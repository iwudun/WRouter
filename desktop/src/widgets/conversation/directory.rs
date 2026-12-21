use super::*;

pub(super) fn directory(
    ui: &mut Ui<'_>,
    visible: &[&ConversationMessage],
    tools: &[PreviewTool],
    pending: &mut Option<JumpTarget>,
    lang: Lang,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let system: Vec<&&ConversationMessage> =
        visible.iter().filter(|m| m.role == "system").collect();
    let dialogue: Vec<&&ConversationMessage> =
        visible.iter().filter(|m| m.role != "system").collect();
    ui.column().w(220.0).min_w(220.0).children(|ui| {
        ui.container(
            Style::column()
                .w_fill()
                .min_w(0.0)
                .rounded(theme.radius)
                .border(1.0, theme.border)
                .bg(theme.muted.alpha(0.25))
                .p(8.0),
        )
        .children(|ui| {
            ui.row().items_center().gap(6.0).children(|ui| {
                icons::draw(ui, "ListTree", 13.0, theme.accent);
                ui.text(t(lang, TextKey::Contents).to_owned())
                    .text_size(11.0)
                    .font_semibold();
            });
            ui.separator();
            ui.scroll().w_fill().max_h(520.0).children(|ui| {
                ui.column().w_fill().min_w(0.0).gap(4.0).children(|ui| {
                    let has_any = !system.is_empty() || !dialogue.is_empty() || !tools.is_empty();
                    if !has_any {
                        ui.text(t(lang, TextKey::NoMatchingMessages).to_owned())
                            .text_size(11.0)
                            .text_color(muted);
                    }
                    if !system.is_empty() {
                        ui.text(format!("{} ({})", t(lang, TextKey::System), system.len()))
                            .text_size(10.0)
                            .font_bold()
                            .text_color(muted);
                        for message in system {
                            directory_entry(
                                ui,
                                message.index,
                                &message.role,
                                message_preview(message),
                                pending,
                            );
                        }
                    }
                    if !dialogue.is_empty() {
                        ui.text(format!(
                            "{} ({})",
                            t(lang, TextKey::Dialogue),
                            dialogue.len()
                        ))
                        .text_size(10.0)
                        .font_bold()
                        .text_color(muted);
                        for message in dialogue {
                            directory_entry(
                                ui,
                                message.index,
                                &message.role,
                                message_preview(message),
                                pending,
                            );
                        }
                    }
                    if !tools.is_empty() {
                        ui.text(format!(
                            "{} ({})",
                            t(lang, TextKey::ToolDeclarations),
                            tools.len()
                        ))
                        .text_size(10.0)
                        .font_bold()
                        .text_color(muted);
                        for tool in tools {
                            let ((), response) = ui
                                .row()
                                .w_fill()
                                .min_w(0.0)
                                .items_center()
                                .gap(4.0)
                                .px(4.0)
                                .py(2.0)
                                .children_with_response(|ui| {
                                    ui.text("⚙".to_owned()).text_size(10.0).text_color(muted);
                                    ui.text(tool.name.clone())
                                        .mono()
                                        .text_size(11.0)
                                        .text_color(muted)
                                        .truncate()
                                        .w_fill();
                                });
                            if response.clicked() {
                                *pending = Some(JumpTarget::Tools);
                            }
                        }
                    }
                });
            });
        });
    });
}

pub(super) fn directory_entry(
    ui: &mut Ui<'_>,
    index: usize,
    role: &str,
    preview: String,
    pending: &mut Option<JumpTarget>,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let marker = role_marker(role);
    let ((), response) = ui
        .row()
        .w_fill()
        .min_w(0.0)
        .items_center()
        .gap(4.0)
        .px(4.0)
        .py(2.0)
        .children_with_response(|ui| {
            ui.text(marker.to_owned()).text_size(10.0).text_color(muted);
            ui.text(format!("#{index}"))
                .mono()
                .text_size(10.5)
                .text_color(muted);
            ui.text(preview)
                .mono()
                .text_size(10.5)
                .text_color(muted)
                .truncate()
                .w_fill();
        });
    if response.clicked() {
        *pending = Some(JumpTarget::Message(index));
    }
}
