//! 日志正文查看器的纯逻辑层（移植
//! `pages/home/components/shared/log-body-core.ts`）。
//!
//! 主线程/Worker 只接收「虚拟化后的节点树」（按路径懒取，每批 ≤ 80 条），
//! 大 payload 的解析/聚合/行过滤都不在渲染路径里做。**L3 修正**：空查询不再
//! 把空 `lower_lines` 写进缓存（此前空查询之后再非空查询恒无匹配）。

use std::collections::BTreeMap;

use serde_json::Value;

use crate::dto::logs::RequestLogBody;

use super::format::{
    FormattedLogBody, decode_uri_component, format_log_body_view, is_json_container,
    js_number_string, json_child_path, utf16_len, utf16_prefix,
};

/// 每批子条目上限（`logBodyChildEntryLimit`）。
pub const LOG_BODY_CHILD_ENTRY_LIMIT: usize = 80;
/// 长字符串折叠截断长度（`logBodyLongStringLimit`）。
pub const LOG_BODY_LONG_STRING_LIMIT: usize = 240;
/// 完整字符串展示上限（1MiB，`logBodyFullStringCap`）。
pub const LOG_BODY_FULL_STRING_CAP: usize = 1024 * 1024;
/// 全文过滤行上限（`logBodyFilterLineCap`）。
pub const LOG_BODY_FILTER_LINE_CAP: usize = 2000;
/// 自动展开的正文文本上限（160K 字符，`logBodyAutoExpandTextLimit`）。
pub const LOG_BODY_AUTO_EXPAND_TEXT_LIMIT: usize = 160 * 1024;
/// 自动展开的条目上限（`logBodyAutoExpandEntryLimit`）。
pub const LOG_BODY_AUTO_EXPAND_ENTRY_LIMIT: usize = 400;
/// 手动「全部展开」的容器上限（`logBodyExpandAllContainerCap`）。
pub const LOG_BODY_EXPAND_ALL_CONTAINER_CAP: usize = 2000;

/// 原始值类型（`LogBodyPrimitiveKind`）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LogBodyPrimitiveKind {
    String,
    Number,
    Boolean,
    Null,
    #[default]
    Other,
}

impl LogBodyPrimitiveKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Number => "number",
            Self::Boolean => "boolean",
            Self::Null => "null",
            Self::Other => "other",
        }
    }
}

impl PartialEq<&str> for LogBodyPrimitiveKind {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<LogBodyPrimitiveKind> for &str {
    fn eq(&self, other: &LogBodyPrimitiveKind) -> bool {
        *self == other.as_str()
    }
}

/// 原始值描述（`LogBodyPrimitiveInfo`）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LogBodyPrimitiveInfo {
    pub display: String,
    pub kind: LogBodyPrimitiveKind,
    /// display 相对完整序列化串被截断（仅 string）；完整串可经 [`string_at`] 取回。
    pub truncated: bool,
    /// string：完整 `JSON.stringify` 后的长度（供 `(+N)` 标注）；其余 0。
    pub full_length: usize,
}

/// 容器描述（`LogBodyContainerInfo`）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LogBodyContainerInfo {
    pub array: bool,
    pub count: usize,
    /// 折叠态预览文本，与旧实现同形：`Array(n)` / `Object(n)` / `Object(80+)`。
    pub summary: String,
}

/// 值描述（`LogBodyValueDescriptor`）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LogBodyValueDescriptor {
    pub container: Option<LogBodyContainerInfo>,
    pub primitive: Option<LogBodyPrimitiveInfo>,
}

/// 子条目键类型（`LogBodyNodeEntry.kind`）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LogBodyEntryKind {
    #[default]
    Index,
    Key,
}

impl LogBodyEntryKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Index => "index",
            Self::Key => "key",
        }
    }
}

impl PartialEq<&str> for LogBodyEntryKind {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<LogBodyEntryKind> for &str {
    fn eq(&self, other: &LogBodyEntryKind) -> bool {
        *self == other.as_str()
    }
}

/// 子条目节点（`LogBodyNodeEntry`）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LogBodyNodeEntry {
    pub path: String,
    pub key: String,
    pub kind: LogBodyEntryKind,
    pub container: Option<LogBodyContainerInfo>,
    pub primitive: Option<LogBodyPrimitiveInfo>,
}

/// 子条目批次（`LogBodyChildrenBatch`）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LogBodyChildrenBatch {
    pub entries: Vec<LogBodyNodeEntry>,
    pub total: usize,
    pub has_more: bool,
}

/// 正文视图元信息（`LogBodyViewMeta`）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LogBodyViewMeta {
    pub text: String,
    /// json 解析成功时为根节点描述（容器或原始值）；非 JSON 正文为 `None`。
    pub root: Option<LogBodyValueDescriptor>,
    /// 小文档自动展开根节点（镜像旧 createInitialVisibleJsonPaths 语义）。
    pub initial_expanded: bool,
}

/// 正文视图（`LogBodyView`）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LogBodyView {
    pub json: Option<Value>,
    pub text: String,
    pub root: Option<LogBodyValueDescriptor>,
    pub initial_expanded: bool,
}

/// 全部展开结果（`LogBodyExpandAllResult`）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LogBodyExpandAllResult {
    pub container_paths: Vec<String>,
    pub batches: BTreeMap<String, LogBodyChildrenBatch>,
}

/// 完整字符串读取结果（`LogBodyStringResult`）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LogBodyStringResult {
    pub display: String,
    pub truncated: bool,
}

/// 全文过滤结果（`LogBodyFilterResult`）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LogBodyFilterResult {
    pub lines: Vec<String>,
    pub matched: bool,
    pub total_matched: usize,
    pub capped: bool,
}

/// 全文过滤缓存（`filterLogBodyLines` 的 cache 参数）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LogBodyFilterCache {
    pub lines: Option<Vec<String>>,
    pub lower_lines: Option<Vec<String>>,
}

/// `createLogBodyView`：解析正文并生成根级描述与自动展开判定。
pub fn create_log_body_view(body: Option<&RequestLogBody>) -> LogBodyView {
    let base = format_log_body_view(body);
    let root = base.json.as_ref().map(describe_value);
    let initial_expanded = compute_initial_expanded(&base);
    LogBodyView {
        json: base.json,
        text: base.text,
        root,
        initial_expanded,
    }
}

fn compute_initial_expanded(base: &FormattedLogBody) -> bool {
    let Some(json) = base.json.as_ref() else {
        return false;
    };
    if !is_json_container(json) {
        return false;
    }
    if utf16_len(&base.text) > LOG_BODY_AUTO_EXPAND_TEXT_LIMIT {
        return false;
    }
    count_all_entries(json) <= LOG_BODY_AUTO_EXPAND_ENTRY_LIMIT
}

/// `describeValue`：容器给出统计摘要，原始值给出截断后的展示。
pub fn describe_value(value: &Value) -> LogBodyValueDescriptor {
    if is_json_container(value) {
        let array = value.is_array();
        let count = count_all_entries(value);
        let summary = if array {
            let length = value.as_array().map(Vec::len).unwrap_or(0);
            format!("Array({length})")
        } else if count > LOG_BODY_CHILD_ENTRY_LIMIT {
            format!("Object({LOG_BODY_CHILD_ENTRY_LIMIT}+)")
        } else {
            format!("Object({count})")
        };
        LogBodyValueDescriptor {
            container: Some(LogBodyContainerInfo {
                array,
                count,
                summary,
            }),
            primitive: None,
        }
    } else {
        LogBodyValueDescriptor {
            container: None,
            primitive: Some(describe_primitive(value)),
        }
    }
}

fn describe_primitive(value: &Value) -> LogBodyPrimitiveInfo {
    match value {
        Value::String(_) => {
            let serialized = serde_json::to_string(value).unwrap_or_default();
            let full_length = utf16_len(&serialized);
            let truncated = full_length > LOG_BODY_LONG_STRING_LIMIT;
            let display = if truncated {
                utf16_prefix(&serialized, LOG_BODY_LONG_STRING_LIMIT).to_owned()
            } else {
                serialized
            };
            LogBodyPrimitiveInfo {
                display,
                kind: LogBodyPrimitiveKind::String,
                truncated,
                full_length,
            }
        }
        Value::Number(number) => LogBodyPrimitiveInfo {
            display: js_number_string(number),
            kind: LogBodyPrimitiveKind::Number,
            truncated: false,
            full_length: 0,
        },
        Value::Bool(flag) => LogBodyPrimitiveInfo {
            display: flag.to_string(),
            kind: LogBodyPrimitiveKind::Boolean,
            truncated: false,
            full_length: 0,
        },
        Value::Null => LogBodyPrimitiveInfo {
            display: "null".to_owned(),
            kind: LogBodyPrimitiveKind::Null,
            truncated: false,
            full_length: 0,
        },
        other => LogBodyPrimitiveInfo {
            display: js_value_display(other),
            kind: LogBodyPrimitiveKind::Other,
            truncated: false,
            full_length: 0,
        },
    }
}

fn js_value_display(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => js_number_string(number),
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .map(|item| {
                if item.is_null() {
                    String::new()
                } else {
                    js_value_display(item)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

fn count_all_entries(value: &Value) -> usize {
    match value {
        Value::Array(items) => items.len(),
        Value::Object(map) => map.len(),
        _ => 0,
    }
}

fn container_entries(value: &Value, limit: usize) -> Vec<(String, &Value)> {
    match value {
        Value::Array(items) => {
            let count = items.len().min(limit);
            (0..count)
                .filter_map(|index| items.get(index).map(|child| (index.to_string(), child)))
                .collect()
        }
        Value::Object(map) => map
            .iter()
            .take(limit)
            .map(|(key, child)| (key.clone(), child))
            .collect(),
        _ => Vec::new(),
    }
}

fn resolve_json_path<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    let mut current = root;
    for raw_segment in path.split('/').skip(1) {
        if !is_json_container(current) {
            return None;
        }
        let segment = decode_uri_component(raw_segment)?;
        current = match current {
            Value::Array(items) => {
                let index = if segment.is_empty() {
                    0
                } else {
                    segment.parse::<usize>().ok()?
                };
                items.get(index)?
            }
            Value::Object(map) => map.get(&segment)?,
            _ => return None,
        };
    }
    Some(current)
}

/// `childrenBatchAt`：按路径懒取一批子条目（默认上限 80，由调用方给出）。
pub fn children_batch_at(json: &Value, path: &str, limit: usize) -> LogBodyChildrenBatch {
    let Some(value) = resolve_json_path(json, path) else {
        return LogBodyChildrenBatch::default();
    };
    if !is_json_container(value) {
        return LogBodyChildrenBatch::default();
    }
    let total = count_all_entries(value);
    let kind = if value.is_array() {
        LogBodyEntryKind::Index
    } else {
        LogBodyEntryKind::Key
    };
    let entries = container_entries(value, limit)
        .into_iter()
        .map(|(key, child)| {
            let descriptor = describe_value(child);
            LogBodyNodeEntry {
                path: json_child_path(path, &key),
                key,
                kind,
                container: descriptor.container,
                primitive: descriptor.primitive,
            }
        })
        .collect::<Vec<_>>();
    let has_more = total > entries.len();
    LogBodyChildrenBatch {
        entries,
        total,
        has_more,
    }
}

/// `expandAllPaths`：按深度优先顺序展开所有容器（受 `container_cap` 保护）。
pub fn expand_all_paths(
    json: &Value,
    limit: usize,
    container_cap: usize,
) -> LogBodyExpandAllResult {
    let mut container_paths = Vec::new();
    let mut batches = BTreeMap::new();
    if !is_json_container(json) {
        return LogBodyExpandAllResult {
            container_paths,
            batches,
        };
    }
    let mut stack: Vec<(String, &Value)> = vec![("$".to_owned(), json)];
    while let Some((path, current)) = stack.pop() {
        if container_paths.len() >= container_cap {
            break;
        }
        if !is_json_container(current) {
            continue;
        }
        container_paths.push(path.clone());
        let batch = children_batch_at(json, &path, limit);
        for entry in &batch.entries {
            if container_paths.len() >= container_cap {
                break;
            }
            if entry.container.is_some()
                && let Some(child) = resolve_json_path(json, &entry.path)
            {
                stack.push((entry.path.clone(), child));
            }
        }
        batches.insert(path, batch);
    }
    LogBodyExpandAllResult {
        container_paths,
        batches,
    }
}

/// `stringAt`：取路径处的完整字符串（超 1MiB 截断并加 `…`）。
pub fn string_at(json: &Value, path: &str) -> LogBodyStringResult {
    match resolve_json_path(json, path) {
        Some(value @ Value::String(_)) => {
            let serialized = serde_json::to_string(value).unwrap_or_default();
            if utf16_len(&serialized) > LOG_BODY_FULL_STRING_CAP {
                LogBodyStringResult {
                    display: format!("{}…", utf16_prefix(&serialized, LOG_BODY_FULL_STRING_CAP)),
                    truncated: true,
                }
            } else {
                LogBodyStringResult {
                    display: serialized,
                    truncated: false,
                }
            }
        }
        Some(value) => LogBodyStringResult {
            display: describe_primitive(value).display,
            truncated: false,
        },
        None => LogBodyStringResult {
            display: "undefined".to_owned(),
            truncated: false,
        },
    }
}

impl LogBodyStringResult {
    fn empty() -> Self {
        Self {
            display: String::new(),
            truncated: false,
        }
    }
}

/// `filterLogBodyLines`：全文按行过滤（大小写不敏感，最多 2000 行）。
///
/// **L3 修正**：缓存里的 `lower_lines` 只在非空查询时计算；空查询不写入空的
/// `lower_lines`，非空查询发现既有 `lower_lines` 为空但 `lines` 非空（或长度
/// 不一致）时重算，避免「先空查询再非空查询恒无匹配」。
pub fn filter_log_body_lines(
    text: &str,
    query: &str,
    cache: Option<&mut LogBodyFilterCache>,
) -> LogBodyFilterResult {
    let normalized = query.trim().to_lowercase();
    let Some(cache) = cache else {
        let lines = split_filter_lines(text);
        if normalized.is_empty() {
            return empty_query_result(&lines);
        }
        let lower_lines: Vec<String> = lines.iter().map(|line| line.to_lowercase()).collect();
        return match_filter_lines(&lines, &lower_lines, &normalized);
    };

    if cache.lines.is_none() {
        cache.lines = Some(split_filter_lines(text));
    }
    if normalized.is_empty() {
        let lines = cache.lines.as_deref().unwrap_or(&[]);
        return empty_query_result(lines);
    }

    let needs_recompute = match (cache.lines.as_deref(), cache.lower_lines.as_deref()) {
        (Some(lines), Some(lower)) => {
            lower.len() != lines.len() || (lower.is_empty() && !lines.is_empty())
        }
        _ => true,
    };
    if needs_recompute {
        let lower_lines = cache
            .lines
            .as_deref()
            .map(|lines| lines.iter().map(|line| line.to_lowercase()).collect())
            .unwrap_or_default();
        cache.lower_lines = Some(lower_lines);
    }
    let lines = cache.lines.as_deref().unwrap_or(&[]);
    let lower_lines = cache.lower_lines.as_deref().unwrap_or(&[]);
    match_filter_lines(lines, lower_lines, &normalized)
}

fn split_filter_lines(text: &str) -> Vec<String> {
    text.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line).to_owned())
        .collect()
}

fn empty_query_result(lines: &[String]) -> LogBodyFilterResult {
    LogBodyFilterResult {
        lines: lines
            .iter()
            .take(LOG_BODY_FILTER_LINE_CAP)
            .cloned()
            .collect(),
        matched: true,
        total_matched: lines.len(),
        capped: lines.len() > LOG_BODY_FILTER_LINE_CAP,
    }
}

fn match_filter_lines(
    lines: &[String],
    lower_lines: &[String],
    normalized: &str,
) -> LogBodyFilterResult {
    let mut matched = Vec::new();
    for (index, lower) in lower_lines.iter().enumerate() {
        if lower.contains(normalized) {
            if let Some(line) = lines.get(index) {
                matched.push(line.clone());
            }
            if matched.len() >= LOG_BODY_FILTER_LINE_CAP {
                break;
            }
        }
    }
    let capped = matched.len() >= LOG_BODY_FILTER_LINE_CAP;
    LogBodyFilterResult {
        matched: !matched.is_empty(),
        total_matched: matched.len(),
        capped,
        lines: matched,
    }
}

#[derive(Debug)]
struct LogBodyCacheItem {
    view: LogBodyView,
    filter_cache: LogBodyFilterCache,
}

/// Worker 与同步回退共用的按 key 缓存（LRU）。持有解析后的 json、格式化
/// 文本与懒生成的行数组。
#[derive(Debug, Default)]
pub struct LogBodyCache {
    limit: usize,
    items: Vec<(String, LogBodyCacheItem)>,
}

impl LogBodyCache {
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            items: Vec::new(),
        }
    }

    pub fn format(&mut self, key: &str, body: Option<&RequestLogBody>) -> LogBodyView {
        if let Some(position) = self.items.iter().position(|(existing, _)| existing == key) {
            let entry = self.items.remove(position);
            let view = entry.1.view.clone();
            self.items.push(entry);
            return view;
        }
        let view = create_log_body_view(body);
        let item = LogBodyCacheItem {
            view: view.clone(),
            filter_cache: LogBodyFilterCache::default(),
        };
        self.items.push((key.to_owned(), item));
        while self.items.len() > self.limit {
            self.items.remove(0);
        }
        view
    }

    pub fn children(&self, key: &str, path: &str) -> LogBodyChildrenBatch {
        self.children_limit(key, path, LOG_BODY_CHILD_ENTRY_LIMIT)
    }

    /// 取某容器前 `limit` 条子项（U7 加载更多：已展开 k 批时取 `(k + 1) * 80` 条，
    /// 返回的 `entries` 是累计前若干条，`has_more` 仍按 `total > entries.len()` 判定）。
    pub fn children_limit(&self, key: &str, path: &str, limit: usize) -> LogBodyChildrenBatch {
        let Some(item) = self.item(key) else {
            return LogBodyChildrenBatch::default();
        };
        let json = item.view.json.as_ref().unwrap_or(&Value::Null);
        children_batch_at(json, path, limit)
    }

    pub fn expand_all(&self, key: &str) -> LogBodyExpandAllResult {
        let Some(item) = self.item(key) else {
            return LogBodyExpandAllResult::default();
        };
        let json = item.view.json.as_ref().unwrap_or(&Value::Null);
        expand_all_paths(
            json,
            LOG_BODY_CHILD_ENTRY_LIMIT,
            LOG_BODY_EXPAND_ALL_CONTAINER_CAP,
        )
    }

    pub fn string_at(&self, key: &str, path: &str) -> LogBodyStringResult {
        let Some(item) = self.item(key) else {
            return LogBodyStringResult::empty();
        };
        let json = item.view.json.as_ref().unwrap_or(&Value::Null);
        string_at(json, path)
    }

    pub fn filter(&mut self, key: &str, query: &str) -> LogBodyFilterResult {
        let Some(position) = self.items.iter().position(|(existing, _)| existing == key) else {
            return LogBodyFilterResult::default();
        };
        let (_, item) = &mut self.items[position];
        let LogBodyCacheItem { view, filter_cache } = item;
        filter_log_body_lines(&view.text, query, Some(filter_cache))
    }

    pub fn forget(&mut self, key: &str) {
        self.items.retain(|(existing, _)| existing != key);
    }

    /// 释放全部解析缓存（切换详情/空闲回收时调用）。
    pub fn clear(&mut self) {
        self.items = Vec::new();
    }

    fn item(&self, key: &str) -> Option<&LogBodyCacheItem> {
        self.items
            .iter()
            .find(|(existing, _)| existing == key)
            .map(|(_, item)| item)
    }
}
