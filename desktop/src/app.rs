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

use cpui::{App, AppControl, FileDialog, FileDialogOutcome, Frame, Rect, Ui, Window};
use cpui_desktop::SingleInstance;
use serde::de::DeserializeOwned;
use serde_json::Value;
use wr_viewmodel::dto::logs::{CallLogPage, RequestLogDetail, RequestLogTracePage};
use wr_viewmodel::dto::providers::{
    ClearCredentialCooldownResult, GatewayEndpointSpeedTestResult,
    GatewayProviderConnectivityCheckReport, GatewayProviderEndpointDetectionReport,
    GatewayProviderModelsFetchResult, ProviderCredentialStats, ProxyPresetTestResult,
    ProxyPresetTestTargetResult,
};
use wr_viewmodel::dto::usage::UsageStatsSnapshot;
use wr_viewmodel::dto::{
    AppConfig, AppInfo, ApplyGatewayAddressResult, GatewayStatus, RuntimeControl,
    SetGatewayEnabledResult, StopServiceResult,
};
use wr_viewmodel::format::{NumberUnitLocale, NumberUnitPreference, resolve_number_unit_locale};

use crate::backend::{BackendEvent, BackendHandle};
use crate::client::error::ManagementError;
use crate::client::events::{SseNotice, SseStatus};
use crate::client::management::{ApiMethod, ManagementApi};
use crate::features::api_keys::state::key_id_of;
use crate::features::api_keys::{ApiKeySaveSuccess, ApiKeysAction};
use crate::features::call_log_detail::CallLogDetailAction;
use crate::features::call_logs::CallLogsAction;
use crate::features::config::{
    ConfigEffect, ConfigKernel, LoadOutcome, OptimisticEdit, SaveRequest,
};
use crate::features::gateway::GatewayControl;
use crate::features::prefs::{self, ThemePreference, UiPrefs};
use crate::features::providers::{EndpointTab, ProvidersAction};
use crate::features::settings::SettingsAction;
use crate::features::shell::{
    self, ModelManagementTab, Route, SettingsPage, ShellActions, UiState,
};
use crate::features::usage_stats::{FetchPlan, UsageStatsAction};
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

pub use crate::features::settings::ExportState;

/// 定时逻辑的计时键。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DeadlineKind {
    Invalidation,
    Unreachable,
    DegradedPoll,
    DrainTimeout,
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
/// 停止服务 / 关闭窗口后等待后端退出的上限（超过即给出可观测提示，U5）。
pub const DRAIN_TIMEOUT: Duration = Duration::from_secs(15);
/// 导出保存对话框键。
const EXPORT_DIALOG_KEY: &str = "export-data";
/// 正文 / 流事件「另存」对话框键。
const SAVE_DIALOG_KEY: &str = "wrouter-save-file";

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

/// 应用状态（`update` 里经 `apply_*` 变更；`ui` 只读快照）。
#[derive(Debug)]
pub struct AppState {
    pub lang: Lang,
    /// 系统区域语言（「跟随系统」选项展示与偏好解析用）。
    pub system_lang: Lang,
    pub prefs: UiPrefs,
    /// 首次配置加载成功后是否还需要把 `AppConfig.theme` 作为一次迁移种子。
    pub prefs_seed_pending: bool,
    pub prefs_error: Option<String>,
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
    pub gateway_control: GatewayControl,
    pub invalidator: DomainInvalidator,
    pub alert: Option<String>,
    pub export: ExportState,
    pub service_stopping: bool,
    /// 开始排空的时刻（SSE 停机通告或本地关闭窗口）。
    pub drain_started: Option<Instant>,
    /// 排空全屏态在 `ui.elapsed()` 时间轴上的起点（帧内超时判定用；定时帧不跑 update）。
    pub drain_ui_started: Option<Duration>,
    /// 排空超过 [`DRAIN_TIMEOUT`] 仍未退出（U5 可观测提示）。
    pub drain_timed_out: bool,
    pub log_dir: String,
    pub data_dir_hint: String,
}

impl AppState {
    pub fn new(log_dir: String, data_dir_hint: String) -> Self {
        Self {
            lang: Lang::default(),
            system_lang: Lang::default(),
            prefs: UiPrefs::default(),
            prefs_seed_pending: false,
            prefs_error: None,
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
            gateway_control: GatewayControl::default(),
            invalidator: DomainInvalidator::new(),
            alert: None,
            export: ExportState::Idle,
            service_stopping: false,
            drain_started: None,
            drain_ui_started: None,
            drain_timed_out: false,
            log_dir,
            data_dir_hint,
        }
    }

    /// 当前生效的数字单位偏好（跟随界面语言或显式指定）。
    pub fn number_unit_preference(&self) -> NumberUnitPreference {
        self.prefs.number_units.number_unit_preference()
    }

    /// 当前 compact 数字使用的 locale。
    pub fn number_locale(&self) -> NumberUnitLocale {
        resolve_number_unit_locale(self.number_unit_preference(), self.lang.is_zh())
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
                    self.drain_started.get_or_insert(now);
                    self.drain_ui_started = None;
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
        self.drain_timed_out = false;
        self.drain_ui_started = None;
        match result {
            Ok(()) if was_draining || self.service_stopping => {}
            Ok(()) => self.alert = Some(t(self.lang, TextKey::BackendExited).to_owned()),
            Err(message) => self.alert = Some(message),
        }
    }
}

/// 使用统计双快照的取数种类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UsageStatsKind {
    Stats,
    Activity,
}

/// 一次 RPC 的去向。
#[derive(Clone, Debug, PartialEq)]
enum PendingRequest {
    Slot {
        kind: SlotKind,
        generation: u64,
    },
    ConfigLoad {
        generation: u64,
    },
    ConfigSave {
        save_request_id: u64,
    },
    ExportData,
    ApplyGatewayAddress {
        host: String,
        port: u16,
    },
    SetGatewayEnabled,
    StopService {
        restart_hint: String,
    },
    ProxyTest {
        seq: u64,
    },
    ProxyCheckStep {
        seq: u64,
        preset_id: String,
        url: String,
    },
    SaveApiKeys {
        seq: u64,
        edit: Box<OptimisticEdit>,
    },
    ApiKeyQuotaUsage {
        seq: u64,
    },
    ApiKeyLastUsed {
        seq: u64,
    },
    DetectProviderEndpoints {
        provider_id: String,
        seq: u64,
        tab: EndpointTab,
    },
    FetchProviderModels {
        provider_id: String,
        seq: u64,
    },
    ConnectivityCheck {
        provider_id: String,
        seq: u64,
    },
    CredentialStats {
        provider_id: String,
        seq: u64,
    },
    ClearCooldown {
        provider_id: String,
        account_id: String,
        seq: u64,
    },
    SpeedTest {
        provider_id: String,
        seq: u64,
    },
    CallLogs {
        seq: u64,
    },
    LogDetail {
        seq: u64,
    },
    LogTrace {
        seq: u64,
        offset: i64,
    },
    UsageStats {
        kind: UsageStatsKind,
        seq: u64,
    },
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
    export_payload: Option<String>,
    export_dialog_opened: bool,
    /// 待另存的原始捕获文本（文件名, 内容）。点击「另存」后填入，保存对话框结果后清空。
    pub pending_save: Option<(String, String)>,
    save_dialog_opened: bool,
    /// 同步执行 RPC（仅测试夹具）：动作发出的请求立即得到应答并落地。
    sync_io: bool,
    /// 是否使用 CPUI 原生文件对话框（测试夹具关闭，改用 `complete_export` 注入结果）。
    native_file_dialog: bool,
    prefs_dir: Option<PathBuf>,
    autostart_sync_enabled: bool,
    last_autostart: Option<bool>,
    /// 自启对账调用轨迹（测试断言「写入配置后与注册表对账」）。
    pub autostart_calls: Vec<bool>,
    /// 上一帧路由（视图切换时触发对应域取数 / 脏域重取，S7）。
    last_route: Route,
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
        let system_locale = crate::platform::locale::system_locale();
        let system_lang = Lang::from_locale(&system_locale);
        let (prefs, prefs_seed_pending) = prefs::load_or_default(&runtime.data_dir);
        let mut state = AppState::new(
            runtime.log_dir.display().to_string(),
            runtime.data_dir.display().to_string(),
        );
        state.system_lang = system_lang;
        state.prefs = prefs;
        state.lang = prefs.effective_lang(system_lang);
        state.prefs_seed_pending = prefs_seed_pending;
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
            export_payload: None,
            export_dialog_opened: false,
            pending_save: None,
            save_dialog_opened: false,
            sync_io: false,
            native_file_dialog: true,
            prefs_dir: Some(runtime.data_dir.clone()),
            autostart_sync_enabled: true,
            last_autostart: None,
            autostart_calls: Vec::new(),
            last_route: Route::Quickstart,
            web_port: runtime.web_port,
            token: runtime.token,
        };
        // P9：正文查看器的解析/过滤跑在常驻后台线程（测试夹具保持同步模式）。
        app.ui_state.call_log_detail.use_worker_service();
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
        Self::harness_app(state, Arc::new(NoopClient), false)
    }

    /// 测试用：同步执行的假客户端（动作发出的 RPC 立即应答并经 `apply_rpc_done`
    /// 落地，对应方案 §3.6 的 L3 夹具）。
    pub fn for_harness_with_client(state: AppState, client: Arc<dyn ManagementApi>) -> Self {
        Self::harness_app(state, client, true)
    }

    fn harness_app(state: AppState, client: Arc<dyn ManagementApi>, sync_io: bool) -> Self {
        let (post, rx) = Post::new();
        Self {
            state,
            ui_state: UiState::for_harness(),
            rx: Some(rx),
            post,
            client,
            backend: None,
            sse: None,
            timers: None,
            pollers: Vec::new(),
            instance: None,
            pending: HashMap::new(),
            next_request_id: 1,
            deadlines: DeadlineTable::new(),
            last_degraded_poll: None,
            export_payload: None,
            export_dialog_opened: false,
            pending_save: None,
            save_dialog_opened: false,
            sync_io,
            native_file_dialog: false,
            prefs_dir: None,
            autostart_sync_enabled: false,
            last_autostart: None,
            autostart_calls: Vec::new(),
            last_route: Route::Quickstart,
            web_port: 0,
            token: String::new(),
        }
    }

    /// 测试用：为偏好持久化指定数据目录（`ui-prefs.json` 落盘到该目录）。
    pub fn with_prefs_dir(mut self, dir: PathBuf) -> Self {
        self.prefs_dir = Some(dir);
        self
    }

    /// 测试用：打开真实注册表对账（默认夹具关闭，只记录调用轨迹）。
    pub fn with_autostart_sync(mut self) -> Self {
        self.autostart_sync_enabled = true;
        self
    }

    fn next_id(&mut self) -> u64 {
        let id = self.next_request_id;
        self.next_request_id += 1;
        id
    }

    /// 发一次管理面 RPC：生产走后台线程（`Update::RpcDone` 回传）；夹具同步落地。
    fn send_rpc(&mut self, pending: PendingRequest, method: ApiMethod, args: Vec<Value>) {
        let request_id = self.next_id();
        self.pending.insert(request_id, pending);
        if self.sync_io {
            let started = Instant::now();
            let client = self.client.clone();
            let result = client.call(method, args);
            let elapsed_ms = started.elapsed().as_millis() as u64;
            self.apply_rpc_done(request_id, method, result, elapsed_ms, Instant::now());
        } else {
            spawn_rpc(
                self.post.clone(),
                self.client.clone(),
                request_id,
                method,
                args,
            );
        }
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
        self.send_rpc(
            PendingRequest::Slot { kind, generation },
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
        self.send_rpc(
            PendingRequest::ConfigLoad { generation },
            ApiMethod::GetConfig,
            Vec::new(),
        );
    }

    fn start_config_save(&mut self, request: SaveRequest) {
        let args = match serde_json::to_value(&request.config) {
            Ok(value) => vec![value],
            Err(error) => {
                log::recoverable(&format!("序列化配置失败（按保存失败处理）: {error}"));
                Vec::new()
            }
        };
        self.send_rpc(
            PendingRequest::ConfigSave {
                save_request_id: request.request_id,
            },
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

    /// F5 / Ctrl+R：刷新当前视图用到的数据（P3 快速开始 = 网关状态 + 配置；
    /// 路由密钥页另刷新用量与最后使用）。
    pub fn refresh_current_view(&mut self) {
        self.start_slot_fetch(SlotKind::Gateway);
        self.start_slot_fetch(SlotKind::RuntimeControl);
        self.start_config_load(true);
        match &self.ui_state.route {
            Route::ApiKeys => {
                let ids = self.api_key_ids();
                self.ui_state.api_keys.usage_key_ids = ids;
                self.start_api_key_usage_fetch(true);
            }
            Route::CallLogs => self.start_call_logs_fetch(true),
            Route::UsageStats => self.start_usage_stats_fetch(FetchPlan::both()),
            _ => {}
        }
    }

    fn start_export(&mut self) {
        if matches!(
            self.state.export,
            ExportState::Fetching | ExportState::Choosing
        ) {
            return;
        }
        self.state.export = ExportState::Fetching;
        self.send_rpc(
            PendingRequest::ExportData,
            ApiMethod::ExportData,
            Vec::new(),
        );
    }

    /// 应用设置域产出的意图（地址应用 / 服务控制 / 偏好 / 导出 / 代理测试）。
    fn apply_settings_action(&mut self, action: SettingsAction) {
        match action {
            SettingsAction::ApplyGatewayAddress { host, port } => {
                if self.state.gateway_control.apply_in_flight.is_some() {
                    return;
                }
                self.state.gateway_control.apply_error = None;
                self.state.gateway_control.apply_in_flight = Some((host.clone(), port));
                self.send_rpc(
                    PendingRequest::ApplyGatewayAddress {
                        host: host.clone(),
                        port,
                    },
                    ApiMethod::ApplyGatewayAddress,
                    vec![serde_json::json!({ "host": host, "port": port })],
                );
            }
            SettingsAction::SetGatewayEnabled(enabled) => {
                if self.state.gateway_control.toggle_in_flight {
                    return;
                }
                self.state.gateway_control.toggle_error = None;
                self.state.gateway_control.toggle_in_flight = true;
                self.send_rpc(
                    PendingRequest::SetGatewayEnabled,
                    ApiMethod::SetGatewayEnabled,
                    vec![serde_json::json!(enabled)],
                );
            }
            SettingsAction::StopService { restart_hint } => {
                if self.state.gateway_control.stop_in_flight {
                    return;
                }
                self.state.gateway_control.exit_error = None;
                self.state.gateway_control.stop_in_flight = true;
                self.send_rpc(
                    PendingRequest::StopService { restart_hint },
                    ApiMethod::StopService,
                    Vec::new(),
                );
            }
            SettingsAction::StartExport => self.start_export(),
            SettingsAction::UpdatePrefs(prefs) => self.apply_prefs(prefs),
            SettingsAction::TestProxyPreset { seq, preset } => {
                match serde_json::to_value(&preset) {
                    Ok(value) => self.send_rpc(
                        PendingRequest::ProxyTest { seq },
                        ApiMethod::TestProxyPreset,
                        vec![serde_json::json!({ "preset": value })],
                    ),
                    Err(error) => {
                        if let Some(draft) = self.ui_state.settings.proxy_draft.as_mut()
                            && draft.test.seq == seq
                        {
                            draft.test.busy = false;
                            draft.test.error = Some(format!("序列化代理预设失败: {error}"));
                        }
                    }
                }
            }
            SettingsAction::StartProxyCheck { seq } => self.issue_proxy_check_step(seq),
        }
    }

    /// 发出批量检测队列中的下一个「代理 × 目标」探测。
    fn issue_proxy_check_step(&mut self, seq: u64) {
        let next_task = {
            let check = &mut self.ui_state.settings.proxy_check;
            if !check.open || check.seq != seq || !check.busy {
                return;
            }
            if check.cancel_requested || check.queue_index >= check.queue.len() {
                check.busy = false;
                check.queue.clear();
                check.queue_index = 0;
                None
            } else {
                let (preset_id, url) = check.queue[check.queue_index].clone();
                check.queue_index += 1;
                Some((preset_id, url))
            }
        };
        let Some((preset_id, url)) = next_task else {
            return;
        };
        let preset = self
            .state
            .config
            .draft()
            .and_then(|config| config.proxy.presets.as_ref())
            .and_then(|presets| presets.iter().find(|preset| preset.id == preset_id))
            .cloned();
        let Some(preset) = preset else {
            self.issue_proxy_check_step(seq);
            return;
        };
        let args = match serde_json::to_value(&preset) {
            Ok(value) => vec![serde_json::json!({ "preset": value, "targets": [url] })],
            Err(_) => {
                self.issue_proxy_check_step(seq);
                return;
            }
        };
        self.send_rpc(
            PendingRequest::ProxyCheckStep {
                seq,
                preset_id,
                url,
            },
            ApiMethod::TestProxyPreset,
            args,
        );
    }

    /// 应用界面偏好：即时生效并持久化到 `ui-prefs.json`（失败显示原因、不静默）。
    fn apply_prefs(&mut self, prefs: UiPrefs) {
        self.state.prefs = prefs;
        self.state.lang = prefs.effective_lang(self.state.system_lang);
        self.state.prefs_seed_pending = false;
        self.state.prefs_error = None;
        if let Some(dir) = &self.prefs_dir
            && let Err(error) = prefs::save_to_dir(dir, &prefs)
        {
            log::recoverable(&format!("保存界面偏好失败: {error}"));
            let prefix = t(self.state.lang, TextKey::SavePreferencesFailed);
            self.state.prefs_error = Some(format!("{prefix}: {error}"));
        }
    }

    /// `AppConfig.theme` 只读迁移种子：仅当 `ui-prefs.json` 缺失时，首次配置加载后
    /// 把后端主题写入偏好文件一次。
    fn maybe_seed_prefs(&mut self) {
        if !self.state.prefs_seed_pending {
            return;
        }
        let Some(theme) = self
            .state
            .config
            .saved()
            .map(|config| ThemePreference::parse(&config.theme))
        else {
            return;
        };
        let mut prefs = self.state.prefs;
        prefs.theme = theme;
        self.apply_prefs(prefs);
    }

    /// 开机自启与配置对账（配置加载/保存成功后调用；幂等，按目标值去重）。
    fn sync_autostart(&mut self, enabled: bool) {
        if self.last_autostart == Some(enabled) {
            return;
        }
        self.last_autostart = Some(enabled);
        self.autostart_calls.push(enabled);
        if !self.autostart_sync_enabled {
            return;
        }
        if std::env::var("WROUTER_DESKTOP_SKIP_AUTOSTART_SYNC").as_deref() == Ok("1") {
            return;
        }
        match autostart::apply(enabled) {
            Ok(true) => log::recoverable(&format!("开机自启已同步为 launchAtLogin={enabled}")),
            Ok(false) => {}
            Err(error) => log::recoverable(&format!("开机自启对账失败: {error}")),
        }
    }

    /// 网关地址/启停变化后刷新 config、runtimeControl、gatewayStatus 三处状态。
    fn refresh_after_gateway_change(&mut self) {
        self.start_config_load(true);
        self.start_slot_fetch(SlotKind::RuntimeControl);
        self.start_slot_fetch(SlotKind::Gateway);
    }

    /// 按失效前缀发起对应取数（status 组、配置、日志与用量；其余域在 P6~P9 接入）。
    ///
    /// S7：失效域只在对应视图可见时重取；不可见时只标脏，回到可见时由
    /// [`Self::sync_route_data`] 触发一次重取。
    pub fn fetch_dirty(&mut self, prefixes: Vec<&'static [&'static str]>) {
        for prefix in prefixes {
            match prefix {
                ["status", "gateway"] => self.start_slot_fetch(SlotKind::Gateway),
                ["status", "runtime-control"] => self.start_slot_fetch(SlotKind::RuntimeControl),
                ["config"] => self.start_config_load(true),
                // `log-appended` / `inflight-changed`：只在调用日志页（含详情页，
                // 用于更新在途条目的状态）可见时重取，其余视图只标脏（S7）。
                ["callLogs"] => match self.ui_state.route {
                    Route::CallLogs | Route::CallLogDetail { .. } => {
                        self.start_call_logs_fetch(false);
                    }
                    _ => self.state.invalidator.mark_dirty(&["callLogs"]),
                },
                // `usage-updated`：路由密钥页刷新最后使用与额度用量；使用统计页
                // 刷新双快照；其余视图只标脏（S7）。
                ["usage"] => match self.ui_state.route {
                    Route::ApiKeys => self.start_api_key_usage_fetch(false),
                    Route::UsageStats => {
                        self.start_usage_stats_fetch(FetchPlan::both());
                    }
                    _ => self.state.invalidator.mark_dirty(&["usage"]),
                },
                _ => {}
            }
        }
    }

    /// 路由切换与脏域出队：进入调用日志 / 使用统计页时发起一次取数；同路由
    /// 下积压的脏域（隐藏期间被标脏）在此补取。
    fn sync_route_data(&mut self) {
        let route = self.ui_state.route.clone();
        if route != self.last_route {
            self.last_route = route.clone();
            match &route {
                Route::CallLogs => {
                    self.state.invalidator.clear_dirty(&["callLogs"]);
                    self.start_call_logs_fetch(false);
                }
                // 进入详情页：列表里已有该条目则无需取数（从列表点入）；否则
                // （直接路由进入 / 列表尚未加载）取一次调用日志以找到条目。
                Route::CallLogDetail { request_id } => {
                    self.state.invalidator.clear_dirty(&["callLogs"]);
                    let known = self
                        .ui_state
                        .call_logs
                        .page
                        .items
                        .iter()
                        .any(|item| &item.request_id == request_id);
                    if !known {
                        self.start_call_logs_fetch(false);
                    }
                }
                Route::UsageStats => {
                    self.state.invalidator.clear_dirty(&["usage"]);
                    self.start_usage_stats_fetch(FetchPlan::both());
                }
                _ => {}
            }
            return;
        }
        match route {
            Route::CallLogs | Route::CallLogDetail { .. }
                if self.state.invalidator.is_stale(&["callLogs"]) =>
            {
                self.state.invalidator.clear_dirty(&["callLogs"]);
                self.start_call_logs_fetch(false);
            }
            Route::UsageStats if self.state.invalidator.is_stale(&["usage"]) => {
                self.state.invalidator.clear_dirty(&["usage"]);
                self.start_usage_stats_fetch(FetchPlan::both());
            }
            _ => {}
        }
    }

    /// 发起一次 `getCallLogs`（手动刷新显示旋转反馈）。
    fn start_call_logs_fetch(&mut self, manual: bool) {
        let seq = self.ui_state.call_logs.begin_fetch(manual);
        let args = vec![self.ui_state.call_logs.filter.args()];
        self.send_rpc(
            PendingRequest::CallLogs { seq },
            ApiMethod::GetCallLogs,
            args,
        );
    }

    /// 发起一次 `getRequestLogDetail`（详情页首次取数）。
    fn start_detail_fetch(&mut self, request_id: String) {
        let seq = self.ui_state.call_log_detail.begin_detail_fetch();
        self.send_rpc(
            PendingRequest::LogDetail { seq },
            ApiMethod::GetRequestLogDetail,
            vec![serde_json::json!({ "request_id": request_id })],
        );
    }

    /// 发起一次 `getRequestLogTrace`（`offset=0` 首屏；否则加载更多）。
    fn start_trace_fetch(&mut self, request_id: String, offset: i64, limit: i64) {
        let seq = self.ui_state.call_log_detail.begin_trace_fetch(offset > 0);
        self.send_rpc(
            PendingRequest::LogTrace { seq, offset },
            ApiMethod::GetRequestLogTrace,
            vec![serde_json::json!({
                "request_id": request_id,
                "offset": offset,
                "limit": limit,
            })],
        );
    }

    /// 按计划发起使用统计的范围快照 / 活跃度快照取数（两者各有世代）。
    fn start_usage_stats_fetch(&mut self, plan: FetchPlan) {
        if plan.stats {
            let seq = self.ui_state.usage_stats.begin_stats_fetch();
            let args = self.ui_state.usage_stats.stats_request_args();
            self.send_rpc(
                PendingRequest::UsageStats {
                    kind: UsageStatsKind::Stats,
                    seq,
                },
                ApiMethod::GetUsageStats,
                args,
            );
        }
        if plan.activity {
            let seq = self.ui_state.usage_stats.begin_activity_fetch();
            let args = self.ui_state.usage_stats.activity_request_args();
            self.send_rpc(
                PendingRequest::UsageStats {
                    kind: UsageStatsKind::Activity,
                    seq,
                },
                ApiMethod::GetUsageStats,
                args,
            );
        }
    }

    /// 把一条 `Update` 应用到状态（异步结果唯一落地入口）。
    fn apply_update(&mut self, update: Update, now: Instant) {
        match update {
            Update::Backend(BackendEvent::Ready(_)) => {}
            Update::Backend(BackendEvent::Exited(result)) => {
                let drain_ms = self
                    .state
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
            } => self.apply_rpc_done(request_id, method, result, elapsed_ms, now),
        }
    }

    /// 一次 RPC 结果的唯一落地入口（生产经 `Update::RpcDone`，夹具同步直调）。
    fn apply_rpc_done(
        &mut self,
        request_id: u64,
        method: ApiMethod,
        result: Result<Value, ManagementError>,
        elapsed_ms: u64,
        now: Instant,
    ) {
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
                        self.maybe_seed_prefs();
                        self.sync_saved_autostart();
                    }
                    LoadOutcome::FailedFirst(message) => {
                        log::recoverable(&format!("读取配置失败（保持只读）: {message}"));
                    }
                    LoadOutcome::FailedRefresh(message) => {
                        log::recoverable(&format!("刷新配置失败（保留旧配置）: {message}"));
                    }
                    LoadOutcome::LoadedRefresh => {
                        self.maybe_seed_prefs();
                        self.sync_saved_autostart();
                    }
                    LoadOutcome::Ignored => {
                        log::recoverable(&format!("丢弃过期配置加载结果 (gen {generation})"));
                    }
                }
            }
            PendingRequest::ConfigSave { save_request_id } => {
                let parsed = match result {
                    Ok(value) => parse_dto::<AppConfig>(ApiMethod::SaveConfig, &value),
                    Err(error) => Err(error.reason()),
                };
                let success = parsed.is_ok();
                let applied = self.state.config.apply_save_result(save_request_id, parsed);
                if !applied {
                    log::recoverable("丢弃未知或过期的保存回包");
                } else if success {
                    log::recoverable("配置已保存");
                    self.sync_saved_autostart();
                    // 供应商新增：保存回包成功后才选中新条目（S5）。
                    if let Some(key) = self
                        .ui_state
                        .providers
                        .on_save_success(self.state.config.draft())
                    {
                        self.ui_state.pending_toast = Some((self.state.lang, key));
                    }
                } else {
                    self.ui_state.providers.on_save_failure();
                    if let Some(error) = self.state.config.error() {
                        log::save_failed("config", error, false);
                    }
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
            PendingRequest::ApplyGatewayAddress { host, port } => {
                self.state.gateway_control.apply_in_flight = None;
                match result {
                    Ok(value) => match parse_dto::<ApplyGatewayAddressResult>(method, &value) {
                        Ok(_) => {
                            self.state.gateway_control.apply_error = None;
                            let settings = &mut self.ui_state.settings;
                            settings.host_draft = host;
                            settings.port_draft = port.to_string();
                            settings.address_draft_dirty = false;
                            self.refresh_after_gateway_change();
                            self.ui_state.pending_toast =
                                Some((self.state.lang, TextKey::ListenAddressApplied));
                        }
                        Err(message) => {
                            self.state.gateway_control.apply_error = Some(message);
                        }
                    },
                    Err(error) => {
                        self.state.gateway_control.apply_error = Some(error.reason());
                    }
                }
            }
            PendingRequest::SetGatewayEnabled => {
                self.state.gateway_control.toggle_in_flight = false;
                match result {
                    Ok(value) => {
                        let _ = parse_dto::<SetGatewayEnabledResult>(method, &value);
                        self.state.gateway_control.toggle_error = None;
                        self.start_slot_fetch(SlotKind::RuntimeControl);
                        self.start_slot_fetch(SlotKind::Gateway);
                    }
                    Err(error) => {
                        self.state.gateway_control.toggle_error = Some(error.reason());
                    }
                }
            }
            PendingRequest::StopService { restart_hint } => {
                self.state.gateway_control.stop_in_flight = false;
                match result {
                    Ok(value) => {
                        let hint = parse_dto::<StopServiceResult>(method, &value)
                            .ok()
                            .map(|parsed| parsed.restart_hint)
                            .filter(|hint| !hint.trim().is_empty())
                            .unwrap_or(restart_hint);
                        self.state.gateway_control.restart_hint = hint;
                        self.state.gateway_control.exit_error = None;
                        self.state.service_stopping = true;
                        if self.state.backend_phase == BackendPhase::Running {
                            self.state.backend_phase = BackendPhase::Draining;
                            self.state.drain_started.get_or_insert(now);
                        }
                    }
                    Err(error) => {
                        self.state.gateway_control.exit_error = Some(error.reason());
                    }
                }
            }
            PendingRequest::ProxyTest { seq } => {
                let Some(draft) = self.ui_state.settings.proxy_draft.as_mut() else {
                    return;
                };
                if draft.test.seq != seq {
                    return;
                }
                draft.test.busy = false;
                match result {
                    Ok(value) => {
                        match parse_dto::<ProxyPresetTestResult>(ApiMethod::TestProxyPreset, &value)
                        {
                            Ok(parsed) => {
                                draft.test.error = None;
                                draft.test.result = Some(parsed);
                            }
                            Err(message) => {
                                draft.test.result = None;
                                draft.test.error = Some(message);
                            }
                        }
                    }
                    Err(error) => {
                        draft.test.result = None;
                        draft.test.error = Some(error.reason());
                    }
                }
            }
            PendingRequest::ProxyCheckStep {
                seq,
                preset_id,
                url,
            } => {
                let lang = self.state.lang;
                let mut continue_queue = false;
                {
                    let check = &mut self.ui_state.settings.proxy_check;
                    if !check.open || check.seq != seq {
                        return;
                    }
                    let row = match result {
                        Ok(value) => {
                            match parse_dto::<ProxyPresetTestResult>(
                                ApiMethod::TestProxyPreset,
                                &value,
                            ) {
                                Ok(parsed) => {
                                    parsed.targets.into_iter().next().unwrap_or_else(|| {
                                        ProxyPresetTestTargetResult {
                                            url: url.clone(),
                                            ok: false,
                                            error: Some(
                                                t(lang, TextKey::ProxyTestFailed).to_owned(),
                                            ),
                                            ..Default::default()
                                        }
                                    })
                                }
                                Err(message) => ProxyPresetTestTargetResult {
                                    url: url.clone(),
                                    ok: false,
                                    error: Some(message),
                                    ..Default::default()
                                },
                            }
                        }
                        Err(error) => ProxyPresetTestTargetResult {
                            url: url.clone(),
                            ok: false,
                            error: Some(error.reason()),
                            ..Default::default()
                        },
                    };
                    check.results.entry(preset_id).or_default().push(row);
                    if check.cancel_requested || check.queue_index >= check.queue.len() {
                        check.busy = false;
                        check.queue.clear();
                        check.queue_index = 0;
                        check.cancel_requested = false;
                    } else {
                        continue_queue = true;
                    }
                }
                if continue_queue {
                    self.issue_proxy_check_step(seq);
                }
            }
            PendingRequest::SaveApiKeys { seq, edit } => {
                let parsed = match result {
                    Ok(value) => parse_dto::<AppConfig>(ApiMethod::SaveApiKeys, &value),
                    Err(error) => Err(error.reason()),
                };
                self.apply_api_keys_save_result(seq, &edit, parsed);
            }
            PendingRequest::ApiKeyQuotaUsage { seq } => {
                let state = &mut self.ui_state.api_keys;
                if state.usage_seq != seq {
                    return;
                }
                if state.usage_pending > 0 {
                    state.usage_pending -= 1;
                }
                match result {
                    Ok(value) => {
                        state.usage = wr_viewmodel::usage::parse_quota_usage_entries(&value);
                    }
                    Err(error) => log::recoverable(&format!(
                        "获取路由密钥用量失败（保留旧值）: {}",
                        error.reason()
                    )),
                }
                if state.usage_pending == 0 {
                    state.usage_loading = false;
                }
            }
            PendingRequest::ApiKeyLastUsed { seq } => {
                let state = &mut self.ui_state.api_keys;
                if state.usage_seq != seq {
                    return;
                }
                if state.usage_pending > 0 {
                    state.usage_pending -= 1;
                }
                match result {
                    Ok(value) => {
                        if let Ok(map) = parse_dto::<std::collections::BTreeMap<String, String>>(
                            ApiMethod::GetApiKeyLastUsed,
                            &value,
                        ) {
                            state.last_used = map;
                        }
                    }
                    Err(error) => log::recoverable(&format!(
                        "获取路由密钥最后使用时间失败（保留旧值）: {}",
                        error.reason()
                    )),
                }
                if state.usage_pending == 0 {
                    state.usage_loading = false;
                }
            }
            PendingRequest::DetectProviderEndpoints {
                provider_id,
                seq,
                tab,
            } => {
                let parsed = match result {
                    Ok(value) => match parse_dto::<GatewayProviderEndpointDetectionReport>(
                        ApiMethod::DetectProviderEndpoints,
                        &value,
                    ) {
                        Ok(report) => Ok(report.results),
                        Err(message) => Err(message),
                    },
                    Err(error) => Err(error.reason()),
                };
                self.ui_state
                    .providers
                    .apply_detection_report(&provider_id, seq, tab, parsed);
            }
            PendingRequest::FetchProviderModels { provider_id, seq } => {
                let parsed = match result {
                    Ok(value) => parse_dto::<GatewayProviderModelsFetchResult>(
                        ApiMethod::FetchProviderModels,
                        &value,
                    ),
                    Err(error) => Err(error.reason()),
                };
                self.ui_state
                    .providers
                    .detail
                    .apply_models_fetch_result(&provider_id, seq, parsed);
            }
            PendingRequest::ConnectivityCheck { provider_id, seq } => {
                let provider_name = self.state.config.draft().and_then(|config| {
                    crate::features::providers::model::find_provider(config, &provider_id)
                        .and_then(|provider| provider.name.clone())
                });
                let parsed = match result {
                    Ok(value) => parse_dto::<GatewayProviderConnectivityCheckReport>(
                        ApiMethod::CheckProviderConnectivity,
                        &value,
                    ),
                    Err(error) => Err(error.reason()),
                };
                self.ui_state.providers.detail.apply_connectivity_result(
                    &provider_id,
                    seq,
                    provider_name,
                    parsed,
                );
            }
            PendingRequest::CredentialStats { provider_id, seq } => {
                let parsed = match result {
                    Ok(value) => parse_dto::<ProviderCredentialStats>(
                        ApiMethod::GetProviderCredentialStats,
                        &value,
                    ),
                    Err(error) => Err(error.reason()),
                };
                self.ui_state
                    .providers
                    .detail
                    .apply_stats_result(&provider_id, seq, parsed);
            }
            PendingRequest::ClearCooldown {
                provider_id,
                account_id,
                seq,
            } => {
                let parsed = match result {
                    Ok(value) => parse_dto::<ClearCredentialCooldownResult>(
                        ApiMethod::ClearCredentialCooldown,
                        &value,
                    ),
                    Err(error) => Err(error.reason()),
                };
                self.ui_state.providers.detail.apply_clear_cooldown_result(
                    &provider_id,
                    &account_id,
                    seq,
                    parsed,
                    self.state.lang,
                );
            }
            PendingRequest::SpeedTest { provider_id, seq } => {
                let parsed = match result {
                    Ok(value) => parse_dto::<Vec<GatewayEndpointSpeedTestResult>>(
                        ApiMethod::TestApiEndpoints,
                        &value,
                    ),
                    Err(error) => Err(error.reason()),
                };
                self.ui_state
                    .providers
                    .detail
                    .apply_speed_result(&provider_id, seq, parsed);
            }
            PendingRequest::CallLogs { seq } => {
                let parsed = match result {
                    Ok(value) => parse_dto::<CallLogPage>(ApiMethod::GetCallLogs, &value),
                    Err(error) => Err(error.reason()),
                };
                if !self.ui_state.call_logs.apply_page(seq, parsed) {
                    log::recoverable(&format!("丢弃过期的调用日志回包 (seq {seq})"));
                }
            }
            PendingRequest::LogDetail { seq } => {
                let parsed = match result {
                    Ok(value) if value.is_null() => Ok(None),
                    Ok(value) => {
                        parse_dto::<RequestLogDetail>(ApiMethod::GetRequestLogDetail, &value)
                            .map(Some)
                    }
                    Err(error) => Err(error.reason()),
                };
                if !self.ui_state.call_log_detail.apply_detail(seq, parsed) {
                    log::recoverable(&format!("丢弃过期的日志详情回包 (seq {seq})"));
                }
            }
            PendingRequest::LogTrace { seq, offset } => {
                let parsed = match result {
                    Ok(value) => {
                        parse_dto::<RequestLogTracePage>(ApiMethod::GetRequestLogTrace, &value)
                    }
                    Err(error) => Err(error.reason()),
                };
                if !self
                    .ui_state
                    .call_log_detail
                    .apply_trace(seq, offset, parsed)
                {
                    log::recoverable(&format!("丢弃过期的流事件回包 (seq {seq})"));
                }
            }
            PendingRequest::UsageStats { kind, seq } => {
                let parsed = match result {
                    Ok(value) => parse_dto::<UsageStatsSnapshot>(ApiMethod::GetUsageStats, &value),
                    Err(error) => Err(error.reason()),
                };
                let applied = match kind {
                    UsageStatsKind::Stats => self.ui_state.usage_stats.apply_stats(seq, parsed),
                    UsageStatsKind::Activity => {
                        self.ui_state.usage_stats.apply_activity(seq, parsed)
                    }
                };
                if !applied {
                    log::recoverable(&format!("丢弃过期的用量统计回包 (seq {seq})"));
                }
            }
        }
    }

    /// 把已保存配置里的 `launchAtLogin` 与系统登录项对账（幂等）。
    fn sync_saved_autostart(&mut self) {
        if let Some(enabled) = self
            .state
            .config
            .saved()
            .map(|config| config.launch_at_login)
        {
            self.sync_autostart(enabled);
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
        self.state.drain_started = Some(Instant::now());
        self.state.drain_ui_started = None;
        self.state.drain_timed_out = false;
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

        // 2.5) 排空超时（U5）：关闭窗口 / 停止服务后超过上限仍未退出 → 可观测提示。
        if self.state.backend_phase == BackendPhase::Draining
            && !self.state.drain_timed_out
            && let Some(started) = self.state.drain_started
            && now.saturating_duration_since(started) >= DRAIN_TIMEOUT
        {
            self.state.drain_timed_out = true;
            log::recoverable("后端排空超过上限仍未退出（显示超时提示）");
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
                // 降级轮询同样覆盖日志与统计（不可见时 fetch_dirty 只标脏）。
                self.state.invalidator.mark_dirty(&["callLogs"]);
                self.state.invalidator.mark_dirty(&["usage"]);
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
        self.deadlines.clear(&DeadlineKind::DrainTimeout);
        if self.state.backend_phase == BackendPhase::Draining
            && !self.state.drain_timed_out
            && let Some(started) = self.state.drain_started
        {
            let at = started + DRAIN_TIMEOUT;
            if at > now {
                self.deadlines.set(DeadlineKind::DrainTimeout, at);
            }
        }
        if let Some(timers) = &self.timers {
            timers.set_deadline(self.deadlines.next());
        }
    }

    /// 处理每帧的导出对话框流程（`ui.show_file_dialog` + `file_dialog_outcome`）。
    fn poll_export_dialog(&mut self, ui: &mut Ui<'_>) {
        if !self.native_file_dialog {
            return;
        }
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
        self.apply_export_dialog_result(result);
    }

    /// 落地一次保存对话框结果（选定路径 / 取消 / 不可用）。
    fn apply_export_dialog_result(&mut self, result: ExportDialogResult) {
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

    /// 测试用：注入导出保存对话框结果（取消 / 选定路径）。
    pub fn complete_export(&mut self, result: ExportDialogResult) {
        if self.state.export != ExportState::Choosing {
            return;
        }
        self.apply_export_dialog_result(result);
    }

    fn apply_shell_actions(&mut self, actions: ShellActions) -> bool {
        let mut changed = false;
        if actions.open_settings_gateway {
            self.ui_state.open_settings(SettingsPage::Gateway);
            changed = true;
        }
        if actions.recheck {
            self.recheck();
            changed = true;
        }
        if actions.retry_config {
            self.start_config_load(false);
            changed = true;
        }
        if actions.dismiss_config_error {
            self.state.config.dismiss_error();
            changed = true;
        }
        if actions.refresh_view {
            self.refresh_current_view();
            changed = true;
        }
        for action in actions.settings {
            self.apply_settings_action(action);
            changed = true;
        }
        for action in actions.api_keys {
            self.apply_api_keys_action(action);
            changed = true;
        }
        for action in actions.providers {
            self.apply_providers_action(action);
            changed = true;
        }
        for action in actions.call_logs {
            self.apply_call_logs_action(action);
            changed = true;
        }
        for action in actions.call_log_detail {
            self.apply_call_log_detail_action(action);
            changed = true;
        }
        for action in actions.usage_stats {
            self.apply_usage_stats_action(action);
            changed = true;
        }
        changed
    }

    /// 应用调用日志页产出的意图（取数、打开详情 / 去定价）。
    fn apply_call_logs_action(&mut self, action: CallLogsAction) {
        match action {
            CallLogsAction::Fetch { manual } => self.start_call_logs_fetch(manual),
            CallLogsAction::OpenDetail { request_id } => {
                self.ui_state.navigate(Route::CallLogDetail { request_id });
            }
            CallLogsAction::OpenPricing {
                provider_id,
                provider_name,
                model,
            } => {
                self.ui_state
                    .providers
                    .request_pricing(provider_id, provider_name, model);
                self.ui_state.model_management_tab = ModelManagementTab::Providers;
                self.ui_state.navigate(Route::Providers);
            }
        }
    }

    /// 应用日志详情页产出的意图（取详情 / 流事件、返回、另存原始文本、打开外链）。
    fn apply_call_log_detail_action(&mut self, action: CallLogDetailAction) {
        match action {
            CallLogDetailAction::FetchDetail { request_id } => {
                self.start_detail_fetch(request_id);
            }
            CallLogDetailAction::FetchTrace {
                request_id,
                offset,
                limit,
            } => {
                self.start_trace_fetch(request_id, offset, limit);
            }
            CallLogDetailAction::Back => {
                self.ui_state.call_log_detail.on_leave();
                self.ui_state.navigate(Route::CallLogs);
            }
            CallLogDetailAction::SaveFile {
                suggested_name,
                content,
            } => {
                self.pending_save = Some((suggested_name, content));
                self.save_dialog_opened = false;
            }
            CallLogDetailAction::OpenUrl { url } => {
                if let Err(error) = crate::platform::opener::open_external(&url) {
                    log::recoverable(&format!("打开外链失败: {error}"));
                }
            }
        }
    }

    /// 处理另存文件对话框流程（`ui.show_file_dialog` + `file_dialog_outcome`）。
    fn poll_save_dialog(&mut self, ui: &mut Ui<'_>) {
        if !self.native_file_dialog {
            return;
        }
        if self.pending_save.is_some() && !self.save_dialog_opened {
            let name = self
                .pending_save
                .as_ref()
                .map(|(name, _)| name.clone())
                .unwrap_or_default();
            ui.show_file_dialog(SAVE_DIALOG_KEY, FileDialog::save_file().file_name(name));
            self.save_dialog_opened = true;
        }
        if !self.save_dialog_opened {
            return;
        }
        let outcome = ui
            .file_dialog_outcome(SAVE_DIALOG_KEY)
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
        self.save_dialog_opened = false;
        self.apply_save_dialog_result(result);
    }

    fn apply_save_dialog_result(&mut self, result: ExportDialogResult) {
        let Some((_name, content)) = self.pending_save.take() else {
            return;
        };
        self.save_dialog_opened = false;
        if let ExportDialogResult::Chosen(Some(path)) = result
            && let Err(error) = export::write_export(&path, &content)
        {
            log::recoverable(&format!("另存文件失败: {error}"));
        }
    }

    /// 测试用：注入另存文件对话框结果（取消 / 选定路径）。
    pub fn complete_save_dialog(&mut self, result: ExportDialogResult) {
        self.apply_save_dialog_result(result);
    }

    /// 应用使用统计页产出的意图（双快照取数）。
    fn apply_usage_stats_action(&mut self, action: UsageStatsAction) {
        match action {
            UsageStatsAction::Fetch(plan) => self.start_usage_stats_fetch(plan),
        }
    }

    /// 应用供应商页产出的意图（端点检测、模型拉取、连通性 / 凭据统计 / 清冷却 / 测速、跳转代理设置）。
    fn apply_providers_action(&mut self, action: ProvidersAction) {
        match action {
            ProvidersAction::DetectEndpoints {
                provider_id,
                seq,
                tab,
                payload,
            } => {
                self.send_rpc(
                    PendingRequest::DetectProviderEndpoints {
                        provider_id,
                        seq,
                        tab,
                    },
                    ApiMethod::DetectProviderEndpoints,
                    vec![payload],
                );
            }
            ProvidersAction::FetchProviderModels {
                provider_id,
                seq,
                payload,
            } => {
                self.send_rpc(
                    PendingRequest::FetchProviderModels { provider_id, seq },
                    ApiMethod::FetchProviderModels,
                    vec![payload],
                );
            }
            ProvidersAction::CheckConnectivity {
                provider_id,
                seq,
                payload,
            } => {
                self.send_rpc(
                    PendingRequest::ConnectivityCheck { provider_id, seq },
                    ApiMethod::CheckProviderConnectivity,
                    vec![payload],
                );
            }
            ProvidersAction::FetchCredentialStats { provider_id, seq } => {
                self.send_rpc(
                    PendingRequest::CredentialStats {
                        provider_id: provider_id.clone(),
                        seq,
                    },
                    ApiMethod::GetProviderCredentialStats,
                    vec![serde_json::json!({ "providerId": provider_id })],
                );
            }
            ProvidersAction::ClearCredentialCooldown {
                provider_id,
                account_id,
                seq,
            } => {
                self.send_rpc(
                    PendingRequest::ClearCooldown {
                        provider_id: provider_id.clone(),
                        account_id: account_id.clone(),
                        seq,
                    },
                    ApiMethod::ClearCredentialCooldown,
                    vec![serde_json::json!({
                        "providerId": provider_id,
                        "accountId": account_id,
                    })],
                );
            }
            ProvidersAction::SpeedTest {
                provider_id,
                seq,
                payload,
            } => {
                self.send_rpc(
                    PendingRequest::SpeedTest { provider_id, seq },
                    ApiMethod::TestApiEndpoints,
                    vec![payload],
                );
            }
            ProvidersAction::OpenProxySettings => {
                self.ui_state.open_settings(SettingsPage::Network);
            }
        }
    }

    /// 应用路由密钥页产出的意图（用量刷新 / `saveApiKeys`）。
    fn apply_api_keys_action(&mut self, action: ApiKeysAction) {
        match action {
            ApiKeysAction::FetchUsage { manual } => {
                self.ui_state.api_keys.usage_key_ids = self.api_key_ids();
                self.start_api_key_usage_fetch(manual);
            }
            ApiKeysAction::SaveKeys(request) => {
                let request = *request;
                let args = match serde_json::to_value(&request.keys) {
                    Ok(value) => vec![value],
                    Err(error) => {
                        log::recoverable(&format!("序列化路由密钥失败（按保存失败处理）: {error}"));
                        Vec::new()
                    }
                };
                self.send_rpc(
                    PendingRequest::SaveApiKeys {
                        seq: request.seq,
                        edit: Box::new(request.edit),
                    },
                    ApiMethod::SaveApiKeys,
                    args,
                );
            }
        }
    }

    fn api_key_ids(&self) -> Option<Vec<String>> {
        let config = self.state.config.draft()?;
        Some(
            wr_viewmodel::api_keys::create_api_key_list(config)
                .iter()
                .map(key_id_of)
                .collect(),
        )
    }

    /// 拉取路由密钥用量与最后使用（两项各自失败都静默保留旧值）。
    fn start_api_key_usage_fetch(&mut self, manual: bool) {
        let seq = {
            let state = &mut self.ui_state.api_keys;
            state.usage_seq = state.usage_seq.wrapping_add(1);
            if manual {
                state.usage_loading = true;
            }
            state.usage_pending = 2;
            state.usage_seq
        };
        self.send_rpc(
            PendingRequest::ApiKeyQuotaUsage { seq },
            ApiMethod::GetApiKeyQuotaUsage,
            Vec::new(),
        );
        self.send_rpc(
            PendingRequest::ApiKeyLastUsed { seq },
            ApiMethod::GetApiKeyLastUsed,
            Vec::new(),
        );
    }

    /// 进入路由密钥页 / 密钥增删后自动拉取用量（对齐现版 `useEffect([apiKeys.length])`）。
    fn sync_api_key_usage(&mut self) -> bool {
        if self.ui_state.route != Route::ApiKeys {
            self.ui_state.api_keys.usage_key_ids = None;
            return false;
        }
        let Some(ids) = self.api_key_ids() else {
            return false;
        };
        if self.ui_state.api_keys.usage_key_ids.as_ref() == Some(&ids) {
            return false;
        }
        self.ui_state.api_keys.usage_key_ids = Some(ids);
        self.start_api_key_usage_fetch(false);
        true
    }

    /// 落地一次 `saveApiKeys` 回包：成功同步配置与弹窗，失败回滚草稿并就地报错。
    fn apply_api_keys_save_result(
        &mut self,
        seq: u64,
        edit: &OptimisticEdit,
        result: Result<AppConfig, String>,
    ) {
        if self.ui_state.api_keys.save_seq != seq {
            log::recoverable("丢弃过期的路由密钥保存回包");
            return;
        }
        let state = &mut self.ui_state.api_keys;
        match result {
            Ok(config) => {
                self.state.config.apply_optimistic_result(edit, Ok(config));
                log::recoverable("路由密钥已保存");
                state.saving = false;
                state.error = None;
                match state.pending_success.take() {
                    Some(ApiKeySaveSuccess::Created(created)) => {
                        state.add_open = false;
                        state.add_models_open = false;
                        state.add_model_query.clear();
                        state.add_draft = wr_viewmodel::api_keys::create_api_key_draft();
                        state.created = Some(created);
                    }
                    Some(ApiKeySaveSuccess::CloseEdit) => {
                        state.edit_target = None;
                        state.edit_models_open = false;
                        state.edit_model_query.clear();
                    }
                    Some(ApiKeySaveSuccess::None) | None => {}
                }
            }
            Err(reason) => {
                log::recoverable(&format!("保存路由密钥失败: {reason}"));
                self.state
                    .config
                    .apply_optimistic_result(edit, Err(reason.clone()));
                state.saving = false;
                state.error = Some(reason);
                state.pending_success = None;
            }
        }
    }

    /// 排空超时判定（U5）：`App::update` 不随定时 / 转圈帧运行，因此在 `ui` 内按
    /// `ui.elapsed()` 幂等判定，保证停在全屏「正在停止」页时也会出现超时提示。
    fn check_drain_timeout(&mut self, now: Duration) {
        if self.state.backend_phase != BackendPhase::Draining {
            self.state.drain_ui_started = None;
            return;
        }
        match self.state.drain_ui_started {
            None => self.state.drain_ui_started = Some(now),
            Some(started) => {
                if !self.state.drain_timed_out && now.saturating_sub(started) >= DRAIN_TIMEOUT {
                    self.state.drain_timed_out = true;
                    log::recoverable("后端排空超过上限仍未退出（显示超时提示）");
                }
            }
        }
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

/// 导出保存对话框的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportDialogResult {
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
        self.check_drain_timeout(ui.elapsed());
        self.poll_export_dialog(ui);
        self.poll_save_dialog(ui);
        self.sync_route_data();

        let before_revision = self.state.config.revision();
        let actions = shell::view(ui, &mut self.state, &mut self.ui_state);
        let mut changed = self.apply_shell_actions(actions);
        self.sync_route_data();

        let now = ui.elapsed();
        self.flush_config_effects(now);
        if self.state.config.revision() != before_revision {
            changed = true;
        }
        if self.sync_api_key_usage() {
            changed = true;
        }
        if changed {
            ui.request_repaint();
        }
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

    /// 自绘区域：用量趋势图（仅在统计页可见时绘制）。
    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        if tag == crate::widgets::charts::TREND_CHART_TAG
            && self.ui_state.route == Route::UsageStats
        {
            self.ui_state.usage_stats.chart.paint(frame, rect);
        }
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        self.post.install_waker(app.waker());
        // 正文解析工作线程完成后经 Waker 唤醒界面（幂等安装）。
        self.ui_state.call_log_detail.install_waker(app.waker());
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

    #[test]
    fn drain_timeout_sets_observable_flag_for_exit_failure_hint() {
        // U5：退出 / 停止服务后后端超时未退出 → 停止页给出可观测提示。
        let mut app = DesktopApp::for_harness(state());
        let base = Instant::now();
        app.state.backend_phase = BackendPhase::Draining;
        app.state.drain_started = Some(base);
        app.process_timers(base + DRAIN_TIMEOUT - Duration::from_millis(1));
        assert!(!app.state.drain_timed_out, "未到上限不提示");
        app.process_timers(base + DRAIN_TIMEOUT);
        assert!(app.state.drain_timed_out, "超过上限置超时提示标志");
    }

    #[test]
    fn ui_frame_drain_timeout_triggers_without_update_ticks() {
        // 定时 / 转圈帧不跑 App::update：帧内幂等判定也必须能在超时后置位。
        let mut app = DesktopApp::for_harness(state());
        app.state.backend_phase = BackendPhase::Draining;
        app.check_drain_timeout(Duration::from_millis(10_000));
        assert!(!app.state.drain_timed_out);
        app.check_drain_timeout(
            Duration::from_millis(10_000) + DRAIN_TIMEOUT - Duration::from_millis(1),
        );
        assert!(!app.state.drain_timed_out);
        app.check_drain_timeout(Duration::from_millis(10_000) + DRAIN_TIMEOUT);
        assert!(app.state.drain_timed_out, "仅靠帧内判定也能触发超时提示");
    }

    #[test]
    fn service_stopping_event_records_drain_start() {
        let mut st = state();
        let base = Instant::now();
        st.apply_sse(SseNotice::ServiceStopping, base);
        assert_eq!(st.backend_phase, BackendPhase::Draining);
        assert_eq!(st.drain_started, Some(base));
        assert!(!st.drain_timed_out);
    }
}
