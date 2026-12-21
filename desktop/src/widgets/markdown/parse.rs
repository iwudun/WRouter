use super::*;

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

pub(super) fn parse(source: &str) -> Vec<Block> {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);
    let mut p = Parser::default();

    for event in Md::new_ext(source, options) {
        match event {
            Event::Start(tag) => parse_start(tag, &mut p),
            Event::End(end) => parse_end(end, &mut p),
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

fn parse_start(tag: Tag, p: &mut Parser) {
    match tag {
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
    }
}

fn parse_end(end: TagEnd, p: &mut Parser) {
    match end {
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
    }
}

pub(super) fn plain(items: &[Inline]) -> String {
    let mut out = String::new();
    walk_plain(items, &mut out);
    out
}

pub(super) fn walk_plain(items: &[Inline], out: &mut String) {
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
