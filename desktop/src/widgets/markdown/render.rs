use super::*;

// ---------------------------------------------------------------------------
// 渲染
// ---------------------------------------------------------------------------

pub(super) fn blocks_out(ui: &mut Ui<'_>, blocks: &[Block], clicked: &mut Option<String>) {
    for block in blocks {
        match block {
            Block::Heading(level, inlines) => {
                let size = match level {
                    1 => 20.0,
                    2 => 16.0,
                    3 => 14.0,
                    _ => 12.5,
                };
                let element = ui
                    .rich_text(|rt| render_weighted(rt, inlines, FontWeight::SEMIBOLD))
                    .text_size(size)
                    .w_fill()
                    .mt(10.0)
                    .mb(4.0)
                    .selectable();
                if let Some(url) = element.clicked_key() {
                    *clicked = Some(url);
                }
            }
            Block::Para(inlines) => {
                let element = ui
                    .rich_text(|rt| render_inline(rt, inlines))
                    .w_fill()
                    .my(2.0)
                    .selectable();
                if let Some(url) = element.clicked_key() {
                    *clicked = Some(url);
                }
            }
            Block::Code { info, text } => code_block(ui, info, text),
            Block::Raw(text) => code_block(ui, "html", text),
            Block::Quote(inner) => {
                let theme = ui.theme();
                ui.container(
                    Style::row()
                        .w_fill()
                        .min_w(0.0)
                        .items_stretch()
                        .rounded(theme.radius)
                        .bg(theme.muted.alpha(0.35))
                        .my(4.0),
                )
                .children(|ui| {
                    ui.column().w(3.0).bg(theme.border);
                    ui.column()
                        .fill()
                        .min_w(0.0)
                        .py(6.0)
                        .pl(12.0)
                        .pr(10.0)
                        .gap(4.0)
                        .children(|ui| {
                            blocks_out(ui, inner, clicked);
                        });
                });
            }
            Block::List { ordered, items } => {
                ui.column()
                    .w_fill()
                    .min_w(0.0)
                    .gap(2.0)
                    .pl(4.0)
                    .my(2.0)
                    .children(|ui| {
                        for (index, item) in items.iter().enumerate() {
                            let task = matches!(
                                item.first(),
                                Some(Block::Para(inlines))
                                    if matches!(inlines.first(), Some(Inline::Task(_)))
                            );
                            let marker = if task {
                                String::new()
                            } else if *ordered {
                                format!("{}. ", index + 1)
                            } else {
                                "• ".to_owned()
                            };
                            ui.row().w_fill().min_w(0.0).items_start().children(|ui| {
                                if !marker.is_empty() {
                                    ui.text(marker).w(20.0);
                                }
                                ui.column().w_fill().min_w(0.0).gap(2.0).children(|ui| {
                                    blocks_out(ui, item, clicked);
                                });
                            });
                        }
                    });
            }
            Block::Table { head, rows } => table_out(ui, head, rows, clicked),
            Block::Rule => ui.column().py(8.0).w_fill().children(|ui| ui.separator()),
        }
    }
}

pub(super) fn char_width(text: &str) -> f32 {
    text.chars()
        .map(|ch| {
            if ch.is_ascii() {
                MONO_ASCII_W
            } else {
                MONO_WIDE_W
            }
        })
        .sum()
}

pub(super) fn code_block(ui: &mut Ui<'_>, info: &str, text: &str) {
    let theme = ui.theme();
    let lines: Vec<&str> = text.trim_end_matches('\n').split('\n').collect();
    let max_line: f32 = lines
        .iter()
        .map(|line| char_width(line))
        .fold(0.0_f32, f32::max);
    let content_width = (max_line + 24.0).max(120.0);
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.45))
            .my(4.0),
    )
    .children(|ui| {
        if !info.is_empty() {
            ui.container(Style::row().w_fill().pl(10.0).pt(6.0))
                .children(|ui| {
                    ui.text(info.to_owned())
                        .text_size(10.0)
                        .text_color(theme.muted_foreground);
                });
        }
        ui.scroll().flex_row().w_fill().min_w(0.0).children(|ui| {
            ui.column()
                .w(content_width)
                .min_w(content_width)
                .p(10.0)
                .gap(1.0)
                .children(|ui| {
                    for line in &lines {
                        // 空行给一个空格，保证行高不塌。
                        ui.text(if line.is_empty() {
                            " ".to_owned()
                        } else {
                            (*line).to_owned()
                        })
                        .mono()
                        .text_size(11.5)
                        .w(content_width - 20.0);
                    }
                });
        });
    });
}

pub(super) fn cell_text(items: &[Inline]) -> String {
    plain(items)
}

pub(super) fn table_out(
    ui: &mut Ui<'_>,
    head: &[Vec<Inline>],
    rows: &[Vec<Vec<Inline>>],
    clicked: &mut Option<String>,
) {
    let theme = ui.theme();
    let columns = head.len().max(rows.first().map(Vec::len).unwrap_or(0));
    if columns == 0 {
        return;
    }
    let mut widths = vec![TABLE_MIN_COL; columns];
    let mut measure = |cells: &[Vec<Inline>]| {
        for (index, cell) in cells.iter().enumerate() {
            if let Some(slot) = widths.get_mut(index) {
                let width = (char_width(&cell_text(cell)) + TABLE_CELL_PAD)
                    .clamp(TABLE_MIN_COL, TABLE_MAX_COL);
                *slot = slot.max(width);
            }
        }
    };
    measure(head);
    for row in rows {
        measure(row);
    }
    let total_width: f32 = widths.iter().sum();

    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .my(4.0),
    )
    .children(|ui| {
        ui.scroll().flex_row().w_fill().min_w(0.0).children(|ui| {
            ui.column()
                .w(total_width)
                .min_w(total_width)
                .children(|ui| {
                    // 表头
                    ui.container(
                        Style::row()
                            .w(total_width)
                            .items_stretch()
                            .bg(theme.muted.alpha(0.5)),
                    )
                    .children(|ui| {
                        for (index, cell) in head.iter().enumerate() {
                            let width = widths[index];
                            ui.container(
                                Style::row()
                                    .w(width)
                                    .min_w(width)
                                    .px(8.0)
                                    .py(5.0)
                                    .items_center(),
                            )
                            .children(|ui| {
                                let element = ui
                                    .rich_text(|rt| render_weighted(rt, cell, FontWeight::SEMIBOLD))
                                    .w(width - 16.0);
                                if let Some(url) = element.clicked_key() {
                                    *clicked = Some(url);
                                }
                            });
                        }
                    });
                    for row in rows {
                        ui.container(
                            Style::row()
                                .w(total_width)
                                .h(1.0)
                                .bg(theme.border.alpha(0.5)),
                        );
                        ui.container(Style::row().w(total_width).items_start())
                            .children(|ui| {
                                for (index, cell) in row.iter().enumerate() {
                                    let Some(&width) = widths.get(index) else {
                                        break;
                                    };
                                    ui.container(
                                        Style::row()
                                            .w(width)
                                            .min_w(width)
                                            .px(8.0)
                                            .py(5.0)
                                            .items_start(),
                                    )
                                    .children(|ui| {
                                        let element = ui
                                            .rich_text(|rt| render_inline(rt, cell))
                                            .w(width - 16.0);
                                        if let Some(url) = element.clicked_key() {
                                            *clicked = Some(url);
                                        }
                                    });
                                }
                            });
                    }
                });
        });
    });
}

pub(super) fn image_label(alt: &str) -> String {
    let trimmed = alt.trim();
    if trimmed.is_empty() {
        "[image]".to_owned()
    } else {
        format!("[{trimmed}]")
    }
}

pub(super) fn render_inline(rt: &mut RichTextUi<'_, '_, String>, items: &[Inline]) {
    for item in items {
        match item {
            Inline::Text(text) => {
                rt.text(text);
            }
            Inline::Code(text) => {
                rt.code(text);
            }
            Inline::Strong(inner) => render_weighted(rt, inner, FontWeight::SEMIBOLD),
            Inline::Emphasis(inner) => render_italic(rt, inner),
            Inline::Strike(inner) => {
                for item in inner {
                    if let Inline::Text(text) = item {
                        rt.text(text).line_through();
                    } else {
                        render_inline(rt, std::slice::from_ref(item));
                    }
                }
            }
            Inline::Link { text, url } => {
                rt.link(text, url.clone());
            }
            Inline::Task(checked) => {
                rt.text(if *checked { "☑ " } else { "☐ " });
            }
            Inline::Image { alt } => {
                rt.text(image_label(alt)).muted();
            }
        }
    }
}

pub(super) fn render_weighted(
    rt: &mut RichTextUi<'_, '_, String>,
    items: &[Inline],
    weight: FontWeight,
) {
    for item in items {
        match item {
            Inline::Text(text) => {
                rt.text(text).font_weight(weight);
            }
            Inline::Code(text) => {
                rt.code(text).font_weight(weight);
            }
            Inline::Link { text, url } => {
                rt.link(text, url.clone()).font_weight(weight);
            }
            other => render_inline(rt, std::slice::from_ref(other)),
        }
    }
}

pub(super) fn render_italic(rt: &mut RichTextUi<'_, '_, String>, items: &[Inline]) {
    for item in items {
        match item {
            Inline::Text(text) => {
                rt.text(text).italic();
            }
            other => render_inline(rt, std::slice::from_ref(other)),
        }
    }
}

/// 单次解析并渲染（无缓存需求的小片段；大文档请用 [`MarkdownDoc`]）。
pub fn view(ui: &mut Ui<'_>, source: &str) -> Option<String> {
    MarkdownDoc::parse(source).view(ui)
}
