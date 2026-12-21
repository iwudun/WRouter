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

mod directory;
mod message;
mod parts;
#[path = "stats.rs"]
mod stats_panel;
mod tool;
mod toolbar;

use directory::*;
use message::*;
use parts::*;
use stats_panel::*;
use tool::*;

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
}
