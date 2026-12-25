//! 日志详情域状态机（P9 方案 §13）：目标绑定、detail / trace 取数槽与世代、
//! 派生缓存（正文适配 / 预览 / 响应摘要 / 尝试列表 / 响应流 Markdown）、
//! 正文面板与弹窗状态。异步结果只经 app 唯一入口落地（seq 过期丢弃）。

use std::collections::HashSet;
use std::sync::Arc;

use cpui::Waker;
use wr_viewmodel::call_log_detail::{
    content_type_from_headers, detail_attempts, to_request_log_body,
};
use wr_viewmodel::call_logs::is_in_flight;
use wr_viewmodel::dto::logs::{
    CallLogEntry, CallLogRetryAttempt, RequestLogBody, RequestLogDetail, RequestLogTraceItem,
    RequestLogTracePage,
};
use wr_viewmodel::format::{DisplayCurrency, NumberUnitLocale};
use wr_viewmodel::logs::{
    PreviewFormat, RequestBodyPreview, ResponseSectionKind, ResponseSummary, request_body_preview,
    response_body_preview, response_summary,
};

use crate::ui::feedback::CopiedFeedback;
use crate::ui::i18n::Lang;
use crate::widgets::conversation::ConversationUiState;
use crate::widgets::json_tree::JsonTreeState;
use crate::widgets::log_body::{LogBodyPanelState, LogBodyService};
use crate::widgets::markdown::MarkdownDoc;

/// 流事件每次取数条数（旧版 `limit: 100`）。
pub const TRACE_PAGE_LIMIT: i64 = 100;

/// 详情页标签页。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DetailTab {
    #[default]
    Request,
    Response,
    Attempts,
}

/// 请求正文展示模式。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RequestBodyMode {
    #[default]
    Conversation,
    Json,
}

/// 响应正文展示模式。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResponseBodyMode {
    #[default]
    Preview,
    Json,
}

/// 详情页产出的意图（由 app 层执行）。
#[derive(Clone, Debug, PartialEq)]
pub enum CallLogDetailAction {
    FetchDetail {
        request_id: String,
    },
    FetchTrace {
        request_id: String,
        offset: i64,
        limit: i64,
    },
    /// 返回调用日志列表。
    Back,
    /// 另存原始捕获文本（app 层弹保存对话框并写盘）。
    SaveFile {
        suggested_name: String,
        content: String,
    },
    /// 打开 Markdown 中的外链（app 层白名单校验后交系统浏览器）。
    OpenUrl {
        url: String,
    },
}

/// 详情视图上下文（只读输入）。
#[derive(Clone, Copy)]
pub struct CallLogDetailContext<'a> {
    pub lang: Lang,
    pub compact: bool,
    pub number_locale: NumberUnitLocale,
    pub currency: DisplayCurrency,
    pub usd_cny_rate: f64,
    /// 网关展示端点（cURL 重放的 origin，L2：不取页面源）。
    pub gateway_endpoint: &'a str,
}

/// 一帧的产出。
#[derive(Debug, Default, PartialEq)]
pub struct CallLogDetailOutcome {
    pub actions: Vec<CallLogDetailAction>,
}

/// 响应内容预览的字符预算：超出部分只在「JSON 原文」/下载里看，避免 CPUI
/// 为一整段超大 Markdown 建出巨量文本/布局节点并长期保留高水位。
pub(crate) const MAX_FLOW_PREVIEW_CHARS: usize = 32 * 1024;

/// 响应流分组 + Markdown 解析缓存（派生，不每帧重解析）。
#[derive(Default, Clone)]
pub(crate) struct ResponseFlowData {
    pub content: String,
    pub reasoning: String,
    pub refusal: String,
    /// `(工具名, 参数原文)`。
    pub tools: Vec<(String, String)>,
    pub content_doc: Option<MarkdownDoc>,
    pub reasoning_doc: Option<MarkdownDoc>,
    /// 预览内容（正文/思考/拒绝/工具参数任一）超过预算被截断。
    pub truncated: bool,
}

impl ResponseFlowData {
    /// 仅在实际展示响应内容预览时解析 Markdown；请求/尝试标签页不承担这份开销。
    pub(crate) fn ensure_docs(&mut self) {
        if self.content_doc.is_none() && !self.content.is_empty() {
            self.content_doc = Some(MarkdownDoc::parse(&self.content));
        }
        if self.reasoning_doc.is_none() && !self.reasoning.is_empty() {
            self.reasoning_doc = Some(MarkdownDoc::parse(&self.reasoning));
        }
    }

    /// 离开响应标签页/空闲回收时释放排版文档，原文保留，切回时按需重建。
    pub(crate) fn release_docs(&mut self) {
        self.content_doc = None;
        self.reasoning_doc = None;
    }
}

/// 派生数据缓存（正文适配 / 预览 / 摘要 / 尝试列表 / 响应流）。
#[derive(Default)]
pub struct DetailDerived {
    key: Option<String>,
    pub request_body: Option<Arc<RequestLogBody>>,
    pub response_body: Option<Arc<RequestLogBody>>,
    pub request_preview: RequestBodyPreview,
    pub response_preview: RequestBodyPreview,
    pub summary: ResponseSummary,
    pub attempts: Vec<CallLogRetryAttempt>,
    pub(crate) flow: ResponseFlowData,
}

/// 尝试卡片的本地展开状态（每个真实/合成尝试一份）。
#[derive(Default)]
pub struct AttemptCardUiState {
    pub show_request: bool,
    pub show_response: bool,
    pub diagnostics_open: bool,
    pub request_headers_tree: JsonTreeState,
    pub request_body_tree: JsonTreeState,
    pub response_headers_tree: JsonTreeState,
    pub response_body_tree: JsonTreeState,
}

/// 流事件弹窗分页状态。
#[derive(Clone, Debug)]
pub struct TraceDialogState {
    pub page: usize,
    pub page_size: usize,
    pub page_input: String,
}

impl Default for TraceDialogState {
    fn default() -> Self {
        Self {
            page: 1,
            page_size: 20,
            page_input: "1".to_owned(),
        }
    }
}

/// 日志详情域界面状态（挂在 `UiState`）。
pub struct CallLogDetailUiState {
    /// 绑定的路由请求 ID（切换目标时整体复位）。
    pub bound_request_id: Option<String>,
    pub detail: Option<RequestLogDetail>,
    pub detail_loading: bool,
    pub detail_error: Option<String>,
    detail_seq: u64,
    detail_requested: bool,
    detail_version: u64,
    mode_synced_version: u64,
    pub trace_items: Vec<RequestLogTraceItem>,
    pub trace_loading: bool,
    pub trace_loading_more: bool,
    pub trace_error: Option<String>,
    pub trace_has_more: bool,
    pub trace_next_offset: Option<i64>,
    pub trace_total: i64,
    trace_seq: u64,
    trace_requested: bool,
    trace_version: u64,
    pub active_tab: DetailTab,
    pub request_mode: RequestBodyMode,
    pub response_mode: ResponseBodyMode,
    pub conversation: ConversationUiState,
    pub request_body_panel: LogBodyPanelState,
    pub response_body_panel: LogBodyPanelState,
    pub log_body_service: LogBodyService,
    pub request_headers_open: bool,
    pub response_headers_open: bool,
    pub flow_reasoning_open: bool,
    pub attempt_cards: Vec<AttemptCardUiState>,
    /// 展开的流事件条目（details 折叠）。
    pub trace_open: HashSet<usize>,
    pub copied: Option<CopiedFeedback>,
    /// cURL 重放弹窗内容（`Some` = 打开）。
    pub curl_dialog: Option<String>,
    /// 流事件查看器弹窗（`Some` = 打开）。
    pub trace_dialog: Option<TraceDialogState>,
    /// 派生缓存（按 item / detail / trace 版本重建）。
    pub derived: DetailDerived,
}

impl Default for CallLogDetailUiState {
    fn default() -> Self {
        Self::new()
    }
}

impl CallLogDetailUiState {
    pub fn new() -> Self {
        Self {
            bound_request_id: None,
            detail: None,
            detail_loading: false,
            detail_error: None,
            detail_seq: 0,
            detail_requested: false,
            detail_version: 0,
            mode_synced_version: 0,
            trace_items: Vec::new(),
            trace_loading: false,
            trace_loading_more: false,
            trace_error: None,
            trace_has_more: false,
            trace_next_offset: None,
            trace_total: 0,
            trace_seq: 0,
            trace_requested: false,
            trace_version: 0,
            active_tab: DetailTab::Request,
            request_mode: RequestBodyMode::Conversation,
            response_mode: ResponseBodyMode::Preview,
            conversation: ConversationUiState::new(),
            request_body_panel: LogBodyPanelState::new(),
            response_body_panel: LogBodyPanelState::new(),
            log_body_service: LogBodyService::sync(),
            request_headers_open: false,
            response_headers_open: false,
            flow_reasoning_open: false,
            attempt_cards: Vec::new(),
            trace_open: HashSet::new(),
            copied: None,
            curl_dialog: None,
            trace_dialog: None,
            derived: DetailDerived::default(),
        }
    }

    /// 生产环境切到后台解析线程（测试夹具保持同步模式）。
    pub fn use_worker_service(&mut self) {
        self.log_body_service = LogBodyService::with_worker();
    }

    /// 安装主循环 Waker（后台解析完成后唤醒界面）。
    pub fn install_waker(&self, waker: Waker) {
        self.log_body_service.install_waker(waker);
    }

    /// 绑定当前路由的 request_id：切换目标时复位全部目标相关状态（后台服务
    /// 的按内容键缓存保留，复访同一正文命中缓存）。
    pub fn bind_request(&mut self, request_id: &str) {
        if self.bound_request_id.as_deref() == Some(request_id) {
            return;
        }
        // 世代前进：旧目标在途回包到达时因 seq 不匹配被丢弃。
        let detail_seq = self.detail_seq.wrapping_add(1);
        let trace_seq = self.trace_seq.wrapping_add(1);
        let service = std::mem::take(&mut self.log_body_service);
        *self = Self::new();
        self.detail_seq = detail_seq;
        self.trace_seq = trace_seq;
        self.log_body_service = service;
        self.bound_request_id = Some(request_id.to_owned());
    }

    /// 释放目标、轨迹、派生解析与正文解析服务缓存；保留绑定请求、标签与
    /// 正文模式，重新可见时重新取数即可恢复。
    pub fn release_reclaimable(&mut self) {
        self.detail_seq = self.detail_seq.wrapping_add(1);
        self.trace_seq = self.trace_seq.wrapping_add(1);
        self.detail = None;
        self.detail_loading = false;
        self.detail_error = None;
        self.detail_requested = false;
        self.trace_items = Vec::new();
        self.trace_loading = false;
        self.trace_loading_more = false;
        self.trace_error = None;
        self.trace_has_more = false;
        self.trace_next_offset = None;
        self.trace_total = 0;
        self.trace_requested = false;
        self.conversation.reset();
        self.request_body_panel.reset();
        self.response_body_panel.reset();
        self.request_headers_open = false;
        self.response_headers_open = false;
        self.flow_reasoning_open = false;
        self.attempt_cards = Vec::new();
        self.trace_open = HashSet::new();
        self.copied = None;
        self.curl_dialog = None;
        self.trace_dialog = None;
        self.derived = DetailDerived::default();
        self.mode_synced_version = 0;
        self.log_body_service.clear_cache();
    }

    /// 离开详情页（返回列表或切到其他路由）：视图态复位并释放全部目标
    /// 数据与派生缓存，重新进入时重新取数。
    pub fn on_leave(&mut self) {
        self.release_reclaimable();
        self.active_tab = DetailTab::Request;
        self.request_mode = RequestBodyMode::Conversation;
        self.response_mode = ResponseBodyMode::Preview;
        self.bound_request_id = None;
    }

    /// 发起 detail 取数（返回本次世代）。
    pub fn begin_detail_fetch(&mut self) -> u64 {
        self.detail_seq = self.detail_seq.wrapping_add(1);
        self.detail_loading = true;
        self.detail_error = None;
        self.detail_requested = true;
        self.detail_seq
    }

    /// 发起 trace 取数（`more=true` 为「加载更多」）。
    pub fn begin_trace_fetch(&mut self, more: bool) -> u64 {
        self.trace_seq = self.trace_seq.wrapping_add(1);
        if more {
            self.trace_loading_more = true;
        } else {
            self.trace_loading = true;
            self.trace_error = None;
        }
        self.trace_requested = true;
        self.trace_seq
    }

    /// 落地 `getRequestLogDetail` 回包；过期世代丢弃。`Ok(None)` 表示成功但无
    /// 该记录（显示「未找到请求记录」）。
    pub fn apply_detail(
        &mut self,
        seq: u64,
        result: Result<Option<RequestLogDetail>, String>,
    ) -> bool {
        if seq != self.detail_seq {
            return false;
        }
        self.detail_loading = false;
        match result {
            Ok(detail) => {
                self.detail = detail;
                self.detail_error = None;
                self.detail_version = self.detail_version.wrapping_add(1);
            }
            Err(message) => {
                self.detail_error = Some(message);
            }
        }
        true
    }

    /// 落地 `getRequestLogTrace` 回包；过期世代丢弃。`offset=0` 替换首屏，
    /// 否则按页追加。
    pub fn apply_trace(
        &mut self,
        seq: u64,
        offset: i64,
        result: Result<RequestLogTracePage, String>,
    ) -> bool {
        if seq != self.trace_seq {
            return false;
        }
        self.trace_loading = false;
        self.trace_loading_more = false;
        match result {
            Ok(page) => {
                if offset <= 0 {
                    self.trace_items = page.items;
                } else {
                    self.trace_items.extend(page.items);
                }
                self.trace_next_offset = page.next_offset;
                self.trace_has_more = page.next_offset.is_some();
                self.trace_total = page.total;
                self.trace_error = None;
                self.trace_version = self.trace_version.wrapping_add(1);
            }
            Err(message) => {
                self.trace_error = Some(message);
            }
        }
        true
    }

    /// 切换标签页；旧版 RequestTab 卸载重挂载 → 会话查看器状态复位。
    pub fn select_tab(&mut self, tab: DetailTab) {
        if self.active_tab == tab {
            return;
        }
        self.active_tab = tab;
        self.conversation.reset();
        self.flow_reasoning_open = false;
        if tab != DetailTab::Response {
            self.derived.flow.release_docs();
        }
    }

    pub fn open_curl_dialog(&mut self, curl: String) {
        self.curl_dialog = Some(curl);
        self.trace_dialog = None;
    }

    pub fn open_trace_dialog(&mut self) {
        self.trace_dialog = Some(TraceDialogState::default());
        self.curl_dialog = None;
    }

    /// 每帧同步：按（item、detail、trace）版本重建派生缓存；detail 首次落地
    /// 后按预览形态重设正文展示模式。
    pub fn sync_derived(&mut self, item: Option<&CallLogEntry>) {
        let Some(item) = item else {
            // 未找到记录 / 列表尚未加载：派生缓存清空（避免显示上一条的内容）。
            if self.derived.key.is_some() {
                self.derived = DetailDerived::default();
                self.attempt_cards.clear();
            }
            return;
        };
        let key = format!(
            "{}|{}|{}|{}|{}|{}|{}",
            item.request_id,
            self.detail_version,
            self.trace_version,
            item.id,
            item.status,
            item.retry_attempts.len(),
            item.error.as_deref().unwrap_or(""),
        );
        if self.derived.key.as_deref() != Some(key.as_str()) {
            self.rebuild_derived(item, key);
        }
        if self.detail_version != self.mode_synced_version {
            self.mode_synced_version = self.detail_version;
            self.request_mode =
                if self.derived.request_preview.format == PreviewFormat::Conversation {
                    RequestBodyMode::Conversation
                } else {
                    RequestBodyMode::Json
                };
            self.response_mode = if self.derived.response_preview.format == PreviewFormat::Response
            {
                ResponseBodyMode::Preview
            } else {
                ResponseBodyMode::Json
            };
        }
    }

    fn rebuild_derived(&mut self, item: &CallLogEntry, key: String) {
        let detail = self.detail.as_ref();
        let request_body = to_request_log_body(
            detail.and_then(|detail| detail.request_body_text.as_deref()),
            detail.and_then(|detail| detail.request_body_size_bytes),
            detail.and_then(|detail| detail.request_body_truncated),
            None,
        )
        .map(Arc::new);
        let response_content_type =
            content_type_from_headers(detail.and_then(|detail| detail.response_headers.as_ref()));
        let response_body = to_request_log_body(
            detail.and_then(|detail| detail.response_body_text.as_deref()),
            detail.and_then(|detail| detail.response_body_size_bytes),
            detail.and_then(|detail| detail.response_body_truncated),
            response_content_type.as_deref(),
        )
        .map(Arc::new);
        let request_preview = request_body
            .as_deref()
            .map(request_body_preview)
            .unwrap_or_default();
        let response_preview = response_body
            .as_deref()
            .map(response_body_preview)
            .unwrap_or_default();
        let summary = response_summary(response_body.as_deref(), &self.trace_items);
        let attempts = detail_attempts(item, detail);
        let flow = build_flow(&response_preview);
        if attempts != self.derived.attempts {
            // 尝试列表结构变化：每卡展开状态复位（与旧版按 attemptId 重挂载一致）。
            self.attempt_cards = (0..attempts.len())
                .map(|_| AttemptCardUiState::default())
                .collect();
        }
        if self.attempt_cards.len() < attempts.len() {
            self.attempt_cards
                .resize_with(attempts.len(), AttemptCardUiState::default);
        }
        self.derived = DetailDerived {
            key: Some(key),
            request_body,
            response_body,
            request_preview,
            response_preview,
            summary,
            attempts,
            flow,
        };
    }

    /// 按需产出取数意图：非在途且未请求过 detail / trace 时各一次。
    pub fn collect_fetch_actions(
        &mut self,
        item: Option<&CallLogEntry>,
        outcome: &mut CallLogDetailOutcome,
    ) {
        let Some(item) = item else {
            return;
        };
        if is_in_flight(item) {
            return;
        }
        let request_id = item.request_id.clone();
        if !self.detail_requested && self.detail.is_none() && self.detail_error.is_none() {
            self.detail_requested = true;
            self.detail_loading = true;
            outcome
                .actions
                .push(CallLogDetailAction::FetchDetail { request_id });
        }
        if !self.trace_requested
            && matches!(self.active_tab, DetailTab::Attempts | DetailTab::Response)
        {
            self.trace_requested = true;
            self.trace_loading = true;
            outcome.actions.push(CallLogDetailAction::FetchTrace {
                request_id: item.request_id.clone(),
                offset: 0,
                limit: TRACE_PAGE_LIMIT,
            });
        }
    }
}

fn build_flow(preview: &RequestBodyPreview) -> ResponseFlowData {
    let Some(sections) = preview.sections.as_deref() else {
        return ResponseFlowData::default();
    };
    let mut content = Vec::new();
    let mut reasoning = Vec::new();
    let mut refusal = Vec::new();
    let mut tools = Vec::new();
    for section in sections {
        match section.kind {
            ResponseSectionKind::Content => {
                if !section.text.is_empty() {
                    content.push(section.text.as_str());
                }
            }
            ResponseSectionKind::Reasoning => {
                if !section.text.is_empty() {
                    reasoning.push(section.text.as_str());
                }
            }
            ResponseSectionKind::Refusal => {
                if !section.text.is_empty() {
                    refusal.push(section.text.as_str());
                }
            }
            ResponseSectionKind::Tool => tools.push((
                section
                    .name
                    .clone()
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| "tool".to_owned()),
                section.text.clone(),
            )),
        }
    }
    let content = content.join("\n\n");
    let reasoning = reasoning.join("\n\n");
    let refusal = refusal.join("\n\n");
    let (content, content_truncated) = truncate_chars(content, MAX_FLOW_PREVIEW_CHARS);
    let (reasoning, reasoning_truncated) = truncate_chars(reasoning, MAX_FLOW_PREVIEW_CHARS);
    let (refusal, refusal_truncated) = truncate_chars(refusal, MAX_FLOW_PREVIEW_CHARS);
    let mut truncated = content_truncated || reasoning_truncated || refusal_truncated;
    for (_, text) in &mut tools {
        let (cut, cut_off) = truncate_chars(std::mem::take(text), MAX_FLOW_PREVIEW_CHARS);
        *text = cut;
        truncated |= cut_off;
    }
    ResponseFlowData {
        content_doc: None,
        reasoning_doc: None,
        content,
        reasoning,
        refusal,
        tools,
        truncated,
    }
}

fn truncate_chars(text: String, max_chars: usize) -> (String, bool) {
    match text.char_indices().nth(max_chars) {
        Some((byte_index, _)) => (text[..byte_index].to_owned(), true),
        None => (text, false),
    }
}

/// 当前时间戳（毫秒；另存文件名用）。
pub fn timestamp_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_millis())
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod state_tests;
