//! 应用壳入口（P3 正式应用框架）。
//!
//! 落地 §3.1 / §3.2 的运行规则：
//! - `App::update` 是排空通道与落地异步结果的唯一入口；`App::ui` 只读状态快照、
//!   处理本帧输入与界面本地状态（页签、路由、配置草稿编辑、复制反馈）；
//! - 配置编辑走单一保存通道 [`ConfigKernel`]（P3：状态机 + 最小验证表单；P4 起全部域接入）；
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
use crate::features::config::{ConfigEffect, ConfigKernel, LoadOutcome, SaveRequest};
use crate::features::shell::{self, Route, SettingsPage, ShellActions, UiState};
use crate::log;
use crate::platform::{autostart, export};
use crate::runtime::channel::{Post, Update};
use crate::runtime::invalidation::{DomainInvalidator, STATUS_MIN_INTERVAL};
use crate::runtime::slot::FetchSlot;
use crate::runtime::threads::{
    QuietPollerHandle, SseHandle, TimerWorker, spawn_quiet_poller, spawn_rpc,
};
use crate::runtime::timers::DeadlineTable;
use crate::ui::i18n::{Lang, TextKey, t};

/// 定时逻辑的计时键。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DeadlineKind {
    Invalidation,
    Unreachable,
    DegradedPoll,
}

/// 窗口尺寸（沿用现版 1280×820、最小 960×640）。
pub const WINDOW_WIDTH: f32 = 1280.0;
pub const WINDOW_HEIGHT: f32 = 820.0;
pub const WINDOW_MIN_WIDTH: f32 = 960.0;
pub const WINDOW_MIN_HEIGHT: f32 = 640.0;

/// 后端不可达多久进入失联态。
pub const UNREACHABLE_AFTER: Duration = Duration::from_secs(3);
/// 非 live 时降级轮询间隔。
pub const DEGRADED_POLL_INTERVAL: Duration = Duration::from_secs(5);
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

/// 导出流程状态（P3 保留数据链，导出入口在 P4 设置页）。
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

/// 应用状态（`update` 里经 `apply_*` 变更；`ui` 只读快照）。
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
    pub config: ConfigKernel,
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
            config: ConfigKernel::new(),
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
                // 重连成功：全量刷新活跃查询（status 组与配置）。
                self.invalidator.add_event("gateway-status", now);
                self.invalidator.add_event("config-changed", now);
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
            Ok(()) => self.alert = Some(t(self.lang, TextKey::BackendExited).to_owned()),
            Err(message) => self.alert = Some(message),
        }
    }
}

/// 一次 RPC 的去向。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PendingRequest {
    Slot { kind: SlotKind, generation: u64 },
    ConfigLoad { generation: u64 },
    ConfigSave { save_request_id: u64 },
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
    pub ui_state: UiState,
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
    autostart_reconciled: bool,
    web_port: u16,
    token: String,
}

impl DesktopApp {
    /// 生产构造：启动 SSE 线程、定时唤醒线程，并发出启动取数与配置加载。
    pub fn new(runtime: Runtime) -> Self {
        let sse = SseHandle::spawn(
            runtime.web_port,
            runtime.token.clone(),
            runtime.post.clone(),
        );
        let timers = TimerWorker::spawn();
        let mut state = AppState::new(
            runtime.log_dir.display().to_string(),
            runtime.data_dir.display().to_string(),
        );
        state.lang = Lang::from_locale(&crate::platform::locale::system_locale());
        let mut app = Self {
            state,
            ui_state: UiState::new(Box::new(crate::platform::clipboard::copy_text)),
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
            autostart_reconciled: false,
            web_port: runtime.web_port,
            token: runtime.token,
        };
        // P3 起界面始终有一个可见视图（单窗口）；失效域可见性门控保留给视图级扩展。
        app.state.invalidator.set_visible(true);
        app.start_slot_fetch(SlotKind::AppInfo);
        app.start_slot_fetch(SlotKind::Gateway);
        app.start_slot_fetch(SlotKind::RuntimeControl);
        app.start_config_load(false);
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
            ui_state: UiState::for_harness(),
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
            autostart_reconciled: true,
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

    /// 加载配置（`refresh=false`：首启/重试；`refresh=true`：SSE 触发的静默刷新）。
    pub fn start_config_load(&mut self, refresh: bool) {
        let generation = if refresh {
            self.state.config.begin_refresh()
        } else {
            self.state.config.begin_load()
        };
        let request_id = self.next_id();
        self.pending
            .insert(request_id, PendingRequest::ConfigLoad { generation });
        spawn_rpc(
            self.post.clone(),
            self.client.clone(),
            request_id,
            ApiMethod::GetConfig,
            Vec::new(),
        );
    }

    fn start_config_save(&mut self, request: SaveRequest) {
        let request_id = self.next_id();
        self.pending.insert(
            request_id,
            PendingRequest::ConfigSave {
                save_request_id: request.request_id,
            },
        );
        let args = match serde_json::to_value(&request.config) {
            Ok(value) => vec![value],
            Err(error) => {
                log::recoverable(&format!("序列化配置失败（按保存失败处理）: {error}"));
                Vec::new()
            }
        };
        spawn_rpc(
            self.post.clone(),
            self.client.clone(),
            request_id,
            ApiMethod::SaveConfig,
            args,
        );
    }

    /// 驱动配置保存通道：把已到期 / 动作型的保存请求发出去（一次只发一个）。
    pub fn flush_config_effects(&mut self, now: Duration) {
        loop {
            let Some(effect) = self.state.config.take_effect(now) else {
                break;
            };
            match effect {
                ConfigEffect::SaveConfig(request) => self.start_config_save(request),
            }
        }
    }

    /// F5 / Ctrl+R：刷新当前视图用到的数据（P3 快速开始 = 网关状态 + 配置）。
    pub fn refresh_current_view(&mut self) {
        self.start_slot_fetch(SlotKind::Gateway);
        self.start_slot_fetch(SlotKind::RuntimeControl);
        self.start_config_load(true);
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

    /// 按失效前缀发起对应取数（status 组与配置；其余域在 P4~P9 接入）。
    pub fn fetch_dirty(&mut self, prefixes: Vec<&'static [&'static str]>) {
        for prefix in prefixes {
            match prefix {
                ["status", "gateway"] => self.start_slot_fetch(SlotKind::Gateway),
                ["status", "runtime-control"] => self.start_slot_fetch(SlotKind::RuntimeControl),
                ["config"] => self.start_config_load(true),
                _ => {}
            }
        }
    }

    /// 把一条 `Update` 应用到状态（异步结果唯一落地入口）。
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
                    PendingRequest::ConfigLoad { generation } => {
                        let parsed = match result {
                            Ok(value) => parse_dto::<AppConfig>(ApiMethod::GetConfig, &value),
                            Err(error) => Err(error.reason()),
                        };
                        let outcome = self.state.config.apply_loaded(generation, parsed);
                        match outcome {
                            LoadOutcome::LoadedFirst => {
                                log::recoverable("配置加载完成");
                                self.reconcile_autostart();
                            }
                            LoadOutcome::FailedFirst(message) => {
                                log::recoverable(&format!("读取配置失败（保持只读）: {message}"));
                            }
                            LoadOutcome::FailedRefresh(message) => {
                                log::recoverable(&format!("刷新配置失败（保留旧配置）: {message}"));
                            }
                            LoadOutcome::LoadedRefresh => {
                                self.reconcile_autostart();
                            }
                            LoadOutcome::Ignored => {
                                log::recoverable(&format!(
                                    "丢弃过期配置加载结果 (gen {generation})"
                                ));
                            }
                        }
                    }
                    PendingRequest::ConfigSave { save_request_id } => {
                        let parsed = match result {
                            Ok(value) => parse_dto::<AppConfig>(ApiMethod::SaveConfig, &value),
                            Err(error) => Err(error.reason()),
                        };
                        let applied = self.state.config.apply_save_result(save_request_id, parsed);
                        if !applied {
                            log::recoverable("丢弃未知或过期的保存回包");
                        }
                    }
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

    /// 开机自启与配置对账（首次配置加载成功后一次；与 P1 行为一致）。
    fn reconcile_autostart(&mut self) {
        if self.autostart_reconciled {
            return;
        }
        let Some(config) = self.state.config.saved() else {
            return;
        };
        self.autostart_reconciled = true;
        let enabled = config.launch_at_login;
        if std::env::var("WROUTER_DESKTOP_SKIP_AUTOSTART_SYNC").as_deref() == Ok("1") {
            return;
        }
        match autostart::apply(enabled) {
            Ok(true) => log::recoverable(&format!("开机自启已同步为 launchAtLogin={enabled}")),
            Ok(false) => {}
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
        let now = Instant::now();
        self.state.unreachable = false;
        self.state.disconnected_since = Some(now);
        self.state.connection = ConnectionView::Connecting;
        self.last_degraded_poll = None;
        if self.backend.is_some() || self.sse.is_some() {
            if let Some(sse) = self.sse.take() {
                sse.stop();
            }
            self.sse = Some(SseHandle::spawn(
                self.web_port,
                self.token.clone(),
                self.post.clone(),
            ));
        }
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

        // 3) 非 live 时 5 秒降级轮询（只刷可见视图；P3 视图始终可见）。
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
                self.state.invalidator.mark_dirty(&["config"]);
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
                self.state.export = ExportState::Failed("file dialog unavailable".to_owned());
            }
        }
    }

    fn apply_shell_actions(&mut self, actions: ShellActions) {
        if actions.open_settings_gateway {
            self.ui_state.open_settings(SettingsPage::Gateway);
        }
        if actions.recheck {
            self.recheck();
        }
        if actions.retry_config {
            self.start_config_load(false);
        }
        if actions.dismiss_config_error {
            self.state.config.dismiss_error();
        }
        if actions.refresh_view {
            self.refresh_current_view();
        }
    }

    /// P4 起导出入口在设置页；P3 保留内部方法挂到数据链上（避免临时窗口回归）。
    #[allow(dead_code)]
    pub fn trigger_export(&mut self) {
        self.start_export();
    }

    /// 当前语言（界面与测试读）。
    pub fn lang(&self) -> Lang {
        self.state.lang
    }

    /// 当前路由（测试读）。
    pub fn route(&self) -> &Route {
        &self.ui_state.route
    }
}

enum ExportDialogResult {
    Chosen(Option<PathBuf>),
    Canceled,
    Unavailable,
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

        let actions = shell::view(ui, &self.state, &mut self.ui_state);
        self.apply_shell_actions(actions);

        let now = ui.elapsed();
        self.flush_config_effects(now);
        if let Some(due) = self.state.config.next_deadline() {
            ui.request_repaint_after(due.saturating_sub(now).max(Duration::from_millis(1)));
        }
        if self.state.export == ExportState::Fetching {
            ui.request_repaint_after(Duration::from_millis(100));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::events::GatewayEvent;
    use crate::features::config::{ConfigPhase, SaveKind};
    use serde_json::json;

    fn state() -> AppState {
        let mut state = AppState::new("C:/logs".to_owned(), "C:/data".to_owned());
        state.lang = Lang::En;
        state
    }

    fn sample_config_json() -> Value {
        json!({
            "version": 2,
            "preferredProvider": "alpha",
            "Providers": [],
            "APIKEYS": [],
            "policies": {},
            "reliability": {},
            "savings": {"prefixPin": {"enabled": false}, "sticky": {"enabled": false, "ttlSecs": 900, "cacheColdSecs": 300}},
            "modelGroups": [],
            "cost": {"displayCurrency": "CNY", "usdCnyRate": 7.2},
            "theme": "system",
            "launchAtLogin": false,
            "gateway": {"enabled": true, "host": "127.0.0.1", "port": 3460},
            "proxy": {},
            "observability": {},
            "Router": {"fallback": {}}
        })
    }

    #[test]
    fn gateway_status_parses_rpc_shape_into_typed_dto() {
        let value = json!({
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
        let app_info = json!({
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

        let control = json!({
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
    fn config_load_rpc_result_populates_kernel() {
        let mut app = DesktopApp::for_harness(state());
        let generation = app.state.config.begin_load();
        let request_id = app.next_id();
        app.pending
            .insert(request_id, PendingRequest::ConfigLoad { generation });
        app.apply_update(
            Update::RpcDone {
                request_id,
                method: ApiMethod::GetConfig,
                result: Ok(sample_config_json()),
                elapsed_ms: 1,
            },
            Instant::now(),
        );
        assert_eq!(app.state.config.phase(), &ConfigPhase::Ready);
        assert!(app.state.config.can_edit());
        assert_eq!(
            app.state.config.draft().unwrap().preferred_provider,
            "alpha"
        );
    }

    #[test]
    fn config_load_failure_keeps_read_only_until_retry() {
        let mut app = DesktopApp::for_harness(state());
        let generation = app.state.config.begin_load();
        let request_id = app.next_id();
        app.pending
            .insert(request_id, PendingRequest::ConfigLoad { generation });
        app.apply_update(
            Update::RpcDone {
                request_id,
                method: ApiMethod::GetConfig,
                result: Err(ManagementError::Rejected {
                    method: ApiMethod::GetConfig,
                    reason: "读取配置失败: boom".to_owned(),
                }),
                elapsed_ms: 1,
            },
            Instant::now(),
        );
        assert!(matches!(
            app.state.config.phase(),
            ConfigPhase::Failed(message) if message.contains("boom")
        ));
        assert!(!app.state.config.can_edit());
    }

    #[test]
    fn config_save_effect_round_trips_through_rpc() {
        let mut state = state();
        let config = AppConfig {
            preferred_provider: "alpha".to_owned(),
            ..Default::default()
        };
        state.config = ConfigKernel::ready(config);
        let mut app = DesktopApp::for_harness(state);
        assert!(
            app.state
                .config
                .edit_action(|config| config.launch_at_login = true)
        );

        let now = Duration::from_millis(0);
        app.flush_config_effects(now);
        let (app_request_id, save_request_id) = app
            .pending
            .iter()
            .find_map(|(request_id, pending)| match pending {
                PendingRequest::ConfigSave { save_request_id } => {
                    Some((*request_id, *save_request_id))
                }
                _ => None,
            })
            .expect("动作型编辑应立即产生保存请求");
        let mut response = sample_config_json();
        response["launchAtLogin"] = json!(true);
        app.apply_update(
            Update::RpcDone {
                request_id: app_request_id,
                method: ApiMethod::SaveConfig,
                result: Ok(response),
                elapsed_ms: 2,
            },
            Instant::now(),
        );
        assert!(app.state.config.saved().unwrap().launch_at_login);
        assert!(!app.state.config.is_dirty());
        assert!(!app.state.config.has_in_flight_save());
        let _ = save_request_id;
    }

    #[test]
    fn config_changed_event_schedules_single_debounced_config_refresh() {
        let mut app = DesktopApp::for_harness(state());
        app.state.invalidator.set_visible(true);
        app.state.connection = ConnectionView::Live;
        let base = Instant::now();
        let generation_before = app.state.config.begin_refresh();
        app.apply_update(
            Update::Sse(SseNotice::Event(GatewayEvent {
                event_type: "config-changed".to_owned(),
                data: json!({}),
            })),
            base,
        );
        app.process_timers(base);
        assert!(
            !app.pending
                .values()
                .any(|pending| matches!(pending, PendingRequest::ConfigLoad { .. })),
            "300ms 去抖前不发起取数"
        );
        app.process_timers(base + Duration::from_millis(300));
        let loads: Vec<u64> = app
            .pending
            .values()
            .filter_map(|pending| match pending {
                PendingRequest::ConfigLoad { generation } => Some(*generation),
                _ => None,
            })
            .collect();
        assert_eq!(loads, vec![generation_before + 1]);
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
                data: json!({"ok": true}),
            }),
            base + Duration::from_millis(100),
        );
        assert_eq!(st.events_seen, 1);
        assert_eq!(st.last_event.as_deref(), Some("gateway-status"));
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
        app.process_timers(base + Duration::from_secs(5));
        assert_eq!(app.last_degraded_poll, Some(base + Duration::from_secs(5)));
        app.process_timers(base + Duration::from_secs(9));
        assert_eq!(app.last_degraded_poll, Some(base + Duration::from_secs(5)));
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
                data: json!({}),
            }),
            base,
        );
        let gateway_before = app.state.gateway.generation();
        let runtime_before = app.state.runtime_control.generation();
        let app_info_before = app.state.app_info.generation();
        app.process_timers(base);
        assert!(app.state.gateway.is_loading());
        assert_eq!(app.state.gateway.generation(), gateway_before + 1);
        assert!(app.state.runtime_control.is_loading());
        assert_eq!(app.state.runtime_control.generation(), runtime_before + 1);
        assert_eq!(app.state.app_info.generation(), app_info_before);
        assert!(
            !app.pending
                .values()
                .any(|pending| matches!(pending, PendingRequest::ConfigLoad { .. })),
            "status 组事件不触发配置刷新"
        );
    }

    #[test]
    fn refresh_current_view_refreshes_gateway_and_config() {
        let mut app = DesktopApp::for_harness(state());
        let gateway_before = app.state.gateway.generation();
        let config_generation = app.state.config.begin_refresh();
        app.refresh_current_view();
        assert_eq!(app.state.gateway.generation(), gateway_before + 1);
        assert!(app.pending.values().any(|pending| matches!(
            pending,
            PendingRequest::ConfigLoad { generation } if *generation == config_generation + 1
        )));
    }

    #[test]
    fn save_kind_is_preserved_in_kernel_effect() {
        // 动作型 / 连续输入的保存请求类型在效果里可区分（日志与测试用）。
        let mut kernel = ConfigKernel::ready(AppConfig::default());
        assert!(kernel.edit_input(Duration::from_millis(0), |c| c.theme = "dark".to_owned()));
        match kernel.take_effect(Duration::from_millis(400)) {
            Some(ConfigEffect::SaveConfig(request)) => {
                assert_eq!(request.kind, SaveKind::Continuous)
            }
            other => panic!("expected save effect, got {other:?}"),
        }
    }
}
