//! 统一语义模型与协议适配管线(方案 20261011_01 §3;契约
//! 20261012_01 §2)。
//!
//! 纯类型 + 协议边缘适配器:无 I/O、无 HTTP、无认证/凭据 ——
//! provider/路由/端点/headers 一律不进内核。编解码只经适配器,
//! 本模块类型不作为 wire 格式。
//!
//! 阶段 B 覆盖非流面;流事件生命周期与 relay 迁移在阶段 C。

pub mod adapter;
pub mod anthropic;
pub mod client_stream;
pub mod diagnostic;
pub mod envelope;
pub mod error;
pub mod finish;
pub mod gemini;
pub mod interactions;
pub mod ir;
pub mod model;
pub mod openai_chat;
pub mod openai_responses;
pub mod parts;
pub mod responses_target;
pub mod source;
pub mod stream;
pub mod synthesis;
pub mod tool_names;
mod util;

use serde_json::Value;

use crate::protocol::contract::Operation;
use crate::provider::ProviderProtocol;
use crate::semantic::adapter::{Decoded, OutboundAdapter, OutboundContext};
use crate::semantic::model::SemanticResponse;

pub use adapter::ensure_combination_supported;
pub use diagnostic::{ConversionDiagnostic, ConversionReport, ConversionStrategy, DiagnosticCode};
pub use error::{ErrorCategory, RetryHint, SemanticError};
pub use model::{
    ContentPart, Extensions, FinishReason, GenerationOptions, IdOrigin, IncompleteReason, Message,
    OpaqueField, OrderedStep, ReasoningBlock, RequestKind, ResponseCandidate, Role, SemanticEvent,
    SemanticRequest, SourceProtocol, StreamPreference, ToolArguments, ToolCall, ToolCallId,
    ToolChoice, ToolDefinition, ToolResult, Usage,
};

// ---------------------------------------------------------------------------
// 管线入口(B6 接线语义)
// ---------------------------------------------------------------------------

/// 出站适配器选择:openai 上游按 style 分流，Gemini 按目标 operation 分流。
fn outbound_adapter(
    target: ProviderProtocol,
    native_responses: bool,
    target_operation: Operation,
) -> &'static dyn OutboundAdapter {
    let _ = native_responses;
    adapter::outbound_for_operation(target, target_operation)
}

fn legacy_target_operation(
    source: SourceProtocol,
    target: ProviderProtocol,
    native_responses: bool,
) -> Operation {
    match target {
        ProviderProtocol::OpenAi if native_responses => Operation::Responses,
        ProviderProtocol::OpenAi => Operation::ChatCompletions,
        ProviderProtocol::Anthropic => Operation::Messages,
        ProviderProtocol::Gemini if source == SourceProtocol::GeminiInteractions => {
            Operation::GeminiInteractions
        }
        ProviderProtocol::Gemini if source == SourceProtocol::GeminiStream => {
            Operation::GeminiStreamGenerateContent
        }
        ProviderProtocol::Gemini => Operation::GeminiGenerateContent,
    }
}

/// 客户端请求 → 上游请求体:Inbound decode → Outbound encode。
/// 组合门禁(`ensure_combination_supported`)由调用方先行;
/// `source == target` 的原生透传格不经本管线(保真约束)。
pub fn convert_request(
    source: SourceProtocol,
    target: ProviderProtocol,
    native_responses: bool,
    payload: &Value,
) -> Result<(Value, ConversionReport), SemanticError> {
    let target_operation = legacy_target_operation(source, target, native_responses);
    convert_request_for_operation(source, target, target_operation, native_responses, payload)
}

/// 目标 operation 已知时的请求转换入口。
#[allow(clippy::result_large_err)]
pub fn convert_request_for_operation(
    source: SourceProtocol,
    target: ProviderProtocol,
    target_operation: Operation,
    native_responses: bool,
    payload: &Value,
) -> Result<(Value, ConversionReport), SemanticError> {
    adapter::ensure_combination_supported_for_operation(source, target, target_operation)?;
    if target_operation == Operation::GeminiInteractions {
        interactions::validate_conversion_request(source, payload)?;
    }
    let inbound = adapter::inbound(source).ok_or_else(|| {
        SemanticError::unsupported(format!("入口协议 {} 无语义适配器", source.as_str()))
    })?;
    let decoded_request = inbound.decode_request(payload)?;
    let ctx = OutboundContext {
        native_responses,
        kind: decoded_request.value.kind,
        target_operation,
    };
    let encoded = outbound_adapter(target, native_responses, target_operation)
        .encode_request(&decoded_request.value, &ctx)?;
    let mut report = decoded_request.report;
    report.diagnostics.extend(encoded.report.diagnostics);
    report.mark_lossy_if_needed();
    Ok((encoded.value, report))
}

/// 上游非流响应 JSON → 客户端协议形态:Outbound decode → Inbound encode。
///
/// 报告带 `source_usage`(20261126_01 §4.2):decode 阶段按**上游协议**
/// 解出的语义用量连同计费标记一并返回,计费/日志据此取上游语义,
/// 不读转换后的客户端 body。
pub fn convert_response(
    source: SourceProtocol,
    target: ProviderProtocol,
    native_responses: bool,
    upstream: &Value,
) -> Result<(Value, ConversionReport), SemanticError> {
    let target_operation = legacy_target_operation(source, target, native_responses);
    convert_response_for_operation(
        source,
        target,
        target_operation,
        native_responses,
        upstream,
        "",
    )
}

/// 目标 operation 已知时的响应转换入口；`requested_model` 非空时按目标
/// 客户端协议回写 model，日志中的实际上游模型由转发层单独保留。
#[allow(clippy::result_large_err)]
pub fn convert_response_for_operation(
    source: SourceProtocol,
    target: ProviderProtocol,
    target_operation: Operation,
    native_responses: bool,
    upstream: &Value,
    requested_model: &str,
) -> Result<(Value, ConversionReport), SemanticError> {
    adapter::ensure_combination_supported_for_operation(source, target, target_operation)?;
    let inbound = adapter::inbound(source).ok_or_else(|| {
        SemanticError::unsupported(format!("入口协议 {} 无语义适配器", source.as_str()))
    })?;
    let ctx = OutboundContext {
        native_responses,
        kind: source.request_kind(),
        target_operation,
    };
    let mut decoded_response: Decoded<SemanticResponse> =
        outbound_adapter(target, native_responses, target_operation)
            .decode_response(upstream, &ctx)?;
    // 上游语义的计费归属在解码侧按协议落定(与流式解码器同一口径):
    // openai 系 / gemini 的输入计数含缓存;anthropic 互斥;gemini 的
    // candidatesTokenCount 不含 thoughts。
    if let Some(usage) = decoded_response.value.usage.as_mut() {
        match target {
            ProviderProtocol::Anthropic => {
                usage.input_includes_cache = false;
            }
            ProviderProtocol::Gemini => {
                usage.input_includes_cache = true;
                usage.output_includes_reasoning = false;
            }
            _ => {
                usage.input_includes_cache = true;
            }
        }
    }
    if !requested_model.is_empty()
        && matches!(
            source,
            SourceProtocol::OpenAi | SourceProtocol::OpenAiResponses
        )
    {
        decoded_response.value.model = Some(requested_model.to_owned());
    }
    let mut report = decoded_response.report;
    report.source_usage = decoded_response.value.usage;
    let encoded = inbound.encode_response(&decoded_response.value)?;
    report.diagnostics.extend(encoded.report.diagnostics);
    report.mark_lossy_if_needed();
    Ok((encoded.value, report))
}

/// 客户端协议形态的完整响应 JSON → 语义响应。
///
/// 用于 A6/缓存重放:缓存里存的是**客户端协议形态**,必须先按同一协议
/// 解码回语义响应,再交给目标编码器;不能拿目标 JSON 直接拼帧。
pub fn decode_client_response(
    source: SourceProtocol,
    value: &Value,
) -> Result<SemanticResponse, SemanticError> {
    if !value.is_object() {
        return Err(SemanticError::unsupported(
            "客户端响应不是 JSON 对象,无法按协议语义解码",
        ));
    }
    let mut report = ConversionReport::semantic();
    let response = match source {
        SourceProtocol::OpenAi => openai_chat::decode_chat_completion(value, &mut report),
        SourceProtocol::OpenAiResponses => {
            openai_responses::decode_responses_json(value, &mut report)
        }
        SourceProtocol::Anthropic => anthropic::decode_anthropic_message(value, &mut report),
        SourceProtocol::Gemini | SourceProtocol::GeminiStream => {
            gemini::decode_gemini_response(value, &mut report)
        }
        SourceProtocol::GeminiInteractions | SourceProtocol::OpenAiEmbeddings => {
            return Err(SemanticError::unsupported(format!(
                "入口协议 {} 没有可重放为流的语义响应解码器",
                source.as_str()
            )));
        }
    };
    Ok(response)
}

/// 上游错误信封(B7):语义错误 → `(http_status, client_envelope)`。
pub fn encode_error_for(
    source: SourceProtocol,
    error: &SemanticError,
    attempts: Option<&[String]>,
) -> (u16, Value) {
    match adapter::inbound(source) {
        Some(inbound) => inbound.encode_error(error, attempts),
        // 无适配器入口(embeddings)沿用 openai 形态。
        None => envelope::encode_error(SourceProtocol::OpenAi, error, attempts),
    }
}

#[cfg(test)]
mod tests;
