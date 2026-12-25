use super::*;

/// 定时逻辑的计时键。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DeadlineKind {
    Invalidation,
    Unreachable,
    DegradedPoll,
    DrainTimeout,
    UnseenReclaim,
}

/// 窗口不可见/最小化多久后释放可重建缓存并回收空闲内存。
pub const UNSEEN_RECLAIM_DELAY: Duration = Duration::from_secs(60);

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
pub(super) fn parse_dto<T: DeserializeOwned + Default>(
    method: ApiMethod,
    value: &Value,
) -> Result<T, String> {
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
    /// 系统外观（「跟随系统」主题选项括注用；不随显式主题偏好改变）。
    pub system_theme_dark: bool,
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
            system_theme_dark: false,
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
pub(super) enum UsageStatsKind {
    Stats,
    Activity,
}

/// 一次 RPC 的去向。
#[derive(Clone, Debug, PartialEq)]
pub(super) enum PendingRequest {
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
