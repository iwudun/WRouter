use super::*;

pub(super) fn message_preview(message: &ConversationMessage) -> String {
    let base = if !message.content.is_empty() {
        message.content.clone()
    } else if let Some(calls) = message
        .tool_calls
        .as_deref()
        .filter(|calls| !calls.is_empty())
    {
        calls
            .iter()
            .map(|call| call.name.clone())
            .collect::<Vec<_>>()
            .join(", ")
    } else if message.reasoning.is_some() {
        "…".to_owned()
    } else {
        String::new()
    };
    let compact: String = base
        .chars()
        .map(|ch| if ch == '\n' { ' ' } else { ch })
        .collect();
    compact.chars().take(44).collect()
}

pub(super) fn role_marker(role: &str) -> &'static str {
    match role {
        "assistant" => "A",
        "system" => "S",
        "tool" => "T",
        "user" => "U",
        _ => "◇",
    }
}

pub(super) fn role_badge(ui: &mut Ui<'_>, role: &str) {
    let badge = ui.badge(role.to_owned());
    match role {
        "assistant" => {
            badge.success();
        }
        "tool" => {
            badge.warning();
        }
        "user" => {
            badge.primary();
        }
        _ => {}
    }
}

pub(super) fn role_border(theme: &cpui::Theme, role: &str) -> cpui::Color {
    match role {
        "assistant" => theme.success.alpha(0.45),
        "tool" => theme.warning.alpha(0.45),
        "user" => theme.accent.alpha(0.45),
        _ => theme.border,
    }
}

pub(super) fn meta_pill(ui: &mut Ui<'_>, text: String, muted: cpui::Color) {
    ui.text(text).mono().text_size(10.0).text_color(muted);
}

pub(super) fn empty_box(ui: &mut Ui<'_>, text: &str, height: f32) {
    let theme = ui.theme();
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .h(height)
            .items_center()
            .justify_center()
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.2)),
    )
    .children(|ui| {
        ui.text(text.to_owned())
            .text_size(12.0)
            .text_color(theme.muted_foreground);
    });
}

pub(super) fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

pub(super) fn utf16_prefix(text: &str, max_units: usize) -> &str {
    if utf16_len(text) <= max_units {
        return text;
    }
    let mut units = 0usize;
    for (index, ch) in text.char_indices() {
        let width = ch.len_utf16();
        if units + width > max_units {
            return &text[..index];
        }
        units += width;
    }
    text
}

impl ConversationUiState {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn message_card(
        &mut self,
        ui: &mut Ui<'_>,
        message: &ConversationMessage,
        tool_call_by_id: &HashMap<String, usize>,
        tool_result_by_id: &HashMap<String, usize>,
        lang: Lang,
        number_locale: NumberUnitLocale,
        clipboard: &mut ClipboardFn,
        pending: &mut Option<JumpTarget>,
    ) {
        let theme = ui.theme();
        let muted = theme.muted_foreground;
        let role = if message.role.is_empty() {
            "tool"
        } else {
            message.role.as_str()
        };
        let expand_all = self.settings.expand_all;
        ui.container(
            Style::column()
                .w_fill()
                .min_w(0.0)
                .rounded(theme.radius)
                .border(1.0, role_border(&theme, role))
                .bg(theme.muted.alpha(0.22)),
        )
        .children(|ui| {
            // 卡片头。
            ui.container(
                Style::row()
                    .w_fill()
                    .min_w(0.0)
                    .flex_wrap()
                    .items_center()
                    .gap(6.0)
                    .px(10.0)
                    .py(6.0),
            )
            .children(|ui| {
                role_badge(ui, role);
                ui.text(format!("#{}", message.index))
                    .mono()
                    .text_size(11.0)
                    .text_color(muted);
                if let Some(item_id) = message.item_id.as_deref().filter(|id| !id.is_empty()) {
                    ui.text(item_id.to_owned())
                        .mono()
                        .text_size(11.0)
                        .text_color(muted)
                        .truncate()
                        .w(180.0)
                        .tooltip(item_id.to_owned());
                }
                ui.spacer();
                let content_len = utf16_len(&message.content);
                if content_len > 0 {
                    meta_pill(ui, format!("{content_len} chars"), muted);
                }
                if let Some(reasoning) = message.reasoning.as_deref().filter(|r| !r.is_empty()) {
                    meta_pill(ui, format!("reasoning {}", utf16_len(reasoning)), muted);
                }
                if let Some(calls) = message
                    .tool_calls
                    .as_deref()
                    .filter(|calls| !calls.is_empty())
                {
                    meta_pill(ui, format!("{} tool call(s)", calls.len()), muted);
                }
                let raw_label = t(lang, TextKey::ViewRawJSON).to_owned();
                if ui
                    .button("")
                    .icon(icons::icon_source("FileText", muted))
                    .icon_only()
                    .ghost()
                    .small()
                    .tooltip(raw_label.clone())
                    .aria_label(raw_label)
                    .clicked()
                {
                    if self.raw_open == Some(message.index) {
                        self.raw_open = None;
                    } else {
                        self.raw_open = Some(message.index);
                    }
                }
            });
            // raw JSON 展开区（单开）。
            if self.raw_open == Some(message.index) {
                let raw_text = wr_viewmodel::call_log_detail::pretty_json(&message.raw);
                ui.container(
                    Style::column()
                        .w_fill()
                        .min_w(0.0)
                        .gap(4.0)
                        .px(10.0)
                        .py(8.0)
                        .bg(theme.muted.alpha(0.45)),
                )
                .children(|ui| {
                    ui.row()
                        .w_fill()
                        .min_w(0.0)
                        .items_center()
                        .gap(8.0)
                        .children(|ui| {
                            ui.text(format!("Raw JSON — message #{}", message.index))
                                .mono()
                                .text_size(11.0)
                                .text_color(muted);
                            ui.spacer();
                            if ui.button(t(lang, TextKey::Copy)).link().small().clicked() {
                                let key = format!("raw:{}", message.index);
                                feedback::copy_value(
                                    ui,
                                    &mut self.copied,
                                    clipboard,
                                    lang,
                                    &key,
                                    &raw_text,
                                );
                            }
                        });
                    ui.scroll().w_fill().max_h(288.0).children(|ui| {
                        ui.text(raw_text)
                            .mono()
                            .text_size(11.0)
                            .selectable()
                            .w_fill();
                    });
                });
            }
            // 卡片正文。
            ui.container(Style::column().w_fill().min_w(0.0).gap(8.0).p(10.0))
                .children(|ui| {
                    self.message_body(
                        ui,
                        message,
                        role,
                        tool_call_by_id,
                        tool_result_by_id,
                        lang,
                        number_locale,
                        expand_all,
                        pending,
                    );
                });
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn message_body(
        &mut self,
        ui: &mut Ui<'_>,
        message: &ConversationMessage,
        role: &str,
        tool_call_by_id: &HashMap<String, usize>,
        tool_result_by_id: &HashMap<String, usize>,
        lang: Lang,
        number_locale: NumberUnitLocale,
        expand_all: bool,
        pending: &mut Option<JumpTarget>,
    ) {
        let theme = ui.theme();
        let muted = theme.muted_foreground;
        let mut has_body = false;
        // reasoning 折叠块（默认展开，可收起）。
        if let Some(reasoning) = message.reasoning.as_deref().filter(|r| !r.is_empty())
            && self.settings.show_reasoning
        {
            has_body = true;
            let key = format!("reasoning:{}", message.index);
            let collapsed = self.collapsed.contains(&key);
            ui.container(
                Style::column()
                    .w_fill()
                    .min_w(0.0)
                    .gap(4.0)
                    .p(8.0)
                    .rounded(theme.radius)
                    .border(1.0, theme.warning.alpha(0.4))
                    .border_dashed()
                    .bg(theme.warning.alpha(0.06)),
            )
            .children(|ui| {
                let marker = if collapsed { "▸" } else { "▾" };
                if ui
                    .button(format!("{marker} ◆ REASONING"))
                    .ghost()
                    .small()
                    .tooltip(t(lang, TextKey::ReasoningThinking).to_owned())
                    .clicked()
                {
                    self.toggle_collapsed(&key);
                }
                if !collapsed {
                    let collapse_key = format!("collapse:{key}");
                    collapse_block(ui, self, &collapse_key, reasoning, expand_all, lang);
                }
            });
        }
        // 正文内容。
        if role != "tool" {
            if let Some(parts) = message.content_parts.as_deref().filter(|p| !p.is_empty()) {
                has_body = true;
                for (index, part) in parts.iter().enumerate() {
                    let key = format!("collapse:{}:part:{index}", message.index);
                    content_part(ui, self, &key, part, expand_all, lang, number_locale);
                }
            } else if !message.content.is_empty() {
                has_body = true;
                let key = format!("collapse:{}:main", message.index);
                collapse_block(ui, self, &key, &message.content, expand_all, lang);
            }
        }
        // 工具调用卡。
        if let Some(calls) = message
            .tool_calls
            .as_deref()
            .filter(|calls| !calls.is_empty())
        {
            has_body = true;
            let show_args = self.settings.show_tool_args;
            for (call_index, call) in calls.iter().enumerate() {
                let result_index = call
                    .id
                    .as_deref()
                    .and_then(|id| tool_result_by_id.get(id).copied());
                let key = format!("toolargs:{}:{call_index}", message.index);
                let args_open = self.expanded.contains(&key);
                tool_call_card(
                    ui,
                    self,
                    call,
                    &key,
                    result_index,
                    show_args,
                    args_open,
                    lang,
                    pending,
                );
            }
        }
        // 工具结果卡。
        if role == "tool" && self.settings.show_tool_result {
            let call_source = message
                .tool_call_id
                .as_deref()
                .and_then(|id| tool_call_by_id.get(id).copied());
            let results: Vec<(Option<String>, String, bool)> = match message
                .tool_results
                .as_deref()
                .filter(|results| !results.is_empty())
            {
                Some(results) => results
                    .iter()
                    .map(|result| {
                        (
                            result.call_id.clone(),
                            result.content.clone(),
                            result.is_error,
                        )
                    })
                    .collect(),
                None => vec![(message.tool_call_id.clone(), message.content.clone(), false)],
            };
            for (index, (call_id, content, _is_error)) in results.iter().enumerate() {
                has_body = true;
                let call_index = call_id
                    .as_deref()
                    .and_then(|id| tool_call_by_id.get(id).copied())
                    .or(call_source);
                let key = format!("collapse:toolresult:{}:{index}", message.index);
                tool_result_card(ui, self, &key, content, call_index, lang, pending);
            }
        }
        if !has_body {
            ui.text(format!("({})", t(lang, TextKey::Empty)))
                .italic()
                .text_size(12.0)
                .text_color(muted);
        }
    }
}
