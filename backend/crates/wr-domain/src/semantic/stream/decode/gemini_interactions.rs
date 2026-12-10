//! Google Interactions 上游 SSE 解码：七类核心事件 → 语义事件/层级更新。

use serde_json::{Value, json};

use crate::semantic::diagnostic::ConversionReport;
use crate::semantic::error::SemanticError;
use crate::semantic::interactions::interactions_usage;
use crate::semantic::ir::{ItemKind, StreamKey, StreamUpdate};
use crate::semantic::model::{
    ContentPart, FinishReason, SemanticEvent, ToolArguments, ToolCall, ToolCallId,
};
use crate::sse::SseEvent;

use super::stream_error;

pub(in crate::semantic::stream) fn decode_gemini_interactions_upstream(
    event: &SseEvent,
    value: &Value,
    out: &mut Vec<SemanticEvent>,
    updates: &mut Vec<StreamUpdate>,
) -> bool {
    let kind = value
        .get("event_type")
        .and_then(Value::as_str)
        .or(event.event.as_deref())
        .unwrap_or("");
    match kind {
        "interaction.created" => {
            push_interaction_metadata(value, out);
            let interaction = value.get("interaction").unwrap_or(value);
            let id = interaction
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let model = interaction
                .get("model")
                .and_then(Value::as_str)
                .map(str::to_owned);
            out.push(SemanticEvent::MessageStart {
                id: id.clone(),
                model: model.clone(),
            });
            updates.push(StreamUpdate::ResponseStart {
                source: crate::semantic::model::SourceProtocol::GeminiInteractions,
                id,
                model,
            });
        }
        "interaction.status_update" => {
            push_interaction_metadata(value, out);
            if let Some(usage) = value.get("usage").or_else(|| {
                value
                    .get("interaction")
                    .and_then(|interaction| interaction.get("usage"))
            }) {
                let usage = interactions_usage(usage);
                out.push(SemanticEvent::Usage(usage));
                updates.push(StreamUpdate::Usage(usage));
            }
            let status = value.get("status").and_then(Value::as_str).or_else(|| {
                value
                    .get("interaction")
                    .and_then(|interaction| interaction.get("status"))
                    .and_then(Value::as_str)
            });
            if let Some(status) = status
                && matches!(
                    status,
                    "completed" | "failed" | "budget_exceeded" | "cancelled" | "incomplete"
                )
            {
                emit_status(status, out, updates);
            }
        }
        "step.start" => decode_step_start(value, out, updates),
        "step.delta" => decode_step_delta(value, out, updates),
        "step.stop" => decode_step_stop(value, out, updates),
        "interaction.completed" => {
            push_interaction_metadata(value, out);
            let interaction = value.get("interaction").unwrap_or(value);
            if let Some(usage) = interaction.get("usage") {
                let usage = interactions_usage(usage);
                out.push(SemanticEvent::Usage(usage));
                updates.push(StreamUpdate::Usage(usage));
            }
            if let Some(steps) = interaction.get("steps").and_then(Value::as_array) {
                for (index, step) in steps.iter().enumerate() {
                    if step.get("type").and_then(Value::as_str) == Some("function_call") {
                        let call = interactions_tool_call(step);
                        let item = json!({
                            "type": "function_call",
                            "id": call.id.local,
                            "call_id": call.id.local,
                            "name": call.name,
                            "arguments": call.arguments.as_raw_string(),
                        });
                        out.push(SemanticEvent::Opaque {
                            raw: json!({
                                "protocol": "openai_responses",
                                "type": "response.output_item.done",
                                "output_index": index,
                                "item": item,
                            }),
                        });
                        updates.push(StreamUpdate::ItemSnapshot {
                            key: StreamKey::item(0, index),
                            snapshot: item,
                        });
                    }
                }
            }
            let status = interaction
                .get("status")
                .and_then(Value::as_str)
                .or_else(|| value.get("status").and_then(Value::as_str))
                .unwrap_or("completed");
            // 与非流 decode_response 同规则：interaction 携带 function_call
            // step 即工具终态，不区分 completed / requires_action，保证
            // JSON 与 SSE 两条转换路径对同一上游给出同一客户端契约。
            let tool_action = interaction
                .get("steps")
                .and_then(Value::as_array)
                .is_some_and(|steps| {
                    steps.iter().any(|step| {
                        step.get("type").and_then(Value::as_str) == Some("function_call")
                    })
                });
            if status == "completed" || tool_action {
                let reason = if tool_action {
                    FinishReason::ToolCall
                } else {
                    FinishReason::Stop
                };
                out.push(SemanticEvent::Finish {
                    candidate: 0,
                    reason: reason.clone(),
                });
                out.push(SemanticEvent::StreamEnd { incomplete: false });
                updates.push(StreamUpdate::Finish {
                    candidate: 0,
                    reason,
                });
                updates.push(StreamUpdate::End { incomplete: false });
            } else {
                emit_status(status, out, updates);
            }
        }
        "error" => {
            let error = stream_error(value.get("error").unwrap_or(value));
            out.push(SemanticEvent::Error(error.clone()));
            updates.push(StreamUpdate::Error(error));
        }
        "" => {
            out.push(SemanticEvent::Opaque {
                raw: json!({
                    "protocol": "gemini_interactions",
                    "event": event.event,
                    "data": event.data,
                }),
            });
            updates.push(StreamUpdate::Opaque { raw: value.clone() });
        }
        other => {
            out.push(SemanticEvent::Opaque {
                raw: json!({
                    "protocol": "gemini_interactions",
                    "event_type": other,
                    "event": event.event,
                    "data": event.data,
                }),
            });
            updates.push(StreamUpdate::Opaque { raw: value.clone() });
            return false;
        }
    }
    true
}

fn push_interaction_metadata(value: &Value, out: &mut Vec<SemanticEvent>) {
    let interaction = value.get("interaction").unwrap_or(value);
    let id = interaction
        .get("id")
        .and_then(Value::as_str)
        .or_else(|| value.get("interaction_id").and_then(Value::as_str));
    let status = interaction
        .get("status")
        .and_then(Value::as_str)
        .or_else(|| value.get("status").and_then(Value::as_str));
    let has_continuation_token = value
        .get("continuation_token")
        .is_some_and(|token| !token.is_null())
        || interaction
            .get("continuation_token")
            .is_some_and(|token| !token.is_null());
    if id.is_none() && status.is_none() && !has_continuation_token {
        return;
    }
    out.push(SemanticEvent::Opaque {
        raw: json!({
            "protocol": "gemini_interactions",
            "kind": "interaction_metadata",
            "id": id,
            "status": status,
            "has_continuation_token": has_continuation_token,
        }),
    });
}

fn emit_status(status: &str, out: &mut Vec<SemanticEvent>, updates: &mut Vec<StreamUpdate>) {
    match status {
        "completed" => {
            out.push(SemanticEvent::Finish {
                candidate: 0,
                reason: FinishReason::Stop,
            });
            out.push(SemanticEvent::StreamEnd { incomplete: false });
            updates.push(StreamUpdate::Finish {
                candidate: 0,
                reason: FinishReason::Stop,
            });
            updates.push(StreamUpdate::End { incomplete: false });
        }
        "incomplete" | "cancelled" => {
            out.push(SemanticEvent::StreamEnd { incomplete: true });
            updates.push(StreamUpdate::End { incomplete: true });
        }
        "requires_continuation"
        | "requires_action"
        | "queued"
        | "idle"
        | "in_progress"
        | "failed"
        | "budget_exceeded" => {
            let error = SemanticError {
                category: crate::semantic::error::ErrorCategory::UpstreamService,
                status: Some(502),
                code: Some("interaction_not_completed".to_owned()),
                param: None,
                message: format!("Interactions status '{status}' is not a completed response"),
                retryable: crate::semantic::error::RetryHint::NotRetryable,
                legacy_type: Some("UPSTREAM_PROTOCOL_ERROR".to_owned()),
                raw_excerpt: None,
            };
            out.push(SemanticEvent::Error(error.clone()));
            updates.push(StreamUpdate::Error(error));
        }
        other => {
            let mut report = ConversionReport::semantic();
            report.push(
                crate::semantic::diagnostic::DiagnosticCode::UnmappedEnum,
                "interaction.status",
                format!("unknown Interactions status '{other}'"),
            );
            let error = SemanticError {
                category: crate::semantic::error::ErrorCategory::UpstreamService,
                status: Some(502),
                code: Some("unsupported_interaction_status".to_owned()),
                param: None,
                message: format!("Interactions returned unknown status '{other}'"),
                retryable: crate::semantic::error::RetryHint::NotRetryable,
                legacy_type: Some("UPSTREAM_PROTOCOL_ERROR".to_owned()),
                raw_excerpt: None,
            };
            out.push(SemanticEvent::Error(error.clone()));
            updates.push(StreamUpdate::Error(error));
        }
    }
}

fn step_index(value: &Value) -> usize {
    value
        .get("step_index")
        .and_then(Value::as_u64)
        .or_else(|| value.get("index").and_then(Value::as_u64))
        .or_else(|| value.pointer("/step/index").and_then(Value::as_u64))
        .unwrap_or(0) as usize
}

fn step_value(value: &Value) -> &Value {
    value.get("step").unwrap_or(value)
}

fn decode_step_start(value: &Value, out: &mut Vec<SemanticEvent>, updates: &mut Vec<StreamUpdate>) {
    let index = step_index(value);
    let step = step_value(value);
    let key = StreamKey::new(0, index, 0);
    match step.get("type").and_then(Value::as_str).unwrap_or("") {
        "thought" => {
            out.push(SemanticEvent::ReasoningStart {
                candidate: 0,
                index,
            });
            updates.push(StreamUpdate::ItemStart {
                key: StreamKey::item(0, index),
                id: step.get("id").and_then(Value::as_str).map(str::to_owned),
                kind: ItemKind::Reasoning,
                extensions: Default::default(),
            });
            updates.push(StreamUpdate::ReasoningStart {
                key,
                id: step.get("id").and_then(Value::as_str).map(str::to_owned),
            });
        }
        "model_output" => {
            out.push(SemanticEvent::PartStart {
                candidate: 0,
                index: 0,
                part: ContentPart::Text {
                    text: String::new(),
                },
            });
            updates.push(StreamUpdate::ItemStart {
                key: StreamKey::item(0, index),
                id: step.get("id").and_then(Value::as_str).map(str::to_owned),
                kind: ItemKind::Message,
                extensions: Default::default(),
            });
            updates.push(StreamUpdate::PartStart {
                key,
                id: step.get("id").and_then(Value::as_str).map(str::to_owned),
                part: ContentPart::Text {
                    text: String::new(),
                },
                extensions: Default::default(),
            });
        }
        "function_call" => {
            let call = interactions_tool_call(step);
            out.push(SemanticEvent::ToolCallStart {
                candidate: 0,
                index,
                call: call.clone(),
            });
            updates.push(StreamUpdate::ItemStart {
                key: StreamKey::item(0, index),
                id: Some(call.id.local.clone()),
                kind: ItemKind::ToolCall,
                extensions: Default::default(),
            });
            updates.push(StreamUpdate::ToolStart {
                key,
                tool_index: index,
                call,
            });
        }
        other => {
            let error = unsupported_step(other);
            out.push(SemanticEvent::Error(error.clone()));
            updates.push(StreamUpdate::Error(error));
        }
    }
}

fn decode_step_delta(value: &Value, out: &mut Vec<SemanticEvent>, updates: &mut Vec<StreamUpdate>) {
    let index = step_index(value);
    let key = StreamKey::new(0, index, 0);
    let delta = value.get("delta").unwrap_or(&Value::Null);
    match delta.get("type").and_then(Value::as_str).unwrap_or("") {
        "text" => {
            let text = delta.get("text").and_then(Value::as_str).unwrap_or("");
            out.push(SemanticEvent::PartDelta {
                candidate: 0,
                index: 0,
                text: text.to_owned(),
            });
            updates.push(StreamUpdate::PartDelta {
                key,
                text: text.to_owned(),
            });
        }
        "thought" | "thought_summary" => {
            let text = delta
                .get("text")
                .and_then(Value::as_str)
                .or_else(|| delta.pointer("/content/text").and_then(Value::as_str))
                .unwrap_or("");
            out.push(SemanticEvent::ReasoningDelta {
                candidate: 0,
                index,
                text: text.to_owned(),
            });
            updates.push(StreamUpdate::ReasoningDelta {
                key,
                text: text.to_owned(),
            });
        }
        "function_arguments" | "function_call_arguments" | "arguments_delta" => {
            let fragment = delta
                .get("arguments")
                .and_then(Value::as_str)
                .or_else(|| delta.get("partial_arguments").and_then(Value::as_str))
                .or_else(|| delta.get("text").and_then(Value::as_str))
                .unwrap_or("");
            out.push(SemanticEvent::ToolArgumentsDelta {
                candidate: 0,
                index,
                fragment: fragment.to_owned(),
            });
            updates.push(StreamUpdate::ToolArgumentsDelta {
                key,
                tool_index: index,
                fragment: fragment.to_owned(),
            });
        }
        other => {
            let error = unsupported_step(other);
            out.push(SemanticEvent::Error(error.clone()));
            updates.push(StreamUpdate::Error(error));
        }
    }
}

fn decode_step_stop(value: &Value, out: &mut Vec<SemanticEvent>, updates: &mut Vec<StreamUpdate>) {
    let index = step_index(value);
    let step = step_value(value);
    let key = StreamKey::new(0, index, 0);
    if let Some(usage) = value.get("step_usage").or_else(|| value.get("usage")) {
        let usage = interactions_usage(usage);
        out.push(SemanticEvent::Usage(usage));
        updates.push(StreamUpdate::Usage(usage));
    }
    out.push(SemanticEvent::PartEnd {
        candidate: 0,
        index: if step.get("type").and_then(Value::as_str) == Some("thought") {
            index
        } else {
            0
        },
    });
    updates.push(StreamUpdate::PartEnd { key });
    if step.get("type").and_then(Value::as_str) == Some("function_call") {
        let call = interactions_tool_call(step);
        let item = json!({
            "type": "function_call",
            "id": call.id.local,
            "call_id": call.id.local,
            "name": call.name,
            "arguments": call.arguments.as_raw_string(),
        });
        out.push(SemanticEvent::Opaque {
            raw: json!({
                "protocol": "openai_responses",
                "type": "response.output_item.done",
                "output_index": index,
                "item": item,
            }),
        });
        updates.push(StreamUpdate::ItemSnapshot {
            key: StreamKey::item(0, index),
            snapshot: item,
        });
    }
    updates.push(StreamUpdate::ItemEnd {
        key: StreamKey::item(0, index),
    });
}

fn interactions_tool_call(step: &Value) -> ToolCall {
    let arguments = match step.get("arguments") {
        Some(Value::String(raw)) => ToolArguments::Raw(raw.clone()),
        Some(value) => ToolArguments::Parsed(value.clone()),
        None => ToolArguments::Parsed(json!({})),
    };
    ToolCall {
        id: ToolCallId {
            local: step
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            origin: crate::semantic::model::IdOrigin::Source,
        },
        name: step
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        arguments,
        extensions: Default::default(),
    }
}

fn unsupported_step(kind: &str) -> SemanticError {
    SemanticError {
        category: crate::semantic::error::ErrorCategory::Unsupported,
        status: Some(502),
        code: Some("unsupported_interaction_step".to_owned()),
        param: None,
        message: format!("Interactions stream contains unsupported step type '{kind}'"),
        retryable: crate::semantic::error::RetryHint::NotRetryable,
        legacy_type: Some("UPSTREAM_PROTOCOL_ERROR".to_owned()),
        raw_excerpt: None,
    }
}
