//! 请求 / 响应正文的会话与内容预览（移植
//! `pages/home/shared/request-body-preview.ts`）。
//!
//! 这是**容错读取器**，不是权威协议实现：识别失败一律回退 raw，不做猜测性
//! 归一。协议识别按独占特征（L7：修复 OpenAI 多模态请求首块 `type:"text"`
//! 被误判为 Anthropic、`tool_calls` 在对话视图丢失）与 L2（Responses 的
//! 数组/对象 `input` 不再被误判为 embeddings）。

use serde_json::{Map, Value, json};

use crate::dto::logs::RequestLogBody;

use super::format::{format_log_body_view, utf16_len};

mod common;
mod request;
mod response;
mod types;

pub use common::content_text;

pub use request::{detect_protocol, request_body_preview};

pub use response::response_body_preview;

pub use types::{
    ConversationMessage, ParsedToolCall, ParsedToolResult, PreviewFormat, PreviewParams,
    PreviewTool, RequestBodyPreview, ResponsePreviewSection, ResponseSectionKind, WireProtocol,
};
