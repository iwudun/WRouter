//! 供应商弹窗：删除确认、设为默认二次确认、模型范围、检测结果。

use cpui::{Style, Ui};
use wr_viewmodel::dto::config::AppConfig;
use wr_viewmodel::dto::providers::GatewayProviderEndpointDetectionResult;
use wr_viewmodel::providers::provider_base_url;

use crate::features::config::ConfigKernel;
use crate::features::providers::endpoints::wire_label;
use crate::features::providers::model::find_provider;
use crate::features::providers::state::ProvidersUiState;
use crate::features::providers::{ProvidersContext, ProvidersOutcome};
use crate::ui::components::dialog::close_dialog_button;
use crate::ui::components::dialog::{ConfirmDialogResult, confirm_dialog};
use crate::ui::components::surface;
use crate::ui::feedback;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

pub const DELETE_DIALOG_KEY: &str = "provider-delete";
pub const DETECTION_DIALOG_KEY: &str = "provider-detection-results";
pub const MODEL_SCOPE_DIALOG_KEY: &str = "provider-model-scope";
pub const DEFAULT_CONFIRM_DIALOG_KEY: &str = "provider-set-default";

pub fn render_all(
    ui: &mut Ui<'_>,
    state: &mut ProvidersUiState,
    kernel: &mut ConfigKernel,
    config: &AppConfig,
    editable: bool,
    ctx: &ProvidersContext,
    outcome: &mut ProvidersOutcome,
) {
    let _ = outcome;
    delete_dialog(ui, state, kernel, config, ctx);
    default_confirm_dialog(ui, state, kernel, ctx);
    model_scope_dialog(ui, state, kernel, config, editable, ctx);
    detection_dialog(ui, state, kernel, ctx);
}

fn delete_dialog(
    ui: &mut Ui<'_>,
    state: &mut ProvidersUiState,
    kernel: &mut ConfigKernel,
    config: &AppConfig,
    ctx: &ProvidersContext,
) {
    let Some(key) = state.delete_provider_id.clone() else {
        if ui.is_dialog_open(DELETE_DIALOG_KEY) {
            ui.close_dialog(DELETE_DIALOG_KEY);
        }
        return;
    };
    let lang = ctx.lang;
    let Some(provider) = find_provider(config, &key) else {
        state.cancel_delete();
        return;
    };
    let name = provider
        .name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| t(lang, TextKey::UnnamedProvider).to_owned());
    let base_url = provider_base_url(provider);
    let url = if base_url.trim().is_empty() {
        t(lang, TextKey::NotSet).to_owned()
    } else {
        base_url
    };
    let description = format!(
        "{}\n{}: {}\n{}: {}\n{}",
        t(lang, TextKey::DeleteThisProviderFromTheConfiguration),
        t(lang, TextKey::Name),
        name,
        t(lang, TextKey::RequestURL),
        url,
        t(
            lang,
            TextKey::ThisActionIsAppliedImmediatelyToTheDraftConfigAndWillAutoSaveWit
        ),
    );
    match confirm_dialog(
        ui,
        lang,
        DELETE_DIALOG_KEY,
        t(lang, TextKey::DeleteProvider).to_owned(),
        description,
        t(lang, TextKey::Cancel).to_owned(),
        t(lang, TextKey::Delete).to_owned(),
        true,
    ) {
        ConfirmDialogResult::Confirmed => {
            state.confirm_delete(kernel);
        }
        ConfirmDialogResult::Canceled => state.cancel_delete(),
        ConfirmDialogResult::Open => {}
    }
}

fn default_confirm_dialog(
    ui: &mut Ui<'_>,
    state: &mut ProvidersUiState,
    kernel: &mut ConfigKernel,
    ctx: &ProvidersContext,
) {
    let Some(confirm) = state.default_confirm.clone() else {
        if ui.is_dialog_open(DEFAULT_CONFIRM_DIALOG_KEY) {
            ui.close_dialog(DEFAULT_CONFIRM_DIALOG_KEY);
        }
        return;
    };
    let lang = ctx.lang;
    let description = t(lang, TextKey::PromotingEndpointDropsModelScope)
        .replace("{count}", &confirm.model_count.to_string());
    match confirm_dialog(
        ui,
        lang,
        DEFAULT_CONFIRM_DIALOG_KEY,
        t(lang, TextKey::SetAsDefault).to_owned(),
        description,
        t(lang, TextKey::Cancel).to_owned(),
        t(lang, TextKey::Confirm).to_owned(),
        false,
    ) {
        ConfirmDialogResult::Confirmed => {
            if let Some(key) = state.confirm_default(kernel) {
                ui.toast(t(lang, key))
                    .danger()
                    .duration(feedback::TOAST_DURATION);
            }
        }
        ConfirmDialogResult::Canceled => state.cancel_default_confirm(),
        ConfirmDialogResult::Open => {}
    }
}

fn model_scope_dialog(
    ui: &mut Ui<'_>,
    state: &mut ProvidersUiState,
    kernel: &mut ConfigKernel,
    config: &AppConfig,
    editable: bool,
    ctx: &ProvidersContext,
) {
    if state.model_scope.is_none() {
        if ui.is_dialog_open(MODEL_SCOPE_DIALOG_KEY) {
            ui.close_dialog(MODEL_SCOPE_DIALOG_KEY);
        }
        return;
    }
    let lang = ctx.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let Some(provider) = state.selected_provider(config).cloned() else {
        state.close_model_scope();
        return;
    };
    let Some(scope) = state.model_scope.clone() else {
        return;
    };
    let models = provider.models_slice().to_vec();
    let title = format!(
        "{} - {}",
        t(lang, TextKey::ModelScope),
        wire_label(lang, scope.wire)
    );
    let selected_models = state
        .model_scope
        .as_ref()
        .map(|dialog| dialog.selected.clone())
        .unwrap_or_default();
    let mut all_checked = state
        .model_scope
        .as_ref()
        .is_some_and(|dialog| dialog.all_models);
    let mut confirm_flag = state
        .model_scope
        .as_ref()
        .is_some_and(|dialog| dialog.confirm_all);
    let require_selection = scope.require_selection;
    let conflict_count = ProvidersUiState::scope_conflict_count(&provider, &scope);
    let mut close = false;
    let mut save = false;
    let mut confirm_all = false;
    let mut reset_confirm = false;

    ui.open_dialog(MODEL_SCOPE_DIALOG_KEY);
    let _ = ui
        .dialog(MODEL_SCOPE_DIALOG_KEY)
        .title(title)
        .children(|ui| {
            close |= close_dialog_button(ui, lang);
            ui.text(t(lang, TextKey::EndpointModelScopeHint).to_owned())
                .text_size(11.0)
                .text_color(muted);
            if confirm_flag {
                amber_banner(
                    ui,
                    t(lang, TextKey::ConfirmDecisionEndpointAllModels).to_owned(),
                    &theme,
                );
            }
            let all_label = t(lang, TextKey::AllModels).to_owned();
            let mut all_toggle = all_checked;
            let all_row = surface::inset_box(
                ui,
                Style::row()
                    .w_fill()
                    .items_center()
                    .gap(6.0)
                    .px(10.0)
                    .py(6.0),
            );
            all_row.children(|ui| {
                if ui
                    .checkbox(&mut all_toggle, all_label)
                    .disabled(!editable)
                    .changed()
                {
                    state.toggle_scope_all(all_toggle);
                    if let Some(dialog) = state.model_scope.as_ref() {
                        all_checked = dialog.all_models;
                        confirm_flag = dialog.confirm_all;
                    }
                }
            });

            let scope_tokens = crate::ui::theme::tokens(&theme);
            ui.scroll()
                .w_fill()
                .max_h(220.0)
                .p(6.0)
                .rounded(theme.radius)
                .border(1.0, scope_tokens.border_subtle)
                .bg(scope_tokens.surface_inset)
                .children(|ui| {
                    if models.is_empty() {
                        ui.column().w_fill().py(12.0).items_center().children(|ui| {
                            ui.text(t(lang, TextKey::NoModelsConfigured).to_owned())
                                .text_size(11.0)
                                .text_color(muted);
                        });
                    }
                    for model in &models {
                        let mut checked =
                            all_checked || selected_models.iter().any(|item| item == model);
                        if ui
                            .checkbox(&mut checked, model.clone())
                            .disabled(all_checked || !editable)
                            .changed()
                        {
                            state.toggle_scope_model(model, checked);
                            if let Some(dialog) = state.model_scope.as_ref() {
                                all_checked = dialog.all_models;
                                confirm_flag = dialog.confirm_all;
                            }
                        }
                    }
                });

            let selected_now = state
                .model_scope
                .as_ref()
                .map(|dialog| dialog.selected.clone())
                .unwrap_or_default();
            if !all_checked && conflict_count > 0 {
                let text = t(lang, TextKey::EndpointModelScopeConflictsWithBindings)
                    .replace("{count}", &conflict_count.to_string());
                amber_banner(ui, text, &theme);
            }

            let can_save = all_checked || !selected_now.is_empty() || !require_selection;
            ui.row()
                .w_fill()
                .flex_wrap()
                .gap(8.0)
                .justify_end()
                .children(|ui| {
                    if ui.button(t(lang, TextKey::Cancel)).outline().clicked() {
                        close = true;
                    }
                    if confirm_flag {
                        if ui.button(t(lang, TextKey::Cancel)).outline().clicked() {
                            reset_confirm = true;
                        }
                        if ui
                            .button(t(lang, TextKey::ConfirmAllModels))
                            .primary()
                            .disabled(!editable)
                            .clicked()
                        {
                            confirm_all = true;
                        }
                    } else if ui
                        .button(t(lang, TextKey::Save))
                        .primary()
                        .disabled(!can_save || !editable)
                        .clicked()
                    {
                        save = true;
                    }
                });
        });
    if ui.dialog_dismissed(MODEL_SCOPE_DIALOG_KEY) {
        close = true;
    }
    if save {
        if let Some(key) = state.apply_model_scope(kernel) {
            ui.toast(t(lang, key))
                .danger()
                .duration(feedback::TOAST_DURATION);
        } else {
            ui.close_dialog(MODEL_SCOPE_DIALOG_KEY);
        }
    } else if confirm_all {
        if let Some(key) = state.confirm_scope_all(kernel) {
            ui.toast(t(lang, key))
                .danger()
                .duration(feedback::TOAST_DURATION);
        } else {
            ui.close_dialog(MODEL_SCOPE_DIALOG_KEY);
        }
    } else if reset_confirm {
        if let Some(dialog) = state.model_scope.as_mut() {
            dialog.confirm_all = false;
            dialog.all_models = false;
        }
    } else if close {
        state.close_model_scope();
        ui.close_dialog(MODEL_SCOPE_DIALOG_KEY);
    }
}

fn detection_dialog(
    ui: &mut Ui<'_>,
    state: &mut ProvidersUiState,
    kernel: &mut ConfigKernel,
    ctx: &ProvidersContext,
) {
    if !state.detection_dialog_open {
        if ui.is_dialog_open(DETECTION_DIALOG_KEY) {
            ui.close_dialog(DETECTION_DIALOG_KEY);
        }
        return;
    }
    let lang = ctx.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let indices = state.visible_detection_indices();
    let results: Vec<(usize, GatewayProviderEndpointDetectionResult)> = indices
        .into_iter()
        .filter_map(|index| {
            state
                .detections
                .get(index)
                .map(|result| (index, result.clone()))
        })
        .collect();
    let success_count = results.iter().filter(|(_, result)| result.ok).count();
    let mut close = false;
    let mut apply_index: Option<usize> = None;

    ui.open_dialog(DETECTION_DIALOG_KEY);
    let _ = ui
        .dialog(DETECTION_DIALOG_KEY)
        .title(t(lang, TextKey::DetectionResults).to_owned())
        .children(|ui| {
            close |= close_dialog_button(ui, lang);
            ui.text(format!(
                "{success_count}/{} {}",
                results.len(),
                t(lang, TextKey::Available)
            ))
            .text_size(11.0)
            .text_color(muted);
            ui.scroll().w_fill().max_h(360.0).children(|ui| {
                for (index, result) in &results {
                    surface::inset_box(ui, Style::column().w_fill().min_w(0.0).gap(6.0).p(10.0))
                        .children(|ui| {
                            ui.row()
                                .w_fill()
                                .min_w(0.0)
                                .items_center()
                                .gap(8.0)
                                .children(|ui| {
                                    ui.text(wire_result_label(lang, &result.wire))
                                        .text_size(12.0)
                                        .font_medium();
                                    ui.spacer();
                                    detection_status_badge(ui, lang, result);
                                });
                            detail_line(
                                ui,
                                t(lang, TextKey::DetectionTime).to_owned(),
                                detection_duration(result),
                                muted,
                                false,
                            );
                            let message = result
                                .message
                                .clone()
                                .filter(|message| !message.trim().is_empty())
                                .unwrap_or_else(|| {
                                    if result.ok {
                                        t(lang, TextKey::Available).to_owned()
                                    } else {
                                        t(lang, TextKey::Unavailable).to_owned()
                                    }
                                });
                            detail_line(
                                ui,
                                t(lang, TextKey::DetectionResult).to_owned(),
                                message,
                                muted,
                                false,
                            );
                            if let Some(endpoint) = result
                                .endpoint
                                .as_deref()
                                .filter(|endpoint| !endpoint.is_empty())
                            {
                                detail_line(
                                    ui,
                                    t(lang, TextKey::DetectedEndpoint).to_owned(),
                                    endpoint.to_owned(),
                                    muted,
                                    true,
                                );
                            }
                            if let Some(model) =
                                result.model.as_deref().filter(|model| !model.is_empty())
                            {
                                detail_line(
                                    ui,
                                    t(lang, TextKey::Model).to_owned(),
                                    model.to_owned(),
                                    muted,
                                    true,
                                );
                            }
                            if let Some(warning) = result
                                .warning
                                .as_deref()
                                .filter(|warning| !warning.trim().is_empty())
                            {
                                detail_line(
                                    ui,
                                    t(lang, TextKey::Warning).to_owned(),
                                    warning.to_owned(),
                                    muted,
                                    false,
                                );
                            }
                            if result.ok {
                                ui.row().w_fill().justify_end().children(|ui| {
                                    if ui
                                        .button(t(lang, TextKey::ApplyAndSave))
                                        .outline()
                                        .small()
                                        .clicked()
                                    {
                                        apply_index = Some(*index);
                                    }
                                });
                            }
                        });
                }
            });
            ui.row()
                .w_fill()
                .flex_wrap()
                .gap(8.0)
                .justify_end()
                .children(|ui| {
                    if ui.button(t(lang, TextKey::Close)).outline().clicked() {
                        close = true;
                    }
                });
        });
    if ui.dialog_dismissed(DETECTION_DIALOG_KEY) {
        close = true;
    }
    if let Some(index) = apply_index {
        if let Some(key) = state.apply_detection(kernel, index) {
            ui.toast(t(lang, key))
                .danger()
                .duration(feedback::TOAST_DURATION);
        } else {
            ui.close_dialog(DETECTION_DIALOG_KEY);
        }
    } else if close {
        state.detection_dialog_open = false;
        ui.close_dialog(DETECTION_DIALOG_KEY);
    }
}

fn wire_result_label(lang: Lang, raw_wire: &str) -> String {
    match wr_viewmodel::dto::providers::ProviderEndpointProtocol::parse(raw_wire) {
        Some(wire) => wire_label(lang, wire),
        None => raw_wire.to_owned(),
    }
}

fn detection_duration(result: &GatewayProviderEndpointDetectionResult) -> String {
    result
        .duration_ms
        .map(|ms| format!("{:.2}s", ms / 1000.0))
        .unwrap_or_else(|| "—".to_owned())
}

fn detection_status_badge(
    ui: &mut Ui<'_>,
    lang: Lang,
    result: &GatewayProviderEndpointDetectionResult,
) {
    let label = if result.ok {
        t(lang, TextKey::Available)
    } else {
        t(lang, TextKey::Unavailable)
    };
    let badge = ui.badge(label);
    if result.ok {
        badge.success();
    } else {
        badge.danger();
    }
}

fn detail_line(ui: &mut Ui<'_>, label: String, value: String, muted: cpui::Color, mono: bool) {
    ui.row()
        .w_fill()
        .min_w(0.0)
        .items_start()
        .gap(8.0)
        .children(|ui| {
            ui.text(label).text_size(11.0).text_color(muted).w(76.0);
            ui.text(value)
                .when(mono, |text| text.mono())
                .text_size(11.0)
                .w_fill();
        });
}

fn amber_banner(ui: &mut Ui<'_>, text: String, theme: &cpui::Theme) {
    ui.container(
        Style::row()
            .w_fill()
            .min_w(0.0)
            .items_start()
            .gap(6.0)
            .p(10.0)
            .rounded(theme.radius)
            .border(1.0, theme.warning.alpha(0.3))
            .bg(theme.warning.alpha(0.1)),
    )
    .children(|ui| {
        icons::draw(ui, "CircleAlert", 14.0, theme.warning);
        ui.text(text)
            .text_size(11.0)
            .text_color(theme.warning)
            .w_fill();
    });
}
