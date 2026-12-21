use super::rows::build_rows;
use super::service::{LogBodyRequest, LogBodyResponse};
use super::*;

// ---------------------------------------------------------------------------
// 面板状态
// ---------------------------------------------------------------------------

/// 树行的派生形态（由 `build_rows` 生成，状态变化时重建）。
#[derive(Clone, Debug)]
pub(super) enum TreeRow {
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

pub(super) enum PanelAction {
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
    pub(super) key: Option<String>,
    pub(super) view: Option<LogBodyViewMeta>,
    pub(super) format_requested: bool,
    pub(super) initial_expand_pending: bool,
    pub(super) expand_all_inflight: bool,
    pub(super) discard_expand_all: bool,
    pub(super) expanded_paths: BTreeSet<String>,
    pub(super) children_cache: HashMap<String, LogBodyChildrenBatch>,
    pub(super) pending_children: BTreeSet<String>,
    /// 每个容器已请求的批数（1 起始）。
    pub(super) batches: HashMap<String, usize>,
    pub(super) string_overrides: HashMap<String, LogBodyStringResult>,
    pub(super) pending_strings: BTreeSet<String>,
    pub(super) filter_result: Option<LogBodyFilterResult>,
    pub(super) filter_applied: Option<String>,
    pub(super) filter_deadline: Option<Duration>,
    /// 查询框文本（响应 tab 的工具栏与面板共用同一份）。
    pub query: String,
    pub prefer_text_body: bool,
    pub fullscreen_open: bool,
    pub copied: Option<CopiedFeedback>,
    pub(super) rows: Vec<TreeRow>,
    pub(super) rows_dirty: bool,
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

    pub(super) fn sync(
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

    pub(super) fn issue(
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

    pub(super) fn drain(&mut self, service: &mut LogBodyService) -> bool {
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

    pub(super) fn apply_actions(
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

    pub(super) fn rebuild_rows_if_dirty(&mut self) {
        if !self.rows_dirty {
            return;
        }
        self.rows_dirty = false;
        self.rows = match self.view.as_ref() {
            Some(view) => build_rows(view, &self.expanded_paths, &self.children_cache),
            None => Vec::new(),
        };
    }
}
