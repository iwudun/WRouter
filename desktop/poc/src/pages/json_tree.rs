//! 验证项 3：JSON 树与过滤。后台线程解析 + 扁平化，`ui.list` 虚拟化出可见行。
//!
//! 四个常量取现版 `log-body-core.ts` / `json-tree-pane.tsx` 的原值。

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cpui::{Color, IconName, Theme, Ui};

/// 每个容器一次展示的子节点数（`logBodyChildEntryLimit`）。
const CHILD_BATCH: usize = 80;
/// 长字符串的截断长度（`logBodyLongStringLimit` / `STRING_DISPLAY_LIMIT`）。
const STRING_DISPLAY: usize = 240;
/// 子节点不超过这个数的容器默认展开（`logBodyAutoExpandEntryLimit`）。
const AUTO_EXPAND_ENTRIES: usize = 400;
/// 「全部展开」最多展开的容器数（`logBodyExpandAllContainerCap`）。
const EXPAND_ALL_CONTAINER_CAP: usize = 2000;
/// 过滤结果行数上限（`logBodyFilterLineCap`）。
const FILTER_ROW_CAP: usize = 2000;
/// 过滤去抖。
const FILTER_DEBOUNCE: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    K512,
    M4,
}

const SIZES: [(Size, &str); 2] = [
    (Size::K512, "512KB（后端默认上限）"),
    (Size::M4, "4MB（调大上限）"),
];

#[derive(Debug)]
pub enum Value {
    Null,
    Bool(bool),
    Number(String),
    Str { full: String },
    Array(usize),
    Object(usize),
}

#[derive(Debug)]
pub struct Node {
    pub key: String,
    pub depth: u32,
    pub parent: Option<u32>,
    pub children: Vec<u32>,
    pub value: Value,
}

#[derive(Debug)]
pub struct Doc {
    pub nodes: Vec<Node>,
    pub bytes: usize,
    pub parse_us: u128,
    pub flatten_us: u128,
    pub containers: usize,
}

#[derive(Debug)]
pub struct Loaded {
    pub size: Size,
    pub generation: u64,
    pub gen_us: u128,
    pub doc: Arc<Doc>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Row {
    Node(u32),
    More { parent: u32, next: usize },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Toggle(u32),
    More { parent: u32, next: usize },
    Select(u32),
}

#[derive(PartialEq)]
pub enum Load {
    Idle,
    Parsing,
    Ready,
}

pub struct JsonTree {
    pub post: Option<crate::Post>,
    pub size: Size,
    pub load: Load,
    pub doc: Option<Arc<Doc>>,
    pub expanded: HashSet<u32>,
    /// 每个容器已展开的批数（每批 `CHILD_BATCH`）。
    shown: HashMap<u32, usize>,
    rows: Vec<Row>,
    pub filter: String,
    filter_applied: String,
    filter_deadline: Option<Instant>,
    pub capped: bool,
    pub gen_us: u128,
    pub rebuild_ms: f64,
    pub selected: Option<u32>,
    /// 被点开全文的长字符串节点。
    pub full_string: Option<u32>,
    generation: u64,
    /// 自动场景：每帧向下滚。
    pub auto_scroll: bool,
    /// 测试用：每帧把列表滚到这个偏移。
    pub scroll_to: Option<f32>,
    /// 测试用：状态行不显示耗时数字（快照要逐像素稳定）。
    pub stable_text: bool,
    scroll_y: f32,
}

impl Default for JsonTree {
    fn default() -> Self {
        Self::new()
    }
}

impl JsonTree {
    pub fn new() -> JsonTree {
        JsonTree {
            post: None,
            size: Size::K512,
            load: Load::Idle,
            doc: None,
            expanded: HashSet::new(),
            shown: HashMap::new(),
            rows: Vec::new(),
            filter: String::new(),
            filter_applied: String::new(),
            filter_deadline: None,
            capped: false,
            gen_us: 0,
            rebuild_ms: 0.0,
            selected: None,
            full_string: None,
            generation: 0,
            auto_scroll: false,
            scroll_to: None,
            stable_text: false,
            scroll_y: 0.0,
        }
    }

    /// 主循环拿到 `Waker` 之后调用：首次自动加载。
    pub fn on_post(&mut self) {
        if self.post.is_some() && self.doc.is_none() && self.load == Load::Idle {
            let size = self.size;
            self.load(size);
        }
    }

    /// 后台线程生成并解析；结果经 `Msg::Json` 回主线程。
    pub fn load(&mut self, size: Size) {
        let Some(post) = self.post.clone() else {
            // `update` 还没跑过（拿不到 Waker）：留待 on_post 再发。
            self.size = size;
            self.load = Load::Idle;
            return;
        };
        self.size = size;
        self.generation += 1;
        self.load = Load::Parsing;
        let generation = self.generation;
        std::thread::Builder::new()
            .name("wrouter-poc-json".to_owned())
            .spawn(move || worker(size, generation, post))
            .expect("启动解析线程");
    }

    pub fn on_loaded(&mut self, loaded: Loaded) {
        if loaded.generation != self.generation {
            return; // 过期结果直接丢
        }
        let doc = loaded.doc;
        self.gen_us = loaded.gen_us;
        self.expanded.clear();
        self.shown.clear();
        self.capped = false;
        // 默认展开：子节点不超过 400 的容器，前两层。
        for (index, node) in doc.nodes.iter().enumerate() {
            let id = index as u32;
            if node.depth < 2
                && !node.children.is_empty()
                && node.children.len() <= AUTO_EXPAND_ENTRIES
            {
                self.expanded.insert(id);
                self.shown.insert(id, 1);
            }
        }
        self.doc = Some(doc);
        self.load = Load::Ready;
        self.selected = None;
        self.full_string = None;
        self.scroll_y = 0.0;
        self.rebuild();
    }

    pub fn expand_all(&mut self) {
        let Some(doc) = &self.doc else {
            return;
        };
        let mut queue = VecDeque::from([0u32]);
        let mut containers = 0usize;
        let mut capped = false;
        while let Some(id) = queue.pop_front() {
            let node = &doc.nodes[id as usize];
            if node.children.is_empty() {
                continue;
            }
            if containers >= EXPAND_ALL_CONTAINER_CAP {
                capped = true;
                break;
            }
            containers += 1;
            self.expanded.insert(id);
            self.shown
                .insert(id, node.children.len().div_ceil(CHILD_BATCH));
            queue.extend(node.children.iter().copied());
        }
        self.capped = capped;
        self.rebuild();
    }

    fn collapse_all(&mut self) {
        self.expanded.clear();
        self.shown.clear();
        self.full_string = None;
        self.capped = false;
        self.rebuild();
    }

    /// 重算可见行。过滤为空走展开树；有过滤词则取命中节点及其祖先，封顶 2000 行。
    fn rebuild(&mut self) {
        let started = Instant::now();
        let mut rows = Vec::new();
        if let Some(doc) = &self.doc {
            if self.filter_applied.is_empty() {
                walk(self, doc, 0, &mut rows);
            } else {
                let needle = self.filter_applied.to_lowercase();
                let mut pushed = vec![false; doc.nodes.len()];
                let mut count = 0usize;
                for (index, node) in doc.nodes.iter().enumerate() {
                    if count >= FILTER_ROW_CAP {
                        self.capped = true;
                        break;
                    }
                    if !matches(node, &needle) {
                        continue;
                    }
                    // 祖先链自上而下补齐（节点是前序编号，祖先一定排在前面）。
                    let mut chain = Vec::new();
                    let mut current = node.parent;
                    while let Some(id) = current {
                        if pushed[id as usize] {
                            break;
                        }
                        chain.push(id);
                        current = doc.nodes[id as usize].parent;
                    }
                    for id in chain.into_iter().rev() {
                        pushed[id as usize] = true;
                        rows.push(Row::Node(id));
                        count += 1;
                    }
                    if !pushed[index] {
                        pushed[index] = true;
                        rows.push(Row::Node(index as u32));
                        count += 1;
                    }
                }
            }
        }
        self.rows = rows;
        self.rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
    }

    fn apply(&mut self, action: Action) {
        let Some(doc) = &self.doc else {
            return;
        };
        match action {
            Action::Toggle(id) => {
                if !self.expanded.remove(&id) {
                    self.expanded.insert(id);
                    self.shown.entry(id).or_insert(1);
                }
            }
            Action::More { parent, next } => {
                self.shown.insert(parent, next);
            }
            Action::Select(id) => {
                let long = matches!(&doc.nodes[id as usize].value, Value::Str { full } if full.chars().count() > STRING_DISPLAY);
                self.full_string = if long && self.full_string != Some(id) {
                    Some(id)
                } else {
                    None
                };
                self.selected = Some(id);
                return;
            }
        }
        self.rebuild();
    }

    fn summary(&self) -> String {
        match (&self.load, &self.doc) {
            (Load::Parsing, _) => format!("{:?} 解析中……（后台线程）", self.size),
            (Load::Idle, _) => "尚未加载".to_owned(),
            (_, Some(doc)) => format!(
                "{:?}：{} 字节；解析 {} ms，扁平化 {} ms（都在后台线程）；节点 {}，容器 {}；可见 {} 行；{}过滤重算 {} ms",
                self.size,
                doc.bytes,
                doc.parse_us as f64 / 1000.0,
                doc.flatten_us as f64 / 1000.0,
                doc.nodes.len(),
                doc.containers,
                self.rows.len(),
                if self.capped { "已达上限；" } else { "" },
                self.rebuild_ms
            ),
            (Load::Ready, None) => "就绪但没有文档".to_owned(),
        }
    }

    pub fn ui(&mut self, ui: &mut Ui<'_>) {
        let theme = ui.theme();
        let now = Instant::now();
        // 只占内容的高度：`.fill()` 会把页面高度对半分走，列表被挤到下半屏。
        ui.column().w_fill().p(16.0).gap(8.0).children(|ui| {
            ui.row().gap(8.0).items_center().children(|ui| {
                ui.text("正文").muted();
                if ui.select(&mut self.size, &SIZES).changed() {
                    let size = self.size;
                    self.load(size);
                }
                if ui.button("重新加载").small().clicked() {
                    let size = self.size;
                    self.load(size);
                }
                if ui.button("全部展开").small().clicked() {
                    self.expand_all();
                }
                if ui.button("全部折叠").small().clicked() {
                    self.collapse_all();
                }
                if ui
                    .text_input(&mut self.filter)
                    .placeholder("过滤键名或值（300ms 去抖，上限 2000 行）")
                    .w(280.0)
                    .response()
                    .changed()
                {
                    self.filter_deadline = Some(now + FILTER_DEBOUNCE);
                }
            });
            if self.stable_text {
                ui.text("（快照模式：省略随机器波动的耗时数字）")
                    .muted()
                    .w_fill();
            } else {
                ui.text(self.summary()).muted().w_fill();
            }
        });
        // 去抖：到点才重算；`ui` 一帧可能跑多遍，取走截止时间保证只算一次。
        if self.filter_deadline.is_some_and(|deadline| now >= deadline) {
            self.filter_deadline = None;
            self.capped = false;
            self.filter_applied = self.filter.trim().to_owned();
            self.rebuild();
        }
        if self.filter_deadline.is_some() {
            ui.request_repaint_after(FILTER_DEBOUNCE);
        }

        let mut action: Option<Action> = None;
        let selected = self.selected;
        let (expanded, shown, rows) = (&self.expanded, &self.shown, &self.rows);
        let doc = self.doc.as_deref();
        let stripe = theme.background.mix(theme.foreground, 0.035);
        let selected_bg = theme.background.mix(theme.accent, 0.18);
        let list = ui
            .list(rows.len())
            .row_height(20.0)
            .fill()
            .show(|ui, index| {
                let Some(doc) = doc else {
                    return;
                };
                let (id, more) = match rows[index] {
                    Row::Node(id) => (id, None),
                    Row::More { parent, next } => (parent, Some(next)),
                };
                let node = &doc.nodes[id as usize];
                let background = match (selected == Some(id), more.is_some()) {
                    (true, _) => selected_bg,
                    (_, true) => theme.background,
                    (_, false) if index % 2 == 1 => stripe,
                    _ => theme.background,
                };
                let ((), response) = ui
                    .row()
                    .fill()
                    .items_center()
                    .bg(background)
                    .pl(node.depth as f32 * 14.0 + 8.0)
                    .pr(8.0)
                    .gap(6.0)
                    .children_with_response(|ui| match more {
                        Some(next) => {
                            let rest = node.children.len() - (next - 1) * CHILD_BATCH;
                            if ui
                                .button(format_args!(
                                    "再显示 {} 条（共 {}）",
                                    rest.min(CHILD_BATCH),
                                    node.children.len()
                                ))
                                .ghost()
                                .small()
                                .clicked()
                            {
                                action = Some(Action::More { parent: id, next });
                            }
                        }
                        None => {
                            let open = expanded.contains(&id);
                            if node.children.is_empty() {
                                ui.text("").w(26.0);
                            } else if ui
                                .button("")
                                .icon(if open {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .icon_only()
                                .ghost()
                                .small()
                                .tooltip(if open { "收起" } else { "展开" })
                                .clicked()
                            {
                                action = Some(Action::Toggle(id));
                            }
                            let is_index = !node.key.is_empty()
                                && node.key.bytes().all(|b| b.is_ascii_digit());
                            ui.text(&node.key)
                                .text_color(if is_index {
                                    theme.muted_foreground
                                } else {
                                    theme.foreground
                                })
                                .font_weight(if is_index {
                                    cpui::FontWeight::NORMAL
                                } else {
                                    cpui::FontWeight::MEDIUM
                                });
                            let (text, color) =
                                display(node, shown.get(&id).copied().unwrap_or(1), &theme);
                            ui.text(text).text_color(color);
                        }
                    });
                if response.clicked() && more.is_none() {
                    action = Some(Action::Select(id));
                }
            });
        if let Some(action) = action {
            self.apply(action);
        }

        if let Some(id) = self.full_string
            && let Some(doc) = &self.doc
            && let Value::Str { full } = &doc.nodes[id as usize].value
        {
            ui.column()
                .fill()
                .max_h(160.0)
                .p(12.0)
                .gap(6.0)
                .border(1.0, theme.border)
                .rounded(6.0)
                .children(|ui| {
                    ui.text(format_args!("完整字符串（{} 字符）", full.chars().count()))
                        .muted();
                    ui.scroll().fill().children(|ui| {
                        ui.text(full).mono().text_size(11.0).selectable().w_fill();
                    });
                });
        }
        if self.auto_scroll {
            self.scroll_y += 900.0;
            ui.set_scroll_offset(&list, self.scroll_y);
            ui.request_repaint();
        } else if let Some(y) = self.scroll_to {
            ui.set_scroll_offset(&list, y);
        }
    }

    pub fn report(&self) -> serde_json::Value {
        let doc = self.doc.as_ref();
        serde_json::json!({
            "size": format!("{:?}", self.size),
            "bytes": doc.map(|d| d.bytes),
            "parse_ms": doc.map(|d| d.parse_us as f64 / 1000.0),
            "flatten_ms": doc.map(|d| d.flatten_us as f64 / 1000.0),
            "nodes": doc.map(|d| d.nodes.len()),
            "containers": doc.map(|d| d.containers),
            "rows": self.rows.len(),
            "visible_rebuild_ms": self.rebuild_ms,
            "capped": self.capped,
        })
    }
}

fn walk(page: &JsonTree, doc: &Doc, id: u32, rows: &mut Vec<Row>) {
    rows.push(Row::Node(id));
    let node = &doc.nodes[id as usize];
    if node.children.is_empty() || !page.expanded.contains(&id) {
        return;
    }
    let batches = page.shown.get(&id).copied().unwrap_or(1);
    let visible = (batches * CHILD_BATCH).min(node.children.len());
    for &child in &node.children[..visible] {
        walk(page, doc, child, rows);
    }
    if visible < node.children.len() {
        rows.push(Row::More {
            parent: id,
            next: batches + 1,
        });
    }
}

fn matches(node: &Node, needle: &str) -> bool {
    node.key.to_lowercase().contains(needle)
        || match &node.value {
            Value::Str { full } => full.to_lowercase().contains(needle),
            Value::Number(n) => n.contains(needle),
            Value::Bool(b) => b.to_string().contains(needle),
            _ => false,
        }
}

/// 值列的展示文本与颜色（着色基元：数字、字符串、布尔）。
fn display(node: &Node, batches: usize, theme: &Theme) -> (String, Color) {
    match &node.value {
        Value::Null => ("null".to_owned(), theme.muted_foreground),
        Value::Bool(value) => (value.to_string(), Color::hex(0x2563eb)),
        Value::Number(n) => (n.clone(), Color::hex(0xb45309)),
        Value::Str { full } => {
            let chars = full.chars().count();
            if chars > STRING_DISPLAY {
                let head: String = full.chars().take(STRING_DISPLAY).collect();
                (
                    format!("\"{head}\" (+{})", chars - STRING_DISPLAY),
                    Color::hex(0x15803d),
                )
            } else {
                (format!("\"{full}\""), Color::hex(0x15803d))
            }
        }
        Value::Array(count) => {
            let more = batches * CHILD_BATCH < *count;
            (
                format!("Array({count}{})", if more { "+" } else { "" }),
                theme.muted_foreground,
            )
        }
        Value::Object(count) => {
            let more = batches * CHILD_BATCH < *count;
            (
                format!("Object({count}{})", if more { "+" } else { "" }),
                theme.muted_foreground,
            )
        }
    }
}

/// 生成一份像聊天请求正文的 JSON，再在后台线程解析它。
///
/// 用 `serde_json::json!` 拼消息，不手写转义；整份文本最后再解析回来，解析耗时才是要测的数。
fn generate(size: Size) -> String {
    let target = match size {
        Size::K512 => 512 * 1024,
        Size::M4 => 4 * 1024 * 1024,
    };
    let mut out = String::with_capacity(target + 8192);
    out.push_str(
        r#"{"model":"claude-sonnet-4-5","stream":true,"temperature":0.7,"system_prompt":""#,
    );
    out.push_str(&"你是一个订单分析助手，请根据用户提供的订单号查询状态。".repeat(400));
    out.push_str(r#"","messages":["#);
    let filler = "填充文本 abcdefghijklmnopqrstuvwxyz 0123456789 ".repeat(12);
    let mut n = 0;
    while out.len() < target {
        let message = if n % 7 == 6 {
            serde_json::json!({
                "role": "assistant",
                "content": null,
                "tool_calls": [{
                    "id": format!("call_{n:08}"),
                    "type": "function",
                    "function": {
                        "name": "lookup_order",
                        "arguments": format!("{{\"order_id\": {n}, \"include\": [\"items\", \"customer\"]}}"),
                    },
                }],
            })
        } else {
            let role = if n % 2 == 0 { "user" } else { "assistant" };
            serde_json::json!({
                "role": role,
                "content": format!(
                    "消息 {n}：请帮我分析第 {n} 号订单的状态、金额与发票信息，并说明是否存在重复扣款。The quick brown fox jumps over the lazy dog. 0123456789 {{}} [] \n \"quoted\" 中文测试，。！{filler}"
                ),
                "name": null,
                "annotations": [],
            })
        };
        out.push_str(&message.to_string());
        out.push(',');
        n += 1;
    }
    out.pop();
    out.push_str(r#"],"tools":[{"type":"function","function":{"name":"lookup_order","description":"查询订单","parameters":{"type":"object","properties":{"order_id":{"type":"integer"}}}}}],"metadata":{"trace":{"span":"abc","sampled":true},"tags":["a","b"]}}"#);
    out
}

fn flatten(
    value: &serde_json::Value,
    key: String,
    depth: u32,
    parent: Option<u32>,
    nodes: &mut Vec<Node>,
) -> u32 {
    let id = nodes.len() as u32;
    let kind = match value {
        serde_json::Value::Null => Value::Null,
        serde_json::Value::Bool(b) => Value::Bool(*b),
        serde_json::Value::Number(n) => Value::Number(n.to_string()),
        serde_json::Value::String(s) => Value::Str { full: s.clone() },
        serde_json::Value::Array(items) => Value::Array(items.len()),
        serde_json::Value::Object(map) => Value::Object(map.len()),
    };
    nodes.push(Node {
        key,
        depth,
        parent,
        children: Vec::new(),
        value: kind,
    });
    let mut children = Vec::new();
    match value {
        serde_json::Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                children.push(flatten(item, index.to_string(), depth + 1, Some(id), nodes));
            }
        }
        serde_json::Value::Object(map) => {
            for (name, item) in map {
                children.push(flatten(item, name.clone(), depth + 1, Some(id), nodes));
            }
        }
        _ => {}
    }
    nodes[id as usize].children = children;
    id
}

fn worker(size: Size, generation: u64, post: crate::Post) {
    let started = Instant::now();
    let text = generate(size);
    let gen_us = started.elapsed().as_micros();
    let started = Instant::now();
    let value: serde_json::Value = serde_json::from_str(&text).expect("生成的 JSON 必须可解析");
    let parse_us = started.elapsed().as_micros();
    let started = Instant::now();
    let mut nodes = Vec::new();
    flatten(&value, "$".to_owned(), 0, None, &mut nodes);
    let flatten_us = started.elapsed().as_micros();
    let containers = nodes
        .iter()
        .filter(|node| !node.children.is_empty())
        .count();
    drop(value);
    post.send(crate::Msg::Json(Loaded {
        size,
        generation,
        gen_us,
        doc: Arc::new(Doc {
            nodes,
            bytes: text.len(),
            parse_us,
            flatten_us,
            containers,
        }),
    }));
}
