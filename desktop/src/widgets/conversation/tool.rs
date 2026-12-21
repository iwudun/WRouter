use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn tool_call_card(
    ui: &mut Ui<'_>,
    state: &mut ConversationUiState,
    call: &ParsedToolCall,
    args_key: &str,
    result_index: Option<usize>,
    show_args: bool,
    args_open: bool,
    lang: Lang,
    pending: &mut Option<JumpTarget>,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .gap(6.0)
            .p(8.0)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.3)),
    )
    .children(|ui| {
        ui.container(
            Style::row()
                .w_fill()
                .min_w(0.0)
                .flex_wrap()
                .items_center()
                .gap(6.0),
        )
        .children(|ui| {
            ui.text(call.name.clone())
                .mono()
                .text_size(12.0)
                .font_semibold()
                .text_color(theme.accent);
            if let Some(id) = call.id.as_deref().filter(|id| !id.is_empty()) {
                ui.text(id.to_owned())
                    .mono()
                    .text_size(10.5)
                    .text_color(muted);
            }
            ui.spacer();
            if let Some(index) = result_index {
                let label = format!("{} #{index} ↓", t(lang, TextKey::JumpToToolResult));
                if ui.button(label).link().small().clicked() {
                    *pending = Some(JumpTarget::Message(index));
                }
            }
        });
        if show_args && !call.arguments.is_empty() {
            let label = if args_open {
                format!("{} ▲", t(lang, TextKey::HideArgs))
            } else {
                format!("{} ▼", t(lang, TextKey::ViewArgsJSON))
            };
            if ui.button(label).ghost().small().clicked() {
                state.toggle_expanded(args_key);
            }
            if args_open {
                ui.container(
                    Style::column()
                        .w_fill()
                        .min_w(0.0)
                        .p(8.0)
                        .rounded(theme.radius_sm)
                        .border(1.0, theme.border)
                        .bg(theme.muted.alpha(0.4)),
                )
                .children(|ui| {
                    ui.scroll().w_fill().max_h(200.0).children(|ui| {
                        ui.text(call.arguments.clone())
                            .mono()
                            .text_size(11.0)
                            .text_color(muted)
                            .selectable()
                            .w_fill();
                    });
                });
            }
        }
    });
}

pub(super) fn tool_result_card(
    ui: &mut Ui<'_>,
    state: &mut ConversationUiState,
    key: &str,
    content: &str,
    call_index: Option<usize>,
    lang: Lang,
    pending: &mut Option<JumpTarget>,
) {
    let theme = ui.theme();
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .gap(4.0)
            .p(8.0)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.3)),
    )
    .children(|ui| {
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(6.0)
            .children(|ui| {
                ui.text(t(lang, TextKey::ToolResult).to_uppercase())
                    .text_size(10.5)
                    .font_semibold()
                    .text_color(theme.warning);
                if let Some(index) = call_index {
                    let tip = t(lang, TextKey::JumpToToolCall).to_owned();
                    if ui
                        .button(format!("#{index} ↑"))
                        .link()
                        .small()
                        .tooltip(tip)
                        .clicked()
                    {
                        *pending = Some(JumpTarget::Message(index));
                    }
                }
            });
        collapse_block(ui, state, key, content, false, lang);
    });
}

impl ConversationUiState {
    pub(super) fn tool_declaration(&mut self, ui: &mut Ui<'_>, index: usize, tool: &PreviewTool) {
        let theme = ui.theme();
        let muted = theme.muted_foreground;
        let key = format!("tooldecl:{index}");
        let open = self.expanded.contains(&key);
        let params = tool.parameters.as_object();
        let required = params
            .and_then(|params| params.get("required"))
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        let prop_count = params
            .and_then(|params| params.get("properties"))
            .and_then(Value::as_object)
            .map(|props| props.len())
            .unwrap_or(0);
        let summary = tool
            .description
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let summary = if summary.chars().count() > 140 {
            let head: String = summary.chars().take(140).collect();
            format!("{head}…")
        } else {
            summary
        };
        ui.container(
            Style::column()
                .w_fill()
                .min_w(0.0)
                .rounded(theme.radius)
                .border(1.0, theme.border)
                .bg(theme.muted.alpha(0.22)),
        )
        .children(|ui| {
            let ((), response) = ui
                .container(
                    Style::row()
                        .w_fill()
                        .min_w(0.0)
                        .items_center()
                        .gap(8.0)
                        .px(12.0)
                        .py(8.0),
                )
                .children_with_response(|ui| {
                    icons::draw(ui, "Wrench", 14.0, theme.accent);
                    ui.text(tool.name.clone())
                        .mono()
                        .text_size(13.0)
                        .font_semibold()
                        .text_color(theme.accent);
                    if !summary.is_empty() {
                        ui.text(summary.clone())
                            .text_size(11.0)
                            .text_color(muted)
                            .truncate()
                            .w_fill();
                    }
                    let meta = if required.is_empty() {
                        format!("{prop_count} props")
                    } else {
                        format!("{prop_count} props · required: {required}")
                    };
                    ui.text(meta).mono().text_size(10.5).text_color(muted);
                    icons::draw(
                        ui,
                        if open { "ChevronDown" } else { "ChevronRight" },
                        13.0,
                        muted,
                    );
                });
            if response.clicked() {
                self.toggle_expanded(&key);
            }
            if open {
                ui.container(
                    Style::column()
                        .w_fill()
                        .min_w(0.0)
                        .gap(6.0)
                        .px(12.0)
                        .pb(10.0),
                )
                .children(|ui| {
                    if !tool.description.is_empty() {
                        ui.text(tool.description.clone())
                            .text_size(11.0)
                            .text_color(muted)
                            .w_fill();
                    }
                    ui.text(format!(
                        "Parameters (JSON Schema) · required: {}",
                        if required.is_empty() {
                            "—".to_owned()
                        } else {
                            required.clone()
                        }
                    ))
                    .mono()
                    .text_size(10.5)
                    .text_color(muted);
                    let pretty = wr_viewmodel::call_log_detail::pretty_json(&tool.parameters);
                    ui.container(
                        Style::column()
                            .w_fill()
                            .min_w(0.0)
                            .p(8.0)
                            .rounded(theme.radius_sm)
                            .border(1.0, theme.border)
                            .bg(theme.muted.alpha(0.45)),
                    )
                    .children(|ui| {
                        ui.scroll().w_fill().max_h(220.0).children(|ui| {
                            ui.text(pretty)
                                .mono()
                                .text_size(11.0)
                                .text_color(muted)
                                .selectable()
                                .w_fill();
                        });
                    });
                });
            }
        });
    }
}
