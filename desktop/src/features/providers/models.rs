//! 模型列表区（P7 方案 §11）：工具栏（检测可用性 / 获取模型 / 添加模型 与
//! 检测态的全选 / 清空 / 开始检测 / 取消）、模型卡片（名称、复制、检测徽标、
//! 编辑 / 删除、模态、Token 限制、协议与决策徽标、价格徽标）。

use cpui::{Style, Ui};
use serde_json::Value;
use wr_viewmodel::dto::providers::GatewayProviderConfig;
use wr_viewmodel::providers::{
    format_context_window, provider_model_price, translate_probe_protocol_message,
    translate_probe_warning,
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

/// 价格徽标（`Unpriced` 或 `¥x / ¥y` + 悬停明细）。
#[derive(Clone, Debug, PartialEq)]
pub struct PriceBadge {
    pub priced: bool,
    pub text: String,
    pub title: String,
}

/// 金额格式化：`symbol + Number(value.toFixed(2))`（去尾零）。
pub fn format_price_amount(symbol: &str, value: f64) -> String {
    if !value.is_finite() {
        return format!("{symbol}0");
    }
    let rounded = (value * 100.0).round() / 100.0;
    let mut text = format!("{rounded:.2}");
    while text.contains('.') && text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    if text == "-0" {
        text = "0".to_owned();
    }
    format!("{symbol}{text}")
}

fn tier_above_text(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

pub fn model_price_badge(provider: &GatewayProviderConfig, model: &str, lang: Lang) -> PriceBadge {
    let Some(price) = provider_model_price(provider, model).and_then(Value::as_object) else {
        return PriceBadge {
            priced: false,
            text: t(lang, TextKey::Unpriced).to_owned(),
            title: String::new(),
        };
    };
    let symbol = if price.get("currency").and_then(Value::as_str) == Some("USD") {
        "$"
    } else {
        "¥"
    };
    let (Some(input), Some(output)) = (
        price.get("inputPerMillion").and_then(Value::as_f64),
        price.get("outputPerMillion").and_then(Value::as_f64),
    ) else {
        return PriceBadge {
            priced: false,
            text: t(lang, TextKey::Unpriced).to_owned(),
            title: String::new(),
        };
    };
    let amount = |value: f64| format_price_amount(symbol, value);
    let cache_read = price.get("cacheReadPerMillion").and_then(Value::as_f64);
    let cache_write = price.get("cacheWritePerMillion").and_then(Value::as_f64);
    let tier_hint = price
        .get("tiers")
        .and_then(Value::as_array)
        .map(|tiers| {
            tiers
                .iter()
                .filter_map(Value::as_object)
                .filter_map(|tier| {
                    let above = tier.get("aboveTokens").and_then(Value::as_f64)?;
                    let tier_input = tier
                        .get("inputPerMillion")
                        .and_then(Value::as_f64)
                        .unwrap_or(input);
                    let tier_output = tier
                        .get("outputPerMillion")
                        .and_then(Value::as_f64)
                        .unwrap_or(output);
                    Some(format!(
                        ">{}: {} / {}",
                        tier_above_text(above),
                        amount(tier_input),
                        amount(tier_output)
                    ))
                })
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let mut lines = vec![
        format!("{} {}", t(lang, TextKey::InputPrice), amount(input)),
        format!("{} {}", t(lang, TextKey::OutputPrice), amount(output)),
        match cache_read {
            Some(value) => format!("{} {}", t(lang, TextKey::CacheReadPrice), amount(value)),
            None => format!(
                "{} {}",
                t(lang, TextKey::CacheReadPrice),
                t(lang, TextKey::InputPricePlaceholder)
            ),
        },
        match cache_write {
            Some(value) => format!("{} {}", t(lang, TextKey::CacheWritePrice), amount(value)),
            None => format!(
                "{} {}",
                t(lang, TextKey::CacheWritePrice),
                t(lang, TextKey::InputPricePlaceholder)
            ),
        },
    ];
    if !tier_hint.is_empty() {
        lines.push(tier_hint);
    }
    PriceBadge {
        priced: true,
        text: format!("{} / {}", amount(input), amount(output)),
        title: lines.join("\n"),
    }
}

fn modality_label(lang: Lang, value: &str) -> String {
    let key = match value {
        "text" => Some(TextKey::Text),
        "image" => Some(TextKey::Image),
        "audio" => Some(TextKey::Audio),
        "video" => Some(TextKey::Video),
        "vector" => Some(TextKey::Vector),
        _ => None,
    };
    match key {
        Some(key) => t(lang, key).to_owned(),
        None => value.to_owned(),
    }
}

fn modality_list(lang: Lang, types: &[String]) -> String {
    types
        .iter()
        .map(|value| modality_label(lang, value))
        .collect::<Vec<_>>()
        .join(", ")
}

fn value_f64(value: Option<&Value>) -> Option<f64> {
    value
        .and_then(|value| value.as_f64())
        .filter(|value| value.is_finite() && *value > 0.0)
}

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
            if ctx.compact || models.len() == 1 {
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
                let half = models.len().div_ceil(2);
                ui.row().w_fill().min_w(0.0).gap(8.0).children(|ui| {
                    for chunk in [&models[..half], &models[half..]] {
                        ui.column().w_fill().min_w(0.0).gap(8.0).children(|ui| {
                            for model in chunk {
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
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .gap(6.0)
            .px(10.0)
            .py(8.0)
            .rounded(theme.radius)
            .border(1.0, border_color)
            .bg(background),
    )
    .children(|ui| {
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(6.0)
            .children(|ui| {
                if check_mode {
                    let mut toggle = checked;
                    if ui.checkbox(&mut toggle, "").changed() {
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
}

fn metadata_row(
    ui: &mut Ui<'_>,
    provider: &GatewayProviderConfig,
    model: &str,
    lang: Lang,
    ctx: &ProvidersContext,
    show_routing: bool,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let (input_types, output_types) = model_ops::model_modalities(provider, model);
    let input_text = modality_list(lang, &input_types);
    let output_text = modality_list(lang, &output_types);
    let modality_aria = format!(
        "{}: {input_text}; {}: {output_text}",
        t(lang, TextKey::Input),
        t(lang, TextKey::Output)
    );
    ui.row()
        .w_fill()
        .min_w(0.0)
        .flex_wrap()
        .items_center()
        .gap(6.0)
        .children(|ui| {
            ui.text(format!("{input_text} → {output_text}"))
                .text_size(10.5)
                .text_color(muted)
                .tooltip(modality_aria);
            let context_window = value_f64(
                provider
                    .model_context_window
                    .as_ref()
                    .and_then(|value| value.get(model)),
            );
            let max_output = value_f64(
                provider
                    .model_max_output_tokens
                    .as_ref()
                    .and_then(|value| value.get(model)),
            );
            if context_window.is_some() || max_output.is_some() {
                let context_text = context_window
                    .map(|value| format_context_window(value, ctx.number_locale))
                    .unwrap_or_default();
                let output_limit_text = max_output
                    .map(|value| format_context_window(value, ctx.number_locale))
                    .unwrap_or_default();
                let mut parts: Vec<String> = Vec::new();
                if !context_text.is_empty() {
                    parts.push(format!(
                        "{}: {context_text}",
                        t(lang, TextKey::ContextWindow)
                    ));
                }
                if !output_limit_text.is_empty() {
                    parts.push(format!(
                        "{}: {output_limit_text}",
                        t(lang, TextKey::MaxOutputTokens)
                    ));
                }
                let title = parts.join("; ");
                let text = match (context_text.is_empty(), output_limit_text.is_empty()) {
                    (false, false) => format!("{context_text} → {output_limit_text}"),
                    (false, true) => context_text,
                    (true, false) => output_limit_text,
                    (true, true) => String::new(),
                };
                if !text.is_empty() {
                    ui.text(text)
                        .text_size(10.5)
                        .text_color(muted)
                        .tooltip(title);
                }
            }
            if show_routing && let Some(wire) = model_ops::model_chat_wire(provider, model) {
                let label = crate::features::providers::endpoints::wire_label(lang, wire);
                ui.badge(label);
            }
            if show_routing {
                let (bound_decision, in_scope) = model_ops::model_decision_flags(provider, model);
                if let Some(wire) = bound_decision {
                    let label = crate::features::providers::endpoints::wire_label(lang, wire);
                    let badge = ui.badge(label);
                    let _ = badge.tooltip(t(lang, TextKey::DecisionProtocolBinding).to_owned());
                } else if in_scope {
                    let badge = ui.badge(t(lang, TextKey::Decision));
                    let _ = badge.tooltip(
                        t(lang, TextKey::IncludedInADecisionEndpointModelScope).to_owned(),
                    );
                }
            }
            let price = model_price_badge(provider, model, lang);
            let badge = ui.badge(price.text);
            if price.priced {
                let _ = badge.tooltip(price.title);
            }
        });
}

/// 模型表单的即时校验与视图共用：金额显示（测试与视图共用）。
pub fn format_token_limit(value: f64, locale: wr_viewmodel::format::NumberUnitLocale) -> String {
    format_context_window(value, locale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn provider(value: Value) -> GatewayProviderConfig {
        serde_json::from_value(value).expect("测试供应商可反序列化")
    }

    #[test]
    fn price_amount_trims_trailing_zeros() {
        assert_eq!(format_price_amount("¥", 9.0), "¥9");
        assert_eq!(format_price_amount("¥", 1.25), "¥1.25");
        assert_eq!(format_price_amount("$", 0.1), "$0.1");
        assert_eq!(format_price_amount("¥", 0.0), "¥0");
        // 与 JS `Number((1.005).toFixed(2))` 同口径（浮点截断为 1）。
        assert_eq!(format_price_amount("¥", 1.005), "¥1");
    }

    #[test]
    fn price_badge_reads_currency_and_tiers() {
        let lang = Lang::En;
        let provider = provider(json!({
            "models": ["m1", "m2"],
            "modelPrices": {
                "m1": {
                    "currency": "CNY",
                    "inputPerMillion": 9,
                    "outputPerMillion": 72,
                    "tiers": [{"aboveTokens": 272000, "inputPerMillion": 18, "outputPerMillion": 108}]
                },
                "m2": {"currency": "USD", "inputPerMillion": 0.5, "outputPerMillion": 2, "cacheReadPerMillion": 0.1}
            }
        }));
        let badge = model_price_badge(&provider, "m1", lang);
        assert!(badge.priced);
        assert_eq!(badge.text, "¥9 / ¥72");
        assert_eq!(
            badge.title,
            "Input price ¥9\nOutput price ¥72\nCache read price = input price\nCache write price = input price\n>272000: ¥18 / ¥108"
        );
        let badge = model_price_badge(&provider, "m2", lang);
        assert!(badge.priced);
        assert_eq!(badge.text, "$0.5 / $2");
        assert!(badge.title.contains("Cache read price $0.1"));
        let badge = model_price_badge(&provider, "missing", lang);
        assert!(!badge.priced);
        assert_eq!(badge.text, "Unpriced");
    }
}
