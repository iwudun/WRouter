//! 日志正文解析、流聚合与响应摘要（移植 `pages/home/shared/logs/*`、
//! `request-body-preview.ts`、`response-summary.ts` 与
//! `components/shared/log-body-core.ts`）。

pub mod body_core;
pub mod body_preview;
pub mod format;
pub mod partial_json;
pub mod response_summary;
pub mod stream_aggregate;

pub use body_core::{
    LOG_BODY_AUTO_EXPAND_ENTRY_LIMIT, LOG_BODY_AUTO_EXPAND_TEXT_LIMIT, LOG_BODY_CHILD_ENTRY_LIMIT,
    LOG_BODY_EXPAND_ALL_CONTAINER_CAP, LOG_BODY_FILTER_LINE_CAP, LOG_BODY_FULL_STRING_CAP,
    LOG_BODY_LONG_STRING_LIMIT, LogBodyCache, LogBodyChildrenBatch, LogBodyContainerInfo,
    LogBodyEntryKind, LogBodyExpandAllResult, LogBodyFilterCache, LogBodyFilterResult,
    LogBodyNodeEntry, LogBodyPrimitiveInfo, LogBodyPrimitiveKind, LogBodyStringResult,
    LogBodyValueDescriptor, LogBodyView, LogBodyViewMeta, children_batch_at, create_log_body_view,
    describe_value, expand_all_paths, filter_log_body_lines, string_at,
};
pub use body_preview::{
    ConversationMessage, ParsedToolCall, ParsedToolResult, PreviewFormat, PreviewParams,
    PreviewTool, RequestBodyPreview, ResponsePreviewSection, ResponseSectionKind, WireProtocol,
    content_text, detect_protocol, request_body_preview, response_body_preview,
};
pub use format::{
    FormattedLogBody, format_js_number, format_log_body_view, format_log_datetime,
    is_json_container, json_child_path, parse_log_stream_payloads,
};
pub use partial_json::{parse_log_json, parse_partial_json};
pub use response_summary::{ResponseSummary, ResponseTerminal, ResponseUsage, response_summary};
pub use stream_aggregate::{aggregate_log_stream_payloads, aggregate_parsed_stream_json};

#[cfg(test)]
mod tests;
