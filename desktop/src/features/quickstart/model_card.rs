//! 模型卡片与元信息（对齐现版 `ProviderModelCardMetadata` / `model-modality` /
//! `model-token-limits`）：模态图标流、上下文/输出 Token、价格徽标。

use cpui::{Color, Style, Ui};
use serde_json::Value;
use wr_viewmodel::dto::GatewayProviderConfig;
use wr_viewmodel::format::NumberUnitLocale;
use wr_viewmodel::providers::{
    format_context_window, provider_model_input_types, provider_model_output_types,
    provider_model_price,
};

use crate::features::quickstart::copy::{copy_button, is_copied};
use crate::features::quickstart::state::QuickstartUiState;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

fn modality_key(kind: &str) -> Option<TextKey> {
    match kind {
        "text" => Some(TextKey::Text),
        "image" => Some(TextKey::Image),
        "audio" => Some(TextKey::Audio),
        "video" => Some(TextKey::Video),
        "vector" => Some(TextKey::Vector),
        _ => None,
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
    modality_key(kind)
        .map(|key| t(lang, key).to_owned())
        .unwrap_or_else(|| kind.to_owned())
}

fn modality_flow(
    ui: &mut Ui<'_>,
    input_types: &[String],
    output_types: &[String],
    muted: Color,
    accent: Color,
) {
    for kind in input_types {
        icons::draw(ui, modality_icon(kind), 13.0, muted);
    }
    icons::draw(ui, "ArrowRight", 11.0, muted.alpha(0.6));
    for kind in output_types {
        icons::draw(ui, modality_icon(kind), 13.0, accent);
    }
}

fn read_model_number(map: Option<&Value>, model: &str) -> Option<f64> {
    map.and_then(|value| value.get(model))
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite() && *value > 0.0)
}

/// 对齐现版 `Number(value.toFixed(2))`：最多两位小数并去掉无意义的零。
fn format_amount(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    if (rounded - rounded.round()).abs() < 1e-9 {
        format!("{rounded:.0}")
    } else {
        let text = format!("{rounded:.2}");
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

fn price_text(provider: &GatewayProviderConfig, model: &str) -> Option<String> {
    let price = provider_model_price(provider, model)?;
    let input = price.get("inputPerMillion").and_then(Value::as_f64)?;
    let output = price.get("outputPerMillion").and_then(Value::as_f64)?;
    let symbol = if price.get("currency").and_then(Value::as_str) == Some("USD") {
        "$"
    } else {
        "¥"
    };
    Some(format!(
        "{symbol}{} / {symbol}{}",
        format_amount(input),
        format_amount(output)
    ))
}

fn price_badge(
    ui: &mut Ui<'_>,
    lang: Lang,
    provider: &GatewayProviderConfig,
    model: &str,
    muted: Color,
) {
    let theme = ui.theme();
    let (text, color) = match price_text(provider, model) {
        Some(text) => (text, muted),
        None => (t(lang, TextKey::Unpriced).to_owned(), muted.alpha(0.7)),
    };
    ui.container(
        Style::row()
            .px(6.0)
            .py(2.0)
            .rounded(theme.radius_sm)
            .bg(theme.muted),
    )
    .children(|ui| {
        ui.text(text)
            .text_size(11.0)
            .font_medium()
            .text_color(color);
    });
}

fn metadata_row(
    ui: &mut Ui<'_>,
    lang: Lang,
    locale: NumberUnitLocale,
    provider: &GatewayProviderConfig,
    model: &str,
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
        .map(|tokens| format_context_window(tokens, locale))
        .unwrap_or_default();
    let max_output_text = max_output
        .map(|tokens| format_context_window(tokens, locale))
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

    let (_, row) = ui
        .row()
        .w_fill()
        .min_w(0.0)
        .items_center()
        .gap(6.0)
        .children_with_response(|ui| {
            ui.row().gap(2.0).items_center().children(|ui| {
                modality_flow(ui, &input_types, &output_types, muted, accent);
            });
            if context.is_some() || max_output.is_some() {
                ui.row().gap(4.0).items_center().children(|ui| {
                    if !context_text.is_empty() {
                        ui.row().gap(3.0).items_center().children(|ui| {
                            icons::draw(ui, "Gauge", 13.0, muted);
                            ui.text(context_text.clone())
                                .text_size(11.0)
                                .text_color(muted)
                                .tabular_nums(true);
                        });
                    }
                    if !context_text.is_empty() && !max_output_text.is_empty() {
                        icons::draw(ui, "ArrowRight", 11.0, muted.alpha(0.6));
                    }
                    if !max_output_text.is_empty() {
                        ui.row().gap(3.0).items_center().children(|ui| {
                            icons::draw(ui, "SquareArrowOutUpRight", 13.0, muted);
                            ui.text(max_output_text.clone())
                                .text_size(11.0)
                                .text_color(muted)
                                .tabular_nums(true);
                        });
                    }
                });
            }
            ui.spacer();
            price_badge(ui, lang, provider, model, muted);
        });
    let mut tooltip = modality_title;
    if !limit_title.is_empty() {
        tooltip.push('\n');
        tooltip.push_str(&limit_title);
    }
    ui.tooltip(&row, tooltip);
}

/// 模型卡片：完整模型名 + 复制按钮 + 元信息行。返回是否点击了复制。
pub fn render(
    ui: &mut Ui<'_>,
    lang: Lang,
    locale: NumberUnitLocale,
    state: &QuickstartUiState,
    provider: &GatewayProviderConfig,
    model: &str,
    full_name: &str,
) -> bool {
    let theme = ui.theme();
    let copied_key = format!("model:{full_name}");
    let copied = is_copied(state, &copied_key);
    let mut copy_clicked = false;
    ui.container(
        Style::column()
            .w_fill()
            .min_h(76.0)
            .gap(8.0)
            .px(12.0)
            .py(8.0)
            .rounded(theme.radius)
            .border(1.0, theme.border.alpha(0.6))
            .justify_center()
            .bg(theme.background),
    )
    .children(|ui| {
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(4.0)
            .children(|ui| {
                ui.text(full_name)
                    .text_size(12.5)
                    .font_medium()
                    .truncate()
                    .w_fill()
                    .tooltip(full_name);
                let aria = format!("{} {}", t(lang, TextKey::Copy), full_name);
                if copy_button(ui, lang, copied, false, aria, t(lang, TextKey::Copy)) {
                    copy_clicked = true;
                }
            });
        metadata_row(ui, lang, locale, provider, model);
    });
    copy_clicked
}
