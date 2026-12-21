//! 请求正文会话查看器（P9 方案 §13.1，`ConversationViewer`）：
//! 统计格、内容目录、消息卡（reasoning 折叠、tool call 卡片、raw JSON 切换）、
//! 工具声明卡、搜索与角色筛选。控件由宿主工具栏行渲染（[`ConversationUiState::toolbar`]）。
//!
//! 长文本折叠常量沿用现版：1000 字符（`展开全部` 受全局开关影响）。

use std::collections::{BTreeMap, HashMap, HashSet};

use cpui::{Style, Ui};
use serde_json::Value;
use wr_viewmodel::format::{NumberUnitLocale, format_compact_number};
use wr_viewmodel::logs::{
    ConversationMessage, ParsedToolCall, PreviewParams, PreviewTool, RequestBodyPreview,
};

use crate::ui::ClipboardFn;
use crate::ui::feedback::{self, CopiedFeedback};
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

/// 对话消息正文折叠阈值（`对话折叠 1000 字符`）。
pub const CONVERSATION_COLLAPSE_LIMIT: usize = 1000;

/// 会话查看器的筛选 / 开关设置。
#[derive(Clone, Debug, PartialEq)]
pub struct ConversationViewSettings {
    pub search: String,
    /// `"all"` 或具体角色名。
    pub role_filter: String,
    pub show_reasoning: bool,
    pub show_tool_args: bool,
    pub show_tool_result: bool,
    pub show_system: bool,
    pub expand_all: bool,
}

impl Default for ConversationViewSettings {
    fn default() -> Self {
        Self {
            search: String::new(),
            role_filter: "all".to_owned(),
            show_reasoning: true,
            show_tool_args: true,
            show_tool_result: true,
            show_system: true,
            expand_all: false,
        }
    }
}

/// 会话内跳转目标（内容目录 / 工具跳转）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JumpTarget {
    Message(usize),
    Tools,
}

/// 会话查看器界面状态（随 tab 切换 / 请求切换重置）。
#[derive(Default)]
pub struct ConversationUiState {
    pub settings: ConversationViewSettings,
    /// 单开手风琴：当前展开 raw JSON 的消息 index。
    pub raw_open: Option<usize>,
    /// 默认收起的块（折叠长文本 / 工具参数 / 工具声明）的展开集。
    pub expanded: HashSet<String>,
    /// 默认展开的块（reasoning / 工具声明整行）的折叠集。
    pub collapsed: HashSet<String>,
    /// 延迟消费的跳转请求（同帧后渲染的目标或下一帧）。
    pub pending_jump: Option<JumpTarget>,
    /// 最近一次执行的跳转（可测）。
    pub last_jump: Option<String>,
    pub copied: Option<CopiedFeedback>,
}

impl ConversationUiState {
    pub fn new() -> Self {
        Self::default()
    }

    /// 重挂载（切 tab / 切请求）时复位到初始状态。
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn toggle_expanded(&mut self, key: &str) {
        if !self.expanded.remove(key) {
            self.expanded.insert(key.to_owned());
        }
    }

    fn toggle_collapsed(&mut self, key: &str) {
        if !self.collapsed.remove(key) {
            self.collapsed.insert(key.to_owned());
        }
    }

    /// 工具栏右侧的会话控件（搜索 / 角色筛选 / 开关 / 全部展开）。
    pub fn toolbar(&mut self, ui: &mut Ui<'_>, preview: &RequestBodyPreview, lang: Lang) {
        let theme = ui.theme();
        let muted = theme.muted_foreground;
        let messages = preview.messages.as_deref().unwrap_or(&[]);
        let role_counts = role_counts(messages);
        let placeholder = t(lang, TextKey::SearchMessages).to_owned();
        let role_options: Vec<(String, String)> =
            std::iter::once(("all".to_owned(), t(lang, TextKey::AllRoles).to_owned()))
                .chain(role_counts.keys().map(|role| (role.clone(), role.clone())))
                .collect();
        let role_aria = t(lang, TextKey::RoleFilter).to_owned();
        let mut role_filter = self.settings.role_filter.clone();
        ui.row()
            .w_fill()
            .min_w(0.0)
            .flex_wrap()
            .items_center()
            .gap(8.0)
            .children(|ui| {
                ui.text_input(&mut self.settings.search)
                    .icon(icons::icon_source("Search", muted))
                    .placeholder(placeholder)
                    .aria_label(t(lang, TextKey::SearchMessages).to_owned())
                    .w(190.0)
                    .small();
                if ui
                    .select(&mut role_filter, &role_options)
                    .small()
                    .w(116.0)
                    .aria_label(role_aria)
                    .changed()
                {
                    self.settings.role_filter = role_filter.clone();
                }
                ui.checkbox(
                    &mut self.settings.show_reasoning,
                    t(lang, TextKey::Reasoning1f3e67).to_owned(),
                );
                ui.checkbox(
                    &mut self.settings.show_tool_args,
                    t(lang, TextKey::ToolArgs).to_owned(),
                );
                ui.checkbox(
                    &mut self.settings.show_tool_result,
                    t(lang, TextKey::ToolResult).to_owned(),
                );
                ui.checkbox(&mut self.settings.show_system, "system");
                let expand_label = t(
                    lang,
                    if self.settings.expand_all {
                        TextKey::CollapseAll
                    } else {
                        TextKey::ExpandAll52840c
                    },
                );
                if ui
                    .button(expand_label)
                    .outline()
                    .small()
                    .icon(icons::icon_source(
                        if self.settings.expand_all {
                            "ChevronsDownUp"
                        } else {
                            "ChevronsUpDown"
                        },
                        muted,
                    ))
                    .clicked()
                {
                    self.settings.expand_all = !self.settings.expand_all;
                }
            });
    }

    /// 会话主体：统计格 → 内容目录 → 消息流 → 工具声明。
    pub fn viewer(
        &mut self,
        ui: &mut Ui<'_>,
        preview: &RequestBodyPreview,
        lang: Lang,
        number_locale: NumberUnitLocale,
        compact: bool,
        clipboard: &mut ClipboardFn,
    ) {
        feedback::tick(ui, &mut self.copied);
        let muted = ui.theme().muted_foreground;
        let messages = preview.messages.as_deref().unwrap_or(&[]);
        let tools = preview.tools.as_deref().unwrap_or(&[]);
        let params = preview.params.clone().unwrap_or_default();

        let mut pending = self.pending_jump.take();
        // 统计格（「工具声明」格点击跳转到工具声明区）。
        stats(
            ui,
            messages,
            tools,
            &params,
            lang,
            number_locale,
            compact,
            &mut pending,
        );

        // 过滤后的可见消息。
        let query = self.settings.search.trim().to_lowercase();
        let role_filter = self.settings.role_filter.clone();
        let show_system = self.settings.show_system;
        let visible: Vec<&ConversationMessage> = messages
            .iter()
            .filter(|message| {
                if role_filter != "all" && message.role != role_filter {
                    return false;
                }
                if message.role == "system" && !show_system {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                let mut haystack = String::new();
                haystack.push_str(&message.content);
                haystack.push('\n');
                if let Some(reasoning) = message.reasoning.as_deref() {
                    haystack.push_str(reasoning);
                }
                for call in message.tool_calls.as_deref().unwrap_or(&[]) {
                    haystack.push('\n');
                    haystack.push_str(&call.name);
                    haystack.push('\n');
                    haystack.push_str(&call.arguments);
                }
                haystack.to_lowercase().contains(&query)
            })
            .collect();

        // 工具调用 / 结果索引。
        let mut tool_call_by_id: HashMap<String, usize> = HashMap::new();
        let mut tool_result_by_id: HashMap<String, usize> = HashMap::new();
        for message in messages {
            for call in message.tool_calls.as_deref().unwrap_or(&[]) {
                if let Some(id) = call.id.as_deref().filter(|id| !id.is_empty()) {
                    tool_call_by_id.insert(id.to_owned(), message.index);
                }
            }
            for result in message.tool_results.as_deref().unwrap_or(&[]) {
                if let Some(id) = result.call_id.as_deref().filter(|id| !id.is_empty()) {
                    tool_result_by_id.insert(id.to_owned(), message.index);
                }
            }
            if message.role == "tool"
                && let Some(id) = message.tool_call_id.as_deref().filter(|id| !id.is_empty())
            {
                tool_result_by_id.insert(id.to_owned(), message.index);
            }
        }

        let wide = ui.window_size().0 >= 1024.0;
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_start()
            .gap(16.0)
            .children(|ui| {
                if wide {
                    directory(
                        ui,
                        &visible,
                        tools,
                        &mut pending,
                        lang,
                    );
                }
                ui.column()
                    .w_fill()
                    .min_w(0.0)
                    .gap(12.0)
                    .children(|ui| {
                        // 消息流标题。
                        ui.text(format!(
                            "{} ({})",
                            t(lang, TextKey::Messages),
                            visible.len()
                        ))
                        .text_size(12.0)
                        .font_semibold()
                        .text_color(muted);
                        if visible.is_empty() {
                            empty_box(ui, t(lang, TextKey::NoMatchingMessages), 64.0);
                        } else {
                            for message in &visible {
                                let target = matches!(pending, Some(JumpTarget::Message(index)) if index == message.index);
                                let ((), response) =
                                    ui.column().w_fill().min_w(0.0).children_with_response(|ui| {
                                        self.message_card(
                                            ui,
                                            message,
                                            &tool_call_by_id,
                                            &tool_result_by_id,
                                            lang,
                                            number_locale,
                                            clipboard,
                                            &mut pending,
                                        );
                                    });
                                if target {
                                    ui.scroll_into_view(&response);
                                    self.last_jump = Some(format!("message:{}", message.index));
                                    pending = None;
                                }
                            }
                        }
                        // 目标不存在（被筛选掉了）时丢弃跳转。
                        if let Some(JumpTarget::Message(index)) = pending
                            && !visible.iter().any(|message| message.index == index)
                        {
                            pending = None;
                        }

                        // 工具声明区。
                        ui.text(format!(
                            "{} ({})",
                            t(lang, TextKey::ToolDeclarations),
                            tools.len()
                        ))
                        .text_size(12.0)
                        .font_semibold()
                        .text_color(muted);
                        let jump_tools = pending == Some(JumpTarget::Tools);
                        let ((), response) =
                            ui.column().w_fill().min_w(0.0).gap(8.0).children_with_response(|ui| {
                                if tools.is_empty() {
                                    empty_box(ui, t(lang, TextKey::NoToolsDeclaredInTheRequest), 44.0);
                                } else {
                                    for (index, tool) in tools.iter().enumerate() {
                                        self.tool_declaration(ui, index, tool);
                                    }
                                }
                            });
                        if jump_tools {
                            ui.scroll_into_view(&response);
                            self.last_jump = Some("tools".to_owned());
                            pending = None;
                        }
                    });
            });
        self.pending_jump = pending;
    }

    #[allow(clippy::too_many_arguments)]
    fn message_card(
        &mut self,
        ui: &mut Ui<'_>,
        message: &ConversationMessage,
        tool_call_by_id: &HashMap<String, usize>,
        tool_result_by_id: &HashMap<String, usize>,
        lang: Lang,
        number_locale: NumberUnitLocale,
        clipboard: &mut ClipboardFn,
        pending: &mut Option<JumpTarget>,
    ) {
        let theme = ui.theme();
        let muted = theme.muted_foreground;
        let role = if message.role.is_empty() {
            "tool"
        } else {
            message.role.as_str()
        };
        let expand_all = self.settings.expand_all;
        ui.container(
            Style::column()
                .w_fill()
                .min_w(0.0)
                .rounded(theme.radius)
                .border(1.0, role_border(&theme, role))
                .bg(theme.muted.alpha(0.22)),
        )
        .children(|ui| {
            // 卡片头。
            ui.container(
                Style::row()
                    .w_fill()
                    .min_w(0.0)
                    .flex_wrap()
                    .items_center()
                    .gap(6.0)
                    .px(10.0)
                    .py(6.0),
            )
            .children(|ui| {
                role_badge(ui, role);
                ui.text(format!("#{}", message.index))
                    .mono()
                    .text_size(11.0)
                    .text_color(muted);
                if let Some(item_id) = message.item_id.as_deref().filter(|id| !id.is_empty()) {
                    ui.text(item_id.to_owned())
                        .mono()
                        .text_size(11.0)
                        .text_color(muted)
                        .truncate()
                        .w(180.0)
                        .tooltip(item_id.to_owned());
                }
                ui.spacer();
                let content_len = utf16_len(&message.content);
                if content_len > 0 {
                    meta_pill(ui, format!("{content_len} chars"), muted);
                }
                if let Some(reasoning) = message.reasoning.as_deref().filter(|r| !r.is_empty()) {
                    meta_pill(ui, format!("reasoning {}", utf16_len(reasoning)), muted);
                }
                if let Some(calls) = message
                    .tool_calls
                    .as_deref()
                    .filter(|calls| !calls.is_empty())
                {
                    meta_pill(ui, format!("{} tool call(s)", calls.len()), muted);
                }
                let raw_label = t(lang, TextKey::ViewRawJSON).to_owned();
                if ui
                    .button("")
                    .icon(icons::icon_source("FileText", muted))
                    .icon_only()
                    .ghost()
                    .small()
                    .tooltip(raw_label.clone())
                    .aria_label(raw_label)
                    .clicked()
                {
                    if self.raw_open == Some(message.index) {
                        self.raw_open = None;
                    } else {
                        self.raw_open = Some(message.index);
                    }
                }
            });
            // raw JSON 展开区（单开）。
            if self.raw_open == Some(message.index) {
                let raw_text = wr_viewmodel::call_log_detail::pretty_json(&message.raw);
                ui.container(
                    Style::column()
                        .w_fill()
                        .min_w(0.0)
                        .gap(4.0)
                        .px(10.0)
                        .py(8.0)
                        .bg(theme.muted.alpha(0.45)),
                )
                .children(|ui| {
                    ui.row()
                        .w_fill()
                        .min_w(0.0)
                        .items_center()
                        .gap(8.0)
                        .children(|ui| {
                            ui.text(format!("Raw JSON — message #{}", message.index))
                                .mono()
                                .text_size(11.0)
                                .text_color(muted);
                            ui.spacer();
                            if ui.button(t(lang, TextKey::Copy)).link().small().clicked() {
                                let key = format!("raw:{}", message.index);
                                feedback::copy_value(
                                    ui,
                                    &mut self.copied,
                                    clipboard,
                                    lang,
                                    &key,
                                    &raw_text,
                                );
                            }
                        });
                    ui.scroll().w_fill().max_h(288.0).children(|ui| {
                        ui.text(raw_text)
                            .mono()
                            .text_size(11.0)
                            .selectable()
                            .w_fill();
                    });
                });
            }
            // 卡片正文。
            ui.container(Style::column().w_fill().min_w(0.0).gap(8.0).p(10.0))
                .children(|ui| {
                    self.message_body(
                        ui,
                        message,
                        role,
                        tool_call_by_id,
                        tool_result_by_id,
                        lang,
                        number_locale,
                        expand_all,
                        pending,
                    );
                });
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn message_body(
        &mut self,
        ui: &mut Ui<'_>,
        message: &ConversationMessage,
        role: &str,
        tool_call_by_id: &HashMap<String, usize>,
        tool_result_by_id: &HashMap<String, usize>,
        lang: Lang,
        number_locale: NumberUnitLocale,
        expand_all: bool,
        pending: &mut Option<JumpTarget>,
    ) {
        let theme = ui.theme();
        let muted = theme.muted_foreground;
        let mut has_body = false;
        // reasoning 折叠块（默认展开，可收起）。
        if let Some(reasoning) = message.reasoning.as_deref().filter(|r| !r.is_empty())
            && self.settings.show_reasoning
        {
            has_body = true;
            let key = format!("reasoning:{}", message.index);
            let collapsed = self.collapsed.contains(&key);
            ui.container(
                Style::column()
                    .w_fill()
                    .min_w(0.0)
                    .gap(4.0)
                    .p(8.0)
                    .rounded(theme.radius)
                    .border(1.0, theme.warning.alpha(0.4))
                    .border_dashed()
                    .bg(theme.warning.alpha(0.06)),
            )
            .children(|ui| {
                let marker = if collapsed { "▸" } else { "▾" };
                if ui
                    .button(format!("{marker} ◆ REASONING"))
                    .ghost()
                    .small()
                    .tooltip(t(lang, TextKey::Reasoning1f3e67).to_owned())
                    .clicked()
                {
                    self.toggle_collapsed(&key);
                }
                if !collapsed {
                    let collapse_key = format!("collapse:{key}");
                    collapse_block(ui, self, &collapse_key, reasoning, expand_all, lang);
                }
            });
        }
        // 正文内容。
        if role != "tool" {
            if let Some(parts) = message.content_parts.as_deref().filter(|p| !p.is_empty()) {
                has_body = true;
                for (index, part) in parts.iter().enumerate() {
                    let key = format!("collapse:{}:part:{index}", message.index);
                    content_part(ui, self, &key, part, expand_all, lang, number_locale);
                }
            } else if !message.content.is_empty() {
                has_body = true;
                let key = format!("collapse:{}:main", message.index);
                collapse_block(ui, self, &key, &message.content, expand_all, lang);
            }
        }
        // 工具调用卡。
        if let Some(calls) = message
            .tool_calls
            .as_deref()
            .filter(|calls| !calls.is_empty())
        {
            has_body = true;
            let show_args = self.settings.show_tool_args;
            for (call_index, call) in calls.iter().enumerate() {
                let result_index = call
                    .id
                    .as_deref()
                    .and_then(|id| tool_result_by_id.get(id).copied());
                let key = format!("toolargs:{}:{call_index}", message.index);
                let args_open = self.expanded.contains(&key);
                tool_call_card(
                    ui,
                    self,
                    call,
                    &key,
                    result_index,
                    show_args,
                    args_open,
                    lang,
                    pending,
                );
            }
        }
        // 工具结果卡。
        if role == "tool" && self.settings.show_tool_result {
            let call_source = message
                .tool_call_id
                .as_deref()
                .and_then(|id| tool_call_by_id.get(id).copied());
            let results: Vec<(Option<String>, String, bool)> = match message
                .tool_results
                .as_deref()
                .filter(|results| !results.is_empty())
            {
                Some(results) => results
                    .iter()
                    .map(|result| {
                        (
                            result.call_id.clone(),
                            result.content.clone(),
                            result.is_error,
                        )
                    })
                    .collect(),
                None => vec![(message.tool_call_id.clone(), message.content.clone(), false)],
            };
            for (index, (call_id, content, _is_error)) in results.iter().enumerate() {
                has_body = true;
                let call_index = call_id
                    .as_deref()
                    .and_then(|id| tool_call_by_id.get(id).copied())
                    .or(call_source);
                let key = format!("collapse:toolresult:{}:{index}", message.index);
                tool_result_card(ui, self, &key, content, call_index, lang, pending);
            }
        }
        if !has_body {
            ui.text(format!("({})", t(lang, TextKey::Empty)))
                .italic()
                .text_size(12.0)
                .text_color(muted);
        }
    }

    fn tool_declaration(&mut self, ui: &mut Ui<'_>, index: usize, tool: &PreviewTool) {
        let theme = ui.theme();
        let muted = theme.muted_foreground;
        let key = format!("tooldecl:{index}");
        let open = self.expanded.contains(&key);
        let params = tool.parameters.as_object();
        let required = params
            .and_then(|params| params.get("required"))
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        let prop_count = params
            .and_then(|params| params.get("properties"))
            .and_then(Value::as_object)
            .map(|props| props.len())
            .unwrap_or(0);
        let summary = tool
            .description
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let summary = if summary.chars().count() > 140 {
            let head: String = summary.chars().take(140).collect();
            format!("{head}…")
        } else {
            summary
        };
        ui.container(
            Style::column()
                .w_fill()
                .min_w(0.0)
                .rounded(theme.radius)
                .border(1.0, theme.border)
                .bg(theme.muted.alpha(0.22)),
        )
        .children(|ui| {
            let ((), response) = ui
                .container(
                    Style::row()
                        .w_fill()
                        .min_w(0.0)
                        .items_center()
                        .gap(8.0)
                        .px(12.0)
                        .py(8.0),
                )
                .children_with_response(|ui| {
                    icons::draw(ui, "Wrench", 14.0, theme.accent);
                    ui.text(tool.name.clone())
                        .mono()
                        .text_size(13.0)
                        .font_semibold()
                        .text_color(theme.accent);
                    if !summary.is_empty() {
                        ui.text(summary.clone())
                            .text_size(11.0)
                            .text_color(muted)
                            .truncate()
                            .w_fill();
                    }
                    let meta = if required.is_empty() {
                        format!("{prop_count} props")
                    } else {
                        format!("{prop_count} props · required: {required}")
                    };
                    ui.text(meta).mono().text_size(10.5).text_color(muted);
                    icons::draw(
                        ui,
                        if open { "ChevronDown" } else { "ChevronRight" },
                        13.0,
                        muted,
                    );
                });
            if response.clicked() {
                self.toggle_expanded(&key);
            }
            if open {
                ui.container(
                    Style::column()
                        .w_fill()
                        .min_w(0.0)
                        .gap(6.0)
                        .px(12.0)
                        .pb(10.0),
                )
                .children(|ui| {
                    if !tool.description.is_empty() {
                        ui.text(tool.description.clone())
                            .text_size(11.0)
                            .text_color(muted)
                            .w_fill();
                    }
                    ui.text(format!(
                        "Parameters (JSON Schema) · required: {}",
                        if required.is_empty() {
                            "—".to_owned()
                        } else {
                            required.clone()
                        }
                    ))
                    .mono()
                    .text_size(10.5)
                    .text_color(muted);
                    let pretty = wr_viewmodel::call_log_detail::pretty_json(&tool.parameters);
                    ui.container(
                        Style::column()
                            .w_fill()
                            .min_w(0.0)
                            .p(8.0)
                            .rounded(theme.radius_sm)
                            .border(1.0, theme.border)
                            .bg(theme.muted.alpha(0.45)),
                    )
                    .children(|ui| {
                        ui.scroll().w_fill().max_h(220.0).children(|ui| {
                            ui.text(pretty)
                                .mono()
                                .text_size(11.0)
                                .text_color(muted)
                                .selectable()
                                .w_fill();
                        });
                    });
                });
            }
        });
    }
}

fn role_counts(messages: &[ConversationMessage]) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for message in messages {
        *counts.entry(message.role.clone()).or_insert(0) += 1;
    }
    counts
}

#[allow(clippy::too_many_arguments)]
fn stats(
    ui: &mut Ui<'_>,
    messages: &[ConversationMessage],
    tools: &[PreviewTool],
    params: &PreviewParams,
    lang: Lang,
    number_locale: NumberUnitLocale,
    compact: bool,
    pending: &mut Option<JumpTarget>,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let total_chars: usize = messages
        .iter()
        .map(|message| utf16_len(&message.content))
        .sum();
    let total_tool_calls: usize = messages
        .iter()
        .map(|message| message.tool_calls.as_deref().map_or(0, |calls| calls.len()))
        .sum();
    let counts = role_counts(messages);
    let max_tokens = params
        .max_tokens
        .filter(|value| value.is_finite())
        .map(|value| format_compact_number(value, number_locale))
        .unwrap_or_else(|| "—".to_owned());
    let stream = params
        .stream
        .map(|value| value.to_string())
        .unwrap_or_else(|| "—".to_owned());
    let tool_choice = match params.tool_choice.as_ref() {
        None => "—".to_owned(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => serde_json::to_string(other).unwrap_or_default(),
    };
    let approx_tokens = format_compact_number((total_chars as f64 / 3.5).round(), number_locale);
    let compact_number = |value: usize| format_compact_number(value as f64, number_locale);

    let cols = if compact { 2 } else { 5 };
    let cells: Vec<(String, String)> = vec![
        (
            t(lang, TextKey::Messages).to_owned(),
            compact_number(messages.len()),
        ),
        (
            t(lang, TextKey::ToolDeclarations).to_owned(),
            compact_number(tools.len()),
        ),
        (
            t(lang, TextKey::ToolCall).to_owned(),
            compact_number(total_tool_calls),
        ),
        ("max_tokens".to_owned(), max_tokens),
        ("stream".to_owned(), stream),
        ("tool_choice".to_owned(), tool_choice),
        (
            t(lang, TextKey::Characters).to_owned(),
            compact_number(total_chars),
        ),
        ("≈Tokens".to_owned(), approx_tokens),
    ];
    ui.grid_cols(cols as u32).w_fill().gap(8.0).children(|ui| {
        for (index, (label, value)) in cells.iter().enumerate() {
            if index == 1 {
                // 旧版第 2 格「工具声明」可点击跳转到下方声明区。
                let ((), response) =
                    ui.container(stat_style(&theme))
                        .children_with_response(|ui| {
                            stat_content(ui, label, value, muted);
                        });
                if response.clicked() {
                    *pending = Some(JumpTarget::Tools);
                }
            } else {
                stat_cell(ui, label, value, muted);
            }
        }
        // 角色分布。
        let roles_value = counts
            .iter()
            .map(|(role, count)| format!("{role} {count}"))
            .collect::<Vec<_>>()
            .join("  ");
        let roles_text = if roles_value.is_empty() {
            "—".to_owned()
        } else {
            roles_value
        };
        stat_cell(ui, t(lang, TextKey::Roles), &roles_text, muted);
    });
}

fn stat_style(theme: &cpui::Theme) -> Style {
    Style::column()
        .w_fill()
        .min_w(0.0)
        .gap(2.0)
        .px(10.0)
        .py(6.0)
        .rounded(theme.radius)
        .border(1.0, theme.border)
        .bg(theme.muted.alpha(0.25))
}

fn stat_content(ui: &mut Ui<'_>, label: &str, value: &str, muted: cpui::Color) {
    ui.text(label.to_owned())
        .text_size(10.0)
        .font_medium()
        .text_color(muted);
    ui.text(value.to_owned())
        .mono()
        .text_size(11.5)
        .font_semibold()
        .truncate()
        .w_fill()
        .tooltip(value.to_owned());
}

fn stat_cell(ui: &mut Ui<'_>, label: &str, value: &str, muted: cpui::Color) {
    let theme = ui.theme();
    ui.container(stat_style(&theme))
        .children(|ui| stat_content(ui, label, value, muted));
}

fn directory(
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

fn directory_entry(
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

fn message_preview(message: &ConversationMessage) -> String {
    let base = if !message.content.is_empty() {
        message.content.clone()
    } else if let Some(calls) = message
        .tool_calls
        .as_deref()
        .filter(|calls| !calls.is_empty())
    {
        calls
            .iter()
            .map(|call| call.name.clone())
            .collect::<Vec<_>>()
            .join(", ")
    } else if message.reasoning.is_some() {
        "…".to_owned()
    } else {
        String::new()
    };
    let compact: String = base
        .chars()
        .map(|ch| if ch == '\n' { ' ' } else { ch })
        .collect();
    compact.chars().take(44).collect()
}

fn role_marker(role: &str) -> &'static str {
    match role {
        "assistant" => "A",
        "system" => "S",
        "tool" => "T",
        "user" => "U",
        _ => "◇",
    }
}

fn role_badge(ui: &mut Ui<'_>, role: &str) {
    let badge = ui.badge(role.to_owned());
    match role {
        "assistant" => {
            badge.success();
        }
        "tool" => {
            badge.warning();
        }
        "user" => {
            badge.primary();
        }
        _ => {}
    }
}

fn role_border(theme: &cpui::Theme, role: &str) -> cpui::Color {
    match role {
        "assistant" => theme.success.alpha(0.45),
        "tool" => theme.warning.alpha(0.45),
        "user" => theme.accent.alpha(0.45),
        _ => theme.border,
    }
}

fn meta_pill(ui: &mut Ui<'_>, text: String, muted: cpui::Color) {
    ui.text(text).mono().text_size(10.0).text_color(muted);
}

fn empty_box(ui: &mut Ui<'_>, text: &str, height: f32) {
    let theme = ui.theme();
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .h(height)
            .items_center()
            .justify_center()
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.2)),
    )
    .children(|ui| {
        ui.text(text.to_owned())
            .text_size(12.0)
            .text_color(theme.muted_foreground);
    });
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn utf16_prefix(text: &str, max_units: usize) -> &str {
    if utf16_len(text) <= max_units {
        return text;
    }
    let mut units = 0usize;
    for (index, ch) in text.char_indices() {
        let width = ch.len_utf16();
        if units + width > max_units {
            return &text[..index];
        }
        units += width;
    }
    text
}

/// 长文本块：超过 1000 字符折叠，可单块展开；受全局「全部展开」控制。
fn collapse_block(
    ui: &mut Ui<'_>,
    state: &mut ConversationUiState,
    key: &str,
    text: &str,
    expand_all: bool,
    lang: Lang,
) {
    let theme = ui.theme();
    let length = utf16_len(text);
    let long = length > CONVERSATION_COLLAPSE_LIMIT;
    let expanded = state.expanded.contains(key);
    let collapsed = long && !expand_all && !expanded;
    let shown = if collapsed {
        format!("{}…", utf16_prefix(text, CONVERSATION_COLLAPSE_LIMIT))
    } else {
        text.to_owned()
    };
    ui.text(shown)
        .mono()
        .text_size(12.0)
        .text_color(theme.foreground)
        .selectable()
        .w_fill();
    if long && !expand_all {
        let label = if collapsed {
            format!("{}（{} chars）▼", t(lang, TextKey::ExpandAll52840c), length)
        } else {
            format!("{} ▲", t(lang, TextKey::Collapse))
        };
        if ui.button(label).ghost().small().clicked() {
            state.toggle_expanded(key);
        }
    }
}

const SKIP_PART_TYPES: [&str; 8] = [
    "thinking",
    "redacted_thinking",
    "tool_use",
    "tool_result",
    "functionCall",
    "functionResponse",
    "reasoning",
    "refusal",
];

/// 多模态 part：文本正常渲染，image/audio 打标，其余展示 JSON。
fn content_part(
    ui: &mut Ui<'_>,
    state: &mut ConversationUiState,
    key: &str,
    part: &Value,
    expand_all: bool,
    lang: Lang,
    _number_locale: NumberUnitLocale,
) {
    let theme = ui.theme();
    match part {
        Value::String(text) => {
            collapse_block(ui, state, key, text, expand_all, lang);
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
        Value::Object(record) => {
            let kind = record.get("type").and_then(Value::as_str);
            if let Some(kind) = kind
                && SKIP_PART_TYPES.contains(&kind)
            {
                return;
            }
            if matches!(kind, Some("text" | "input_text" | "output_text"))
                && let Some(text) = record.get("text").and_then(Value::as_str)
            {
                collapse_block(ui, state, key, text, expand_all, lang);
                return;
            }
            if matches!(kind, Some("image_url" | "image"))
                || record.get("image_url").is_some()
                || record.get("source").is_some()
            {
                media_badge(ui, "[image]");
                return;
            }
            if matches!(kind, Some("input_audio" | "audio")) {
                media_badge(ui, "[audio]");
                return;
            }
            let pretty = wr_viewmodel::call_log_detail::pretty_json(part);
            ui.container(
                Style::column()
                    .w_fill()
                    .min_w(0.0)
                    .p(8.0)
                    .rounded(theme.radius_sm)
                    .border(1.0, theme.border)
                    .bg(theme.muted.alpha(0.3)),
            )
            .children(|ui| {
                ui.text(pretty)
                    .mono()
                    .text_size(11.0)
                    .text_color(theme.muted_foreground)
                    .selectable()
                    .w_fill();
            });
        }
        Value::Array(_) => {
            let pretty = wr_viewmodel::call_log_detail::pretty_json(part);
            ui.text(pretty).mono().text_size(11.0).selectable().w_fill();
        }
    }
}

fn media_badge(ui: &mut Ui<'_>, label: &str) {
    let theme = ui.theme();
    ui.container(
        Style::row()
            .items_center()
            .gap(4.0)
            .px(8.0)
            .py(4.0)
            .rounded(theme.radius_sm)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.3)),
    )
    .children(|ui| {
        ui.text(label.to_owned())
            .mono()
            .text_size(11.0)
            .text_color(theme.muted_foreground);
    });
}

#[allow(clippy::too_many_arguments)]
fn tool_call_card(
    ui: &mut Ui<'_>,
    state: &mut ConversationUiState,
    call: &ParsedToolCall,
    args_key: &str,
    result_index: Option<usize>,
    show_args: bool,
    args_open: bool,
    lang: Lang,
    pending: &mut Option<JumpTarget>,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .gap(6.0)
            .p(8.0)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.3)),
    )
    .children(|ui| {
        ui.container(
            Style::row()
                .w_fill()
                .min_w(0.0)
                .flex_wrap()
                .items_center()
                .gap(6.0),
        )
        .children(|ui| {
            ui.text(call.name.clone())
                .mono()
                .text_size(12.0)
                .font_semibold()
                .text_color(theme.accent);
            if let Some(id) = call.id.as_deref().filter(|id| !id.is_empty()) {
                ui.text(id.to_owned())
                    .mono()
                    .text_size(10.5)
                    .text_color(muted);
            }
            ui.spacer();
            if let Some(index) = result_index {
                let label = format!("{} #{index} ↓", t(lang, TextKey::JumpToToolResult));
                if ui.button(label).link().small().clicked() {
                    *pending = Some(JumpTarget::Message(index));
                }
            }
        });
        if show_args && !call.arguments.is_empty() {
            let label = if args_open {
                format!("{} ▲", t(lang, TextKey::HideArgs))
            } else {
                format!("{} ▼", t(lang, TextKey::ViewArgsJSON))
            };
            if ui.button(label).ghost().small().clicked() {
                state.toggle_expanded(args_key);
            }
            if args_open {
                ui.container(
                    Style::column()
                        .w_fill()
                        .min_w(0.0)
                        .p(8.0)
                        .rounded(theme.radius_sm)
                        .border(1.0, theme.border)
                        .bg(theme.muted.alpha(0.4)),
                )
                .children(|ui| {
                    ui.scroll().w_fill().max_h(200.0).children(|ui| {
                        ui.text(call.arguments.clone())
                            .mono()
                            .text_size(11.0)
                            .text_color(muted)
                            .selectable()
                            .w_fill();
                    });
                });
            }
        }
    });
}

fn tool_result_card(
    ui: &mut Ui<'_>,
    state: &mut ConversationUiState,
    key: &str,
    content: &str,
    call_index: Option<usize>,
    lang: Lang,
    pending: &mut Option<JumpTarget>,
) {
    let theme = ui.theme();
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .gap(4.0)
            .p(8.0)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.3)),
    )
    .children(|ui| {
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(6.0)
            .children(|ui| {
                ui.text(t(lang, TextKey::ToolResult).to_uppercase())
                    .text_size(10.5)
                    .font_semibold()
                    .text_color(theme.warning);
                if let Some(index) = call_index {
                    let tip = t(lang, TextKey::JumpToToolCall).to_owned();
                    if ui
                        .button(format!("#{index} ↑"))
                        .link()
                        .small()
                        .tooltip(tip)
                        .clicked()
                    {
                        *pending = Some(JumpTarget::Message(index));
                    }
                }
            });
        collapse_block(ui, state, key, content, false, lang);
    });
}
