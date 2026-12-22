//! 模型管理页框架（P6 接管）：顶部标签页（供应商 / 模型分组）与卡片容器；
//! 内容分发到 `features::providers` 与 `features::model_groups`（域间不互相依赖）。

use cpui::{Ui, accesskit::Role};

use crate::features::config::ConfigKernel;
use crate::features::model_groups::{self, ModelGroupsContext, ModelGroupsUiState};
use crate::features::providers::{self, ProvidersAction, ProvidersContext, ProvidersUiState};
use crate::features::settings::widgets;
use crate::features::shell::state::ModelManagementTab;
use crate::ui::ClipboardFn;
use crate::ui::components::surface;
use crate::ui::i18n::{Lang, TextKey, t};

/// 渲染模型管理页（主内容滚动区内）；返回供应商域产出的意图。
#[allow(clippy::too_many_arguments)]
pub fn view(
    ui: &mut Ui<'_>,
    tab: &mut ModelManagementTab,
    providers_state: &mut ProvidersUiState,
    model_groups_state: &mut ModelGroupsUiState,
    clipboard: &mut ClipboardFn,
    kernel: &mut ConfigKernel,
    lang: Lang,
    compact: bool,
    number_locale: wr_viewmodel::format::NumberUnitLocale,
) -> Vec<ProvidersAction> {
    if kernel.draft().is_none() {
        ui.column().w_fill().gap(12.0).children(|ui| {
            widgets::config_missing(ui, lang, kernel.phase());
        });
        return Vec::new();
    }
    let Some(config) = kernel.draft().cloned() else {
        return Vec::new();
    };
    let provider_count = config.providers.len();
    let group_count = config.model_groups.len();
    let mut actions = Vec::new();
    surface::card(ui)
        .w_fill()
        .fill()
        .min_w(0.0)
        .min_h(0.0)
        .children(|ui| {
            tab_bar(
                ui,
                tab,
                providers_state,
                model_groups_state,
                provider_count,
                group_count,
                lang,
            );
            ui.separator();
            match *tab {
                ModelManagementTab::Providers => {
                    let ctx = ProvidersContext {
                        lang,
                        compact,
                        number_locale,
                    };
                    let outcome = providers::view(ui, providers_state, kernel, clipboard, &ctx);
                    actions.extend(outcome.actions);
                }
                ModelManagementTab::ModelGroups => {
                    let ctx = ModelGroupsContext { lang, compact };
                    model_groups::view(ui, model_groups_state, clipboard, kernel, &ctx);
                }
            }
        });
    actions
}

#[allow(clippy::too_many_arguments)]
fn tab_bar(
    ui: &mut Ui<'_>,
    tab: &mut ModelManagementTab,
    providers_state: &mut ProvidersUiState,
    model_groups_state: &mut ModelGroupsUiState,
    provider_count: usize,
    group_count: usize,
    lang: Lang,
) {
    let tabs = [
        (
            ModelManagementTab::Providers,
            TextKey::Providers,
            provider_count,
        ),
        (
            ModelManagementTab::ModelGroups,
            TextKey::ModelGroups,
            group_count,
        ),
    ];
    ui.row()
        .w_fill()
        .h(40.0)
        .items_center()
        .gap(4.0)
        .px(8.0)
        .children(|ui| {
            for (value, label, count) in tabs {
                let active = *tab == value;
                let title = format!("{} {}", t(lang, label), count);
                let mut button = ui
                    .button(title)
                    .small()
                    .aria_role(Role::Tab)
                    .aria_label(format!("{} {count}", t(lang, label)));
                button = if active {
                    button.outline()
                } else {
                    button.ghost()
                };
                if button.clicked() && !active {
                    *tab = value;
                    providers_state.query.clear();
                    model_groups_state.query.clear();
                }
            }
        });
}
