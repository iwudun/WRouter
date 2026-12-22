//! 模型列表区（P7 方案 §11）：工具栏（检测可用性 / 获取模型 / 添加模型 与
//! 检测态的全选 / 清空 / 开始检测 / 取消）、模型卡片（名称、复制、检测徽标、
//! 编辑 / 删除、模态、Token 限制、协议与决策徽标、价格徽标）。

use cpui::{Style, Ui};
use wr_viewmodel::dto::providers::GatewayProviderConfig;
use wr_viewmodel::providers::{
    format_context_window, translate_probe_protocol_message, translate_probe_warning,
};

use crate::features::config::ConfigKernel;
use crate::features::providers::detail::ProviderDetailState;
use crate::features::providers::model_ops;
use crate::features::providers::state::ProvidersUiState;
use crate::features::providers::{ProvidersContext, ProvidersOutcome, credential_ops};
use crate::ui::ClipboardFn;
use crate::ui::feedback;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

pub use crate::widgets::model_meta::{
    PriceBadge, format_price_amount, model_metadata_row, model_price_badge,
};

pub(crate) fn translate_probe_message(message: Option<&str>) -> String {
    translate_probe_protocol_message(message, &|text| text.to_owned())
}

pub(crate) fn translate_probe_warning_text(lang: Lang, warning: Option<&str>) -> String {
    translate_probe_warning(warning, &|text| match text {
        "Upstream echoed model" => t(lang, TextKey::UpstreamEchoedModel).to_owned(),
        "instead of requested" => t(lang, TextKey::InsteadOfRequested).to_owned(),
        _ => text.to_owned(),
    })
}

/// 模型行检测徽标（可用 / 不可用；悬停显示上次检测时间与详情）。
fn check_badge(ui: &mut Ui<'_>, lang: Lang, record: &model_ops::ModelCheckRecord) {
    let state_key = if record.supported {
        TextKey::Available
    } else {
        TextKey::Unavailable
    };
    let detail = [
        t(lang, state_key).to_owned(),
        translate_probe_message(record.message.as_deref()),
        translate_probe_warning_text(lang, record.warning.as_deref()),
    ]
    .into_iter()
    .filter(|item| !item.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    let checked_at =
        wr_viewmodel::datetime::format_timestamp_millis(record.checked_at_ms, lang.to_viewmodel());
    let title = format!("{}: {checked_at}\n{detail}", t(lang, TextKey::LastChecked));
    let badge = ui.badge(t(lang, state_key));
    let badge = if record.supported {
        badge.success()
    } else {
        badge.warning()
    };
    let _ = badge.tooltip(title);
}

#[allow(clippy::too_many_arguments)]
fn models_check_actions(
    ui: &mut Ui<'_>,
    detail: &mut ProviderDetailState,
    provider: &GatewayProviderConfig,
    provider_id: &str,
    models: &[String],
    lang: Lang,
    outcome: &mut ProvidersOutcome,
) {
    let theme = ui.theme();
    let busy = detail.check_busy;
    let selected_len = detail.check_selection.len();
    if ui
        .button(t(lang, TextKey::SelectAll))
        .outline()
        .small()
        .disabled(busy || models.is_empty())
        .clicked()
    {
        detail.check_selection = models.to_vec();
    }
    if ui
        .button(t(lang, TextKey::ClearAll))
        .outline()
        .small()
        .disabled(busy || selected_len == 0)
        .clicked()
    {
        detail.check_selection.clear();
    }
    let start_label = t(lang, TextKey::StartCheck).to_owned();
    if ui
        .button(start_label)
        .primary()
        .small()
        .icon(icons::icon_source(
            if busy { "LoaderCircle" } else { "ShieldCheck" },
            theme.accent_foreground,
        ))
        .disabled(busy || selected_len == 0)
        .clicked()
    {
        match detail.start_check(provider_id, provider) {
            Ok(Some(action)) => outcome.actions.push(action),
            Ok(None) => {}
            Err(key) => {
                ui.toast(t(lang, key))
                    .danger()
                    .duration(feedback::TOAST_DURATION);
            }
        }
    }
    if ui
        .button(t(lang, TextKey::Cancel))
        .outline()
        .small()
        .disabled(busy)
        .clicked()
    {
        detail.exit_check_mode();
    }
}

#[allow(clippy::too_many_arguments)]
fn models_normal_actions(
    ui: &mut Ui<'_>,
    detail: &mut ProviderDetailState,
    provider: &GatewayProviderConfig,
    provider_id: &str,
    editable: bool,
    models: &[String],
    base_url: &str,
    has_key: bool,
    lang: Lang,
    outcome: &mut ProvidersOutcome,
) {
    let muted = ui.theme().muted_foreground;
    let check_label = t(lang, TextKey::CheckAvailability).to_owned();
    let check_disabled = base_url.trim().is_empty() || !has_key || models.is_empty();
    if ui
        .button(check_label)
        .outline()
        .small()
        .icon(icons::icon_source("ShieldCheck", muted))
        .disabled(check_disabled)
        .clicked()
    {
        detail.enter_check_mode(provider);
    }
    let fetch_label = t(lang, TextKey::FetchModels).to_owned();
    if ui
        .button(fetch_label)
        .outline()
        .small()
        .icon(icons::icon_source("ListPlus", muted))
        .disabled(base_url.trim().is_empty())
        .clicked()
        && let Some(action) = detail.open_models_fetch(provider_id, provider)
    {
        outcome.actions.push(action);
    }
    let add_label = t(lang, TextKey::AddModel).to_owned();
    if ui
        .button(add_label)
        .outline()
        .small()
        .icon(icons::icon_source("Plus", muted))
        .disabled(!editable)
        .clicked()
    {
        detail.open_add_model(provider_id, provider);
    }
}

#[allow(clippy::too_many_arguments)]
fn models_actions(
    ui: &mut Ui<'_>,
    detail: &mut ProviderDetailState,
    provider: &GatewayProviderConfig,
    provider_id: &str,
    editable: bool,
    models: &[String],
    base_url: &str,
    has_key: bool,
    lang: Lang,
    outcome: &mut ProvidersOutcome,
) {
    ui.row().flex_wrap().items_center().gap(6.0).children(|ui| {
        if detail.check_mode {
            models_check_actions(ui, detail, provider, provider_id, models, lang, outcome);
        } else {
            models_normal_actions(
                ui,
                detail,
                provider,
                provider_id,
                editable,
                models,
                base_url,
                has_key,
                lang,
                outcome,
            );
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn models_grid(
    ui: &mut Ui<'_>,
    detail: &mut ProviderDetailState,
    kernel: &mut ConfigKernel,
    clipboard: &mut ClipboardFn,
    provider: &GatewayProviderConfig,
    provider_id: &str,
    models: &[String],
    editable: bool,
    lang: Lang,
    ctx: &ProvidersContext,
    outcome: &mut ProvidersOutcome,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    if models.is_empty() {
        ui.container(
            Style::row()
                .w_fill()
                .items_center()
                .justify_center()
                .px(12.0)
                .py(16.0)
                .rounded(theme.radius)
                .border(1.0, theme.border.alpha(0.6))
                .bg(theme.muted.alpha(0.2)),
        )
        .children(|ui| {
            ui.text(t(lang, TextKey::NoModelsConfigured).to_owned())
                .text_size(12.0)
                .text_color(muted);
        });
    } else {
        ui.container(
            Style::column()
                .w_fill()
                .min_w(0.0)
                .p(8.0)
                .rounded(theme.radius)
                .border(1.0, theme.border.alpha(0.6))
                .bg(theme.muted.alpha(0.12)),
        )
        .children(|ui| {
            // 旧版用容器查询 @min-[760px]:grid-cols-2：详情区不够宽时单列。
            let two_columns = !ctx.compact && models.len() > 1 && ui.available_width() >= 760.0;
            if !two_columns {
                ui.column().w_fill().min_w(0.0).gap(8.0).children(|ui| {
                    for model in models {
                        model_card(
                            ui,
                            detail,
                            kernel,
                            clipboard,
                            provider,
                            provider_id,
                            model,
                            editable,
                            ctx,
                            outcome,
                        );
                    }
                });
            } else {
                ui.grid_cols(2).w_fill().min_w(0.0).gap(8.0).children(|ui| {
                    for model in models {
                        model_card(
                            ui,
                            detail,
                            kernel,
                            clipboard,
                            provider,
                            provider_id,
                            model,
                            editable,
                            ctx,
                            outcome,
                        );
                    }
                });
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
pub fn view(
    ui: &mut Ui<'_>,
    state: &mut ProvidersUiState,
    kernel: &mut ConfigKernel,
    clipboard: &mut ClipboardFn,
    provider: &GatewayProviderConfig,
    provider_id: &str,
    editable: bool,
    ctx: &ProvidersContext,
    outcome: &mut ProvidersOutcome,
) {
    let lang = ctx.lang;
    let muted = ui.theme().muted_foreground;
    let detail = &mut state.detail;
    feedback::tick(ui, &mut detail.copied_model);
    let models: Vec<String> = provider.models_slice().to_vec();
    let base_url = provider.api_base_url.clone().unwrap_or_default();
    let has_key = credential_ops::has_usable_key(provider);

    ui.column().w_fill().min_w(0.0).gap(8.0).children(|ui| {
        ui.row()
            .w_fill()
            .min_w(0.0)
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(8.0)
            .children(|ui| {
                ui.row().min_w(0.0).items_center().gap(8.0).children(|ui| {
                    ui.text(t(lang, TextKey::ModelsList).to_owned())
                        .text_size(12.5)
                        .font_medium();
                    if model_ops::decision_serves_all_models(provider) {
                        let text = t(lang, TextKey::DecisionEndpointsServeAllModels).to_owned();
                        ui.text(text.clone())
                            .text_size(11.0)
                            .text_color(muted)
                            .tooltip(text);
                    }
                });
                models_actions(
                    ui,
                    detail,
                    provider,
                    provider_id,
                    editable,
                    &models,
                    &base_url,
                    has_key,
                    lang,
                    outcome,
                );
            });

        models_grid(
            ui,
            detail,
            kernel,
            clipboard,
            provider,
            provider_id,
            &models,
            editable,
            lang,
            ctx,
            outcome,
        );
    });
}

#[allow(clippy::too_many_arguments)]
fn model_card(
    ui: &mut Ui<'_>,
    detail: &mut ProviderDetailState,
    kernel: &mut ConfigKernel,
    clipboard: &mut ClipboardFn,
    provider: &GatewayProviderConfig,
    provider_id: &str,
    model: &str,
    editable: bool,
    ctx: &ProvidersContext,
    _outcome: &mut ProvidersOutcome,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let provider_name = provider.name.clone().unwrap_or_default();
    let full_name = format!("{provider_name}/{model}");
    let check_mode = detail.check_mode;
    let checked = detail.is_check_selected(model);
    let check_record = detail.check_record(provider_id, model).cloned();

    let border_color = if check_mode && checked {
        theme.accent.alpha(0.6)
    } else {
        theme.border.alpha(0.6)
    };
    let background = if check_mode && checked {
        theme.accent.alpha(0.08)
    } else {
        theme.background.alpha(0.7)
    };
    let mut checkbox_changed = false;
    let mut card = ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .gap(6.0)
            .px(10.0)
            .py(8.0)
            .rounded(theme.radius)
            .border(1.0, border_color)
            .bg(background),
    );
    if check_mode {
        card = card.hover(|style| style.bg(theme.accent.alpha(0.04)));
    }
    let ((), card_response) = card.children_with_response(|ui| {
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(6.0)
            .children(|ui| {
                if check_mode {
                    let mut toggle = checked;
                    if ui.checkbox(&mut toggle, "").changed() {
                        checkbox_changed = true;
                        detail.toggle_check_model(model);
                    }
                }
                ui.row()
                    .w_fill()
                    .min_w(0.0)
                    .items_center()
                    .gap(4.0)
                    .children(|ui| {
                        ui.container(Style::row().w_fill().min_w(0.0))
                            .children(|ui| {
                                ui.text(full_name.clone())
                                    .text_size(12.5)
                                    .font_medium()
                                    .truncate()
                                    .tooltip(full_name.clone());
                            });
                        if !check_mode {
                            let copied = feedback::is_copied(&detail.copied_model, &full_name);
                            let aria = if copied {
                                t(lang, TextKey::Copied).to_owned()
                            } else {
                                format!("{} {full_name}", t(lang, TextKey::CopyModelName))
                            };
                            let tip = if copied {
                                t(lang, TextKey::Copied).to_owned()
                            } else {
                                t(lang, TextKey::CopyModelName).to_owned()
                            };
                            if feedback::copy_button(ui, lang, copied, false, aria, tip) {
                                feedback::copy_value(
                                    ui,
                                    &mut detail.copied_model,
                                    clipboard,
                                    lang,
                                    &full_name,
                                    &full_name,
                                );
                            }
                        }
                        if let Some(record) = check_record.as_ref() {
                            check_badge(ui, lang, record);
                        }
                    });
                if !check_mode {
                    let edit_title = t(lang, TextKey::EditModel).to_owned();
                    let edit_aria = format!("{edit_title} {full_name}");
                    if ui
                        .button("")
                        .icon(icons::icon_source("Pencil", muted))
                        .icon_only()
                        .ghost()
                        .small()
                        .disabled(!editable)
                        .tooltip(edit_title)
                        .aria_label(edit_aria)
                        .clicked()
                    {
                        detail.open_edit_model(provider_id, provider, model);
                    }
                    let remove_title = t(lang, TextKey::RemoveModel).to_owned();
                    let remove_aria = format!("{} {full_name}", t(lang, TextKey::Remove));
                    if ui
                        .button("")
                        .icon(icons::icon_source("Trash2", muted))
                        .icon_only()
                        .ghost()
                        .small()
                        .disabled(!editable)
                        .tooltip(remove_title)
                        .aria_label(remove_aria)
                        .clicked()
                    {
                        detail.remove_model(
                            kernel,
                            provider_id,
                            provider.name.as_deref(),
                            model,
                            lang,
                        );
                    }
                }
            });
        metadata_row(ui, provider, model, lang, ctx, !check_mode);
    });
    if check_mode && !checkbox_changed && card_response.clicked() {
        detail.toggle_check_model(model);
    }
}

fn metadata_row(
    ui: &mut Ui<'_>,
    provider: &GatewayProviderConfig,
    model: &str,
    lang: Lang,
    ctx: &ProvidersContext,
    show_routing: bool,
) {
    crate::widgets::model_meta::model_metadata_row(
        ui,
        lang,
        ctx.number_locale,
        provider,
        model,
        show_routing,
    );
}

/// 模型表单的即时校验与视图共用：金额显示（测试与视图共用）。
pub fn format_token_limit(value: f64, locale: wr_viewmodel::format::NumberUnitLocale) -> String {
    format_context_window(value, locale)
}
