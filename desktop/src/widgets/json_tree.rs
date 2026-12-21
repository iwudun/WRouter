//! 尝试卡内嵌的轻量 JSON 树（P9 方案 §13.1，`JsonTreePane`）：同步渲染、
//! 受控展开集、每容器分批 80 条，末尾提供可点的「加载更多」（修 U7）、
//! 长字符串 240 字符截断可就地展开、全部展开容器上限 2000。
//!
//! 与正文查看器（[`super::log_body`]）职责不同：这里体量小、不用后台解析、
//! 同步绘制并保留完整无障碍文本；正文查看器负责懒加载与虚拟化。

use std::collections::{BTreeSet, HashMap};

use cpui::{RichTextUi, Ui};
use serde_json::Value;
use wr_viewmodel::dto::logs::RequestLogBody;
use wr_viewmodel::logs::{
    LOG_BODY_CHILD_ENTRY_LIMIT, LOG_BODY_EXPAND_ALL_CONTAINER_CAP, LOG_BODY_LONG_STRING_LIMIT,
    format_log_body_view, is_json_container,
};

use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

/// 控件内嵌树的最大高度（旧 `max-h-[420px]`）。
pub const JSON_TREE_MAX_HEIGHT: f32 = 420.0;

/// 与 `LogJsonPanel` 相同的正文解析口径：完整 JSON → SSE 聚合 → 截断部分树恢复。
pub fn parse_pane_value(text: &str) -> Option<Value> {
    if text.is_empty() {
        return None;
    }
    let body = RequestLogBody {
        encoding: "utf8".to_owned(),
        size_bytes: text.encode_utf16().count() as i64,
        text: text.to_owned(),
        ..Default::default()
    };
    format_log_body_view(Some(&body)).json
}

fn child_path(parent: &str, key: &str) -> String {
    if parent.is_empty() {
        key.to_owned()
    } else {
        format!("{parent}\u{1f}{key}")
    }
}

/// `jsonTreeContainerPaths`：全部容器路径（先根后子、根为 `""`，上限 2000）。
pub fn container_paths(value: &Value) -> Vec<String> {
    let mut paths = Vec::new();
    fn walk(path: String, value: &Value, paths: &mut Vec<String>) {
        if paths.len() >= LOG_BODY_EXPAND_ALL_CONTAINER_CAP || !is_json_container(value) {
            return;
        }
        paths.push(path.clone());
        match value {
            Value::Array(items) => {
                for (index, item) in items.iter().enumerate() {
                    if paths.len() >= LOG_BODY_EXPAND_ALL_CONTAINER_CAP {
                        break;
                    }
                    walk(child_path(&path, &index.to_string()), item, paths);
                }
            }
            Value::Object(map) => {
                for (key, item) in map {
                    if paths.len() >= LOG_BODY_EXPAND_ALL_CONTAINER_CAP {
                        break;
                    }
                    walk(child_path(&path, key), item, paths);
                }
            }
            _ => {}
        }
    }
    walk(String::new(), value, &mut paths);
    paths
}

fn container_entries(value: &Value) -> Vec<(String, bool, &Value)> {
    match value {
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(index, item)| (index.to_string(), true, item))
            .collect(),
        Value::Object(map) => map
            .iter()
            .map(|(key, item)| (key.clone(), false, item))
            .collect(),
        _ => Vec::new(),
    }
}

fn container_summary(value: &Value) -> String {
    match value {
        Value::Array(items) => format!("Array({})", items.len()),
        Value::Object(map) => format!("Object({})", map.len()),
        _ => String::new(),
    }
}

enum Action {
    Toggle(String),
    ToggleString(String),
    More(String),
}

/// 一棵尝试卡小树的状态（每个捕获子卡一份）。
#[derive(Default)]
pub struct JsonTreeState {
    source: Option<String>,
    parsed: Option<Value>,
    expanded: BTreeSet<String>,
    expanded_strings: BTreeSet<String>,
    /// 每个容器已展示的批数（每批 80 条；「加载更多」递增）。
    shown_batches: HashMap<String, usize>,
    container_paths: Vec<String>,
}

impl JsonTreeState {
    pub fn new() -> Self {
        Self::default()
    }

    /// 同步源文本（变了才重解析并复位展开态：根展开）。
    pub fn sync(&mut self, text: &str) {
        if self.source.as_deref() == Some(text) {
            return;
        }
        self.source = Some(text.to_owned());
        self.parsed = parse_pane_value(text);
        self.container_paths = self
            .parsed
            .as_ref()
            .map(container_paths)
            .unwrap_or_default();
        self.expanded.clear();
        self.expanded.insert(String::new());
        self.expanded_strings.clear();
        self.shown_batches.clear();
    }

    pub fn is_parseable(&self) -> bool {
        self.parsed.is_some()
    }

    pub fn has_containers(&self) -> bool {
        !self.container_paths.is_empty()
    }

    /// 某容器当前已展示的批数（U7「加载更多」递增；测试断言用）。
    pub fn shown_batches_for(&self, path: &str) -> usize {
        self.shown_batches.get(path).copied().unwrap_or(1)
    }

    /// 当前是否已全部展开（宿主标题行按钮的文案切换）。
    pub fn all_open(&self) -> bool {
        !self.container_paths.is_empty() && self.expanded.len() >= self.container_paths.len()
    }

    /// 宿主「全部展开 / 全部折叠」单枚按钮。
    pub fn toggle_all(&mut self) {
        if self.all_open() {
            self.expanded.clear();
        } else {
            self.expanded = self.container_paths.iter().cloned().collect();
        }
    }

    fn apply(&mut self, action: Action) {
        match action {
            Action::Toggle(path) => {
                if !self.expanded.remove(&path) {
                    self.expanded.insert(path);
                }
            }
            Action::ToggleString(path) => {
                if !self.expanded_strings.remove(&path) {
                    self.expanded_strings.insert(path);
                }
            }
            Action::More(path) => {
                *self.shown_batches.entry(path).or_insert(1) += 1;
            }
        }
    }

    /// 渲染：解析失败回退原文；外层负责纵向滚动（最大高度 420）。
    pub fn view(&mut self, ui: &mut Ui<'_>, lang: Lang) {
        let theme = ui.theme();
        let Some(parsed) = self.parsed.as_ref() else {
            let source = self.source.clone().unwrap_or_default();
            ui.scroll()
                .w_fill()
                .max_h(JSON_TREE_MAX_HEIGHT)
                .children(|ui| {
                    ui.text(source).mono().text_size(11.0).selectable().w_fill();
                });
            return;
        };
        let mut actions = Vec::new();
        let expanded = &self.expanded;
        let expanded_strings = &self.expanded_strings;
        let shown_batches = &self.shown_batches;
        ui.scroll()
            .w_fill()
            .max_h(JSON_TREE_MAX_HEIGHT)
            .children(|ui| {
                ui.column().w_fill().min_w(0.0).p(8.0).children(|ui| {
                    if is_json_container(parsed) {
                        let entries = container_entries(parsed);
                        let root_open = expanded.contains("");
                        if entries.is_empty() {
                            empty_container_row(ui, None, parsed.is_array(), true, 0, &theme);
                        } else {
                            container_line(
                                ui,
                                lang,
                                None,
                                "",
                                0,
                                true,
                                parsed,
                                root_open,
                                &mut actions,
                            );
                            if root_open {
                                children_rows(
                                    ui,
                                    lang,
                                    parsed,
                                    &entries,
                                    "",
                                    0,
                                    true,
                                    expanded,
                                    expanded_strings,
                                    shown_batches,
                                    &mut actions,
                                );
                            }
                        }
                    } else {
                        let element = ui
                            .rich_text(|rt| {
                                primitive_inline(rt, parsed, "", expanded_strings, &theme)
                            })
                            .text_size(11.0)
                            .w_fill()
                            .selectable();
                        if let Some(key) = element.clicked_key()
                            && let Some(path) = key.strip_prefix("str:")
                        {
                            actions.push(Action::ToggleString(path.to_owned()));
                        }
                    }
                });
            });
        for action in actions {
            self.apply(action);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn container_line(
    ui: &mut Ui<'_>,
    lang: Lang,
    key: Option<(&str, bool)>,
    path: &str,
    depth: usize,
    is_last: bool,
    value: &Value,
    open: bool,
    actions: &mut Vec<Action>,
) {
    let theme = ui.theme();
    let array = value.is_array();
    let toggle_label = t(
        lang,
        if open {
            TextKey::Collapse
        } else {
            TextKey::Expand
        },
    );
    ui.row()
        .w_fill()
        .min_w(0.0)
        .items_start()
        .pl(depth as f32 * 14.0)
        .gap(2.0)
        .children(|ui| {
            if ui
                .button("")
                .icon(icons::icon_source(
                    if open { "ChevronDown" } else { "ChevronRight" },
                    theme.muted_foreground,
                ))
                .icon_only()
                .ghost()
                .small()
                .tooltip(toggle_label)
                .aria_label(toggle_label)
                .clicked()
            {
                actions.push(Action::Toggle(path.to_owned()));
            }
            let summary = container_summary(value);
            let element = ui
                .rich_text(|rt| {
                    if let Some((label, index)) = key {
                        push_key(rt, label, index, &theme);
                    }
                    rt.text(if array { "[" } else { "{" }).mono();
                    if !open {
                        rt.text(" ").mono().muted();
                        rt.text(summary).mono().muted();
                        rt.text(if array { "]" } else { "}" }).mono();
                        if !is_last {
                            rt.text(",").mono();
                        }
                    }
                })
                .text_size(11.0)
                .w_fill()
                .selectable();
            let _ = element;
        });
}

fn empty_container_row(
    ui: &mut Ui<'_>,
    key: Option<(&str, bool)>,
    array: bool,
    is_last: bool,
    depth: usize,
    theme: &cpui::Theme,
) {
    ui.row()
        .w_fill()
        .min_w(0.0)
        .pl(depth as f32 * 14.0)
        .gap(2.0)
        .children(|ui| {
            ui.text("").w(24.0);
            let _ = ui
                .rich_text(|rt| {
                    if let Some((label, index)) = key {
                        push_key(rt, label, index, theme);
                    }
                    let empty = if array { "[]" } else { "{}" };
                    rt.text(if is_last {
                        empty.to_owned()
                    } else {
                        format!("{empty},")
                    })
                    .mono();
                })
                .text_size(11.0)
                .w_fill();
        });
}

#[allow(clippy::too_many_arguments)]
fn children_rows(
    ui: &mut Ui<'_>,
    lang: Lang,
    container: &Value,
    entries: &[(String, bool, &Value)],
    path: &str,
    depth: usize,
    is_last: bool,
    expanded: &BTreeSet<String>,
    expanded_strings: &BTreeSet<String>,
    shown_batches: &HashMap<String, usize>,
    actions: &mut Vec<Action>,
) {
    let theme = ui.theme();
    let batches = shown_batches.get(path).copied().unwrap_or(1).max(1);
    let visible = (batches * LOG_BODY_CHILD_ENTRY_LIMIT).min(entries.len());
    for (index, (key, is_index, item)) in entries.iter().take(visible).enumerate() {
        let entry_path = child_path(path, key);
        let last = index + 1 == visible && visible == entries.len();
        value_row(
            ui,
            lang,
            item,
            Some((key.as_str(), *is_index)),
            &entry_path,
            depth + 1,
            last,
            expanded,
            expanded_strings,
            shown_batches,
            actions,
        );
    }
    if visible < entries.len() {
        let remaining = entries.len() - visible;
        // U7：末尾提供可点的「加载更多」（旧版是纯文本 `... +N` 不能续载）。
        let tip = t(lang, TextKey::LoadMore);
        ui.row()
            .w_fill()
            .min_w(0.0)
            .pl((depth + 1) as f32 * 14.0)
            .gap(2.0)
            .children(|ui| {
                ui.text("").w(24.0);
                if ui
                    .button(format!("... +{remaining}"))
                    .link()
                    .small()
                    .tooltip(tip.to_owned())
                    .clicked()
                {
                    actions.push(Action::More(path.to_owned()));
                }
            });
    }
    // 收尾符行。
    let array = container.is_array();
    ui.row()
        .w_fill()
        .min_w(0.0)
        .pl(depth as f32 * 14.0)
        .gap(2.0)
        .children(|ui| {
            ui.text("").w(24.0);
            let close = if array { "]" } else { "}" };
            ui.text(if is_last {
                close.to_owned()
            } else {
                format!("{close},")
            })
            .mono()
            .text_size(11.0)
            .text_color(theme.foreground);
        });
}

#[allow(clippy::too_many_arguments)]
fn value_row(
    ui: &mut Ui<'_>,
    lang: Lang,
    value: &Value,
    key: Option<(&str, bool)>,
    path: &str,
    depth: usize,
    is_last: bool,
    expanded: &BTreeSet<String>,
    expanded_strings: &BTreeSet<String>,
    shown_batches: &HashMap<String, usize>,
    actions: &mut Vec<Action>,
) {
    let theme = ui.theme();
    if !is_json_container(value) {
        let clicked = ui
            .rich_text(|rt| {
                if let Some((label, index)) = key {
                    push_key(rt, label, index, &theme);
                }
                primitive_inline(rt, value, path, expanded_strings, &theme);
                if !is_last {
                    rt.text(",").mono();
                }
            })
            .text_size(11.0)
            .w_fill()
            .selectable()
            .clicked_key();
        // 点击长字符串「… (+N)」链接：同一行的 rich_text key 以 `str:` 前缀返回。
        if let Some(key) = clicked
            && let Some(path) = key.strip_prefix("str:")
        {
            actions.push(Action::ToggleString(path.to_owned()));
        }
        return;
    }
    let entries = container_entries(value);
    if entries.is_empty() {
        empty_container_row(ui, key, value.is_array(), is_last, depth, &theme);
        return;
    }
    let open = expanded.contains(path);
    container_line(ui, lang, key, path, depth, is_last, value, open, actions);
    if open {
        children_rows(
            ui,
            lang,
            value,
            &entries,
            path,
            depth,
            is_last,
            expanded,
            expanded_strings,
            shown_batches,
            actions,
        );
    }
}

fn push_key(rt: &mut RichTextUi<'_, '_, String>, label: &str, index: bool, theme: &cpui::Theme) {
    if index {
        rt.text(label).mono().text_color(theme.muted_foreground);
    } else {
        rt.text(serde_json::to_string(label).unwrap_or_default())
            .mono()
            .text_color(theme.accent);
    }
    rt.text(": ").mono();
}

fn primitive_inline(
    rt: &mut RichTextUi<'_, '_, String>,
    value: &Value,
    path: &str,
    expanded_strings: &BTreeSet<String>,
    theme: &cpui::Theme,
) {
    match value {
        Value::Null => {
            rt.text("null").mono().text_color(theme.muted_foreground);
        }
        Value::Bool(flag) => {
            rt.text(flag.to_string()).mono().text_color(theme.accent);
        }
        Value::Number(number) => {
            rt.text(number.to_string()).mono().text_color(theme.warning);
        }
        Value::String(_) => {
            let serialized = serde_json::to_string(value).unwrap_or_default();
            let truncated = serialized.encode_utf16().count() > LOG_BODY_LONG_STRING_LIMIT;
            if !truncated || expanded_strings.contains(path) {
                rt.text(serialized).mono().text_color(theme.success);
            } else {
                let head = utf16_prefix(&serialized, LOG_BODY_LONG_STRING_LIMIT).to_owned();
                let remaining = serialized.encode_utf16().count() - LOG_BODY_LONG_STRING_LIMIT;
                rt.text(head).mono().text_color(theme.success);
                rt.link(format!("… (+{remaining})"), format!("str:{path}"))
                    .mono()
                    .text_color(theme.muted_foreground);
            }
        }
        other => {
            rt.text(other.to_string()).mono();
        }
    }
}

fn utf16_prefix(value: &str, max_units: usize) -> &str {
    if value.encode_utf16().count() <= max_units {
        return value;
    }
    let mut units = 0usize;
    for (index, ch) in value.char_indices() {
        let width = ch.len_utf16();
        if units + width > max_units {
            return &value[..index];
        }
        units += width;
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_json_sse_and_truncated_bodies_like_log_body_view() {
        assert!(parse_pane_value("").is_none());
        assert_eq!(parse_pane_value("{\"a\":1}"), Some(json!({"a": 1})));
        // SSE 文本聚合成流式 JSON 对象。
        let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\ndata: [DONE]\n";
        let parsed = parse_pane_value(sse).expect("SSE 聚合成功");
        assert!(parsed.is_object(), "{parsed}");
        assert!(parsed.get("streamed_data").is_some(), "{parsed}");
        // 截断 JSON 部分树恢复。
        let truncated = "{\"a\":1,\"b\":[1,2,\"x";
        let parsed = parse_pane_value(truncated).expect("部分树恢复");
        assert_eq!(parsed["a"], 1);
        assert!(parse_pane_value("not json").is_none());
    }

    #[test]
    fn container_paths_are_preorder_and_capped() {
        let value = json!({"a": {"b": 1}, "c": [{"d": 2}]});
        assert_eq!(container_paths(&value), vec!["", "a", "c", "c\u{1f}0"]);

        // 全部展开容器上限 2000。
        let mut nested = json!({});
        let mut big = json!([]);
        for _ in 0..40 {
            big = json!([big]);
        }
        for i in 0..2500 {
            nested[format!("k{i}")] = json!({});
        }
        assert_eq!(
            container_paths(&nested).len(),
            LOG_BODY_EXPAND_ALL_CONTAINER_CAP
        );
        assert_eq!(container_paths(&big).len(), 41);
    }

    #[test]
    fn state_toggles_expand_more_and_long_strings() {
        let mut state = JsonTreeState::new();
        let items: Vec<Value> = (0..200).map(|i| json!(i)).collect();
        let long = "x".repeat(300);
        let text = json!({"items": items, "long": long}).to_string();
        state.sync(&text);
        assert!(state.is_parseable());
        assert!(state.has_containers());
        // 初始仅根展开（items 数组容器仍折叠 → 非全展开）。
        assert!(!state.all_open());
        let root = state.container_paths.clone();
        assert_eq!(root.len(), 2);
        state.toggle_all();
        assert_eq!(state.expanded.len(), root.len());
        assert!(state.all_open());
        state.toggle_all();
        assert!(state.expanded.is_empty(), "已全展开时点击折叠");
        assert!(!state.all_open());
        state.toggle_all();
        assert!(state.all_open());

        // 加载更多：每容器已展示批数递增。
        state.apply(Action::More("".to_owned()));
        assert_eq!(state.shown_batches.get("").copied(), Some(2));
        state.apply(Action::More("".to_owned()));
        assert_eq!(state.shown_batches.get("").copied(), Some(3));
        // 长字符串展开切换。
        state.apply(Action::ToggleString("long".to_owned()));
        assert!(state.expanded_strings.contains("long"));
        state.apply(Action::ToggleString("long".to_owned()));
        assert!(!state.expanded_strings.contains("long"));
        // 文本切换复位。
        state.sync("{}");
        assert!(state.expanded_strings.is_empty());
        assert!(state.expanded.contains(""));
    }

    #[test]
    fn long_string_serialization_counts_utf16_units() {
        let long = "中".repeat(250);
        let value = Value::String(long);
        let serialized = serde_json::to_string(&value).unwrap();
        assert!(serialized.encode_utf16().count() > LOG_BODY_LONG_STRING_LIMIT);
        let head = utf16_prefix(&serialized, LOG_BODY_LONG_STRING_LIMIT);
        assert!(serialized.starts_with(head));
    }
}
