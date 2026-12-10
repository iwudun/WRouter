//! Google Interactions 上游适配器（P4a/P4b）。
//!
//! 只实现 OpenAI Chat/Responses → Interactions 的正向转换；原生
//! Interactions Relay 不经语义内核，反向转换属 P5。

#![allow(clippy::result_large_err)]

use serde_json::{Map, Value, json};

use crate::provider::ProviderProtocol;
use crate::semantic::adapter::{
    AdapterCapabilities, Decoded, OutboundAdapter, OutboundContext, StreamMode,
};
use crate::semantic::diagnostic::{ConversionReport, DiagnosticCode};
use crate::semantic::error::{ErrorCategory, RetryHint, SemanticError};
use crate::semantic::model::{
    FinishReason, IdOrigin, OrderedStep, ReasoningEffort, RequestKind, Role, SemanticRequest,
    SemanticResponse, SourceProtocol, StreamPreference, ToolArguments, ToolCall, ToolCallId,
    ToolChoice, ToolDefinition, ToolResult, Usage,
};

const INTERACTIONS_CHAT: AdapterCapabilities = AdapterCapabilities {
    request_kinds: &[RequestKind::Chat],
    stream_modes: &[StreamMode::NonStream, StreamMode::Stream],
    supports_prefill_continuation: false,
};

pub struct InteractionsOutbound;

impl OutboundAdapter for InteractionsOutbound {
    fn protocol(&self) -> ProviderProtocol {
        ProviderProtocol::Gemini
    }

    fn capabilities(&self) -> AdapterCapabilities {
        INTERACTIONS_CHAT
    }

    fn encode_request(
        &self,
        request: &SemanticRequest,
        _ctx: &OutboundContext,
    ) -> Result<Decoded<Value>, SemanticError> {
        let mut report = request.report();
        let body = encode_request(request, &mut report)?;
        report.mark_lossy_if_needed();
        Ok(Decoded::new(body, report))
    }

    fn decode_response(
        &self,
        raw: &Value,
        _ctx: &OutboundContext,
    ) -> Result<Decoded<SemanticResponse>, SemanticError> {
        let mut report = ConversionReport::semantic();
        let response = decode_response(raw, &mut report)?;
        report.mark_lossy_if_needed();
        Ok(Decoded::new(response, report))
    }
}

/// 在 Inbound decode 前检查原始 OpenAI 请求，防止状态、签名、多模态等
/// 证据在现有 decoder 中被折叠/丢弃后才被发现。
pub fn validate_conversion_request(
    source: SourceProtocol,
    raw: &Value,
) -> Result<(), SemanticError> {
    let Some(map) = raw.as_object() else {
        return Err(invalid_request("OpenAI request must be a JSON object"));
    };
    for key in [
        "previous_response_id",
        "previous_interaction_id",
        "continuation_token",
        "webhook_config",
        "agent",
        "environment",
        "safety_settings",
        "cache_control",
        "service_tier",
        "response_format",
    ] {
        if map.contains_key(key) {
            return Err(invalid_request(format!(
                "Interactions conversion does not support request field '{key}'"
            )));
        }
    }
    if map
        .get("store")
        .is_some_and(|value| value.as_bool() == Some(true))
        || map
            .get("background")
            .is_some_and(|value| value.as_bool() == Some(true))
    {
        return Err(invalid_request(
            "Interactions conversion only supports stateless foreground requests",
        ));
    }
    if source == SourceProtocol::OpenAi
        && map.get("n").and_then(Value::as_u64).is_some_and(|n| n > 1)
    {
        return Err(invalid_request(
            "Interactions conversion does not support multiple candidates",
        ));
    }
    if let Some(tools) = map.get("tools").and_then(Value::as_array) {
        for tool in tools {
            let kind = tool
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("function");
            if kind != "function" {
                return Err(invalid_request(format!(
                    "Interactions conversion does not support built-in tool type '{kind}'"
                )));
            }
        }
    }
    match source {
        SourceProtocol::OpenAi => validate_chat_messages(map.get("messages"))?,
        SourceProtocol::OpenAiResponses => validate_responses_input(map.get("input"))?,
        _ => {}
    }
    Ok(())
}

fn validate_chat_messages(messages: Option<&Value>) -> Result<(), SemanticError> {
    let Some(messages) = messages.and_then(Value::as_array) else {
        return Ok(());
    };
    for message in messages {
        let Some(content) = message.get("content") else {
            continue;
        };
        let Value::Array(parts) = content else {
            continue;
        };
        for part in parts {
            if part.get("thoughtSignature").is_some()
                || part.get("signature").is_some()
                || part.get("encrypted_content").is_some()
            {
                return Err(invalid_request(
                    "Interactions conversion does not support reasoning signatures or encrypted reasoning",
                ));
            }
            let kind = part.get("type").and_then(Value::as_str).unwrap_or("text");
            if !matches!(kind, "text" | "input_text" | "output_text") {
                return Err(invalid_request(format!(
                    "Interactions conversion only supports text content, got '{kind}'"
                )));
            }
        }
    }
    Ok(())
}

fn validate_responses_input(input: Option<&Value>) -> Result<(), SemanticError> {
    let Some(items) = input.and_then(Value::as_array) else {
        return Ok(());
    };
    for item in items {
        let Some(map) = item.as_object() else {
            continue;
        };
        let kind = map.get("type").and_then(Value::as_str).unwrap_or("message");
        match kind {
            "message" => {
                if let Some(parts) = map.get("content").and_then(Value::as_array) {
                    for part in parts {
                        if part.get("thoughtSignature").is_some()
                            || part.get("signature").is_some()
                            || part.get("encrypted_content").is_some()
                        {
                            return Err(invalid_request(
                                "Interactions conversion does not support reasoning signatures or encrypted reasoning",
                            ));
                        }
                        let part_kind = part.get("type").and_then(Value::as_str).unwrap_or("");
                        if !matches!(part_kind, "input_text" | "output_text" | "text") {
                            return Err(invalid_request(format!(
                                "Interactions conversion only supports text content, got '{part_kind}'"
                            )));
                        }
                    }
                }
            }
            "function_call" | "function_call_output" => {}
            "reasoning" => {
                if map.contains_key("encrypted_content") || map.contains_key("signature") {
                    return Err(invalid_request(
                        "Interactions conversion does not support encrypted or signed reasoning",
                    ));
                }
            }
            other => {
                return Err(invalid_request(format!(
                    "Interactions conversion does not support Responses input item '{other}'"
                )));
            }
        }
    }
    Ok(())
}

fn encode_request(
    request: &SemanticRequest,
    report: &mut ConversionReport,
) -> Result<Value, SemanticError> {
    let mut body = Map::new();
    body.insert("model".to_owned(), json!(request.model));
    body.insert(
        "stream".to_owned(),
        json!(matches!(request.stream, StreamPreference::Explicit(true))),
    );
    body.insert("store".to_owned(), Value::Bool(false));

    let mut system_parts = Vec::new();
    let mut input = Vec::new();
    let mut call_names = std::collections::HashMap::new();
    for message in &request.messages {
        match message.role {
            Role::System | Role::Developer => {
                let text = message.joined_text();
                if !text.is_empty() {
                    system_parts.push(text);
                }
            }
            Role::User => {
                let text = message.joined_text();
                if text.is_empty() {
                    return Err(invalid_request(
                        "Interactions conversion got an empty user message",
                    ));
                }
                input.push(json!({
                    "type": "user_input",
                    "content": [{"type": "text", "text": text}],
                }));
            }
            Role::Assistant => {
                if let Some(reasoning) = &message.reasoning {
                    if reasoning.signature.is_some() || !reasoning.opaque.is_empty() {
                        return Err(invalid_request(
                            "Interactions conversion does not support signed or opaque reasoning",
                        ));
                    }
                    if !reasoning.text.is_empty() {
                        input.push(json!({
                            "type": "thought",
                            "summary": [{"type": "text", "text": reasoning.text}],
                        }));
                    }
                }
                let text = message.joined_text();
                if !text.is_empty() {
                    input.push(json!({
                        "type": "model_output",
                        "content": [{"type": "text", "text": text}],
                    }));
                }
                for call in &message.tool_calls {
                    input.push(encode_function_call(call, report)?);
                    if !call.id.local.is_empty() {
                        call_names.insert(call.id.local.clone(), call.name.clone());
                    }
                }
            }
            Role::Tool => {
                let result = message.tool_result.as_ref().ok_or_else(|| {
                    invalid_request("Interactions conversion got a tool message without result")
                })?;
                let mut result = result.clone();
                if result.resolved_by_name.is_none()
                    && let Some(call_id) = result.call_ref.as_ref().map(|id| id.local.as_str())
                {
                    result.resolved_by_name = call_names.get(call_id).cloned();
                }
                input.push(encode_function_result(&result, report));
            }
        }
    }
    if input.is_empty() {
        return Err(invalid_request(
            "Interactions conversion got no input messages",
        ));
    }
    if !system_parts.is_empty() {
        if system_parts.len() > 1 {
            report.push(
                DiagnosticCode::MergedContent,
                "messages[system]",
                "multiple system/developer messages merged".to_owned(),
            );
        }
        body.insert(
            "system_instruction".to_owned(),
            json!(system_parts.join("\n\n")),
        );
    }
    body.insert("input".to_owned(), Value::Array(input));

    let mut generation = Map::new();
    if let Some(value) = request.generation.temperature {
        generation.insert("temperature".to_owned(), json!(value));
    }
    if let Some(value) = request.generation.top_p {
        generation.insert("top_p".to_owned(), json!(value));
    }
    if let Some(value) = request.generation.max_tokens {
        generation.insert("max_output_tokens".to_owned(), json!(value));
    }
    if !request.generation.stop_sequences.is_empty() {
        generation.insert(
            "stop_sequences".to_owned(),
            json!(request.generation.stop_sequences),
        );
    }
    if let Some(effort) = &request.generation.reasoning_effort {
        let level = match effort {
            ReasoningEffort::Minimal | ReasoningEffort::Low => "low",
            ReasoningEffort::Medium => "medium",
            ReasoningEffort::High | ReasoningEffort::Max => "high",
            ReasoningEffort::Off | ReasoningEffort::Opaque(_) => {
                report.push(
                    DiagnosticCode::AdjustedValue,
                    "reasoning.effort",
                    "reasoning effort has no exact Interactions thinking_level; omitted".to_owned(),
                );
                ""
            }
        };
        if !level.is_empty() {
            generation.insert("thinking_level".to_owned(), json!(level));
        }
    }
    if let Some(thinking) = &request.generation.thinking
        && thinking.include_thoughts == Some(true)
    {
        generation.insert("thinking_summaries".to_owned(), Value::Bool(true));
    }
    if let Some(choice) = &request.tool_choice {
        generation.insert("tool_choice".to_owned(), encode_tool_choice(choice, report));
    }
    if !generation.is_empty() {
        body.insert("generation_config".to_owned(), Value::Object(generation));
    }

    if !request.tools.is_empty() {
        body.insert(
            "tools".to_owned(),
            Value::Array(request.tools.iter().map(encode_tool_definition).collect()),
        );
    }
    if request.generation.parallel_tool_calls.is_some() {
        report.push(
            DiagnosticCode::DroppedField,
            "parallel_tool_calls",
            "Interactions has no independent parallel_tool_calls field".to_owned(),
        );
    }
    for field in &request.opaque {
        report.push(
            DiagnosticCode::DroppedField,
            field.path.clone(),
            "OpenAI request field has no Interactions equivalent".to_owned(),
        );
    }
    Ok(Value::Object(body))
}

fn encode_function_call(
    call: &ToolCall,
    report: &mut ConversionReport,
) -> Result<Value, SemanticError> {
    let mut id = call.id.local.clone();
    if id.is_empty() {
        id = format!("call_{}", uuid::Uuid::new_v4().simple());
        report.push(
            DiagnosticCode::RegeneratedId,
            "tool_call.id",
            "missing function call id regenerated".to_owned(),
        );
    }
    let arguments = match &call.arguments {
        ToolArguments::Parsed(value) => value.clone(),
        ToolArguments::Raw(raw) => {
            serde_json::from_str::<Value>(raw).unwrap_or_else(|_| json!({"raw": raw}))
        }
    };
    Ok(json!({
        "type": "function_call",
        "id": id,
        "name": call.name,
        "arguments": arguments,
    }))
}

fn encode_function_result(result: &ToolResult, report: &mut ConversionReport) -> Value {
    let call_id = result
        .call_ref
        .as_ref()
        .map(|id| id.local.clone())
        .or_else(|| result.resolved_by_name.clone())
        .unwrap_or_default();
    if call_id.is_empty() {
        report.push(
            DiagnosticCode::RegeneratedId,
            "function_result.call_id",
            "function result without call id cannot be paired; name fallback used".to_owned(),
        );
    }
    let content = match &result.content {
        Value::String(text) => {
            serde_json::from_str::<Value>(text).unwrap_or_else(|_| Value::String(text.clone()))
        }
        other => other.clone(),
    };
    let value = if result.is_error {
        json!({"is_error": true, "content": content})
    } else {
        content
    };
    json!({
        "type": "function_result",
        "name": result.resolved_by_name.clone().unwrap_or_default(),
        "call_id": call_id,
        "result": value,
    })
}

fn encode_tool_definition(tool: &ToolDefinition) -> Value {
    let mut value = json!({
        "type": "function",
        "name": tool.name,
        "parameters": tool.parameters_schema,
    });
    if let Some(description) = &tool.description {
        value["description"] = json!(description);
    }
    value
}

fn encode_tool_choice(choice: &ToolChoice, report: &mut ConversionReport) -> Value {
    match choice {
        ToolChoice::Auto => json!("auto"),
        ToolChoice::None => json!("none"),
        ToolChoice::Required => json!("required"),
        ToolChoice::Named { name } => json!({"type": "function", "name": name}),
        ToolChoice::Opaque(_value) => {
            report.push(
                DiagnosticCode::UnmappedEnum,
                "tool_choice",
                "opaque tool choice cannot be mapped to Interactions".to_owned(),
            );
            Value::Null
        }
    }
}

fn decode_response(
    raw: &Value,
    report: &mut ConversionReport,
) -> Result<SemanticResponse, SemanticError> {
    let map = raw
        .as_object()
        .ok_or_else(|| invalid_request("Interactions response must be an object"))?;
    const KNOWN: &[&str] = &[
        "id",
        "status",
        "model",
        "system_instruction",
        "input",
        "generation_config",
        "tools",
        "response_format",
        "safety_settings",
        "service_tier",
        "steps",
        "usage",
        "created",
        "updated",
        "output_text",
        "continuation_ids",
        "previous_interaction_id",
        "continuation_token",
        "background",
        "webhook_config",
        "labels",
        "agent",
        "environment",
    ];
    for key in map.keys() {
        if !KNOWN.contains(&key.as_str()) {
            return Err(invalid_request(format!(
                "Interactions response contains unsupported field '{key}'"
            )));
        }
    }
    let status = map
        .get("status")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid_request("Interactions response is missing status"))?;
    let requires_tool_action = status == "requires_action"
        && map
            .get("steps")
            .and_then(Value::as_array)
            .is_some_and(|steps| {
                steps
                    .iter()
                    .any(|step| step.get("type").and_then(Value::as_str) == Some("function_call"))
            });
    if status != "completed" && !requires_tool_action {
        return Err(invalid_request(format!(
            "Interactions response status '{status}' cannot be converted as a completed response"
        )));
    }

    let mut response = SemanticResponse::new();
    response.id = map.get("id").and_then(Value::as_str).map(str::to_owned);
    response.model = map.get("model").and_then(Value::as_str).map(str::to_owned);
    response.usage = map
        .get("usage")
        .filter(|value| value.is_object())
        .map(interactions_usage);
    let mut has_tool_call = false;

    if let Some(steps) = map.get("steps").and_then(Value::as_array) {
        for (index, step) in steps.iter().enumerate() {
            let step = step.as_object().ok_or_else(|| {
                invalid_request(format!("Interactions step {index} must be an object"))
            })?;
            match step.get("type").and_then(Value::as_str).unwrap_or("") {
                "thought" => {
                    if step.contains_key("signature") || step.contains_key("encrypted_content") {
                        return Err(invalid_request(
                            "Interactions thought signature cannot be converted",
                        ));
                    }
                    let text = thought_text(step.get("summary"));
                    if !text.is_empty() {
                        response.ordered_steps.push(OrderedStep::Reasoning { text });
                    }
                }
                "model_output" => {
                    for part in step
                        .get("content")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                    {
                        let kind = part.get("type").and_then(Value::as_str).unwrap_or("");
                        if kind != "text" {
                            return Err(invalid_request(format!(
                                "Interactions model_output part '{kind}' cannot be converted"
                            )));
                        }
                        response.ordered_steps.push(OrderedStep::Text {
                            text: part
                                .get("text")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned(),
                        });
                    }
                }
                "function_call" => {
                    let call = decode_function_call(step, report)?;
                    has_tool_call = true;
                    response.ordered_steps.push(OrderedStep::ToolCall { call });
                }
                "function_result" => {
                    return Err(invalid_request(
                        "Interactions response unexpectedly contains a function result",
                    ));
                }
                other => {
                    return Err(invalid_request(format!(
                        "Interactions response contains unsupported step type '{other}'"
                    )));
                }
            }
        }
    } else if let Some(text) = map.get("output_text").and_then(Value::as_str) {
        response.ordered_steps.push(OrderedStep::Text {
            text: text.to_owned(),
        });
    }

    let finish = if has_tool_call {
        FinishReason::ToolCall
    } else {
        FinishReason::Stop
    };
    response.finish = Some(finish);
    Ok(response)
}

fn thought_text(summary: Option<&Value>) -> String {
    match summary {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| item.get("text").and_then(Value::as_str))
            .collect::<String>(),
        _ => String::new(),
    }
}

fn decode_function_call(
    step: &Map<String, Value>,
    report: &mut ConversionReport,
) -> Result<ToolCall, SemanticError> {
    let name = step
        .get("name")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| invalid_request("Interactions function_call is missing name"))?
        .to_owned();
    let mut id = step
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    if id.is_empty() {
        id = format!("call_{}", uuid::Uuid::new_v4().simple());
        report.push(
            DiagnosticCode::RegeneratedId,
            "steps.function_call.id",
            "missing function call id regenerated".to_owned(),
        );
    }
    let arguments = match step.get("arguments") {
        Some(Value::String(raw)) => ToolArguments::Raw(raw.clone()),
        Some(value) => ToolArguments::Parsed(value.clone()),
        None => ToolArguments::Parsed(json!({})),
    };
    Ok(ToolCall {
        id: ToolCallId {
            local: id,
            origin: IdOrigin::Source,
        },
        name,
        arguments,
        extensions: Default::default(),
    })
}

pub fn interactions_usage(value: &Value) -> Usage {
    let mut usage = Usage::reported();
    usage.input_includes_cache = true;
    usage.output_includes_reasoning = false;
    usage.input = value.get("total_input_tokens").and_then(Value::as_i64);
    usage.output = value.get("total_output_tokens").and_then(Value::as_i64);
    usage.total = value.get("total_tokens").and_then(Value::as_i64);
    usage.reasoning = value.get("total_thought_tokens").and_then(Value::as_i64);
    usage.cache_read = value.get("total_cached_tokens").and_then(Value::as_i64);
    usage
}

fn invalid_request(message: impl Into<String>) -> SemanticError {
    SemanticError {
        category: ErrorCategory::InvalidRequest,
        status: Some(400),
        code: Some("invalid_interactions_conversion".to_owned()),
        param: None,
        message: message.into(),
        retryable: RetryHint::NotRetryable,
        legacy_type: Some("INVALID_ARGUMENT".to_owned()),
        raw_excerpt: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::contract::Operation;
    use crate::semantic::adapter::InboundAdapter;
    use crate::semantic::convert_request_for_operation;
    use serde_json::json;

    #[test]
    fn chat_request_maps_text_tools_and_usage_response() {
        let raw = json!({
            "model": "m",
            "messages": [
                {"role": "system", "content": "be nice"},
                {"role": "user", "content": "hi"},
                {"role": "assistant", "content": "", "tool_calls": [{
                    "id": "call_1", "type": "function",
                    "function": {"name": "lookup", "arguments": "{\"q\":\"hi\"}"}
                }]},
                {"role": "tool", "tool_call_id": "call_1", "content": "ok"}
            ],
            "tools": [{"type": "function", "function": {
                "name": "lookup", "description": "find", "parameters": {"type": "object"}
            }}],
            "temperature": 0.2,
            "max_tokens": 32,
            "stream": false
        });
        let (encoded, report) = convert_request_for_operation(
            SourceProtocol::OpenAi,
            ProviderProtocol::Gemini,
            Operation::GeminiInteractions,
            false,
            &raw,
        )
        .unwrap();
        assert_eq!(encoded["model"], json!("m"));
        assert_eq!(encoded["store"], json!(false));
        assert_eq!(encoded["system_instruction"], json!("be nice"));
        assert_eq!(encoded["input"][0]["type"], json!("user_input"));
        assert_eq!(encoded["input"][1]["type"], json!("function_call"));
        assert_eq!(encoded["input"][1]["id"], json!("call_1"));
        assert_eq!(encoded["input"][2]["type"], json!("function_result"));
        assert_eq!(encoded["generation_config"]["max_output_tokens"], json!(32));
        assert!(report.diagnostics.is_empty(), "{report:?}");

        let upstream = json!({
            "id": "int_1",
            "status": "completed",
            "model": "upstream-model",
            "steps": [
                {"type": "thought", "summary": [{"type": "text", "text": "think"}]},
                {"type": "model_output", "content": [{"type": "text", "text": "hello"}]},
                {"type": "function_call", "id": "call_2", "name": "lookup", "arguments": {"q": "x"}}
            ],
            "usage": {
                "total_input_tokens": 3, "total_output_tokens": 4,
                "total_tokens": 7, "total_thought_tokens": 1, "total_cached_tokens": 2
            }
        });
        let decoded = InteractionsOutbound
            .decode_response(
                &upstream,
                &OutboundContext {
                    target_operation: Operation::GeminiInteractions,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(decoded.value.id.as_deref(), Some("int_1"));
        assert_eq!(decoded.value.joined_text(), "hello");
        assert!(decoded.value.candidates.is_empty());
        assert!(decoded.value.ordered_steps.iter().any(|step| matches!(
            step,
            OrderedStep::ToolCall { call } if call.name == "lookup"
        )));
        let usage = decoded.value.usage.unwrap();
        assert_eq!(usage.input, Some(3));
        assert_eq!(usage.reasoning, Some(1));
        assert_eq!(usage.cache_read, Some(2));
    }

    #[test]
    fn ordered_steps_are_preserved_for_responses_and_rejected_when_chat_cannot_express_them() {
        let upstream = json!({
            "id": "int_order",
            "status": "completed",
            "steps": [
                {"type": "thought", "summary": [{"type": "text", "text": "think"}]},
                {"type": "model_output", "content": [{"type": "text", "text": "before"}]},
                {"type": "function_call", "id": "call_1", "name": "lookup", "arguments": {}},
                {"type": "model_output", "content": [{"type": "text", "text": "after"}]}
            ]
        });
        let decoded = InteractionsOutbound
            .decode_response(
                &upstream,
                &OutboundContext {
                    target_operation: Operation::GeminiInteractions,
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(decoded.value.candidates.is_empty());
        assert_eq!(decoded.value.ordered_steps.len(), 4);

        let encoded = crate::semantic::openai_responses::Inbound
            .encode_response(&decoded.value)
            .unwrap();
        let types: Vec<&str> = encoded.value["output"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["type"].as_str().unwrap())
            .collect();
        assert_eq!(
            types,
            vec!["reasoning", "message", "function_call", "message"]
        );
        assert_eq!(encoded.value["output_text"], json!("beforeafter"));

        assert!(
            crate::semantic::openai_chat::Inbound
                .encode_response(&decoded.value)
                .is_err()
        );
    }

    #[test]
    fn requires_action_with_function_call_is_a_tool_terminal() {
        let upstream = json!({
            "id": "int_action",
            "status": "requires_action",
            "steps": [
                {"type": "function_call", "id": "call_1", "name": "lookup", "arguments": {"q": "x"}}
            ]
        });
        let decoded = InteractionsOutbound
            .decode_response(
                &upstream,
                &OutboundContext {
                    target_operation: Operation::GeminiInteractions,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(decoded.value.finish, Some(FinishReason::ToolCall));
        assert!(decoded.value.incomplete.is_none());
    }

    #[test]
    fn conversion_rejects_stateful_and_multimodal_requests_before_decode() {
        for raw in [
            json!({"model": "m", "input": "hi", "previous_response_id": "resp_1"}),
            json!({"model": "m", "input": "hi", "store": true}),
            json!({"model": "m", "input": [{"type": "input_image", "image_url": "x"}]}),
            json!({"model": "m", "input": "hi", "tools": [{"type": "web_search_preview"}]}),
        ] {
            assert!(validate_conversion_request(SourceProtocol::OpenAiResponses, &raw).is_err());
        }
    }
}
