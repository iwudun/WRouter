//! 模型卡片共用的元信息行（快速开始与模型管理）：模态图标、Token 限制、
//! 协议 / 决策徽标与价格徽标（含悬停明细）。

use cpui::{Style, Ui, accesskit::Role};
use serde_json::Value;
use wr_viewmodel::dto::providers::{GatewayProviderConfig, ProviderEndpointProtocol as Wire};
use wr_viewmodel::format::NumberUnitLocale;
use wr_viewmodel::providers::{
    format_context_window, provider_model_chat_wire, provider_model_decision_flags,
    provider_model_input_types, provider_model_output_types, provider_model_price,
    provider_protocol_short_label,
};

use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

/// 模型卡片共用容器样式（快速开始与模型管理）：统一最小高度、内边距、行距与圆角。
pub fn model_card_style(theme: &cpui::Theme) -> Style {
    Style::column()
        .w_fill()
        .min_w(0.0)
        .min_h(76.0)
        .gap(8.0)
        .px(12.0)
        .py(8.0)
        .rounded(theme.radius)
        .justify_center()
}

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

/// 协议短名（与端点表、模型绑定下拉同口径）。
pub fn wire_label(lang: Lang, wire: Wire) -> String {
    let raw = provider_protocol_short_label(wire.as_str());
    let key = match raw.as_str() {
        "OpenAI Chat" => Some(TextKey::OpenAIChat),
        "Responses" => Some(TextKey::Responses),
        "Anthropic" => Some(TextKey::Anthropic),
        "Gemini" => Some(TextKey::Gemini),
        "Gemini Interactions" => Some(TextKey::GeminiInteractions),
        "OpenAI Decisions" => Some(TextKey::OpenAIDecisions),
        "System One" => Some(TextKey::SystemOne),
        _ => None,
    };
    match key {
        Some(key) => t(lang, key).to_owned(),
        None => raw,
    }
}

fn modality_icon(kind: &str) -> &'static str {
    match kind {
        "text" => "Type",
        "image" => "Image",
        "audio" => "AudioLines",
        "video" => "Video",
        "vector" => "Waypoints",
        _ => "Type",
    }
}

fn modality_label(lang: Lang, kind: &str) -> String {
    let key = match kind {
        "text" => Some(TextKey::Text),
        "image" => Some(TextKey::Image),
        "audio" => Some(TextKey::Audio),
        "video" => Some(TextKey::Video),
        "vector" => Some(TextKey::Vector),
        _ => None,
    };
    key.map(|key| t(lang, key).to_owned())
        .unwrap_or_else(|| kind.to_owned())
}

fn read_model_number(map: Option<&Value>, model: &str) -> Option<f64> {
    map.and_then(|value| value.get(model))
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite() && *value > 0.0)
}

fn draw_icon(
    ui: &mut Ui<'_>,
    name: &'static str,
    size: f32,
    color: cpui::Color,
    label: Option<String>,
) -> cpui::Response {
    let mut element = ui.add(icons::LucideIcon { name, size, color });
    if let Some(label) = label {
        element = element.aria_role(Role::Image).aria_label(label);
    }
    element.response()
}

/// 模型卡片元信息行（模态 → Token 限制 → 协议 / 决策徽标 → 价格）。
#[allow(clippy::too_many_arguments)]
pub fn model_metadata_row(
    ui: &mut Ui<'_>,
    lang: Lang,
    number_locale: NumberUnitLocale,
    provider: &GatewayProviderConfig,
    model: &str,
    show_routing: bool,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let accent = theme.accent;
    let input_types = provider_model_input_types(provider, model);
    let metadata = provider
        .model_metadata
        .as_ref()
        .and_then(|value| value.get(model));
    let output_types = provider_model_output_types(metadata);

    let modality_title = format!(
        "{}: {}; {}: {}",
        t(lang, TextKey::Input),
        input_types
            .iter()
            .map(|kind| modality_label(lang, kind))
            .collect::<Vec<_>>()
            .join(", "),
        t(lang, TextKey::Output),
        output_types
            .iter()
            .map(|kind| modality_label(lang, kind))
            .collect::<Vec<_>>()
            .join(", "),
    );
    let context = read_model_number(provider.model_context_window.as_ref(), model);
    let max_output = read_model_number(provider.model_max_output_tokens.as_ref(), model);
    let context_text = context
        .map(|tokens| format_context_window(tokens, number_locale))
        .unwrap_or_default();
    let max_output_text = max_output
        .map(|tokens| format_context_window(tokens, number_locale))
        .unwrap_or_default();
    let limit_title = [
        (!context_text.is_empty())
            .then(|| format!("{}: {}", t(lang, TextKey::ContextWindow), context_text)),
        (!max_output_text.is_empty())
            .then(|| format!("{}: {}", t(lang, TextKey::MaxOutputTokens), max_output_text)),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("; ");

    ui.row()
        .w_fill()
        .min_w(0.0)
        .flex_wrap()
        .items_center()
        .gap(6.0)
        .children(|ui| {
            ui.row().items_center().gap(2.0).children(|ui| {
                let mut labelled = false;
                for kind in &input_types {
                    let response = draw_icon(
                        ui,
                        modality_icon(kind),
                        13.0,
                        muted,
                        (!labelled).then(|| modality_title.clone()),
                    );
                    labelled = true;
                    ui.tooltip(&response, modality_title.clone());
                }
                let arrow = icons::draw(ui, "ArrowRight", 11.0, muted.alpha(0.6));
                ui.tooltip(&arrow, modality_title.clone());
                for kind in &output_types {
                    let response = draw_icon(
                        ui,
                        modality_icon(kind),
                        13.0,
                        accent,
                        (!labelled).then(|| modality_title.clone()),
                    );
                    labelled = true;
                    ui.tooltip(&response, modality_title.clone());
                }
            });
            if context.is_some() || max_output.is_some() {
                let mut labelled = false;
                ui.row().gap(4.0).items_center().children(|ui| {
                    if !context_text.is_empty() {
                        ui.row().gap(3.0).items_center().children(|ui| {
                            let response = draw_icon(
                                ui,
                                "Gauge",
                                13.0,
                                muted,
                                (!labelled).then(|| limit_title.clone()),
                            );
                            labelled = true;
                            ui.tooltip(&response, limit_title.clone());
                            ui.text(context_text.clone())
                                .text_size(11.0)
                                .text_color(muted)
                                .tabular_nums(true)
                                .tooltip(limit_title.clone());
                        });
                    }
                    if !context_text.is_empty() && !max_output_text.is_empty() {
                        icons::draw(ui, "ArrowRight", 11.0, muted.alpha(0.6));
                    }
                    if !max_output_text.is_empty() {
                        ui.row().gap(3.0).items_center().children(|ui| {
                            let response = draw_icon(
                                ui,
                                "SquareArrowOutUpRight",
                                13.0,
                                muted,
                                (!labelled).then(|| limit_title.clone()),
                            );
                            labelled = true;
                            ui.tooltip(&response, limit_title.clone());
                            ui.text(max_output_text.clone())
                                .text_size(11.0)
                                .text_color(muted)
                                .tabular_nums(true)
                                .tooltip(limit_title.clone());
                        });
                    }
                });
            }
            if show_routing {
                if let Some(wire) = provider_model_chat_wire(provider, model) {
                    ui.badge(wire_label(lang, wire));
                }
                let (bound_decision, in_scope) = provider_model_decision_flags(provider, model);
                if let Some(wire) = bound_decision {
                    let badge = ui.badge(wire_label(lang, wire));
                    let _ = badge.tooltip(t(lang, TextKey::DecisionProtocolBinding).to_owned());
                } else if in_scope {
                    let badge = ui.badge(t(lang, TextKey::Decision));
                    let _ = badge.tooltip(
                        t(lang, TextKey::IncludedInADecisionEndpointModelScope).to_owned(),
                    );
                }
            }
            ui.spacer();
            let price = model_price_badge(provider, model, lang);
            ui.container(
                Style::row()
                    .px(6.0)
                    .py(2.0)
                    .rounded(theme.radius_sm)
                    .bg(theme.muted),
            )
            .children(|ui| {
                ui.text(price.text)
                    .text_size(11.0)
                    .font_medium()
                    .text_color(muted)
                    .when(price.priced, |text| text.tooltip(price.title));
            });
        });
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
