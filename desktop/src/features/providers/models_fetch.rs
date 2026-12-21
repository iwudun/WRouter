//! 「获取模型」弹窗（P7 方案 §11）：打开即拉上游模型列表，搜索 / 多选后批量
//! 入库；已存在模型禁选并标「已添加」；不写虚构元数据（L8）；失败展示原因并可重试。

use cpui::{Style, Ui};
use wr_viewmodel::dto::providers::GatewayProviderConfig;

use crate::features::config::ConfigKernel;
use crate::features::providers::detail_state::{ModelsFetchStatus, ProviderDetailState};
use crate::features::providers::{ProvidersContext, ProvidersOutcome};
use crate::ui::i18n::{TextKey, t};
use crate::ui::icons;

pub const MODELS_FETCH_DIALOG_KEY: &str = "provider-models-fetch";

#[allow(clippy::too_many_arguments)]
pub fn view(
    ui: &mut Ui<'_>,
    state: &mut ProviderDetailState,
    kernel: &mut ConfigKernel,
    provider: &GatewayProviderConfig,
    provider_id: &str,
    editable: bool,
    ctx: &ProvidersContext,
    outcome: &mut ProvidersOutcome,
) {
    if state.models_fetch.is_none() {
        if ui.is_dialog_open(MODELS_FETCH_DIALOG_KEY) {
            ui.close_dialog(MODELS_FETCH_DIALOG_KEY);
        }
        return;
    }
    let lang = ctx.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let existing: Vec<String> = provider.models_slice().to_vec();
    let mut close = false;
    let mut save = false;
    let mut retry = false;

    ui.open_dialog(MODELS_FETCH_DIALOG_KEY);
    let _ = ui
        .dialog(MODELS_FETCH_DIALOG_KEY)
        .title(t(lang, TextKey::FetchModels).to_owned())
        .children(|ui| {
            let Some(dialog) = state.models_fetch.as_mut() else {
                return;
            };
            let status = dialog.status.clone();
            match status {
                ModelsFetchStatus::Loading => {
                    ui.row()
                        .items_center()
                        .gap(6.0)
                        .px(10.0)
                        .py(10.0)
                        .rounded(theme.radius)
                        .border(1.0, theme.border)
                        .children(|ui| {
                            icons::draw(ui, "LoaderCircle", 14.0, muted);
                            ui.text(t(lang, TextKey::FetchingModels).to_owned())
                                .text_size(12.0)
                                .text_color(muted);
                        });
                }
                ModelsFetchStatus::Failed(message) => {
                    let display = if message == "Failed to fetch models." {
                        t(lang, TextKey::FailedToFetchModels).to_owned()
                    } else {
                        message
                    };
                    ui.column()
                        .w_fill()
                        .min_w(0.0)
                        .gap(6.0)
                        .px(10.0)
                        .py(8.0)
                        .rounded(theme.radius)
                        .border(1.0, theme.danger.alpha(0.3))
                        .bg(theme.danger.alpha(0.05))
                        .children(|ui| {
                            ui.text(display).text_size(12.0).text_color(theme.danger);
                            if ui
                                .button(t(lang, TextKey::Retry))
                                .outline()
                                .small()
                                .clicked()
                            {
                                retry = true;
                            }
                        });
                }
                ModelsFetchStatus::Loaded(models) if models.is_empty() => {
                    ui.container(
                        Style::row()
                            .w_fill()
                            .items_center()
                            .justify_center()
                            .px(12.0)
                            .py(14.0)
                            .rounded(theme.radius)
                            .border(1.0, theme.border.alpha(0.6))
                            .bg(theme.muted.alpha(0.2)),
                    )
                    .children(|ui| {
                        ui.text(t(lang, TextKey::NoModelsAvailable).to_owned())
                            .text_size(12.0)
                            .text_color(muted);
                    });
                }
                ModelsFetchStatus::Loaded(models) => {
                    let selectable: Vec<String> = models
                        .iter()
                        .filter(|model| !existing.contains(model))
                        .cloned()
                        .collect();
                    let query = dialog.search.trim().to_lowercase();
                    let filtered: Vec<String> = if query.is_empty() {
                        models.clone()
                    } else {
                        models
                            .iter()
                            .filter(|model| model.to_lowercase().contains(&query))
                            .cloned()
                            .collect()
                    };
                    ui.column().w_fill().min_w(0.0).gap(6.0).children(|ui| {
                        ui.row()
                            .w_fill()
                            .min_w(0.0)
                            .items_center()
                            .gap(6.0)
                            .children(|ui| {
                                let search_label = t(lang, TextKey::SearchModels).to_owned();
                                ui.container(Style::row().w_fill().min_w(0.0))
                                    .children(|ui| {
                                        ui.text_input(&mut dialog.search)
                                            .w_fill()
                                            .disabled(!editable)
                                            .aria_label(search_label.clone())
                                            .placeholder(search_label)
                                            .response();
                                    });
                                if ui
                                    .button(t(lang, TextKey::SelectAll))
                                    .outline()
                                    .small()
                                    .disabled(selectable.is_empty() || !editable)
                                    .clicked()
                                {
                                    dialog.selected = selectable.clone();
                                }
                                if ui
                                    .button(t(lang, TextKey::Clear))
                                    .outline()
                                    .small()
                                    .disabled(dialog.selected.is_empty() || !editable)
                                    .clicked()
                                {
                                    dialog.selected.clear();
                                }
                            });
                        ui.scroll()
                            .w_fill()
                            .max_h(280.0)
                            .rounded(theme.radius)
                            .border(1.0, theme.border)
                            .children(|ui| {
                                if filtered.is_empty() {
                                    ui.column().w_fill().px(10.0).py(10.0).children(|ui| {
                                        ui.text(t(lang, TextKey::NoMatchingModels).to_owned())
                                            .text_size(11.0)
                                            .text_color(muted);
                                    });
                                }
                                for model in &filtered {
                                    let added = existing.contains(model);
                                    let mut checked = dialog.selected.contains(model);
                                    ui.row()
                                        .w_fill()
                                        .min_w(0.0)
                                        .items_center()
                                        .gap(6.0)
                                        .px(10.0)
                                        .py(4.0)
                                        .children(|ui| {
                                            if ui
                                                .checkbox(&mut checked, "")
                                                .disabled(added || !editable)
                                                .changed()
                                            {
                                                if checked {
                                                    dialog.selected.push(model.clone());
                                                } else {
                                                    dialog.selected.retain(|item| item != model);
                                                }
                                            }
                                            ui.container(Style::row().w_fill().min_w(0.0))
                                                .children(|ui| {
                                                    ui.text(model.clone())
                                                        .text_size(12.0)
                                                        .truncate()
                                                        .tooltip(model.clone());
                                                });
                                            if added {
                                                ui.badge(t(lang, TextKey::Added));
                                            }
                                        });
                                }
                            });
                    });
                }
            }
            ui.row().w_fill().justify_end().gap(8.0).children(|ui| {
                if ui.button(t(lang, TextKey::Cancel)).outline().clicked() {
                    close = true;
                }
                let selected_count = dialog.selected.len();
                let confirm_label = if selected_count > 0 {
                    format!("{} ({selected_count})", t(lang, TextKey::AddModel))
                } else {
                    t(lang, TextKey::AddModel).to_owned()
                };
                if ui
                    .button(confirm_label)
                    .primary()
                    .disabled(selected_count == 0 || !editable)
                    .clicked()
                {
                    save = true;
                }
            });
        });
    if ui.dialog_dismissed(MODELS_FETCH_DIALOG_KEY) {
        close = true;
    }
    if close {
        state.close_models_fetch();
        ui.close_dialog(MODELS_FETCH_DIALOG_KEY);
    } else if retry {
        if let Some(action) = state.retry_models_fetch(provider_id, provider) {
            outcome.actions.push(action);
        }
    } else if save {
        state.confirm_models_fetch(kernel, provider_id, lang);
    }
}
