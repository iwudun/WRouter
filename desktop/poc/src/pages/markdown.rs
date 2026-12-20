//! 验证项 2：Markdown。`pulldown-cmark` 解析成块级结构，再用 `rich_text` 等控件排出来。
//!
//! 解析只做一次（进页面时），`ui` 的每一遍只做渲染——`App::ui` 一帧可能跑多遍。

use cpui::{RichTextUi, Style, Ui};

/// 阅读区最大宽度，宽窗口下不把段落拉到整屏。
const READING_WIDTH: f32 = 860.0;

#[derive(Clone, Debug)]
enum Inline {
    Text(String),
    Code(String),
    Strong(Vec<Inline>),
    Emphasis(Vec<Inline>),
    Strike(Vec<Inline>),
    Link { text: String, url: String },
    Math(String),
    Task(bool),
    Image { alt: String, url: String },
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
    Html(String),
}

pub struct Markdown {
    blocks: Vec<Block>,
    source_lines: usize,
    pub last_link: Option<String>,
}

impl Markdown {
    pub fn new(source: &str) -> Markdown {
        Markdown {
            blocks: parse(source),
            source_lines: source.lines().count(),
            last_link: None,
        }
    }

    pub fn ui(&mut self, ui: &mut Ui<'_>) {
        let blocks = &self.blocks;
        let source_lines = self.source_lines;
        let last_link = self.last_link.clone();
        let link_clicked = &mut self.last_link;
        ui.scroll().fill().children(|ui| {
            let width = ui.available_width();
            ui.column()
                .w(width.min(READING_WIDTH))
                .p(20.0)
                .gap(6.0)
                .children(|ui| {
                    blocks_out(ui, blocks, link_clicked);
                });
            ui.column().p(20.0).children(|ui| {
                ui.text(format_args!(
                    "源文档 {source_lines} 行；上次点击的链接：{}",
                    last_link.as_deref().unwrap_or("—")
                ))
                .muted();
            });
        });
    }
}

// ---------------------------------------------------------------------------
// 解析
// ---------------------------------------------------------------------------

/// 正在构建的容器。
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
    /// 图片：目标地址与累计 alt 文本。
    image: Option<(String, String)>,
    table: Option<TableBuilder>,
}

impl Parser {
    /// 当前段落 / 标题收成一个块。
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
                    p.leaf = Some(level as u8);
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
                Tag::Image { dest_url, .. } => {
                    p.image = Some((dest_url.to_string(), String::new()))
                }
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
                        p.push(Block::Html(html));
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
                    if let Some((url, alt)) = p.image.take() {
                        p.inline(Inline::Image { alt, url });
                    }
                }
                TagEnd::TableHead
                | TagEnd::FootnoteDefinition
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
                } else if let Some((_, alt)) = p.image.as_mut() {
                    alt.push_str(&text);
                } else {
                    p.inline(Inline::Text(text.to_string()));
                }
            }
            Event::Code(text) => {
                if let Some((_, alt)) = p.image.as_mut() {
                    alt.push_str(&text);
                } else {
                    p.inline(Inline::Code(text.to_string()));
                }
            }
            Event::InlineMath(text) | Event::DisplayMath(text) => {
                p.inline(Inline::Math(text.to_string()))
            }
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
            Inline::Text(s) | Inline::Code(s) | Inline::Math(s) => out.push_str(s),
            Inline::Strong(v) | Inline::Emphasis(v) | Inline::Strike(v) => walk_plain(v, out),
            Inline::Link { text, .. } => out.push_str(text),
            Inline::Task(_) | Inline::Image { .. } => {}
        }
    }
}

// ---------------------------------------------------------------------------
// 渲染
// ---------------------------------------------------------------------------

fn blocks_out(ui: &mut Ui<'_>, blocks: &[Block], link_clicked: &mut Option<String>) {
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
                    .rich_text(|rt| render_weighted(rt, inlines, cpui::FontWeight::SEMIBOLD))
                    .text_size(size)
                    .w_fill()
                    .mt(10.0)
                    .mb(4.0);
                if let Some(url) = element.clicked_key() {
                    *link_clicked = Some(url);
                }
            }
            Block::Para(inlines) => {
                let element = ui
                    .rich_text(|rt| render_inline(rt, inlines))
                    .w_fill()
                    .my(2.0);
                if let Some(url) = element.clicked_key() {
                    *link_clicked = Some(url);
                }
            }
            Block::Code { info, text } => code_block(ui, info, text),
            Block::Quote(inner) => {
                let theme = ui.theme();
                ui.container(
                    Style::row()
                        .w_fill()
                        .items_stretch()
                        .rounded(6.0)
                        .bg(theme.muted)
                        .my(4.0),
                )
                .children(|ui| {
                    ui.column().w(3.0).bg(theme.border_strong);
                    ui.column()
                        .fill()
                        .py(8.0)
                        .pl(12.0)
                        .pr(10.0)
                        .gap(4.0)
                        .children(|ui| {
                            blocks_out(ui, inner, link_clicked);
                        });
                });
            }
            Block::List { ordered, items } => {
                ui.column().w_fill().gap(2.0).pl(4.0).my(2.0).children(|ui| {
                    for (index, item) in items.iter().enumerate() {
                        let task = matches!(item.first(), Some(Block::Para(v)) if matches!(v.first(), Some(Inline::Task(_))));
                        let marker = if task {
                            String::new()
                        } else if *ordered {
                            format!("{}. ", index + 1)
                        } else {
                            "• ".to_owned()
                        };
                        ui.row().w_fill().items_start().children(|ui| {
                            if !marker.is_empty() {
                                ui.text(marker).w(20.0);
                            }
                            ui.column().w_fill().gap(2.0).children(|ui| {
                                blocks_out(ui, item, link_clicked);
                            });
                        });
                    }
                });
            }
            Block::Table { head, rows } => table_out(ui, head, rows, link_clicked),
            Block::Rule => ui.column().py(8.0).children(|ui| ui.separator()),
            Block::Html(text) => code_block(ui, "html", text),
        }
    }
}

fn code_block(ui: &mut Ui<'_>, info: &str, text: &str) {
    let theme = ui.theme();
    let lines: Vec<&str> = text.trim_end_matches('\n').split('\n').collect();
    ui.column()
        .w_fill()
        .p(10.0)
        .gap(1.0)
        .rounded(6.0)
        .bg(theme.muted)
        .my(4.0)
        .children(|ui| {
            if !info.is_empty() {
                ui.text(info).muted().text_size(10.0).mb(4.0);
            }
            for line in lines {
                // 空行给一个空格，保证行高不塌。
                ui.text(if line.is_empty() { " " } else { line })
                    .mono()
                    .text_size(11.5)
                    .w_fill();
            }
        });
}

fn table_out(
    ui: &mut Ui<'_>,
    head: &[Vec<Inline>],
    rows: &[Vec<Vec<Inline>>],
    link_clicked: &mut Option<String>,
) {
    let theme = ui.theme();
    let columns = head.len().max(rows.first().map(Vec::len).unwrap_or(0));
    if columns == 0 {
        return;
    }
    ui.container(
        Style::column()
            .w_fill()
            .border(1.0, theme.border)
            .rounded(6.0)
            .overflow_hidden()
            .my(4.0),
    )
    .children(|ui| {
        let mut row = |ui: &mut Ui<'_>, cells: &[Vec<Inline>], header: bool| {
            ui.grid_cols(columns as u32)
                .w_fill()
                .items_stretch()
                .when(header, |style| style.bg(theme.muted))
                .children(|ui| {
                    for cell in cells {
                        ui.column().p(8.0).border(1.0, theme.border).children(|ui| {
                            let element = ui.rich_text(|rt| render_inline(rt, cell)).w_fill();
                            if let Some(url) = element.clicked_key() {
                                *link_clicked = Some(url);
                            }
                        });
                    }
                });
        };
        row(ui, head, true);
        for cells in rows {
            row(ui, cells, false);
        }
    });
}

fn render_inline<'a>(rt: &mut RichTextUi<'_, 'a, String>, items: &[Inline]) {
    for item in items {
        match item {
            Inline::Text(s) => {
                rt.text(s);
            }
            Inline::Code(s) => {
                rt.code(s);
            }
            Inline::Math(s) => {
                rt.text(format_args!("⟨{s}⟩")).italic().muted();
            }
            Inline::Strong(inner) => render_weighted(rt, inner, cpui::FontWeight::SEMIBOLD),
            Inline::Emphasis(inner) => render_italic(rt, inner),
            Inline::Strike(inner) => {
                for item in inner {
                    if let Inline::Text(s) = item {
                        rt.text(s).line_through();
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
            Inline::Image { alt, url } => {
                rt.tag(format_args!("图片：{alt}"), url.clone());
            }
        }
    }
}

fn render_weighted<'a>(
    rt: &mut RichTextUi<'_, 'a, String>,
    items: &[Inline],
    weight: cpui::FontWeight,
) {
    for item in items {
        match item {
            Inline::Text(s) => {
                rt.text(s).font_weight(weight);
            }
            Inline::Code(s) => {
                rt.code(s).font_weight(weight);
            }
            Inline::Link { text, url } => {
                rt.link(text, url.clone()).font_weight(weight);
            }
            other => render_inline(rt, std::slice::from_ref(other)),
        }
    }
}

fn render_italic<'a>(rt: &mut RichTextUi<'_, 'a, String>, items: &[Inline]) {
    for item in items {
        match item {
            Inline::Text(s) => {
                rt.text(s).italic();
            }
            other => render_inline(rt, std::slice::from_ref(other)),
        }
    }
}

/// GFM 样例：覆盖 h1–h4、段落、链接、行内 code、代码块、引用、列表（含任务列表与嵌套）、
/// 表格、图片、分隔线，以及中文与不同颜色的链接、行内 code 相邻的排布。
pub const SAMPLE: &str = r#"
# 一级标题 Heading

## 二级标题：中文与拉丁混排

WRouter 是一个 **模型聚合网关**：把多家供应商的 `OpenAI`、`Anthropic`、`Gemini` 接口统一成
同一种调用方式。详情见[接口文档](https://example.com/docs)与[常见问题](https://example.com/faq)。

### 相邻异色片段（0.4.1 修复的 #551）

参见[配置说明](https://example.com/config)与`WROUTER_DATA_DIR`、**环境变量**；这是链接文字后面紧跟行内代码与加粗，全部是中文：[路由密钥](https://example.com/keys)`sk-xxxx`**额度**、[模型分组](https://example.com/groups)`modelGroups`**粘性**。

英文版本：see the [configuration guide](https://example.com/config) and `WROUTER_DATA_DIR` plus **environment variables**.

#### 四级标题：列表

- 第一项，含 `inline code` 与 *斜体*
- [ ] 待办：核对~~旧价格~~新价格
- [x] 已完成：迁移到 CPUI
  - 嵌套的第二层
    - 第三层，中文标点，。！？；：「」『』（）

1. 有序列表第一项
2. 第二项，带 [链接](https://example.com)
3. 第三项

> 引用块：**粗体**、`代码`、[链接](https://example.com)。
> 第二行。

| 供应商 | 协议 | 端点 | 备注 |
| --- | --- | --- | --- |
| OpenAI | `openai-chat` | `https://api.openai.com/v1` | 官方 |
| 智谱 | `openai-chat` | `https://open.bigmodel.cn/api/paas/v4` | 国内直连 |
| Anthropic | `anthropic` | `https://api.anthropic.com` | 需要 `x-api-key` |

![示意图](https://example.com/diagram.png)

---

行内公式 $E = mc^2$ 与显示公式：

$$
\int_{0}^{1} x^2 \, dx = \frac{1}{3}
$$

```rust
fn main() {
    // 中文注释
    let 名称 = "WRouter";
    println!("你好，{名称}");
}
```

    缩进式代码块
    第二行

<div>内联 HTML 片段</div>

普通段落结束。数字 1234567890，符号 → ← ✓ ✗ • ● ◆ ￥ € £ ±×÷ ≈≤≥。
"#;
