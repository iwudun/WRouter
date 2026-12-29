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
use crate::platform::{autostart, export, memory};
use crate::runtime::channel::{Post, Update};
use crate::runtime::invalidation::{DomainInvalidator, STATUS_MIN_INTERVAL};
use crate::runtime::slot::FetchSlot;
use crate::runtime::threads::{
    QuietPollerHandle, RpcPool, SseHandle, TimerWorker, spawn_quiet_poller, spawn_rpc,
};
use crate::runtime::timers::DeadlineTable;
use crate::ui::i18n::{Lang, TextKey, t};

pub use crate::features::settings::ExportState;

mod actions;
mod dialogs;
mod rpc;
mod state;
#[cfg(test)]
mod tests;
mod timers;
mod update;

pub use dialogs::ExportDialogResult;
pub use state::{
    AppState, BackendPhase, ConnectionView, DEGRADED_POLL_INTERVAL, DRAIN_TIMEOUT, DeadlineKind,
    UNREACHABLE_AFTER, UNSEEN_RECLAIM_DELAY, WINDOW_HEIGHT, WINDOW_MIN_HEIGHT, WINDOW_MIN_WIDTH,
    WINDOW_WIDTH,
};
use state::{PendingRequest, SlotKind, UsageStatsKind, parse_dto};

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

/// 外链打开器（生产走系统默认浏览器；夹具只记录不真开）。
type ExternalOpener = Box<dyn Fn(&str) -> Result<(), String>>;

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
    rpc_pool: Option<RpcPool>,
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
    /// 外链打开轨迹（测试断言「点击前往下载打开的是发布页」）。
    pub opened_urls: Vec<String>,
    /// 外链打开器（生产走系统默认浏览器；夹具只记录不真开）。
    external_opener: ExternalOpener,
    /// 是否允许更新检查发起真实网络请求（夹具关闭，由测试注入回包）。
    online_update_check: bool,
    /// 上一帧路由（视图切换时触发对应域取数 / 脏域重取，S7）。
    last_route: Route,
    /// 窗口不可见/最小化的起始时刻与本次隐藏周期是否已回收。
    unseen_since: Option<Instant>,
    unseen_reclaimed: bool,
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
        state.system_theme_dark = crate::platform::theme::system_theme_is_dark();
        state.prefs = prefs;
        state.lang = state.prefs.effective_lang(system_lang);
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
            rpc_pool: Some(RpcPool::spawn()),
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
            opened_urls: Vec::new(),
            external_opener: Box::new(crate::platform::opener::open_external),
            online_update_check: true,
            last_route: Route::Quickstart,
            unseen_since: None,
            unseen_reclaimed: false,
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
            rpc_pool: None,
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
            opened_urls: Vec::new(),
            external_opener: Box::new(|_| Ok(())),
            online_update_check: false,
            last_route: Route::Quickstart,
            unseen_since: None,
            unseen_reclaimed: false,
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

    /// 窗口不可见/最小化状态机（对齐 Winc 的 unseen reclaim）：持续不可见
    /// 满 [`UNSEEN_RECLAIM_DELAY`] 后释放可重建缓存并强制回收 mimalloc 空闲页；
    /// 恢复可见时把积压的脏域补取回来。
    pub(super) fn sync_unseen_reclaim(&mut self, unseen: bool, now: Instant) {
        if !unseen {
            if self.unseen_since.take().is_some() {
                self.unseen_reclaimed = false;
                let prefixes = self.state.invalidator.set_visible(true);
                self.fetch_dirty(prefixes);
            }
            return;
        }
        let _ = self.state.invalidator.set_visible(false);
        let since = *self.unseen_since.get_or_insert(now);
        if !self.unseen_reclaimed && now.saturating_duration_since(since) >= UNSEEN_RECLAIM_DELAY {
            self.unseen_reclaimed = true;
            self.ui_state.release_reclaimable_caches();
            memory::collect_free_pages();
            self.state.invalidator.mark_dirty(&["callLogs"]);
            self.state.invalidator.mark_dirty(&["usage"]);
            log::memory_reclaimed(now.saturating_duration_since(since).as_millis());
        }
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
        let unseen = !app.is_window_visible(Window::MAIN) || app.is_window_minimized(Window::MAIN);
        self.sync_unseen_reclaim(unseen, now);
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
