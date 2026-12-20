//! 应用壳（P1 最小状态窗口；P3 会被应用框架替换）。
//!
//! 这里落地 §3.1 / §3.2 的运行规则：
//! - `App::update` 是排空通道与变更状态的唯一入口（`AppState::apply_*`）；
//! - `App::ui` 只读状态快照、处理本帧输入；
//! - 关闭窗口先置停机态并保留窗口，后端排空退出后再退出进程；
//! - 后端异常退出在窗口内用 `alert_dialog` 提示；
//! - 失效域只在视图可见时重取（S7），SSE 断联 3 秒进入失联态，
//!   非 live 时 5 秒降级轮询。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use cpui::{App, AppControl, FileDialog, FileDialogOutcome, Ui, Window};
use cpui_desktop::SingleInstance;
use serde::de::DeserializeOwned;
use serde_json::Value;
use wr_viewmodel::dto::{AppConfig, AppInfo, GatewayStatus, RuntimeControl};

use crate::backend::{BackendEvent, BackendHandle};
use crate::client::error::ManagementError;
use crate::client::events::{SseNotice, SseStatus};
use crate::client::management::{ApiMethod, ManagementApi};
use crate::log;
use crate::platform::{autostart, export};
use crate::runtime::channel::{Post, Update};
use crate::runtime::invalidation::{DomainInvalidator, STATUS_MIN_INTERVAL};
use crate::runtime::slot::FetchSlot;
use crate::runtime::threads::{
    QuietPollerHandle, SseHandle, TimerWorker, spawn_quiet_poller, spawn_rpc,
};
use crate::runtime::timers::DeadlineTable;

/// 定时逻辑的计时键。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DeadlineKind {
    Invalidation,
    Unreachable,
    DegradedPoll,
}

use crate::ui::i18n::{Lang, TextKey, t};

/// 窗口尺寸（沿用现版 1280×820、最小 960×640）。
pub const WINDOW_WIDTH: f32 = 1280.0;
pub const WINDOW_HEIGHT: f32 = 820.0;
pub const WINDOW_MIN_WIDTH: f32 = 960.0;
pub const WINDOW_MIN_HEIGHT: f32 = 640.0;

/// 后端不可达多久进入失联态。
pub const UNREACHABLE_AFTER: Duration = Duration::from_secs(3);
/// 非 live 时降级轮询间隔。
pub const DEGRADED_POLL_INTERVAL: Duration = Duration::from_secs(5);
/// 后端异常退出提示弹窗键。
const ALERT_DIALOG_KEY: &str = "backend-exit";
/// 导出保存对话框键。
const EXPORT_DIALOG_KEY: &str = "export-data";

/// 后端阶段。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackendPhase {
    Running,
    Draining,
    Exited,
}

/// 界面侧的 SSE 连接态（含停机后的 Stopped）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionView {
    Connecting,
    Live,
    Reconnecting,
    Stopped,
}

impl ConnectionView {
    fn from_status(status: SseStatus) -> Self {
        match status {
            SseStatus::Connecting => ConnectionView::Connecting,
            SseStatus::Live => ConnectionView::Live,
            SseStatus::Reconnecting => ConnectionView::Reconnecting,
        }
    }
}

/// 状态域（取数槽种类）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotKind {
    AppInfo,
    Gateway,
    RuntimeControl,
}

/// 把一次管理面 RPC 的 `value` 解析为视图模型 DTO（P2 起不再手写
/// `serde_json::Value` 字段提取；解析失败按可恢复错误记日志）。
fn parse_dto<T: DeserializeOwned + Default>(method: ApiMethod, value: &Value) -> Result<T, String> {
    serde_json::from_value::<T>(value.clone()).map_err(|error| {
        log::recoverable(&format!("解析 {} 回包为 DTO 失败: {error}", method.name()));
        format!("{} 回包格式异常: {error}", method.name())
    })
}

/// 导出流程状态。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ExportState {
    #[default]
    Idle,
    Fetching,
    Choosing,
    Canceled,
    Written(String),
    Failed(String),
}

/// 应用状态（`update` 里经 `apply_*` 变更；`ui` 只读）。
#[derive(Debug)]
pub struct AppState {
    pub lang: Lang,
    pub backend_phase: BackendPhase,
    pub connection: ConnectionView,
    pub disconnected_since: Option<Instant>,
    pub unreachable: bool,
    pub events_seen: u64,
    pub last_event: Option<String>,
    pub gateway: FetchSlot<GatewayStatus>,
    pub runtime_control: FetchSlot<RuntimeControl>,
    pub app_info: FetchSlot<AppInfo>,
    pub invalidator: DomainInvalidator,
    pub alert: Option<String>,
    pub export: ExportState,
    pub service_stopping: bool,
    pub log_dir: String,
    pub data_dir_hint: String,
}

impl AppState {
    pub fn new(log_dir: String, data_dir_hint: String) -> Self {
        Self {
            lang: Lang::default(),
            backend_phase: BackendPhase::Running,
            connection: ConnectionView::Connecting,
            disconnected_since: None,
            unreachable: false,
            events_seen: 0,
            last_event: None,
            gateway: FetchSlot::new(),
            runtime_control: FetchSlot::new(),
            app_info: FetchSlot::new(),
            invalidator: DomainInvalidator::new(),
            alert: None,
            export: ExportState::Idle,
            service_stopping: false,
            log_dir,
            data_dir_hint,
        }
    }

    /// 应用一条 SSE 通知（纯状态变更）。
    pub fn apply_sse(&mut self, notice: SseNotice, now: Instant) {
        match notice {
            SseNotice::Status(status) => {
                let view = ConnectionView::from_status(status);
                if self.connection != view {
                    log::sse_status(&format!("{:?} -> {:?}", self.connection, view));
                }
                self.connection = view;
                match view {
                    ConnectionView::Live => {
                        self.disconnected_since = None;
                        self.unreachable = false;
                    }
                    ConnectionView::Connecting | ConnectionView::Reconnecting => {
                        self.disconnected_since.get_or_insert(now);
                    }
                    ConnectionView::Stopped => {}
                }
            }
            SseNotice::Event(event) => {
                self.events_seen += 1;
                self.last_event = Some(event.event_type.clone());
                self.invalidator.add_event(&event.event_type, now);
            }
            SseNotice::Reconnected => {
                log::sse_reconnected();
                self.connection = ConnectionView::Live;
                self.disconnected_since = None;
                self.unreachable = false;
                // 重连成功：全量刷新活跃查询（P1 只有 status 组）。
                self.invalidator.add_event("gateway-status", now);
            }
            SseNotice::ServiceStopping => {
                log::sse_service_stopping(0);
                self.connection = ConnectionView::Stopped;
                self.disconnected_since = None;
                self.unreachable = false;
                self.service_stopping = true;
                if self.backend_phase == BackendPhase::Running {
                    self.backend_phase = BackendPhase::Draining;
                }
            }
        }
    }

    /// 后端线程退出（纯状态变更）。
    pub fn apply_backend_exited(&mut self, result: Result<(), String>) {
        let was_draining = self.backend_phase == BackendPhase::Draining;
        self.backend_phase = BackendPhase::Exited;
        self.connection = ConnectionView::Stopped;
        self.disconnected_since = None;
        self.unreachable = false;
        match result {
            Ok(()) if was_draining || self.service_stopping => {}
            Ok(()) => self.alert = Some("后端已退出".to_owned()),
            Err(message) => self.alert = Some(message),
        }
    }
}

/// 一次 RPC 的去向。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PendingRequest {
    Slot { kind: SlotKind, generation: u64 },
    StartupConfig,
    ExportData,
}

/// 构造应用所需的运行时依赖（由 `lib::run` 装配）。
pub struct Runtime {
    pub post: Post,
    pub rx: Receiver<Update>,
    pub client: Arc<dyn ManagementApi>,
    pub backend: BackendHandle,
    pub instance: Option<SingleInstance>,
    pub web_port: u16,
    pub token: String,
    pub log_dir: PathBuf,
    pub data_dir: PathBuf,
}

/// 桌面应用（实现 CPUI [`App`]）。
pub struct DesktopApp {
    pub state: AppState,
    rx: Option<Receiver<Update>>,
    post: Post,
    client: Arc<dyn ManagementApi>,
    backend: Option<BackendHandle>,
    sse: Option<SseHandle>,
    timers: Option<TimerWorker>,
    pollers: Vec<QuietPollerHandle>,
    instance: Option<SingleInstance>,
    pending: HashMap<u64, PendingRequest>,
    next_request_id: u64,
    deadlines: DeadlineTable<DeadlineKind>,
    last_degraded_poll: Option<Instant>,
    drain_started: Option<Instant>,
    export_payload: Option<String>,
    export_dialog_opened: bool,
    alert_opened: bool,
    startup_sync_requested: bool,
    web_port: u16,
    token: String,
}

impl DesktopApp {
    /// 生产构造：启动 SSE 线程、定时唤醒线程，并发出启动取数。
    pub fn new(runtime: Runtime) -> Self {
        let sse = SseHandle::spawn(
            runtime.web_port,
            runtime.token.clone(),
            runtime.post.clone(),
        );
        let timers = TimerWorker::spawn();
        let mut app = Self {
            state: AppState::new(
                runtime.log_dir.display().to_string(),
                runtime.data_dir.display().to_string(),
            ),
            rx: Some(runtime.rx),
            post: runtime.post.clone(),
            client: runtime.client.clone(),
            backend: Some(runtime.backend),
            sse: Some(sse),
            timers: Some(timers),
            pollers: Vec::new(),
            instance: runtime.instance,
            pending: HashMap::new(),
            next_request_id: 1,
            deadlines: DeadlineTable::new(),
            last_degraded_poll: None,
            drain_started: None,
            export_payload: None,
            export_dialog_opened: false,
            alert_opened: false,
            startup_sync_requested: false,
            web_port: runtime.web_port,
            token: runtime.token,
        };
        // P1 的最小状态窗口始终可见（P3 起按视图可见性切换）。
        app.state.invalidator.set_visible(true);
        app.start_slot_fetch(SlotKind::AppInfo);
        app.start_slot_fetch(SlotKind::Gateway);
        app.start_slot_fetch(SlotKind::RuntimeControl);
        // 静默刷新：与 SSE 心跳驱动的 status 组 3s 最小间隔同节奏；值不变不唤醒。
        for method in [ApiMethod::GetGatewayStatus, ApiMethod::GetRuntimeControl] {
            app.pollers.push(spawn_quiet_poller(
                app.post.clone(),
                app.client.clone(),
                method,
                STATUS_MIN_INTERVAL,
            ));
        }
        app
    }

    /// 测试/冒烟用：不启动线程、不连后端，仅以给定状态渲染。
    pub fn for_harness(state: AppState) -> Self {
        let (post, rx) = Post::new();
        Self {
            state,
            rx: Some(rx),
            post,
            client: Arc::new(NoopClient),
            backend: None,
            sse: None,
            timers: None,
            pollers: Vec::new(),
            instance: None,
            pending: HashMap::new(),
            next_request_id: 1,
            deadlines: DeadlineTable::new(),
            last_degraded_poll: None,
            drain_started: None,
            export_payload: None,
            export_dialog_opened: false,
            alert_opened: false,
            startup_sync_requested: true,
            web_port: 0,
            token: String::new(),
        }
    }

    fn next_id(&mut self) -> u64 {
        let id = self.next_request_id;
        self.next_request_id += 1;
        id
    }

    /// 发起一次取数：开始槽（保留旧数据）→ 记 pending → 起请求线程。
    fn start_slot_fetch(&mut self, kind: SlotKind) {
        let (method, generation) = match kind {
            SlotKind::AppInfo => (ApiMethod::GetAppInfo, self.state.app_info.begin()),
            SlotKind::Gateway => (ApiMethod::GetGatewayStatus, self.state.gateway.begin()),
            SlotKind::RuntimeControl => (
                ApiMethod::GetRuntimeControl,
                self.state.runtime_control.begin(),
            ),
        };
        let request_id = self.next_id();
        self.pending
            .insert(request_id, PendingRequest::Slot { kind, generation });
        spawn_rpc(
            self.post.clone(),
            self.client.clone(),
            request_id,
            method,
            Vec::new(),
        );
    }

    /// 启动对账：读一次 getConfig，按 `launchAtLogin` 同步 OS 登录项。
    pub fn start_startup_config_sync(&mut self) {
        if self.startup_sync_requested {
            return;
        }
        self.startup_sync_requested = true;
        let request_id = self.next_id();
        self.pending
            .insert(request_id, PendingRequest::StartupConfig);
        spawn_rpc(
            self.post.clone(),
            self.client.clone(),
            request_id,
            ApiMethod::GetConfig,
            Vec::new(),
        );
    }

    fn start_export(&mut self) {
        if matches!(
            self.state.export,
            ExportState::Fetching | ExportState::Choosing
        ) {
            return;
        }
        self.state.export = ExportState::Fetching;
        let request_id = self.next_id();
        self.pending.insert(request_id, PendingRequest::ExportData);
        spawn_rpc(
            self.post.clone(),
            self.client.clone(),
            request_id,
            ApiMethod::ExportData,
            Vec::new(),
        );
    }

    /// 按失效前缀发起对应取数（P1 只消费 status 组；其余域在 P4~P9 接入）。
    pub fn fetch_dirty(&mut self, prefixes: Vec<&'static [&'static str]>) {
        for prefix in prefixes {
            match prefix {
                ["status", "gateway"] => self.start_slot_fetch(SlotKind::Gateway),
                ["status", "runtime-control"] => self.start_slot_fetch(SlotKind::RuntimeControl),
                _ => {}
            }
        }
    }

    /// 把一条 `Update` 应用到状态（唯一状态变更入口）。
    fn apply_update(&mut self, update: Update, now: Instant) {
        match update {
            Update::Backend(BackendEvent::Ready(_)) => {}
            Update::Backend(BackendEvent::Exited(result)) => {
                let drain_ms = self
                    .drain_started
                    .map(|started| now.saturating_duration_since(started).as_millis());
                match &result {
                    Ok(()) => {
                        log::backend_exited(Ok(()));
                        if let Some(ms) = drain_ms {
                            log::backend_drained(ms);
                        }
                    }
                    Err(message) => log::backend_exited(Err(message.as_str())),
                }
                if let Some(sse) = &self.sse {
                    sse.stop();
                }
                for poller in &self.pollers {
                    poller.stop();
                }
                self.state.apply_backend_exited(result);
            }
            Update::Sse(notice) => self.state.apply_sse(notice, now),
            Update::Refreshed { method, value } => match method {
                ApiMethod::GetGatewayStatus => {
                    if let Ok(status) = parse_dto::<GatewayStatus>(method, &value) {
                        self.state.gateway.replace(status);
                        log::status_refreshed(method.name());
                    }
                }
                ApiMethod::GetRuntimeControl => {
                    if let Ok(control) = parse_dto::<RuntimeControl>(method, &value) {
                        self.state.runtime_control.replace(control);
                    }
                }
                _ => {}
            },
            Update::RpcDone {
                request_id,
                method,
                result,
                elapsed_ms,
            } => {
                if let Err(error) = &result {
                    log::rpc_failed(method.name(), elapsed_ms, &error.reason());
                }
                let Some(pending) = self.pending.remove(&request_id) else {
                    log::recoverable(&format!("收到未知 request_id 的 RPC 结果: {request_id}"));
                    return;
                };
                match pending {
                    PendingRequest::Slot { kind, generation } => {
                        let applied = match (kind, result) {
                            (SlotKind::AppInfo, Ok(value)) => {
                                let parsed = parse_dto::<AppInfo>(method, &value);
                                self.state.app_info.apply(generation, parsed)
                            }
                            (SlotKind::AppInfo, Err(error)) => {
                                self.state.app_info.apply(generation, Err(error.reason()))
                            }
                            (SlotKind::Gateway, Ok(value)) => {
                                let parsed = parse_dto::<GatewayStatus>(method, &value);
                                self.state.gateway.apply(generation, parsed)
                            }
                            (SlotKind::Gateway, Err(error)) => {
                                self.state.gateway.apply(generation, Err(error.reason()))
                            }
                            (SlotKind::RuntimeControl, Ok(value)) => {
                                let parsed = parse_dto::<RuntimeControl>(method, &value);
                                self.state.runtime_control.apply(generation, parsed)
                            }
                            (SlotKind::RuntimeControl, Err(error)) => self
                                .state
                                .runtime_control
                                .apply(generation, Err(error.reason())),
                        };
                        if !applied {
                            log::recoverable(&format!(
                                "丢弃过期取数结果: {} (gen {generation})",
                                method.name()
                            ));
                        }
                    }
                    PendingRequest::StartupConfig => match result {
                        Ok(value) => self.reconcile_autostart(&value),
                        Err(error) => log::recoverable(&format!(
                            "读后端配置失败（跳过开机自启对账）: {}",
                            error.reason()
                        )),
                    },
                    PendingRequest::ExportData => match result {
                        Ok(value) => match serde_json::to_string_pretty(&value) {
                            Ok(text) => {
                                self.export_payload = Some(text);
                                self.state.export = ExportState::Choosing;
                            }
                            Err(error) => {
                                self.state.export =
                                    ExportState::Failed(format!("导出内容序列化失败: {error}"));
                            }
                        },
                        Err(error) => {
                            self.state.export = ExportState::Failed(error.reason());
                        }
                    },
                }
            }
        }
    }

    fn reconcile_autostart(&mut self, config: &Value) {
        // 类型化读取 `launchAtLogin`（P2：DTO 替代 Value 字段提取）。
        let enabled = match serde_json::from_value::<AppConfig>(config.clone()) {
            Ok(parsed) => parsed.launch_at_login,
            Err(error) => {
                log::recoverable(&format!(
                    "解析 getConfig 回包为 DTO 失败（回退原始字段读取）: {error}"
                ));
                config
                    .get("launchAtLogin")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            }
        };
        if std::env::var("WROUTER_DESKTOP_SKIP_AUTOSTART_SYNC").as_deref() == Ok("1") {
            return;
        }
        match autostart::apply(enabled) {
            Ok(changed) => {
                if changed {
                    log::recoverable(&format!("开机自启已同步为 launchAtLogin={enabled}"));
                }
            }
            Err(error) => log::recoverable(&format!("开机自启对账失败: {error}")),
        }
    }

    /// 关闭窗口请求：后端还在跑时置停机态、保留窗口等排空；已退出才允许关闭。
    pub fn request_close(&mut self) -> bool {
        match self.state.backend_phase {
            BackendPhase::Running => {
                self.begin_drain();
                false
            }
            BackendPhase::Draining => false,
            BackendPhase::Exited => true,
        }
    }

    fn begin_drain(&mut self) {
        if self.state.backend_phase != BackendPhase::Running {
            return;
        }
        self.state.backend_phase = BackendPhase::Draining;
        self.drain_started = Some(Instant::now());
        log::backend_stop_requested();
        if let Some(backend) = self.backend.as_mut() {
            backend.stop();
        }
        if let Some(sse) = &self.sse {
            sse.stop();
        }
        for poller in &self.pollers {
            poller.stop();
        }
    }

    /// 失联后的「重新检测」：重启 SSE 连接并刷新状态域。
    pub fn recheck(&mut self) {
        if let Some(sse) = self.sse.take() {
            sse.stop();
        }
        self.sse = Some(SseHandle::spawn(
            self.web_port,
            self.token.clone(),
            self.post.clone(),
        ));
        let now = Instant::now();
        self.state.unreachable = false;
        self.state.disconnected_since = Some(now);
        self.state.connection = ConnectionView::Connecting;
        self.last_degraded_poll = None;
        self.start_slot_fetch(SlotKind::Gateway);
        self.start_slot_fetch(SlotKind::RuntimeControl);
    }

    /// 定时逻辑：失效域到期、失联判定、降级轮询，然后重排截止时间。
    fn process_timers(&mut self, now: Instant) {
        // 1) 失效合并器到期 → 可见时取走待重取前缀（S7）。
        let prefixes = self.state.invalidator.take_due(now);
        self.fetch_dirty(prefixes);

        // 2) 失联判定：SSE 断开连续 3 秒。
        if self.state.backend_phase == BackendPhase::Running
            && !self.state.unreachable
            && let Some(since) = self.state.disconnected_since
            && now.saturating_duration_since(since) >= UNREACHABLE_AFTER
        {
            self.state.unreachable = true;
            log::recoverable("SSE 连续 3 秒不可达：进入失联态");
        }

        // 3) 非 live 时 5 秒降级轮询（只刷可见视图；P1 视图始终可见）。
        //    第一次轮询在断联满 5 秒时（断联起点之前已有初始取数）。
        if self.state.backend_phase == BackendPhase::Running
            && self.state.connection != ConnectionView::Live
        {
            let base = self.last_degraded_poll.or(self.state.disconnected_since);
            let due =
                base.is_none_or(|at| now.saturating_duration_since(at) >= DEGRADED_POLL_INTERVAL);
            if due {
                self.last_degraded_poll = Some(now);
                self.state.invalidator.mark_dirty(&["status", "gateway"]);
                self.state
                    .invalidator
                    .mark_dirty(&["status", "runtime-control"]);
                let prefixes = self.state.invalidator.take_due(now);
                self.fetch_dirty(prefixes);
            }
        } else if self.state.connection == ConnectionView::Live {
            self.last_degraded_poll = None;
        }

        self.schedule_timers(now);
    }

    fn schedule_timers(&mut self, now: Instant) {
        self.deadlines.clear(&DeadlineKind::Invalidation);
        if let Some(at) = self.state.invalidator.next_deadline() {
            self.deadlines.set(
                DeadlineKind::Invalidation,
                at.max(now + Duration::from_millis(1)),
            );
        }
        self.deadlines.clear(&DeadlineKind::Unreachable);
        if self.state.backend_phase == BackendPhase::Running
            && !self.state.unreachable
            && let Some(since) = self.state.disconnected_since
        {
            let at = since + UNREACHABLE_AFTER;
            if at > now {
                self.deadlines.set(DeadlineKind::Unreachable, at);
            }
        }
        self.deadlines.clear(&DeadlineKind::DegradedPoll);
        if self.state.backend_phase == BackendPhase::Running
            && self.state.connection != ConnectionView::Live
        {
            let base = self
                .last_degraded_poll
                .or(self.state.disconnected_since)
                .unwrap_or(now);
            let at = (base + DEGRADED_POLL_INTERVAL).max(now + Duration::from_millis(1));
            self.deadlines.set(DeadlineKind::DegradedPoll, at);
        }
        if let Some(timers) = &self.timers {
            timers.set_deadline(self.deadlines.next());
        }
    }

    /// 处理每帧的导出对话框流程（`ui.show_file_dialog` + `file_dialog_outcome`）。
    fn poll_export_dialog(&mut self, ui: &mut Ui<'_>) {
        if self.state.export == ExportState::Choosing
            && !self.export_dialog_opened
            && self.export_payload.is_some()
        {
            ui.show_file_dialog(
                EXPORT_DIALOG_KEY,
                FileDialog::save_file()
                    .file_name(export::EXPORT_FILE_NAME)
                    .filter("JSON", &["json"]),
            );
            self.export_dialog_opened = true;
        }
        if !self.export_dialog_opened {
            return;
        }
        let outcome = ui
            .file_dialog_outcome(EXPORT_DIALOG_KEY)
            .map(|outcome| match outcome {
                FileDialogOutcome::Chosen(paths) => {
                    Some(ExportDialogResult::Chosen(paths.first().cloned()))
                }
                FileDialogOutcome::Cancelled => Some(ExportDialogResult::Canceled),
                FileDialogOutcome::Unavailable => Some(ExportDialogResult::Unavailable),
                _ => None,
            });
        let Some(Some(result)) = outcome else {
            return;
        };
        self.export_dialog_opened = false;
        let payload = self.export_payload.take().unwrap_or_default();
        match result {
            ExportDialogResult::Chosen(Some(path)) => match export::write_export(&path, &payload) {
                Ok(()) => {
                    self.state.export = ExportState::Written(path.display().to_string());
                }
                Err(error) => self.state.export = ExportState::Failed(error),
            },
            ExportDialogResult::Chosen(None) | ExportDialogResult::Canceled => {
                self.state.export = ExportState::Canceled;
            }
            ExportDialogResult::Unavailable => {
                self.state.export = ExportState::Failed(
                    bi(
                        self.state.lang,
                        "系统文件对话框不可用",
                        "File dialog unavailable",
                    )
                    .to_owned(),
                );
            }
        }
    }

    fn app_version(&self) -> String {
        self.state
            .app_info
            .data()
            .map(|info| info.version.clone())
            .filter(|version| !version.is_empty())
            .unwrap_or_else(|| wr_server::VERSION.to_owned())
    }
}

enum ExportDialogResult {
    Chosen(Option<PathBuf>),
    Canceled,
    Unavailable,
}

/// 仅 P1 最小状态窗口临时使用的双语文案（P3 应用框架替换后全部使用 `TextKey`）。
fn bi(lang: Lang, zh: &'static str, en: &'static str) -> &'static str {
    match lang {
        Lang::Zh => zh,
        Lang::En => en,
    }
}

fn connection_label(lang: Lang, connection: ConnectionView) -> &'static str {
    match connection {
        ConnectionView::Connecting => bi(lang, "连接中", "Connecting"),
        ConnectionView::Live => bi(lang, "实时", "Live"),
        ConnectionView::Reconnecting => bi(lang, "重连中", "Reconnecting"),
        ConnectionView::Stopped => bi(lang, "已停止", "Stopped"),
    }
}

fn gateway_state_key(state: &str) -> Option<TextKey> {
    match state {
        "running" => Some(TextKey::Running),
        "stopped" => Some(TextKey::Paused),
        "starting" => Some(TextKey::GatewayStarting),
        "error" => Some(TextKey::GatewayError),
        _ => None,
    }
}

struct NoopClient;

impl ManagementApi for NoopClient {
    fn call(&self, method: ApiMethod, _args: Vec<Value>) -> Result<Value, ManagementError> {
        Err(ManagementError::Transport {
            method,
            message: "test client".to_owned(),
        })
    }
}

impl App for DesktopApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.poll_export_dialog(ui);

        if let Some(message) = self.state.alert.clone() {
            if !self.alert_opened {
                ui.open_dialog(ALERT_DIALOG_KEY);
                self.alert_opened = true;
            }
            let lang = self.state.lang;
            let description = format!(
                "{message}\n{}: {}",
                bi(lang, "日志目录", "Log directory"),
                self.state.log_dir
            );
            let confirmed = ui
                .alert_dialog(ALERT_DIALOG_KEY, t(lang, TextKey::ServiceStopped))
                .description(description)
                .confirm(t(lang, TextKey::Confirm))
                .danger()
                .confirmed();
            if confirmed {
                ui.quit();
            }
        }

        let lang = self.state.lang;
        let version = self.app_version();
        let title = self.app_title();
        let mut act_export = false;
        let mut act_recheck = false;
        let state = &self.state;

        ui.column().fill().p(20.0).gap(12.0).children(|ui| {
            ui.row().w_fill().items_center().gap(8.0).children(|ui| {
                ui.heading(&title);
                ui.text(format!("v{version}")).muted();
                ui.spacer();
                let badge = ui.badge(format!("SSE {}", connection_label(lang, state.connection)));
                match state.connection {
                    ConnectionView::Live => drop(badge.success()),
                    ConnectionView::Connecting | ConnectionView::Reconnecting => {
                        drop(badge.warning())
                    }
                    ConnectionView::Stopped => drop(badge.danger()),
                }
            });

            if state.unreachable {
                let alert = ui
                    .alert(bi(
                        lang,
                        "SSE 连续 3 秒未收到实时事件；后端可能已失去响应。",
                        "No events received for 3 seconds; the backend may not be responding.",
                    ))
                    .title(bi(lang, "后端失去响应", "Backend not responding"))
                    .danger();
                drop(alert);
            }

            // ---- 后端与网关状态 ----
            ui.card().p(14.0).gap(6.0).children(|ui| {
                ui.row().w_fill().items_center().children(|ui| {
                    ui.text(t(lang, TextKey::GatewayStatus)).font_semibold();
                    ui.spacer();
                    match state.backend_phase {
                        BackendPhase::Running => {
                            if state.connection == ConnectionView::Live {
                                drop(ui.badge(t(lang, TextKey::Running)).success());
                            } else {
                                drop(ui.badge(t(lang, TextKey::Starting)).warning());
                            }
                        }
                        BackendPhase::Draining => {
                            ui.spinner();
                            drop(ui.badge(t(lang, TextKey::StoppingService)).warning());
                        }
                        BackendPhase::Exited => {
                            drop(ui.badge(t(lang, TextKey::ServiceStopped)).danger());
                        }
                    }
                });

                match state.gateway.data() {
                    Some(info) => {
                        let gateway_state = gateway_state_key(&info.state)
                            .map(|key| t(lang, key))
                            .unwrap_or(info.state.as_str());
                        ui.text(format_args!(
                            "{}: {gateway_state}",
                            t(lang, TextKey::GatewayStatus)
                        ));
                        ui.text(format_args!(
                            "{}: {}",
                            t(lang, TextKey::GatewayAddress),
                            if info.endpoint.is_empty() {
                                "-"
                            } else {
                                info.endpoint.as_str()
                            }
                        ))
                        .mono();
                        if let Some(error) = &info.last_error {
                            ui.alert(format_args!("{}: {error}", t(lang, TextKey::GatewayError)))
                                .danger();
                        }
                    }
                    None => {
                        if let Some(error) = state.gateway.error() {
                            ui.alert(format_args!("{}: {error}", t(lang, TextKey::GatewayStatus)))
                                .danger();
                        } else {
                            ui.row().gap(8.0).items_center().children(|ui| {
                                ui.spinner();
                                ui.text(bi(lang, "加载网关状态…", "Loading gateway status…"))
                                    .muted();
                            });
                        }
                    }
                }

                ui.text(format_args!(
                    "{}: {} {}",
                    bi(lang, "SSE 事件", "SSE events"),
                    state.events_seen,
                    state
                        .last_event
                        .as_deref()
                        .map(|event| format!("({event})"))
                        .unwrap_or_default()
                ))
                .muted();
                if let Some(error) = state.gateway.error() {
                    ui.text(format_args!(
                        "{}: {error}",
                        bi(lang, "最近错误", "Last error")
                    ))
                    .muted();
                }
            });

            // ---- 应用信息 ----
            ui.card().p(14.0).gap(6.0).children(|ui| {
                ui.text(bi(lang, "应用信息", "Application")).font_semibold();
                let (data_dir, config_dir) = match state.app_info.data() {
                    Some(info) => (
                        if info.data_dir.is_empty() {
                            state.data_dir_hint.as_str()
                        } else {
                            info.data_dir.as_str()
                        },
                        info.config_dir.as_str(),
                    ),
                    None => (state.data_dir_hint.as_str(), ""),
                };
                ui.text(format_args!(
                    "{}: {data_dir}",
                    t(lang, TextKey::SettingsData)
                ))
                .mono();
                if !config_dir.is_empty() {
                    ui.text(format_args!(
                        "{}: {config_dir}",
                        bi(lang, "配置目录", "Config directory")
                    ))
                    .mono();
                }
                ui.text(format_args!(
                    "{}: {}",
                    bi(lang, "日志目录", "Log directory"),
                    state.log_dir
                ))
                .mono();
                // MiSans 许可条款 1：软件内声明使用 MiSans（关于页 P4 完整呈现）。
                ui.text(crate::ui::fonts::FONT_NOTICE).muted();
            });

            // ---- 操作 ----
            ui.row().gap(8.0).items_center().children(|ui| {
                if ui
                    .button(bi(lang, "导出数据", "Export data"))
                    .small()
                    .loading(state.export == ExportState::Fetching)
                    .clicked()
                {
                    act_export = true;
                }
                if ui.button(t(lang, TextKey::ReCheck)).small().clicked() {
                    act_recheck = true;
                }
                match &state.export {
                    ExportState::Idle => {}
                    ExportState::Fetching => {
                        ui.text(bi(lang, "正在读取导出内容…", "Preparing export…"))
                            .muted();
                    }
                    ExportState::Choosing => {
                        ui.text(bi(lang, "请选择保存位置…", "Choose where to save…"))
                            .muted();
                    }
                    ExportState::Canceled => {
                        ui.text(bi(lang, "已取消导出", "Export canceled")).muted();
                    }
                    ExportState::Written(path) => {
                        ui.text(format_args!("{}: {path}", bi(lang, "已导出", "Exported")));
                    }
                    ExportState::Failed(error) => {
                        ui.alert(format_args!(
                            "{}: {error}",
                            bi(lang, "导出失败", "Export failed")
                        ))
                        .danger();
                    }
                }
            });
        });

        // 排空/加载期间保持帧：转圈动画与关闭流程的界面响应。
        if state.backend_phase == BackendPhase::Draining {
            ui.request_repaint();
        }
        if state.gateway.is_loading() || state.export == ExportState::Fetching {
            ui.request_repaint_after(Duration::from_millis(100));
        }

        if act_export {
            self.start_export();
        }
        if act_recheck {
            self.recheck();
        }
    }

    fn close_requested(&mut self, _window: Window) -> bool {
        self.request_close()
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        self.post.install_waker(app.waker());
        if let Some(timers) = &self.timers {
            timers.set_waker(app.waker());
        }
        if let Some(instance) = &self.instance {
            instance.wake_with(app.waker());
            for activation in instance.activations() {
                app.focus_window_with_token(Window::MAIN, activation.activation_token());
            }
        }

        let now = Instant::now();
        let mut drained = Vec::new();
        if let Some(rx) = &self.rx {
            while let Ok(update) = rx.try_recv() {
                drained.push(update);
            }
        }
        for update in drained {
            self.apply_update(update, now);
        }
        self.process_timers(now);

        // 后端已退出且无待确认的异常提示 → 退出进程；有提示则等用户在弹窗里确认。
        if self.state.backend_phase == BackendPhase::Exited && self.state.alert.is_none() {
            app.quit();
        } else if app.windows().is_empty() {
            // 窗口被用户关闭且无需继续等待（无窗口就不再有界面可显示）。
            app.quit();
        }
    }
}

impl DesktopApp {
    fn app_title(&self) -> String {
        self.state
            .app_info
            .data()
            .map(|info| info.name.clone())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "WRouter".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::events::GatewayEvent;

    fn state() -> AppState {
        AppState::new("C:/logs".to_owned(), "C:/data".to_owned())
    }

    #[test]
    fn gateway_status_parses_rpc_shape_into_typed_dto() {
        let value = serde_json::json!({
            "ok": true,
            "name": "WRouter",
            "version": "0.2.6",
            "endpoint": "http://127.0.0.1:3460",
            "state": "running",
            "gatewayEnabled": true,
            "lastError": null,
        });
        let info = parse_dto::<GatewayStatus>(ApiMethod::GetGatewayStatus, &value).unwrap();
        assert_eq!(info.name, "WRouter");
        assert_eq!(info.version, "0.2.6");
        assert_eq!(info.endpoint, "http://127.0.0.1:3460");
        assert_eq!(info.state, "running");
        assert!(info.gateway_enabled);
        assert_eq!(info.last_error, None);
    }

    #[test]
    fn app_info_and_runtime_control_parse_into_typed_dto() {
        let app_info = serde_json::json!({
            "name": "WRouter",
            "version": "0.2.6",
            "platform": "windows-x86_64",
            "python": "rust (0.2.6)",
            "ports": {"gateway": 3460, "web": 3462, "proxy": 3463},
            "dataDir": "C:/data",
            "configDir": "C:/config",
            "frontendDir": "C:/frontend"
        });
        let parsed = parse_dto::<AppInfo>(ApiMethod::GetAppInfo, &app_info).unwrap();
        assert_eq!(parsed.data_dir, "C:/data");
        assert_eq!(parsed.config_dir, "C:/config");

        let control = serde_json::json!({
            "ok": true,
            "managedBy": "embedded",
            "canPause": true,
            "canExit": false,
            "exitAction": "exitApp",
            "restartHint": "",
            "stopping": false,
            "gatewayState": "running",
            "gatewayEnabled": true,
            "gatewayError": null,
            "gatewayEndpoint": "http://127.0.0.1:3460",
            "gatewayBindHost": "127.0.0.1",
            "networkEndpoints": [],
            "managementEndpoint": "http://127.0.0.1:3462",
            "gatewayAddressSource": "default"
        });
        let parsed = parse_dto::<RuntimeControl>(ApiMethod::GetRuntimeControl, &control).unwrap();
        assert_eq!(parsed.managed_by, "embedded");
        assert!(parsed.can_pause);
        assert!(!parsed.can_exit);
    }

    #[test]
    fn autostart_reconcile_reads_typed_app_config() {
        let config = serde_json::json!({
            "version": 2,
            "preferredProvider": "",
            "Providers": [],
            "APIKEYS": [],
            "policies": {},
            "reliability": {},
            "savings": {"prefixPin": {"enabled": false}, "sticky": {"enabled": false, "ttlSecs": 900, "cacheColdSecs": 300}},
            "modelGroups": [],
            "cost": {"displayCurrency": "CNY", "usdCnyRate": 7.2},
            "theme": "system",
            "launchAtLogin": true,
            "gateway": {"enabled": true, "host": "127.0.0.1", "port": 3460},
            "proxy": {},
            "observability": {},
            "Router": {"fallback": {}}
        });
        let parsed: AppConfig = serde_json::from_value(config).unwrap();
        assert!(parsed.launch_at_login);
    }

    #[test]
    fn sse_status_and_events_update_state() {
        let mut st = state();
        let base = Instant::now();
        st.apply_sse(SseNotice::Status(SseStatus::Connecting), base);
        assert_eq!(st.connection, ConnectionView::Connecting);
        assert_eq!(st.disconnected_since, Some(base));
        st.apply_sse(
            SseNotice::Status(SseStatus::Live),
            base + Duration::from_millis(50),
        );
        assert_eq!(st.connection, ConnectionView::Live);
        assert_eq!(st.disconnected_since, None);
        st.apply_sse(
            SseNotice::Event(GatewayEvent {
                event_type: "gateway-status".to_owned(),
                data: serde_json::json!({"ok": true}),
            }),
            base + Duration::from_millis(100),
        );
        assert_eq!(st.events_seen, 1);
        assert_eq!(st.last_event.as_deref(), Some("gateway-status"));
        // 心跳失效入队（status 组到期由定时逻辑处理）。
        assert_eq!(
            st.invalidator.next_deadline(),
            Some(base + Duration::from_millis(100))
        );
    }

    #[test]
    fn service_stopping_stops_reconnect_and_switches_to_draining() {
        let mut st = state();
        st.apply_sse(SseNotice::ServiceStopping, Instant::now());
        assert_eq!(st.connection, ConnectionView::Stopped);
        assert!(st.service_stopping);
        assert_eq!(st.backend_phase, BackendPhase::Draining);
        // 停机通告不是业务事件。
        assert_eq!(st.events_seen, 0);
    }

    #[test]
    fn abnormal_backend_exit_raises_alert_while_normal_drain_does_not() {
        let mut st = state();
        st.apply_backend_exited(Err("后端异常结束: boom".to_owned()));
        assert_eq!(st.backend_phase, BackendPhase::Exited);
        assert_eq!(st.alert.as_deref(), Some("后端异常结束: boom"));

        let mut st = state();
        st.backend_phase = BackendPhase::Draining;
        st.apply_backend_exited(Ok(()));
        assert_eq!(st.backend_phase, BackendPhase::Exited);
        assert!(st.alert.is_none(), "请求关闭后的正常停机不应弹异常提示");

        let mut st = state();
        st.apply_backend_exited(Ok(()));
        assert!(st.alert.is_some(), "未请求关闭却退出属于异常，应提示");
    }

    #[test]
    fn close_request_enters_draining_and_keeps_window_open() {
        let mut app = DesktopApp::for_harness(state());
        assert!(!app.request_close());
        assert_eq!(app.state.backend_phase, BackendPhase::Draining);
        // 排空中再次关闭仍然保留窗口，直到后端退出。
        assert!(!app.request_close());
        app.state.apply_backend_exited(Ok(()));
        assert!(app.request_close());
    }

    #[test]
    fn unreachable_after_three_seconds_without_sse() {
        let mut app = DesktopApp::for_harness(state());
        let base = Instant::now();
        app.state
            .apply_sse(SseNotice::Status(SseStatus::Reconnecting), base);
        assert!(!app.state.unreachable);
        app.process_timers(base + Duration::from_millis(2999));
        assert!(!app.state.unreachable);
        app.process_timers(base + Duration::from_secs(3));
        assert!(app.state.unreachable);
        // 恢复 live 清除失联态。
        app.state.apply_sse(
            SseNotice::Status(SseStatus::Live),
            base + Duration::from_secs(4),
        );
        assert!(!app.state.unreachable);
    }

    #[test]
    fn degraded_poll_marks_status_dirty_every_five_seconds_when_not_live() {
        let mut app = DesktopApp::for_harness(state());
        app.state.invalidator.set_visible(true);
        let base = Instant::now();
        app.state
            .apply_sse(SseNotice::Status(SseStatus::Reconnecting), base);
        app.process_timers(base);
        assert_eq!(
            app.last_degraded_poll, None,
            "断联起点不立即轮询（已有初始取数）"
        );
        // 满 5 秒：触发第一次降级轮询。
        app.process_timers(base + Duration::from_secs(5));
        assert_eq!(app.last_degraded_poll, Some(base + Duration::from_secs(5)));
        // 5 秒内不再轮询。
        app.process_timers(base + Duration::from_secs(9));
        assert_eq!(app.last_degraded_poll, Some(base + Duration::from_secs(5)));
        // 再满 5 秒：第二次轮询。
        app.process_timers(base + Duration::from_secs(10));
        assert_eq!(app.last_degraded_poll, Some(base + Duration::from_secs(10)));
    }

    #[test]
    fn visible_invalidation_fetches_only_status_prefixes() {
        let mut app = DesktopApp::for_harness(state());
        app.state.invalidator.set_visible(true);
        app.state.connection = ConnectionView::Live;
        let base = Instant::now();
        app.state.apply_sse(
            SseNotice::Event(GatewayEvent {
                event_type: "gateway-status".to_owned(),
                data: serde_json::json!({}),
            }),
            base,
        );
        let gateway_before = app.state.gateway.generation();
        let runtime_before = app.state.runtime_control.generation();
        let app_info_before = app.state.app_info.generation();
        app.process_timers(base);
        // status 组的两个前缀各自触发取数：槽进入 Loading、generation 前进。
        assert!(app.state.gateway.is_loading());
        assert_eq!(app.state.gateway.generation(), gateway_before + 1);
        assert!(app.state.runtime_control.is_loading());
        assert_eq!(app.state.runtime_control.generation(), runtime_before + 1);
        // config 等 P1 未接入的域不触发取数。
        assert_eq!(app.state.app_info.generation(), app_info_before);
    }
}
