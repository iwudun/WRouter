use super::*;

const SKIP_PART_TYPES: [&str; 8] = [
    "thinking",
    "redacted_thinking",
    "tool_use",
    "tool_result",
    "functionCall",
    "functionResponse",
    "reasoning",
    "refusal",
];

/// 长文本块：超过 1000 字符折叠，可单块展开；受全局「全部展开」控制。
pub(super) fn collapse_block(
    ui: &mut Ui<'_>,
    state: &mut ConversationUiState,
    key: &str,
    text: &str,
    expand_all: bool,
    lang: Lang,
) {
    let theme = ui.theme();
    let length = utf16_len(text);
    let long = length > CONVERSATION_COLLAPSE_LIMIT;
    let expanded = state.expanded.contains(key);
    let collapsed = long && !expand_all && !expanded;
    let shown = if collapsed {
        format!("{}…", utf16_prefix(text, CONVERSATION_COLLAPSE_LIMIT))
    } else {
        text.to_owned()
    };
    ui.text(shown)
        .mono()
        .text_size(12.0)
        .text_color(theme.foreground)
        .selectable()
        .w_fill();
    if long && !expand_all {
        let label = if collapsed {
            format!("{}（{} chars）▼", t(lang, TextKey::ExpandAll), length)
        } else {
            format!("{} ▲", t(lang, TextKey::Collapse))
        };
        if ui.button(label).ghost().small().clicked() {
            state.toggle_expanded(key);
        }
    }
}

/// 多模态 part：文本正常渲染，image/audio 打标，其余展示 JSON。
pub(super) fn content_part(
    ui: &mut Ui<'_>,
    state: &mut ConversationUiState,
    key: &str,
    part: &Value,
    expand_all: bool,
    lang: Lang,
    _number_locale: NumberUnitLocale,
) {
    let theme = ui.theme();
    match part {
        Value::String(text) => {
            collapse_block(ui, state, key, text, expand_all, lang);
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
        Value::Object(record) => {
            let kind = record.get("type").and_then(Value::as_str);
            if let Some(kind) = kind
                && SKIP_PART_TYPES.contains(&kind)
            {
                return;
            }
            if matches!(kind, Some("text" | "input_text" | "output_text"))
                && let Some(text) = record.get("text").and_then(Value::as_str)
            {
                collapse_block(ui, state, key, text, expand_all, lang);
                return;
            }
            if matches!(kind, Some("image_url" | "image"))
                || record.get("image_url").is_some()
                || record.get("source").is_some()
            {
                media_badge(ui, "[image]");
                return;
            }
            if matches!(kind, Some("input_audio" | "audio")) {
                media_badge(ui, "[audio]");
                return;
            }
            let pretty = wr_viewmodel::call_log_detail::pretty_json(part);
            ui.container(
                Style::column()
                    .w_fill()
                    .min_w(0.0)
                    .p(8.0)
                    .rounded(theme.radius_sm)
                    .border(1.0, theme.border)
                    .bg(theme.muted.alpha(0.3)),
            )
            .children(|ui| {
                ui.text(pretty)
                    .mono()
                    .text_size(11.0)
                    .text_color(theme.muted_foreground)
                    .selectable()
                    .w_fill();
            });
        }
        Value::Array(_) => {
            let pretty = wr_viewmodel::call_log_detail::pretty_json(part);
            ui.text(pretty).mono().text_size(11.0).selectable().w_fill();
        }
    }
}

pub(super) fn media_badge(ui: &mut Ui<'_>, label: &str) {
    let theme = ui.theme();
    ui.container(
        Style::row()
            .items_center()
            .gap(4.0)
            .px(8.0)
            .py(4.0)
            .rounded(theme.radius_sm)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.3)),
    )
    .children(|ui| {
        ui.text(label.to_owned())
            .mono()
            .text_size(11.0)
            .text_color(theme.muted_foreground);
    });
}
