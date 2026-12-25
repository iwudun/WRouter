//! 壳的界面状态（立即模式：输入处理在 `ui` 里就地更新，异步结果仍只经
//! `AppState::apply` 落地）。

use crate::features::api_keys::ApiKeysUiState;
use crate::features::model_groups::ModelGroupsUiState;
use crate::features::providers::ProvidersUiState;
use crate::features::quickstart::QuickstartUiState;
use crate::features::settings::SettingsUiState;
use crate::features::shell::route::{Route, SettingsPage};
use crate::ui::ClipboardFn;

/// 模型管理页的顶部标签页（P6 起由壳层承载）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModelManagementTab {
    #[default]
    Providers,
    ModelGroups,
}

/// 壳与重启引导用的全部界面本地状态。
pub struct UiState {
    pub route: Route,
    /// 「返回应用」回到最近一次的非设置视图。
    pub last_home_route: Route,
    /// 再次进入设置时保留上次停留的子页。
    pub last_settings_page: SettingsPage,
    pub quickstart: QuickstartUiState,
    /// 设置域本地状态（草稿、弹窗、复制反馈；S8 跨子页保留）。
    pub settings: SettingsUiState,
    /// 路由密钥域本地状态（查询、筛选、弹窗、复制反馈、用量数据）。
    pub api_keys: ApiKeysUiState,
    /// 模型管理页当前标签页（供应商 / 模型分组）。
    pub model_management_tab: ModelManagementTab,
    /// 供应商域本地状态（列表缓存、选中项、端点编辑与检测）。
    pub providers: ProvidersUiState,
    /// 聚合模型域本地状态（分组选择、目标行草稿、快捷添加、浮层）。
    pub model_groups: ModelGroupsUiState,
    /// 调用日志域本地状态（筛选、分页、展开、在途计时）。
    pub call_logs: crate::features::call_logs::CallLogsUiState,
    /// 日志详情域本地状态（取数槽、派生缓存、正文面板与弹窗）。
    pub call_log_detail: crate::features::call_log_detail::CallLogDetailUiState,
    /// 使用统计域本地状态（双快照、筛选、派生缓存、图表与排行选择）。
    pub usage_stats: crate::features::usage_stats::UsageStatsUiState,
    /// 剪贴板写入（生产=系统剪贴板写入+校验；测试可注入记录/失败替身）。
    pub clipboard: ClipboardFn,
    /// 后端异常退出提示弹窗已打开（单模态，避免重复 `open_dialog`）。
    pub alert_opened: bool,
    /// 快捷键 Ctrl/Cmd+F 的设置标记（P3 快速开始没有搜索框，留给后续视图消费）。
    pub focus_search_requested: bool,
    /// F5 / Ctrl+R「刷新当前视图」计数（可观测、可测）。
    pub refresh_requests: u64,
    /// 待显示的壳级 Toast（异步结果落地后由下一帧渲染，如「监听地址已应用」）。
    pub pending_toast: Option<(crate::ui::i18n::Lang, crate::ui::i18n::TextKey)>,
}

impl UiState {
    pub fn new(clipboard: ClipboardFn) -> Self {
        Self {
            route: Route::Quickstart,
            last_home_route: Route::Quickstart,
            last_settings_page: SettingsPage::Gateway,
            quickstart: QuickstartUiState::default(),
            settings: SettingsUiState::default(),
            api_keys: ApiKeysUiState::new(),
            model_management_tab: ModelManagementTab::Providers,
            providers: ProvidersUiState::new(),
            model_groups: ModelGroupsUiState::new(),
            call_logs: crate::features::call_logs::CallLogsUiState::new(),
            call_log_detail: crate::features::call_log_detail::CallLogDetailUiState::new(),
            usage_stats: crate::features::usage_stats::UsageStatsUiState::new(),
            clipboard,
            alert_opened: false,
            focus_search_requested: false,
            refresh_requests: 0,
            pending_toast: None,
        }
    }

    /// 释放各页可重建的重缓存（窗口不可见/空闲回收）；筛选与选择状态保留。
    pub fn release_reclaimable_caches(&mut self) {
        self.call_log_detail.release_reclaimable();
        self.usage_stats.release_reclaimable();
    }

    /// 测试夹具：默认剪贴板写入恒成功（不触碰系统剪贴板）。
    pub fn for_harness() -> Self {
        Self::new(Box::new(|_| true))
    }

    /// 注入剪贴板写入实现（测试）。
    pub fn set_clipboard(&mut self, clipboard: impl FnMut(&str) -> bool + 'static) {
        self.clipboard = Box::new(clipboard);
    }

    /// 导航到指定视图；进入非设置视图时记住它作为「返回应用」目标。
    pub fn navigate(&mut self, route: Route) {
        if !route.is_settings() {
            self.last_home_route = route.clone();
        }
        self.route = route;
    }

    /// 打开设置并停在指定子页。
    pub fn open_settings(&mut self, page: SettingsPage) {
        self.last_settings_page = page;
        self.route = Route::Settings(page);
    }

    /// 设置模式顶部的「返回应用」。
    pub fn exit_settings(&mut self) {
        self.route = self.last_home_route.clone();
    }

    /// 取走一次「聚焦搜索框」请求。
    pub fn take_focus_search_request(&mut self) -> bool {
        std::mem::take(&mut self.focus_search_requested)
    }
}
