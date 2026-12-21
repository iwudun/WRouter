//! 日志正文查看器（P9 方案 §13.1，`LogJsonPanel`）：
//! - 后台解析服务：常驻线程 + 通道 + `Waker` 替代 Web Worker（测试夹具用同步模式）；
//! - 树 / 全文切换、全文过滤（最多 2000 行，L3 修正）与命中高亮；
//! - 全部展开（容器上限 2000）/ 全部折叠；
//! - 长字符串 240 截断与展开（上限 1Mi 字符，经后台取回）；
//! - 每批 80 条懒加载 + 可点「加载更多」（U7）；
//! - 整块复制（`view.text`）、全屏查看器。
//!
//! 正文捕获的「另存」在各 tab 工具栏（导出原始 `body.text`，不在本组件内）。

use std::collections::{BTreeSet, HashMap};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use cpui::{FontWeight, Key, Place, RichTextUi, Style, Ui, Waker};
use wr_viewmodel::call_log_detail::log_body_cache_key;
use wr_viewmodel::dto::logs::RequestLogBody;
use wr_viewmodel::format::{NumberUnitLocale, format_bytes, format_compact_number};
use wr_viewmodel::logs::{
    LOG_BODY_CHILD_ENTRY_LIMIT, LogBodyCache, LogBodyChildrenBatch, LogBodyExpandAllResult,
    LogBodyFilterResult, LogBodyNodeEntry, LogBodyPrimitiveInfo, LogBodyPrimitiveKind,
    LogBodyStringResult, LogBodyValueDescriptor, LogBodyViewMeta,
};

use crate::ui::ClipboardFn;
use crate::ui::feedback::{self, CopiedFeedback};
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

/// 全文过滤防抖（`120ms`）。
pub const LOG_BODY_FILTER_DEBOUNCE: Duration = Duration::from_millis(120);

// ---------------------------------------------------------------------------
// 后台解析服务
// ---------------------------------------------------------------------------

#[derive(Debug)]
enum LogBodyRequest {
    Format {
        key: String,
        body: Box<RequestLogBody>,
    },
    Children {
        key: String,
        path: String,
        limit: usize,
    },
    ExpandAll {
        key: String,
    },
    StringAt {
        key: String,
        path: String,
    },
    Filter {
        key: String,
        query: String,
    },
}

#[derive(Debug)]
enum LogBodyResponse {
    Formatted {
        key: String,
        meta: LogBodyViewMeta,
    },
    Children {
        key: String,
        path: String,
        limit: usize,
        batch: LogBodyChildrenBatch,
    },
    ExpandedAll {
        key: String,
        result: LogBodyExpandAllResult,
    },
    String {
        key: String,
        path: String,
        result: LogBodyStringResult,
    },
    Filtered {
        key: String,
        query: String,
        result: LogBodyFilterResult,
    },
}

fn compute(cache: &mut LogBodyCache, request: LogBodyRequest) -> LogBodyResponse {
    match request {
        LogBodyRequest::Format { key, body } => {
            let view = cache.format(&key, Some(&body));
            LogBodyResponse::Formatted {
                key,
                meta: LogBodyViewMeta {
                    text: view.text,
                    root: view.root,
                    initial_expanded: view.initial_expanded,
                },
            }
        }
        LogBodyRequest::Children { key, path, limit } => {
            let batch = cache.children_limit(&key, &path, limit);
            LogBodyResponse::Children {
                key,
                path,
                limit,
                batch,
            }
        }
        LogBodyRequest::ExpandAll { key } => LogBodyResponse::ExpandedAll {
            result: cache.expand_all(&key),
            key,
        },
        LogBodyRequest::StringAt { key, path } => {
            let result = cache.string_at(&key, &path);
            LogBodyResponse::String { key, path, result }
        }
        LogBodyRequest::Filter { key, query } => {
            let result = cache.filter(&key, &query);
            LogBodyResponse::Filtered { key, query, result }
        }
    }
}

/// 正文解析服务：`Sync` 模式（测试夹具，调用即算）或常驻工作线程（生产，完成后
/// 经 `Waker` 唤醒主循环）。结果按内容键缓存在缓存持有者内（LRU）。
pub struct LogBodyService {
    responses: Arc<Mutex<Vec<LogBodyResponse>>>,
    sender: Option<Sender<LogBodyRequest>>,
    cache: Option<LogBodyCache>,
    worker: Option<JoinHandle<()>>,
    waker: Arc<Mutex<Option<Waker>>>,
}

impl Default for LogBodyService {
    fn default() -> Self {
        Self::sync()
    }
}

impl LogBodyService {
    /// 同步模式（测试夹具与无窗口环境）：不发线程，调用即产生响应。
    pub fn sync() -> Self {
        Self {
            responses: Arc::new(Mutex::new(Vec::new())),
            sender: None,
            cache: Some(LogBodyCache::new(12)),
            worker: None,
            waker: Arc::new(Mutex::new(None)),
        }
    }

    /// 后台线程模式（生产）：常驻工作线程 + 通道 + Waker。
    pub fn with_worker() -> Self {
        let (tx, rx): (Sender<LogBodyRequest>, Receiver<LogBodyRequest>) = mpsc::channel();
        let responses = Arc::new(Mutex::new(Vec::<LogBodyResponse>::new()));
        let waker: Arc<Mutex<Option<Waker>>> = Arc::new(Mutex::new(None));
        let thread_responses = responses.clone();
        let thread_waker = waker.clone();
        let worker = std::thread::Builder::new()
            .name("wrouter-log-body".to_owned())
            .spawn(move || {
                let mut cache = LogBodyCache::new(4);
                while let Ok(request) = rx.recv() {
                    let response = compute(&mut cache, request);
                    if let Ok(mut queue) = thread_responses.lock() {
                        queue.push(response);
                    }
                    let wake = thread_waker.lock().ok().and_then(|slot| slot.clone());
                    if let Some(waker) = wake {
                        waker.wake();
                    }
                }
            })
            .ok();
        Self {
            responses,
            sender: Some(tx),
            cache: None,
            worker,
            waker,
        }
    }

    pub fn is_sync(&self) -> bool {
        self.sender.is_none()
    }

    /// 安装主循环 Waker（幂等；首次安装后工作线程的结果才会唤醒界面）。
    pub fn install_waker(&self, waker: Waker) {
        if let Ok(mut slot) = self.waker.lock()
            && slot.is_none()
        {
            *slot = Some(waker);
        }
    }

    fn request(&mut self, request: LogBodyRequest) {
        if let Some(sender) = &self.sender {
            let _ = sender.send(request);
            return;
        }
        if let Some(cache) = self.cache.as_mut() {
            let response = compute(cache, request);
            if let Ok(mut queue) = self.responses.lock() {
                queue.push(response);
            }
        }
    }

    fn drain(&mut self) -> Vec<LogBodyResponse> {
        self.responses
            .lock()
            .map(|mut queue| std::mem::take(&mut *queue))
            .unwrap_or_default()
    }
}

impl Drop for LogBodyService {
    fn drop(&mut self) {
        // 断开通道让工作线程退出并等待收尾（不残留后台线程）。
        self.sender = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl std::fmt::Debug for LogBodyService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LogBodyService")
            .field("sync", &self.is_sync())
            .finish()
    }
}

// ---------------------------------------------------------------------------
// 面板状态
// ---------------------------------------------------------------------------

/// 树行的派生形态（由 `build_rows` 生成，状态变化时重建）。
#[derive(Clone, Debug)]
enum TreeRow {
    Container {
        path: String,
        depth: usize,
        key: Option<(String, bool)>,
        array: bool,
        open: bool,
        summary: String,
        empty: bool,
        trailing_comma: bool,
    },
    Primitive {
        path: String,
        depth: usize,
        key: Option<(String, bool)>,
        primitive: LogBodyPrimitiveInfo,
        trailing_comma: bool,
    },
    Close {
        depth: usize,
        array: bool,
    },
    More {
        path: String,
        depth: usize,
        remaining: usize,
    },
}

enum PanelAction {
    TogglePath(String),
    ToggleString(String),
    MoreChildren(String),
    ExpandAll,
    CollapseAll,
    TogglePreferText,
    OpenFullscreen,
    CloseFullscreen,
}

/// 单个正文面板的界面状态（请求正文 / 响应正文各一份）。
#[derive(Default)]
pub struct LogBodyPanelState {
    key: Option<String>,
    view: Option<LogBodyViewMeta>,
    format_requested: bool,
    initial_expand_pending: bool,
    expand_all_inflight: bool,
    discard_expand_all: bool,
    expanded_paths: BTreeSet<String>,
    children_cache: HashMap<String, LogBodyChildrenBatch>,
    pending_children: BTreeSet<String>,
    /// 每个容器已请求的批数（1 起始）。
    batches: HashMap<String, usize>,
    string_overrides: HashMap<String, LogBodyStringResult>,
    pending_strings: BTreeSet<String>,
    filter_result: Option<LogBodyFilterResult>,
    filter_applied: Option<String>,
    filter_deadline: Option<Duration>,
    /// 查询框文本（响应 tab 的工具栏与面板共用同一份）。
    pub query: String,
    pub prefer_text_body: bool,
    pub fullscreen_open: bool,
    pub copied: Option<CopiedFeedback>,
    rows: Vec<TreeRow>,
    rows_dirty: bool,
}

impl LogBodyPanelState {
    pub fn new() -> Self {
        Self::default()
    }

    /// 切请求时整体复位（含查询文本、全文切换与全屏态）。
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// 当前是否已拿到解析结果（可测）。
    pub fn is_ready(&self) -> bool {
        self.view.is_some()
    }

    /// 当前树行数（可测）。
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// 是否处于 JSON 树模式（可测）。
    pub fn show_json_tree(&self) -> bool {
        self.view.as_ref().is_some_and(|view| view.root.is_some())
            && self.query.trim().is_empty()
            && !self.prefer_text_body
    }

    pub fn visible_expanded(&self) -> usize {
        self.expanded_paths.len()
    }

    fn sync(
        &mut self,
        service: &mut LogBodyService,
        key: Option<String>,
        body: Option<&Arc<RequestLogBody>>,
        elapsed: Duration,
    ) {
        if self.key != key {
            // 切换正文目标（请求 / 响应内容变化）：解析结果、展开集、查询、全屏
            // 全部复位；后台服务按内容键缓存，复访同一正文时命中缓存。
            *self = Self::default();
            self.key = key;
        }
        // 驱动循环：同步模式下把「发请求 → 立即得响应」推进到稳定；后台模式每帧
        // 最多推进一个请求（等待 Waker 唤醒下一帧）。
        for _ in 0..256 {
            let progressed = self.drain(service);
            let issued = self.issue(service, body, elapsed);
            if !service.is_sync() {
                break;
            }
            if !issued && !progressed {
                break;
            }
        }
        self.rebuild_rows_if_dirty();
    }

    fn issue(
        &mut self,
        service: &mut LogBodyService,
        body: Option<&Arc<RequestLogBody>>,
        elapsed: Duration,
    ) -> bool {
        let Some(key) = self.key.clone() else {
            return false;
        };
        if !self.format_requested && self.view.is_none() {
            let Some(body) = body else {
                return false;
            };
            self.format_requested = true;
            service.request(LogBodyRequest::Format {
                key,
                body: Box::new((**body).clone()),
            });
            return true;
        }
        if self.view.is_none() {
            return false;
        }
        if self.initial_expand_pending && !self.expand_all_inflight {
            self.initial_expand_pending = false;
            self.expand_all_inflight = true;
            self.discard_expand_all = false;
            service.request(LogBodyRequest::ExpandAll { key });
            return true;
        }
        // 懒展开：找已展开但尚未取到批次的容器（一次补一个）。
        if !self.expand_all_inflight
            && let Some(missing) = self
                .expanded_paths
                .iter()
                .find(|path| {
                    !self.children_cache.contains_key(*path)
                        && !self.pending_children.contains(*path)
                })
                .cloned()
        {
            let batches = self.batches.get(&missing).copied().unwrap_or(1).max(1);
            self.pending_children.insert(missing.clone());
            service.request(LogBodyRequest::Children {
                key,
                path: missing,
                limit: batches * LOG_BODY_CHILD_ENTRY_LIMIT,
            });
            return true;
        }
        // 全文过滤（树模式不触发，且清掉旧结果；空查询不污染缓存 L3）。
        let view = self.view.as_ref().expect("view checked");
        let show_tree =
            view.root.is_some() && self.query.trim().is_empty() && !self.prefer_text_body;
        if !show_tree {
            let wanted = self.query.clone();
            if self.filter_applied.as_deref() != Some(wanted.as_str())
                || self.filter_result.is_none()
            {
                if !wanted.trim().is_empty() {
                    let deadline = *self
                        .filter_deadline
                        .get_or_insert(elapsed + LOG_BODY_FILTER_DEBOUNCE);
                    if elapsed >= deadline {
                        self.filter_deadline = None;
                        self.filter_applied = Some(wanted.clone());
                        service.request(LogBodyRequest::Filter { key, query: wanted });
                        return true;
                    }
                } else {
                    self.filter_deadline = None;
                    self.filter_applied = Some(wanted.clone());
                    service.request(LogBodyRequest::Filter { key, query: wanted });
                    return true;
                }
            }
        } else {
            self.filter_result = None;
            self.filter_applied = None;
            self.filter_deadline = None;
        }
        false
    }

    fn drain(&mut self, service: &mut LogBodyService) -> bool {
        let responses = service.drain();
        let mut changed = false;
        for response in responses {
            match response {
                LogBodyResponse::Formatted { key, meta } => {
                    if self.key.as_deref() != Some(key.as_str()) {
                        continue;
                    }
                    self.initial_expand_pending = meta.initial_expanded;
                    self.expand_all_inflight = false;
                    self.discard_expand_all = false;
                    self.view = Some(meta);
                    self.expanded_paths.clear();
                    self.children_cache.clear();
                    self.pending_children.clear();
                    self.batches.clear();
                    self.string_overrides.clear();
                    self.pending_strings.clear();
                    self.filter_result = None;
                    self.filter_applied = None;
                    self.filter_deadline = None;
                    self.rows_dirty = true;
                    changed = true;
                }
                LogBodyResponse::ExpandedAll { key, result } => {
                    if self.key.as_deref() != Some(key.as_str()) {
                        continue;
                    }
                    self.expand_all_inflight = false;
                    if self.discard_expand_all {
                        self.discard_expand_all = false;
                        continue;
                    }
                    self.expanded_paths = result.container_paths.into_iter().collect();
                    self.children_cache = result.batches.into_iter().collect();
                    self.pending_children.clear();
                    self.batches.clear();
                    self.rows_dirty = true;
                    changed = true;
                }
                LogBodyResponse::Children {
                    key,
                    path,
                    limit,
                    batch,
                } => {
                    if self.key.as_deref() != Some(key.as_str()) {
                        continue;
                    }
                    let expected = self.batches.get(&path).copied().unwrap_or(1).max(1)
                        * LOG_BODY_CHILD_ENTRY_LIMIT;
                    self.pending_children.remove(&path);
                    // 丢弃比当前期望批次更旧的响应（乱序/连点加载更多）。
                    if limit < expected {
                        continue;
                    }
                    self.children_cache.insert(path, batch);
                    self.rows_dirty = true;
                    changed = true;
                }
                LogBodyResponse::String { key, path, result } => {
                    if self.key.as_deref() != Some(key.as_str()) {
                        continue;
                    }
                    if self.pending_strings.remove(&path) {
                        self.string_overrides.insert(path, result);
                        self.rows_dirty = true;
                        changed = true;
                    }
                }
                LogBodyResponse::Filtered { key, query, result } => {
                    if self.key.as_deref() == Some(key.as_str())
                        && self.filter_applied.as_deref() == Some(query.as_str())
                    {
                        self.filter_result = Some(result);
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    fn apply_actions(
        &mut self,
        service: &mut LogBodyService,
        key: Option<&str>,
        actions: &[PanelAction],
    ) {
        for action in actions {
            match action {
                PanelAction::TogglePath(path) => {
                    if !self.expanded_paths.remove(path) {
                        self.expanded_paths.insert(path.clone());
                    }
                    self.rows_dirty = true;
                }
                PanelAction::ToggleString(path) => {
                    if self.string_overrides.remove(path).is_some() {
                        self.rows_dirty = true;
                        continue;
                    }
                    // 在途时再点取消（对应响应到达后因不在 pending 而被丢弃）。
                    if self.pending_strings.remove(path) {
                        continue;
                    }
                    if let Some(key) = key {
                        self.pending_strings.insert(path.clone());
                        service.request(LogBodyRequest::StringAt {
                            key: key.to_owned(),
                            path: path.clone(),
                        });
                    }
                }
                PanelAction::MoreChildren(path) => {
                    if let Some(key) = key {
                        let next = self.batches.get(path).copied().unwrap_or(1) + 1;
                        self.batches.insert(path.clone(), next);
                        self.pending_children.insert(path.clone());
                        service.request(LogBodyRequest::Children {
                            key: key.to_owned(),
                            path: path.clone(),
                            limit: next * LOG_BODY_CHILD_ENTRY_LIMIT,
                        });
                    }
                }
                PanelAction::ExpandAll => {
                    if let Some(key) = key
                        && self.view.is_some()
                    {
                        self.discard_expand_all = false;
                        self.expand_all_inflight = true;
                        service.request(LogBodyRequest::ExpandAll {
                            key: key.to_owned(),
                        });
                    }
                }
                PanelAction::CollapseAll => {
                    if self.expand_all_inflight {
                        self.discard_expand_all = true;
                    }
                    self.expanded_paths.clear();
                    self.children_cache.clear();
                    self.pending_children.clear();
                    self.batches.clear();
                    self.string_overrides.clear();
                    self.pending_strings.clear();
                    self.rows_dirty = true;
                }
                PanelAction::TogglePreferText => {
                    self.prefer_text_body = !self.prefer_text_body;
                    self.filter_result = None;
                    self.filter_applied = None;
                    self.filter_deadline = None;
                    self.rows_dirty = true;
                }
                PanelAction::OpenFullscreen => self.fullscreen_open = true,
                PanelAction::CloseFullscreen => self.fullscreen_open = false,
            }
        }
    }

    fn rebuild_rows_if_dirty(&mut self) {
        if !self.rows_dirty {
            return;
        }
        self.rows_dirty = false;
        self.rows = match self.view.as_ref() {
            Some(view) => build_rows(view, &self.expanded_paths, &self.children_cache),
            None => Vec::new(),
        };
    }

    /// 渲染正文面板（含工具栏、内容区与全屏层）。
    pub fn view(
        &mut self,
        ui: &mut Ui<'_>,
        service: &mut LogBodyService,
        body: Option<&Arc<RequestLogBody>>,
        props: &LogBodyProps<'_>,
        clipboard: &mut ClipboardFn,
    ) {
        let elapsed = ui.elapsed();
        let key = body.map(|body| log_body_cache_key(Some(body.as_ref())));
        self.sync(service, key.clone(), body, elapsed);
        feedback::tick(ui, &mut self.copied);
        if self.fullscreen_open && ui.key_pressed(Key::Escape) {
            self.fullscreen_open = false;
        }
        let mut actions = Vec::new();
        if self.fullscreen_open {
            // 占位保持外层高度；实际内容在全屏浮层内渲染（避免同一棵树声明两次）。
            ui.container(Style::column().w_fill().min_w(0.0).h(160.0));
        } else {
            render_toolbar(ui, self, body, props, false, clipboard, &mut actions);
            let height = content_height(ui);
            render_content(ui, self, props, height, &mut actions);
        }
        if self.fullscreen_open {
            render_fullscreen(ui, self, body, props, clipboard, &mut actions);
        }
        if !actions.is_empty() {
            self.apply_actions(service, key.as_deref(), &actions);
            self.sync(service, key, body, elapsed);
            ui.request_repaint();
        }
        if let Some(deadline) = self.filter_deadline {
            let delay = deadline
                .saturating_sub(elapsed)
                .max(Duration::from_millis(1));
            ui.request_repaint_after(delay);
        }
    }
}

/// 正文面板上下文。
#[derive(Clone, Copy)]
pub struct LogBodyProps<'a> {
    pub lang: Lang,
    pub number_locale: NumberUnitLocale,
    pub title: &'a str,
    pub subtitle: Option<&'a str>,
    pub subtitle_error: bool,
    /// 响应 tab 把搜索框上提到工具栏行（面板内隐藏搜索框）。
    pub hide_toolbar_search: bool,
}

fn content_height(ui: &mut Ui<'_>) -> f32 {
    (ui.window_size().1 - 380.0).clamp(240.0, 560.0)
}

// ---------------------------------------------------------------------------
// 派生树行
// ---------------------------------------------------------------------------

fn build_rows(
    view: &LogBodyViewMeta,
    expanded: &BTreeSet<String>,
    children: &HashMap<String, LogBodyChildrenBatch>,
) -> Vec<TreeRow> {
    let mut rows = Vec::new();
    let Some(root) = view.root.as_ref() else {
        return rows;
    };
    if root.container.is_none() {
        if let Some(primitive) = root.primitive.clone() {
            rows.push(TreeRow::Primitive {
                path: "$".to_owned(),
                depth: 0,
                key: None,
                primitive,
                trailing_comma: false,
            });
        }
        return rows;
    }
    push_container(&mut rows, "$", 0, None, root, expanded, children);
    rows
}

fn push_container(
    rows: &mut Vec<TreeRow>,
    path: &str,
    depth: usize,
    key: Option<(String, bool)>,
    descriptor: &LogBodyValueDescriptor,
    expanded: &BTreeSet<String>,
    children: &HashMap<String, LogBodyChildrenBatch>,
) {
    let Some(container) = descriptor.container.as_ref() else {
        if let Some(primitive) = descriptor.primitive.clone() {
            rows.push(TreeRow::Primitive {
                path: path.to_owned(),
                depth,
                key,
                primitive,
                trailing_comma: false,
            });
        }
        return;
    };
    let open = container.count > 0 && expanded.contains(path);
    rows.push(TreeRow::Container {
        path: path.to_owned(),
        depth,
        key,
        array: container.array,
        open,
        summary: container.summary.clone(),
        empty: container.count == 0,
        trailing_comma: false,
    });
    if !open {
        return;
    }
    let Some(batch) = children.get(path) else {
        rows.push(TreeRow::Close {
            depth,
            array: container.array,
        });
        return;
    };
    let last = batch.entries.len().saturating_sub(1);
    for (index, entry) in batch.entries.iter().enumerate() {
        let trailing = index < last || batch.has_more;
        let child_key = Some((entry.key.clone(), entry.kind.as_str() == "index"));
        if entry.container.is_some() {
            // 展开的容器子项：递归（自身展开时会在末尾补 Close）。展开容器的
            // open 行与 Close 行沿用旧版不跟尾逗号；折叠态才带逗号。
            let start = rows.len();
            let descriptor = LogBodyValueDescriptor {
                container: entry.container.clone(),
                primitive: entry.primitive.clone(),
            };
            push_container(
                rows,
                &entry.path,
                depth + 1,
                child_key,
                &descriptor,
                expanded,
                children,
            );
            if !nesting_open(entry, expanded)
                && let Some(TreeRow::Container { trailing_comma, .. }) = rows[start..].first_mut()
            {
                *trailing_comma = trailing;
            }
        } else if let Some(primitive) = entry.primitive.clone() {
            rows.push(TreeRow::Primitive {
                path: entry.path.clone(),
                depth: depth + 1,
                key: child_key,
                primitive,
                trailing_comma: trailing,
            });
        }
    }
    if batch.has_more {
        rows.push(TreeRow::More {
            path: path.to_owned(),
            depth: depth + 1,
            remaining: batch.total.saturating_sub(batch.entries.len()),
        });
    }
    rows.push(TreeRow::Close {
        depth,
        array: container.array,
    });
}

fn nesting_open(entry: &LogBodyNodeEntry, expanded: &BTreeSet<String>) -> bool {
    entry
        .container
        .as_ref()
        .is_some_and(|container| container.count > 0 && expanded.contains(&entry.path))
}

// ---------------------------------------------------------------------------
// 渲染
// ---------------------------------------------------------------------------

fn render_toolbar(
    ui: &mut Ui<'_>,
    panel: &mut LogBodyPanelState,
    body: Option<&Arc<RequestLogBody>>,
    props: &LogBodyProps<'_>,
    force_search: bool,
    clipboard: &mut ClipboardFn,
    actions: &mut Vec<PanelAction>,
) {
    let lang = props.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let has_json = panel.view.as_ref().is_some_and(|view| view.root.is_some());
    let show_tree = has_json && panel.query.trim().is_empty() && !panel.prefer_text_body;
    let view_ready = panel.view.is_some();
    let hide_search = props.hide_toolbar_search && !force_search;
    let filter_aria = format!("{} {} JSON", t(lang, TextKey::Filter), props.title);
    let placeholder = t(lang, TextKey::FilterJSON).to_owned();
    ui.row()
        .w_fill()
        .min_w(0.0)
        .flex_wrap()
        .items_center()
        .gap(6.0)
        .children(|ui| {
            if !hide_search {
                ui.text_input(&mut panel.query)
                    .icon(icons::icon_source("Search", muted))
                    .placeholder(placeholder)
                    .aria_label(filter_aria)
                    .w(220.0)
                    .small();
            }
            if show_tree {
                let expand_label = t(lang, TextKey::ExpandAll52840c).to_owned();
                if ui
                    .button("")
                    .icon(icons::icon_source("ChevronsUpDown", muted))
                    .icon_only()
                    .outline()
                    .small()
                    .tooltip(expand_label.clone())
                    .aria_label(expand_label)
                    .clicked()
                {
                    actions.push(PanelAction::ExpandAll);
                }
                let collapse_label = t(lang, TextKey::CollapseAll).to_owned();
                if ui
                    .button("")
                    .icon(icons::icon_source("ChevronsDownUp", muted))
                    .icon_only()
                    .outline()
                    .small()
                    .tooltip(collapse_label.clone())
                    .aria_label(collapse_label)
                    .clicked()
                {
                    actions.push(PanelAction::CollapseAll);
                }
            }
            if has_json && panel.query.trim().is_empty() {
                let label = if panel.prefer_text_body {
                    "JSON".to_owned()
                } else {
                    t(lang, TextKey::ShowFullContent).to_owned()
                };
                if ui.button(label).link().small().clicked() {
                    actions.push(PanelAction::TogglePreferText);
                }
            }
            if let Some(body) = body {
                if let Some(content_type) = body.content_type.as_deref().filter(|v| !v.is_empty()) {
                    ui.text(content_type.to_owned())
                        .text_size(10.5)
                        .text_color(muted);
                }
                if body.size_bytes > 0 {
                    ui.text(format_bytes(body.size_bytes as f64))
                        .text_size(10.5)
                        .text_color(muted);
                }
                if body.truncated {
                    ui.badge(t(lang, TextKey::Truncated).to_owned());
                }
            }
            ui.spacer();
            let fullscreen_label = t(lang, TextKey::OpenFullscreenJSONViewer).to_owned();
            if ui
                .button("")
                .icon(icons::icon_source("Maximize2", muted))
                .icon_only()
                .outline()
                .small()
                .tooltip(fullscreen_label.clone())
                .aria_label(fullscreen_label)
                .clicked()
            {
                actions.push(PanelAction::OpenFullscreen);
            }
            let copied = feedback::is_copied(&panel.copied, "body-copy");
            let copy_label = format!(
                "{} {} {}",
                t(lang, TextKey::Copy),
                props.title,
                t(lang, TextKey::Body)
            );
            if feedback::copy_button(
                ui,
                lang,
                copied,
                !view_ready,
                copy_label.clone(),
                copy_label,
            ) {
                let text = panel
                    .view
                    .as_ref()
                    .map(|view| view.text.clone())
                    .unwrap_or_default();
                feedback::copy_value(ui, &mut panel.copied, clipboard, lang, "body-copy", &text);
            }
        });
}

fn render_content(
    ui: &mut Ui<'_>,
    panel: &mut LogBodyPanelState,
    props: &LogBodyProps<'_>,
    height: f32,
    actions: &mut Vec<PanelAction>,
) {
    let lang = props.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .h(height)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.18)),
    )
    .children(|ui| {
        let Some(view) = panel.view.as_ref() else {
            centered_hint(ui, t(lang, TextKey::ParsingBody), muted);
            return;
        };
        let show_tree =
            view.root.is_some() && panel.query.trim().is_empty() && !panel.prefer_text_body;
        if show_tree {
            if panel.rows.is_empty() {
                centered_hint(ui, "No body", muted);
                return;
            }
            let rows = &panel.rows;
            let overrides = &panel.string_overrides;
            ui.list(rows.len())
                .row_height(20.0)
                .fill()
                .show(|ui, index| {
                    if let Some(row) = rows.get(index) {
                        render_tree_row(ui, row, overrides, props, actions);
                    }
                });
        } else {
            match panel.filter_result.as_ref() {
                None => {
                    centered_hint(ui, t(lang, TextKey::ParsingBody), muted);
                }
                Some(result) if !result.matched => {
                    centered_hint(ui, t(lang, TextKey::NoMatchingLines), muted);
                }
                Some(result) => {
                    let query = panel.query.clone();
                    ui.scroll().w_fill().min_w(0.0).fill().children(|ui| {
                        ui.column()
                            .w_fill()
                            .min_w(0.0)
                            .p(10.0)
                            .gap(1.0)
                            .children(|ui| {
                                for line in &result.lines {
                                    highlight_line(ui, line, &query, &theme);
                                }
                                if result.capped {
                                    ui.text(t(lang, TextKey::ShowingFirst2000LinesOnly).to_owned())
                                        .text_size(10.5)
                                        .text_color(muted);
                                }
                            });
                    });
                }
            }
        }
    });
}

fn centered_hint(ui: &mut Ui<'_>, text: &str, muted: cpui::Color) {
    ui.container(
        Style::column()
            .w_fill()
            .h_fill()
            .items_center()
            .justify_center(),
    )
    .children(|ui| {
        ui.text(text.to_owned()).text_size(12.0).text_color(muted);
    });
}

fn render_fullscreen(
    ui: &mut Ui<'_>,
    panel: &mut LogBodyPanelState,
    body: Option<&Arc<RequestLogBody>>,
    props: &LogBodyProps<'_>,
    clipboard: &mut ClipboardFn,
    actions: &mut Vec<PanelAction>,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let lang = props.lang;
    let full_props = LogBodyProps {
        hide_toolbar_search: false,
        ..*props
    };
    ui.overlay(Place::Fill).bg(theme.background).children(|ui| {
        ui.column()
            .fill()
            .min_w(0.0)
            .gap(8.0)
            .p(14.0)
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .min_w(0.0)
                    .items_center()
                    .gap(8.0)
                    .children(|ui| {
                        ui.text(props.title.to_owned()).text_size(15.0).font_bold();
                        if let Some(subtitle) = props.subtitle {
                            ui.text(subtitle.to_owned()).text_size(12.0).text_color(
                                if props.subtitle_error {
                                    theme.danger
                                } else {
                                    muted
                                },
                            );
                        }
                        ui.spacer();
                        let close_label = t(lang, TextKey::CloseFullscreenJSONViewer).to_owned();
                        if ui
                            .button("")
                            .icon(icons::icon_source("X", muted))
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(close_label.clone())
                            .aria_label(close_label)
                            .clicked()
                        {
                            actions.push(PanelAction::CloseFullscreen);
                        }
                    });
                render_toolbar(ui, panel, body, &full_props, true, clipboard, actions);
                let height = (ui.window_size().1 - 120.0).max(240.0);
                render_content(ui, panel, &full_props, height, actions);
            });
    });
}

fn push_key(rt: &mut RichTextUi<'_, '_, String>, key: &(String, bool), theme: &cpui::Theme) {
    if key.1 {
        rt.text(key.0.clone())
            .mono()
            .text_color(theme.muted_foreground);
    } else {
        rt.text(serde_json::to_string(&key.0).unwrap_or_default())
            .mono()
            .text_color(theme.accent);
    }
    rt.text(": ").mono();
}

fn render_tree_row(
    ui: &mut Ui<'_>,
    row: &TreeRow,
    overrides: &HashMap<String, LogBodyStringResult>,
    props: &LogBodyProps<'_>,
    actions: &mut Vec<PanelAction>,
) {
    let lang = props.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let base = Style::row()
        .w_fill()
        .min_w(0.0)
        .items_center()
        .gap(2.0)
        .h(20.0);
    match row {
        TreeRow::Container {
            path,
            depth,
            key,
            array,
            open,
            summary,
            empty,
            trailing_comma,
        } => {
            ui.container(base.pl(8.0 + *depth as f32 * 16.0))
                .children(|ui| {
                    if *empty {
                        ui.text("").w(16.0);
                        let open_ch = if *array { "[" } else { "{" };
                        let close_ch = if *array { "]" } else { "}" };
                        let _ = ui
                            .rich_text(|rt| {
                                if let Some(key) = key {
                                    push_key(rt, key, &theme);
                                }
                                rt.text(format!("{open_ch}{close_ch}")).mono();
                            })
                            .text_size(11.0);
                    } else {
                        let label = t(
                            lang,
                            if *open {
                                TextKey::Collapse
                            } else {
                                TextKey::Expand
                            },
                        );
                        if ui
                            .button("")
                            .icon(icons::icon_source(
                                if *open { "ChevronDown" } else { "ChevronRight" },
                                muted,
                            ))
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(label)
                            .aria_label(label)
                            .clicked()
                        {
                            actions.push(PanelAction::TogglePath(path.clone()));
                        }
                        let open_ch = if *array { "[" } else { "{" };
                        let close_ch = if *array { "]" } else { "}" };
                        let _ = ui
                            .rich_text(|rt| {
                                if let Some(key) = key {
                                    push_key(rt, key, &theme);
                                }
                                rt.text(open_ch).mono();
                                if !*open {
                                    rt.text(" ").mono().muted();
                                    rt.text(summary.clone()).mono().muted();
                                    rt.text(close_ch).mono();
                                    if *trailing_comma {
                                        rt.text(",").mono();
                                    }
                                }
                            })
                            .text_size(11.0);
                    }
                });
        }
        TreeRow::Primitive {
            path,
            depth,
            key,
            primitive,
            trailing_comma,
        } => {
            let override_value = overrides.get(path);
            ui.container(base.pl(8.0 + *depth as f32 * 16.0))
                .children(|ui| {
                    ui.text("").w(16.0);
                    let clicked = ui
                        .rich_text(|rt| {
                            if let Some(key) = key {
                                push_key(rt, key, &theme);
                            }
                            push_primitive(rt, path, primitive, override_value, &theme);
                            if *trailing_comma {
                                rt.text(",").mono();
                            }
                        })
                        .text_size(11.0)
                        .clicked_key();
                    if let Some(key) = clicked
                        && let Some(path) = key.strip_prefix("str:")
                    {
                        actions.push(PanelAction::ToggleString(path.to_owned()));
                    }
                });
        }
        TreeRow::Close { depth, array } => {
            ui.container(base.pl(8.0 + *depth as f32 * 16.0))
                .children(|ui| {
                    ui.text("").w(16.0);
                    ui.text(if *array { "]" } else { "}" })
                        .mono()
                        .text_size(11.0);
                });
        }
        TreeRow::More {
            path,
            depth,
            remaining,
        } => {
            ui.container(base.pl(8.0 + *depth as f32 * 16.0))
                .children(|ui| {
                    ui.text("").w(16.0);
                    let count = format_compact_number(*remaining as f64, props.number_locale);
                    let tip = t(lang, TextKey::LoadMore).to_owned();
                    if ui
                        .button(format!("... +{count}"))
                        .link()
                        .small()
                        .tooltip(tip)
                        .clicked()
                    {
                        actions.push(PanelAction::MoreChildren(path.clone()));
                    }
                });
        }
    }
}

fn push_primitive(
    rt: &mut RichTextUi<'_, '_, String>,
    path: &str,
    primitive: &LogBodyPrimitiveInfo,
    override_value: Option<&LogBodyStringResult>,
    theme: &cpui::Theme,
) {
    match primitive.kind {
        LogBodyPrimitiveKind::String => match override_value {
            Some(result) => {
                rt.text(result.display.clone())
                    .mono()
                    .text_color(theme.success);
                if result.truncated {
                    rt.text(format!(" ({})", "truncated")).mono().muted();
                }
            }
            None => {
                rt.text(primitive.display.clone())
                    .mono()
                    .text_color(theme.success);
                if primitive.truncated {
                    let shown = primitive.display.encode_utf16().count();
                    let more = primitive.full_length.saturating_sub(shown);
                    rt.link(format!("… (+{more})"), format!("str:{path}"))
                        .mono()
                        .text_color(theme.muted_foreground);
                }
            }
        },
        LogBodyPrimitiveKind::Number => {
            rt.text(primitive.display.clone())
                .mono()
                .text_color(theme.warning);
        }
        LogBodyPrimitiveKind::Boolean => {
            rt.text(primitive.display.clone())
                .mono()
                .text_color(theme.accent);
        }
        LogBodyPrimitiveKind::Null => {
            rt.text("null").mono().text_color(theme.muted_foreground);
        }
        LogBodyPrimitiveKind::Other => {
            rt.text(primitive.display.clone()).mono();
        }
    }
}

fn highlight_line(ui: &mut Ui<'_>, line: &str, query: &str, theme: &cpui::Theme) {
    if line.is_empty() {
        ui.text(" ".to_owned()).mono().text_size(11.0);
        return;
    }
    let normalized = query.trim().to_lowercase();
    if normalized.is_empty() {
        ui.text(line.to_owned())
            .mono()
            .text_size(11.0)
            .selectable()
            .w_fill();
        return;
    }
    let segments = highlight_segments(line, &normalized);
    let _ = ui
        .rich_text::<String>(|rt| {
            for (text, matched) in &segments {
                if *matched {
                    rt.text((*text).to_owned())
                        .mono()
                        .bg(theme.warning.alpha(0.35))
                        .font_weight(FontWeight::SEMIBOLD);
                } else {
                    rt.text((*text).to_owned()).mono();
                }
            }
        })
        .text_size(11.0)
        .w_fill();
}

fn highlight_segments<'a>(line: &'a str, normalized: &str) -> Vec<(&'a str, bool)> {
    if normalized.is_empty() {
        return vec![(line, false)];
    }
    let lower = line.to_lowercase();
    // 小写化改变字节长度时（少数字符扩展）放弃高亮，仍显示整行。
    if lower.len() != line.len() {
        return vec![(line, false)];
    }
    let mut segments = Vec::new();
    let mut index = 0usize;
    while index < line.len() {
        if let Some(found) = lower[index..].find(normalized) {
            let start = index + found;
            let end = start + normalized.len();
            if start > index {
                segments.push((&line[index..start], false));
            }
            segments.push((&line[start..end], true));
            index = end;
        } else {
            segments.push((&line[index..], false));
            break;
        }
    }
    if segments.is_empty() {
        segments.push((line, false));
    }
    segments
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use wr_viewmodel::dto::logs::RequestLogBody;

    fn body_from(text: &str) -> Arc<RequestLogBody> {
        Arc::new(RequestLogBody {
            encoding: "utf8".to_owned(),
            size_bytes: text.encode_utf16().count() as i64,
            text: text.to_owned(),
            ..Default::default()
        })
    }

    fn sync_panel(panel: &mut LogBodyPanelState, service: &mut LogBodyService, text: &str) {
        let body = body_from(text);
        let key = log_body_cache_key(Some(body.as_ref()));
        panel.sync(service, Some(key), Some(&body), Duration::ZERO);
    }

    fn noop_props() -> LogBodyProps<'static> {
        LogBodyProps {
            lang: Lang::Zh,
            number_locale: NumberUnitLocale::ZhCn,
            title: "请求正文",
            subtitle: None,
            subtitle_error: false,
            hide_toolbar_search: false,
        }
    }

    #[test]
    fn service_worker_parses_off_thread_and_drains_via_queue() {
        // 512KB 正文：请求调用立即返回（不阻塞主线程），结果稍后由队列取回。
        let items: Vec<Value> = (0..4500)
            .map(|i| json!({"i": i, "text": "填充文本 abcdef".repeat(6)}))
            .collect();
        let text = json!({"messages": items}).to_string();
        assert!(text.len() > 512 * 1024, "样本应超过 512KB: {}", text.len());
        let body = body_from(&text);
        let key = log_body_cache_key(Some(body.as_ref()));
        let mut service = LogBodyService::with_worker();
        let started = std::time::Instant::now();
        service.request(LogBodyRequest::Format {
            key: key.clone(),
            body: Box::new((*body).clone()),
        });
        assert!(
            started.elapsed() < Duration::from_millis(50),
            "请求入队不应阻塞主线程: {:?}",
            started.elapsed()
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let mut formatted = None;
        while std::time::Instant::now() < deadline && formatted.is_none() {
            for response in service.drain() {
                if let LogBodyResponse::Formatted { key: got, meta } = response
                    && got == key
                {
                    formatted = Some(meta);
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let meta = formatted.expect("后台解析应回传结果");
        assert!(meta.root.is_some());
        // 大文档（>160K 字符）不自动全展开。
        assert!(!meta.initial_expanded);
    }

    #[test]
    fn tree_builds_lazy_children_and_load_more_and_long_string_override() {
        let items: Vec<Value> = (0..200).map(|i| json!(i)).collect();
        let long = "x".repeat(300);
        let text = json!({"items": items, "long": long}).to_string();
        let mut service = LogBodyService::sync();
        let mut panel = LogBodyPanelState::new();
        sync_panel(&mut panel, &mut service, &text);
        // 小文档自动展开（≤400 条目）：根 + items 容器全部展开；items 首批 80 + More。
        assert!(panel.is_ready());
        assert!(panel.show_json_tree());
        let rows = panel.rows.clone();
        assert!(
            rows.iter()
                .any(|row| matches!(row, TreeRow::More { remaining: 120, .. })),
            "首批 80 条后应有加载更多"
        );
        // 初始 rows 由 sync 内部 rebuild 生成，状态同步。
        assert!(panel.visible_expanded() >= 2);
        // 长字符串截断 + 展开（经后台 StringAt）。
        let string_row = rows
            .iter()
            .find_map(|row| match row {
                TreeRow::Primitive {
                    path, primitive, ..
                } if path == "$/long" => Some(primitive.clone()),
                _ => None,
            })
            .expect("long 字段行");
        assert!(string_row.truncated);
        panel.apply_actions(
            &mut service,
            panel.key.clone().as_deref(),
            &[PanelAction::ToggleString("$/long".to_owned())],
        );
        panel.sync(&mut service, panel.key.clone(), None, Duration::ZERO);
        let override_value = panel.string_overrides.get("$/long").expect("完整字符串");
        assert!(!override_value.truncated);
        assert!(override_value.display.len() > 300);
        // 加载更多：200 条 → 二批 160 + 三批 200 后不再有 More。
        panel.apply_actions(
            &mut service,
            panel.key.clone().as_deref(),
            &[PanelAction::MoreChildren("$/items".to_owned())],
        );
        // 同步模式下请求已入队，用内部 drain 推进。
        let _ = panel.drain(&mut service);
        panel.apply_actions(
            &mut service,
            panel.key.clone().as_deref(),
            &[PanelAction::MoreChildren("$/items".to_owned())],
        );
        let _ = panel.drain(&mut service);
        panel.rows_dirty = true;
        panel.rebuild_rows_if_dirty();
        assert!(
            !panel
                .rows
                .iter()
                .any(|row| matches!(row, TreeRow::More { .. })),
            "全部加载后不再显示加载更多"
        );
        // 全部折叠：只剩根容器行（折叠态）。
        panel.apply_actions(
            &mut service,
            panel.key.clone().as_deref(),
            &[PanelAction::CollapseAll],
        );
        panel.rows_dirty = true;
        panel.rebuild_rows_if_dirty();
        assert_eq!(panel.row_count(), 1);
    }

    #[test]
    fn non_json_body_filter_applies_debounce_and_l3_empty_query_does_not_pollute_cache() {
        let text = "alpha\nbeta needle\ngamma needle";
        let mut service = LogBodyService::sync();
        let mut panel = LogBodyPanelState::new();
        sync_panel(&mut panel, &mut service, text);
        // 非 JSON：树模式关闭，空查询立即得到全文（L3 修复的关键前置）。
        assert!(!panel.show_json_tree());
        let initial = panel.filter_result.clone().expect("过滤结果");
        assert!(initial.matched);
        assert_eq!(initial.lines.len(), 3);
        // 输入查询：防抖 120ms 内不发请求。
        panel.query = "needle".to_owned();
        panel.filter_applied = None;
        panel.filter_result = None;
        panel.sync(
            &mut service,
            panel.key.clone(),
            None,
            Duration::from_millis(10),
        );
        assert!(panel.filter_result.is_none(), "防抖未到不触发过滤");
        assert!(panel.filter_deadline.is_some());
        panel.sync(
            &mut service,
            panel.key.clone(),
            None,
            Duration::from_millis(200),
        );
        let filtered = panel.filter_result.clone().expect("防抖后过滤结果");
        assert!(filtered.matched);
        assert_eq!(filtered.lines, vec!["beta needle", "gamma needle"]);
        // 清空查询回到全文行，再搜仍能命中（L3）。
        panel.query.clear();
        panel.sync(
            &mut service,
            panel.key.clone(),
            None,
            Duration::from_millis(210),
        );
        assert_eq!(panel.filter_result.as_ref().unwrap().lines.len(), 3);
        panel.query = "alpha".to_owned();
        panel.sync(
            &mut service,
            panel.key.clone(),
            None,
            Duration::from_millis(400),
        );
        assert!(
            panel.filter_deadline.is_some(),
            "非空查询重新进入 120ms 防抖"
        );
        panel.sync(
            &mut service,
            panel.key.clone(),
            None,
            Duration::from_millis(600),
        );
        let alpha = panel.filter_result.clone().expect("再次过滤");
        assert_eq!(alpha.lines, vec!["alpha"]);
        // 无匹配行。
        panel.query = "nothing-here".to_owned();
        panel.sync(
            &mut service,
            panel.key.clone(),
            None,
            Duration::from_millis(700),
        );
        panel.sync(
            &mut service,
            panel.key.clone(),
            None,
            Duration::from_millis(900),
        );
        assert!(!panel.filter_result.as_ref().unwrap().matched);
    }

    #[test]
    fn prefer_text_body_reveals_full_content_and_still_filters() {
        let text = json!({"a": "needle value", "b": 1}).to_string();
        let mut service = LogBodyService::sync();
        let mut panel = LogBodyPanelState::new();
        sync_panel(&mut panel, &mut service, &text);
        assert!(panel.show_json_tree());
        panel.apply_actions(
            &mut service,
            panel.key.clone().as_deref(),
            &[PanelAction::TogglePreferText],
        );
        panel.sync(&mut service, panel.key.clone(), None, Duration::ZERO);
        assert!(!panel.show_json_tree());
        let full = panel.filter_result.clone().expect("全文过滤结果");
        assert!(full.matched);
        assert!(
            full.lines
                .iter()
                .any(|line| line.contains("\"needle value\""))
        );
        // 「查看完整内容」之后仍可筛出结果（L3）。
        panel.query = "needle".to_owned();
        panel.sync(
            &mut service,
            panel.key.clone(),
            None,
            Duration::from_millis(10),
        );
        panel.sync(
            &mut service,
            panel.key.clone(),
            None,
            Duration::from_millis(500),
        );
        let hit = panel.filter_result.clone().expect("过滤结果");
        assert!(hit.matched, "全文模式下应能筛出 needle");
        assert!(hit.lines.iter().any(|line| line.contains("needle")));
    }

    #[test]
    fn highlight_segments_marks_case_insensitive_matches() {
        let segments = highlight_segments("Hello NEEDLE world needle", "needle");
        assert_eq!(
            segments,
            vec![
                ("Hello ", false),
                ("NEEDLE", true),
                (" world ", false),
                ("needle", true)
            ]
        );
        assert_eq!(
            highlight_segments("no match", "xyz"),
            vec![("no match", false)]
        );
    }

    #[test]
    fn props_placeholder_compiles() {
        let _ = noop_props();
    }
}
