use super::*;

pub(super) fn role_counts(messages: &[ConversationMessage]) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for message in messages {
        *counts.entry(message.role.clone()).or_insert(0) += 1;
    }
    counts
}

#[allow(clippy::too_many_arguments)]
pub(super) fn stats(
    ui: &mut Ui<'_>,
    messages: &[ConversationMessage],
    tools: &[PreviewTool],
    params: &PreviewParams,
    lang: Lang,
    number_locale: NumberUnitLocale,
    compact: bool,
    pending: &mut Option<JumpTarget>,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let total_chars: usize = messages
        .iter()
        .map(|message| utf16_len(&message.content))
        .sum();
    let total_tool_calls: usize = messages
        .iter()
        .map(|message| message.tool_calls.as_deref().map_or(0, |calls| calls.len()))
        .sum();
    let counts = role_counts(messages);
    let max_tokens = params
        .max_tokens
        .filter(|value| value.is_finite())
        .map(|value| format_compact_number(value, number_locale))
        .unwrap_or_else(|| "—".to_owned());
    let stream = params
        .stream
        .map(|value| value.to_string())
        .unwrap_or_else(|| "—".to_owned());
    let tool_choice = match params.tool_choice.as_ref() {
        None => "—".to_owned(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => serde_json::to_string(other).unwrap_or_default(),
    };
    let approx_tokens = format_compact_number((total_chars as f64 / 3.5).round(), number_locale);
    let compact_number = |value: usize| format_compact_number(value as f64, number_locale);

    let cols = if compact { 2 } else { 5 };
    let cells: Vec<(String, String)> = vec![
        (
            t(lang, TextKey::Messages).to_owned(),
            compact_number(messages.len()),
        ),
        (
            t(lang, TextKey::ToolDeclarations).to_owned(),
            compact_number(tools.len()),
        ),
        (
            t(lang, TextKey::ToolCall).to_owned(),
            compact_number(total_tool_calls),
        ),
        ("max_tokens".to_owned(), max_tokens),
        ("stream".to_owned(), stream),
        ("tool_choice".to_owned(), tool_choice),
        (
            t(lang, TextKey::Characters).to_owned(),
            compact_number(total_chars),
        ),
        ("≈Tokens".to_owned(), approx_tokens),
    ];
    ui.grid_cols(cols as u32).w_fill().gap(8.0).children(|ui| {
        for (index, (label, value)) in cells.iter().enumerate() {
            if index == 1 {
                // 旧版第 2 格「工具声明」可点击跳转到下方声明区。
                let ((), response) =
                    ui.container(stat_style(&theme))
                        .children_with_response(|ui| {
                            stat_content(ui, label, value, muted);
                        });
                if response.clicked() {
                    *pending = Some(JumpTarget::Tools);
                }
            } else {
                stat_cell(ui, label, value, muted);
            }
        }
        // 角色分布。
        let roles_value = counts
            .iter()
            .map(|(role, count)| format!("{role} {count}"))
            .collect::<Vec<_>>()
            .join("  ");
        let roles_text = if roles_value.is_empty() {
            "—".to_owned()
        } else {
            roles_value
        };
        stat_cell(ui, t(lang, TextKey::Roles), &roles_text, muted);
    });
}

pub(super) fn stat_style(theme: &cpui::Theme) -> Style {
    Style::column()
        .w_fill()
        .min_w(0.0)
        .gap(2.0)
        .px(10.0)
        .py(6.0)
        .rounded(theme.radius)
        .border(1.0, theme.border)
        .bg(theme.muted.alpha(0.25))
}

pub(super) fn stat_content(ui: &mut Ui<'_>, label: &str, value: &str, muted: cpui::Color) {
    ui.text(label.to_owned())
        .text_size(10.0)
        .font_medium()
        .text_color(muted);
    ui.text(value.to_owned())
        .mono()
        .text_size(11.5)
        .font_semibold()
        .truncate()
        .w_fill()
        .tooltip(value.to_owned());
}

pub(super) fn stat_cell(ui: &mut Ui<'_>, label: &str, value: &str, muted: cpui::Color) {
    let theme = ui.theme();
    ui.container(stat_style(&theme))
        .children(|ui| stat_content(ui, label, value, muted));
}
