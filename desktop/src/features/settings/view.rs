//! 设置域入口：按子页分发并汇总交给应用的意图。

use cpui::Ui;
use wr_viewmodel::dto::{AppInfo, RuntimeControl};

use crate::features::config::ConfigKernel;
use crate::features::gateway::GatewayControl;
use crate::features::prefs::UiPrefs;
use crate::features::settings::state::{ExportState, SettingsUiState};
use crate::features::settings::{
    SettingsAction, about_page, cost_page, data_page, gateway_page, general_page, logs_page,
    network_page, routing_page,
};
use crate::features::shell::SettingsPage;
use crate::runtime::slot::FetchSlot;
use crate::ui::ClipboardFn;
use crate::ui::feedback;
use crate::ui::i18n::Lang;

/// 设置域只读输入（从 `AppState` 借出的快照；配置草稿走 `ConfigKernel`）。
pub struct SettingsContext<'a> {
    pub lang: Lang,
    pub system_lang: Lang,
    pub system_theme_dark: bool,
    pub compact: bool,
    pub runtime_control: &'a FetchSlot<RuntimeControl>,
    pub app_info: &'a FetchSlot<AppInfo>,
    pub export: &'a ExportState,
    pub log_dir: &'a str,
    pub data_dir_hint: &'a str,
    pub gateway_control: &'a GatewayControl,
    pub prefs: &'a UiPrefs,
    pub prefs_error: Option<&'a str>,
}

/// 设置域交给应用执行的意图集合。
#[derive(Debug, Default, PartialEq)]
pub struct SettingsOutcome {
    pub actions: Vec<SettingsAction>,
}

/// 渲染当前设置子页。配置草稿编辑（动作型 / 连续输入）在 `ui` 内直接落进
/// `ConfigKernel`；RPC / 偏好持久化等意图经 [`SettingsOutcome`] 返回给应用。
pub fn view(
    ui: &mut Ui<'_>,
    page: SettingsPage,
    state: &mut SettingsUiState,
    clipboard: &mut ClipboardFn,
    kernel: &mut ConfigKernel,
    ctx: &SettingsContext<'_>,
) -> SettingsOutcome {
    let mut outcome = SettingsOutcome::default();
    feedback::tick(ui, &mut state.copied);
    match page {
        SettingsPage::General => general_page::view(ui, state, kernel, ctx, &mut outcome),
        SettingsPage::Cost => cost_page::view(ui, state, kernel, ctx, &mut outcome),
        SettingsPage::About => about_page::view(ui, state, ctx, &mut outcome),
        SettingsPage::Gateway => {
            gateway_page::view(ui, state, clipboard, kernel, ctx, &mut outcome)
        }
        SettingsPage::Network => network_page::view(ui, state, kernel, ctx, &mut outcome),
        SettingsPage::RoutingFallback => routing_page::view(ui, state, kernel, ctx, &mut outcome),
        SettingsPage::CallLogs => logs_page::view(ui, state, kernel, ctx, &mut outcome),
        SettingsPage::Data => data_page::view(ui, state, ctx, &mut outcome),
    }
    outcome
}
