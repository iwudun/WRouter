//! Markdown 渲染（P9 方案 §13.1）：`pulldown-cmark` 解析为块级结构，再映射为
//! CPUI 控件（移植 P0 预研验证件 `poc/src/pages/markdown.rs`）。
//!
//! 口径：
//! - 标题 / 段落 / 链接 / 行内 code / 代码块 / 引用 / 列表 / 表格 / 图片 /
//!   hr 全部块级映射；
//! - 图片只显示替代文本（`[alt]`），不加载任何远程资源（旧版生产 CSP 也不放行）；
//! - 长尾不支持项（内联 HTML、脚注、公式）降级为原文文本，不丢内容；
//! - 代码块与表格横向滚动；解析只做一次（进派生缓存），渲染帧不重复解析。

use cpui::{FontWeight, RichTextUi, Style, Ui};

/// 代码块 / 表格内容最大宽度估算（横向滚动用；中文按全宽近似）。
const MONO_ASCII_W: f32 = 7.0;
const MONO_WIDE_W: f32 = 12.2;
const TABLE_CELL_PAD: f32 = 20.0;
const TABLE_MIN_COL: f32 = 96.0;
const TABLE_MAX_COL: f32 = 320.0;

#[derive(Clone, Debug)]
enum Inline {
    Text(String),
    Code(String),
    Strong(Vec<Inline>),
    Emphasis(Vec<Inline>),
    Strike(Vec<Inline>),
    Link { text: String, url: String },
    Task(bool),
    Image { alt: String },
}

#[derive(Clone, Debug)]
enum Block {
    Heading(u8, Vec<Inline>),
    Para(Vec<Inline>),
    Code {
        info: String,
        text: String,
    },
    Quote(Vec<Block>),
    List {
        ordered: bool,
        items: Vec<Vec<Block>>,
    },
    Table {
        head: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
    Rule,
    /// 不支持的长尾块（HTML 块等）降级为原文展示。
    Raw(String),
}

/// 解析后的 Markdown 文档（可缓存，渲染只读）。
#[derive(Clone, Debug, Default)]
pub struct MarkdownDoc {
    blocks: Vec<Block>,
}

impl MarkdownDoc {
    pub fn parse(source: &str) -> Self {
        Self {
            blocks: parse(source),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// 渲染文档；返回本帧被点击的链接 URL（调用方负责白名单校验）。
    pub fn view(&self, ui: &mut Ui<'_>) -> Option<String> {
        let mut clicked = None;
        blocks_out(ui, &self.blocks, &mut clicked);
        clicked
    }
}

/// 单次解析并渲染（无缓存需求的小片段；大文档请用 [`MarkdownDoc`]）。
pub fn view(ui: &mut Ui<'_>, source: &str) -> Option<String> {
    MarkdownDoc::parse(source).view(ui)
}

// ---------------------------------------------------------------------------
// 解析
// ---------------------------------------------------------------------------

enum Frame {
    Quote(Vec<Block>),
    List {
        start: Option<u64>,
        items: Vec<Vec<Block>>,
    },
    Item(Vec<Block>),
}

#[derive(Clone)]
enum Span {
    Strong,
    Emphasis,
    Strike,
    Link(String),
}

#[derive(Default)]
struct TableBuilder {
    head: Vec<Vec<Inline>>,
    rows: Vec<Vec<Vec<Inline>>>,
    row: Vec<Vec<Inline>>,
    header: bool,
}

#[derive(Default)]
struct Parser {
    stack: Vec<Frame>,
    root: Vec<Block>,
    /// 当前段落 / 标题的行内片段。
    pending: Vec<Inline>,
    leaf: Option<u8>,
    spans: Vec<(Span, usize)>,
    /// 代码块：语言与累计文本。
    code: Option<(String, String)>,
    html: Option<String>,
    /// 图片：累计 alt 文本。
    image: Option<String>,
    table: Option<TableBuilder>,
}

impl Parser {
    fn flush(&mut self) {
        let Some(level) = self.leaf.take() else {
            return;
        };
        let pending = std::mem::take(&mut self.pending);
        let block = if level == 0 {
            Block::Para(pending)
        } else {
            Block::Heading(level, pending)
        };
        self.push(block);
    }

    fn push(&mut self, block: Block) {
        match self.stack.last_mut() {
            Some(Frame::Quote(blocks) | Frame::Item(blocks)) => blocks.push(block),
            Some(Frame::List { .. }) => unreachable!("列表层不直接放块"),
            None => self.root.push(block),
        }
    }

    fn inline(&mut self, inline: Inline) {
        self.pending.push(inline);
    }
}

fn parse(source: &str) -> Vec<Block> {
    use pulldown_cmark::{CodeBlockKind, Event, Options, Parser as Md, Tag, TagEnd};

    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);
    let mut p = Parser::default();

    for event in Md::new_ext(source, options) {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => {
                    p.flush();
                    p.leaf = Some(0);
                }
                Tag::Heading { level, .. } => {
                    p.flush();
                    p.leaf = Some((level as u8).min(4));
                }
                Tag::BlockQuote(_) => {
                    p.flush();
                    p.stack.push(Frame::Quote(Vec::new()));
                }
                Tag::CodeBlock(kind) => {
                    p.flush();
                    let info = match kind {
                        CodeBlockKind::Fenced(info) => info.to_string(),
                        CodeBlockKind::Indented => String::new(),
                    };
                    p.code = Some((info, String::new()));
                }
                Tag::HtmlBlock => {
                    p.flush();
                    p.html = Some(String::new());
                }
                Tag::List(start) => {
                    p.flush();
                    p.stack.push(Frame::List {
                        start,
                        items: Vec::new(),
                    });
                }
                Tag::Item => {
                    p.flush();
                    // 紧凑列表的项里没有 Paragraph 事件，文本直接来：先垫一个隐式段落。
                    p.leaf = Some(0);
                    p.stack.push(Frame::Item(Vec::new()));
                }
                Tag::Table(_) => {
                    p.flush();
                    p.table = Some(TableBuilder::default());
                }
                Tag::TableHead => {
                    if let Some(table) = p.table.as_mut() {
                        table.header = true;
                        table.row.clear();
                    }
                }
                Tag::TableRow => {
                    if let Some(table) = p.table.as_mut() {
                        table.row.clear();
                    }
                }
                Tag::TableCell => p.pending.clear(),
                Tag::Emphasis => p.spans.push((Span::Emphasis, p.pending.len())),
                Tag::Strong => p.spans.push((Span::Strong, p.pending.len())),
                Tag::Strikethrough => p.spans.push((Span::Strike, p.pending.len())),
                Tag::Link { dest_url, .. } => p
                    .spans
                    .push((Span::Link(dest_url.to_string()), p.pending.len())),
                Tag::Image { .. } => p.image = Some(String::new()),
                Tag::FootnoteDefinition(_)
                | Tag::DefinitionList
                | Tag::DefinitionListTitle
                | Tag::DefinitionListDefinition
                | Tag::MetadataBlock(_)
                | Tag::Superscript
                | Tag::Subscript => {}
            },
            Event::End(end) => match end {
                TagEnd::Paragraph | TagEnd::Heading(_) => p.flush(),
                TagEnd::BlockQuote(_) => {
                    p.flush();
                    if let Some(Frame::Quote(blocks)) = p.stack.pop() {
                        p.push(Block::Quote(blocks));
                    }
                }
                TagEnd::CodeBlock => {
                    if let Some((info, text)) = p.code.take() {
                        p.push(Block::Code { info, text });
                    }
                }
                TagEnd::HtmlBlock => {
                    if let Some(html) = p.html.take() {
                        p.push(Block::Raw(html));
                    }
                }
                TagEnd::Item => {
                    p.flush();
                    if let Some(Frame::Item(item)) = p.stack.pop()
                        && let Some(Frame::List { items, .. }) = p.stack.last_mut()
                    {
                        items.push(item);
                    }
                }
                TagEnd::List(_) => {
                    p.flush();
                    if let Some(Frame::List { start, items }) = p.stack.pop() {
                        p.push(Block::List {
                            ordered: start.is_some(),
                            items,
                        });
                    }
                }
                TagEnd::TableCell => {
                    if let Some(table) = p.table.as_mut() {
                        let cell = std::mem::take(&mut p.pending);
                        table.row.push(cell);
                    }
                }
                TagEnd::TableHead => {
                    // pulldown-cmark 0.13 的表头单元格直接挂在 TableHead 下（无
                    // TableRow 事件）：在此收走表头行。
                    if let Some(table) = p.table.as_mut() {
                        if table.header && !table.row.is_empty() {
                            table.head = std::mem::take(&mut table.row);
                        }
                        table.header = false;
                    }
                }
                TagEnd::TableRow => {
                    if let Some(table) = p.table.as_mut() {
                        let row = std::mem::take(&mut table.row);
                        if table.header {
                            table.head = row;
                            table.header = false;
                        } else {
                            table.rows.push(row);
                        }
                    }
                }
                TagEnd::Table => {
                    if let Some(table) = p.table.take() {
                        p.push(Block::Table {
                            head: table.head,
                            rows: table.rows,
                        });
                    }
                }
                TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough | TagEnd::Link => {
                    if let Some((span, from)) = p.spans.pop() {
                        let inner = p.pending.split_off(from);
                        p.inline(match span {
                            Span::Strong => Inline::Strong(inner),
                            Span::Emphasis => Inline::Emphasis(inner),
                            Span::Strike => Inline::Strike(inner),
                            Span::Link(url) => Inline::Link {
                                text: plain(&inner),
                                url,
                            },
                        });
                    }
                }
                TagEnd::Image => {
                    if let Some(alt) = p.image.take() {
                        p.inline(Inline::Image { alt });
                    }
                }
                TagEnd::FootnoteDefinition
                | TagEnd::DefinitionList
                | TagEnd::DefinitionListTitle
                | TagEnd::DefinitionListDefinition
                | TagEnd::MetadataBlock(_)
                | TagEnd::Superscript
                | TagEnd::Subscript => {}
            },
            Event::Text(text) => {
                if let Some((_, code)) = p.code.as_mut() {
                    code.push_str(&text);
                } else if let Some(html) = p.html.as_mut() {
                    html.push_str(&text);
                } else if let Some(alt) = p.image.as_mut() {
                    alt.push_str(&text);
                } else {
                    p.inline(Inline::Text(text.to_string()));
                }
            }
            Event::Code(text) => {
                if let Some(alt) = p.image.as_mut() {
                    alt.push_str(&text);
                } else {
                    p.inline(Inline::Code(text.to_string()));
                }
            }
            Event::InlineMath(text) => p.inline(Inline::Text(format!("${text}$"))),
            Event::DisplayMath(text) => p.inline(Inline::Text(format!("$${text}$$"))),
            Event::TaskListMarker(checked) => p.inline(Inline::Task(checked)),
            Event::SoftBreak | Event::HardBreak => p.inline(Inline::Text(" ".to_owned())),
            Event::Rule => {
                p.flush();
                p.push(Block::Rule);
            }
            Event::Html(text) => {
                if let Some(html) = p.html.as_mut() {
                    html.push_str(&text);
                } else {
                    p.inline(Inline::Text(text.to_string()));
                }
            }
            Event::InlineHtml(text) => p.inline(Inline::Text(text.to_string())),
            Event::FootnoteReference(text) => p.inline(Inline::Text(format!("[^{text}]"))),
        }
    }
    p.flush();
    p.root
}

fn plain(items: &[Inline]) -> String {
    let mut out = String::new();
    walk_plain(items, &mut out);
    out
}

fn walk_plain(items: &[Inline], out: &mut String) {
    for item in items {
        match item {
            Inline::Text(text) | Inline::Code(text) => out.push_str(text),
            Inline::Strong(inner) | Inline::Emphasis(inner) | Inline::Strike(inner) => {
                walk_plain(inner, out)
            }
            Inline::Link { text, .. } => out.push_str(text),
            Inline::Task(checked) => out.push_str(if *checked { "☑" } else { "☐" }),
            Inline::Image { alt } => out.push_str(alt),
        }
    }
}

// ---------------------------------------------------------------------------
// 渲染
// ---------------------------------------------------------------------------

fn blocks_out(ui: &mut Ui<'_>, blocks: &[Block], clicked: &mut Option<String>) {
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

fn char_width(text: &str) -> f32 {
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

fn code_block(ui: &mut Ui<'_>, info: &str, text: &str) {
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

fn cell_text(items: &[Inline]) -> String {
    plain(items)
}

fn table_out(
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

fn image_label(alt: &str) -> String {
    let trimmed = alt.trim();
    if trimmed.is_empty() {
        "[image]".to_owned()
    } else {
        format!("[{trimmed}]")
    }
}

fn render_inline(rt: &mut RichTextUi<'_, '_, String>, items: &[Inline]) {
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

fn render_weighted(rt: &mut RichTextUi<'_, '_, String>, items: &[Inline], weight: FontWeight) {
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

fn render_italic(rt: &mut RichTextUi<'_, '_, String>, items: &[Inline]) {
    for item in items {
        match item {
            Inline::Text(text) => {
                rt.text(text).italic();
            }
            other => render_inline(rt, std::slice::from_ref(other)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 解析结构的轻量断言辅助：把文档块数 / 段落文本暴露给测试。
    fn plain_doc(source: &str) -> String {
        fn collect_blocks(blocks: &[Block], out: &mut Vec<String>) {
            for block in blocks {
                match block {
                    Block::Heading(level, inlines) => {
                        out.push(format!("h{level}:{}", plain(inlines)))
                    }
                    Block::Para(inlines) => out.push(plain(inlines)),
                    Block::Code { info, text } => out.push(format!("code[{info}]:{text}")),
                    Block::Quote(inner) => collect_blocks(inner, out),
                    Block::List { ordered, items } => {
                        for item in items {
                            collect_blocks(item, out);
                        }
                        out.push(format!("list:{}:{}", ordered, items.len()));
                    }
                    Block::Table { head, rows } => {
                        out.push(format!(
                            "table:{}:{}:{}",
                            head.len(),
                            rows.len(),
                            head.first()
                                .map(|cells| cell_text(cells))
                                .unwrap_or_default()
                        ));
                    }
                    Block::Rule => out.push("rule".to_owned()),
                    Block::Raw(text) => out.push(format!("raw:{text}")),
                }
            }
        }
        let doc = MarkdownDoc::parse(source);
        let mut out = Vec::new();
        collect_blocks(&doc.blocks, &mut out);
        out.join("|")
    }

    #[test]
    fn parses_gfm_blocks_including_tight_lists_and_tables() {
        let source = r#"# 一级标题

## 二级标题 **粗体**

段落含 `code`、[链接](https://example.com) 与 ~~删除线~~。

- 第一项
- [x] 已完成
- [ ] 待办

1. 有序一
2. 有序二

> 引用块

| 供应商 | 协议 |
| --- | --- |
| OpenAI | `openai-chat` |

![示意图](https://example.com/a.png)

---

<div>html</div>
"#;
        let text = plain_doc(source);
        assert!(text.contains("h1:一级标题"), "{text}");
        assert!(text.contains("h2:二级标题 粗体"), "{text}");
        assert!(text.contains("段落含 code、链接 与 删除线。"), "{text}");
        assert!(text.contains("第一项"), "紧凑列表不丢行: {text}");
        assert!(text.contains("已完成"), "{text}");
        assert!(text.contains("☑"), "{text}");
        assert!(text.contains("☐"), "{text}");
        assert!(text.contains("list:true:2"), "{text}");
        assert!(text.contains("list:false:3"), "{text}");
        assert!(text.contains("引用块"), "{text}");
        assert!(text.contains("table:2:1:供应商"), "{text}");
        assert!(text.contains("rule"), "{text}");
        assert!(
            text.contains("raw:<div>html</div>"),
            "HTML 块降级为原文: {text}"
        );
        // 图片不产生远程资源，只保留替代文本；行内 code 原文保留。
        let doc = MarkdownDoc::parse("看图 ![示意图](https://example.com/a.png) 与 $E=mc^2$");
        let Block::Para(inlines) = &doc.blocks[0] else {
            panic!("段落");
        };
        let rendered = plain(inlines);
        assert!(rendered.contains("示意图"), "{rendered}");
        assert!(rendered.contains("E=mc^2"), "公式降级原文: {rendered}");
        assert!(
            !rendered.contains("example.com/a.png"),
            "图片 URL 不进文本: {rendered}"
        );
    }

    #[test]
    fn image_label_only_shows_alt_text() {
        assert_eq!(image_label("示意图"), "[示意图]");
        assert_eq!(image_label("  "), "[image]");
    }

    #[test]
    fn empty_document_has_no_blocks() {
        let doc = MarkdownDoc::parse("");
        assert!(doc.is_empty());
    }
}
