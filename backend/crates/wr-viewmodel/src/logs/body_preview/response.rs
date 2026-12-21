use super::request::{is_previewable, raw_preview};
use super::*;

use super::types::*;

use super::common::*;

/// 响应正文预览（按协议分支解析内容/reasoning/工具）。
pub fn response_body_preview(body: &RequestLogBody) -> RequestBodyPreview {
    let raw = body.text.as_str();
    if !is_previewable(body, raw) {
        return raw_preview(raw, WireProtocol::Unknown);
    }
    let parsed = format_log_body_view(Some(body)).json;
    let Some(Value::Object(root)) = parsed else {
        return raw_preview(raw, WireProtocol::Unknown);
    };
    let protocol = detect_protocol(&root);
    let sections = extract_response_sections(&root, protocol);
    if sections.is_empty() {
        return raw_preview(raw, protocol);
    }
    let text = sections
        .iter()
        .map(|section| section.text.as_str())
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    RequestBodyPreview {
        format: PreviewFormat::Response,
        messages: None,
        params: None,
        parsed: true,
        protocol,
        sections: Some(sections),
        tools: None,
        text,
    }
}

pub(super) fn extract_response_sections(
    root: &Map<String, Value>,
    protocol: WireProtocol,
) -> Vec<ResponsePreviewSection> {
    match protocol {
        WireProtocol::Anthropic => anthropic_response_sections(root),
        WireProtocol::Gemini => gemini_response_sections(root),
        WireProtocol::OpenAiResponses => responses_response_sections(root),
        _ => chat_response_sections(root),
    }
}

pub(super) fn section(
    kind: ResponseSectionKind,
    name: Option<String>,
    text: String,
) -> ResponsePreviewSection {
    ResponsePreviewSection { kind, name, text }
}

pub(super) fn chat_response_sections(root: &Map<String, Value>) -> Vec<ResponsePreviewSection> {
    let mut sections = Vec::new();
    let choices = match root.get("choices") {
        Some(Value::Array(items)) => items.as_slice(),
        _ => &[],
    };
    let first = choices.first().and_then(Value::as_object);
    let message = first
        .and_then(|first| first.get("message"))
        .and_then(Value::as_object);
    let delta = first
        .and_then(|first| first.get("delta"))
        .and_then(Value::as_object);
    let reasoning = coalesce_value(message, &["reasoning_content"])
        .or_else(|| coalesce_value(message, &["reasoning"]))
        .or_else(|| coalesce_value(delta, &["reasoning_content"]))
        .or_else(|| coalesce_value(delta, &["reasoning"]))
        .or_else(|| coalesce_value(Some(root), &["reasoning_content"]))
        .or_else(|| coalesce_value(Some(root), &["thinking"]));
    if let Some(reasoning) = reasoning {
        sections.push(section(
            ResponseSectionKind::Reasoning,
            None,
            content_text(reasoning),
        ));
    }
    let content = coalesce_value(message, &["content"])
        .or_else(|| coalesce_value(delta, &["content"]))
        .or_else(|| coalesce_value(Some(root), &["output_text"]));
    if let Some(content) = content
        && !matches!(content, Value::String(text) if text.is_empty())
    {
        sections.push(section(
            ResponseSectionKind::Content,
            None,
            content_text(content),
        ));
    }
    let refusal =
        coalesce_value(message, &["refusal"]).or_else(|| coalesce_value(delta, &["refusal"]));
    if let Some(Value::String(refusal)) = refusal
        && !refusal.is_empty()
    {
        sections.push(section(ResponseSectionKind::Refusal, None, refusal.clone()));
    }
    let calls = coalesce_value(message, &["tool_calls"])
        .or_else(|| coalesce_value(delta, &["tool_calls"]))
        .or_else(|| coalesce_value(Some(root), &["tool_calls"]));
    if let Some(Value::Array(calls)) = calls {
        for (index, call) in calls.iter().enumerate() {
            let Some(call) = call.as_object() else {
                continue;
            };
            let function = call
                .get("function")
                .and_then(Value::as_object)
                .unwrap_or(call);
            let name =
                string_field(function.get("name")).unwrap_or_else(|| format!("Tool {}", index + 1));
            let text = content_text_with_default(
                Some(function),
                &["arguments", "input"],
                Value::String(String::new()),
            );
            sections.push(section(ResponseSectionKind::Tool, Some(name), text));
        }
    }
    sections
}

pub(super) fn anthropic_response_sections(
    root: &Map<String, Value>,
) -> Vec<ResponsePreviewSection> {
    let mut sections = Vec::new();
    let content: Vec<&Map<String, Value>> = match root.get("content") {
        Some(Value::Array(blocks)) => blocks.iter().filter_map(Value::as_object).collect(),
        _ => Vec::new(),
    };
    for block in content {
        match block.get("type").and_then(Value::as_str) {
            Some("thinking") => sections.push(section(
                ResponseSectionKind::Reasoning,
                None,
                content_text_with_default(Some(block), &["thinking"], Value::String(String::new())),
            )),
            Some("redacted_thinking") => sections.push(section(
                ResponseSectionKind::Reasoning,
                None,
                "[redacted thinking]".to_owned(),
            )),
            Some("text") => sections.push(section(
                ResponseSectionKind::Content,
                None,
                content_text_with_default(Some(block), &["text"], Value::String(String::new())),
            )),
            Some("tool_use") => {
                let name = string_field(block.get("name")).unwrap_or_else(|| "tool_use".to_owned());
                let text =
                    content_text_with_default(Some(block), &["input"], Value::Object(Map::new()));
                sections.push(section(ResponseSectionKind::Tool, Some(name), text));
            }
            Some("tool_result") => {
                let name = string_field(block.get("tool_use_id"))
                    .unwrap_or_else(|| "tool_result".to_owned());
                let text = content_text_with_default(
                    Some(block),
                    &["content"],
                    Value::String(String::new()),
                );
                sections.push(section(ResponseSectionKind::Tool, Some(name), text));
            }
            _ => {}
        }
    }
    sections
}

pub(super) fn gemini_response_sections(root: &Map<String, Value>) -> Vec<ResponsePreviewSection> {
    let mut sections = Vec::new();
    let candidates = match root.get("candidates") {
        Some(Value::Array(items)) => items.as_slice(),
        _ => &[],
    };
    let first = candidates.first().and_then(Value::as_object);
    let content = first
        .and_then(|first| first.get("content"))
        .and_then(Value::as_object);
    let parts: Vec<&Map<String, Value>> = content
        .and_then(|content| content.get("parts"))
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_object).collect())
        .unwrap_or_default();
    for part in parts {
        if part.get("thought") == Some(&Value::Bool(true))
            && let Some(Value::String(text)) = part.get("text")
        {
            sections.push(section(ResponseSectionKind::Reasoning, None, text.clone()));
        } else if let Some(Value::String(text)) = part.get("text") {
            sections.push(section(ResponseSectionKind::Content, None, text.clone()));
        }
        if let Some(call) = part.get("functionCall").and_then(Value::as_object) {
            let name = string_field(call.get("name")).unwrap_or_else(|| "functionCall".to_owned());
            let text = content_text_with_default(Some(call), &["args"], Value::Object(Map::new()));
            sections.push(section(ResponseSectionKind::Tool, Some(name), text));
        }
    }
    sections
}

pub(super) fn responses_response_sections(
    root: &Map<String, Value>,
) -> Vec<ResponsePreviewSection> {
    let mut sections = Vec::new();
    let output: Vec<&Map<String, Value>> = match root.get("output") {
        Some(Value::Array(items)) => items.iter().filter_map(Value::as_object).collect(),
        _ => Vec::new(),
    };
    for item in output {
        match item.get("type").and_then(Value::as_str) {
            Some("reasoning") => sections.push(section(
                ResponseSectionKind::Reasoning,
                None,
                content_text_with_default(
                    Some(item),
                    &["summary", "content"],
                    Value::String(String::new()),
                ),
            )),
            Some("function_call") => {
                let name =
                    string_field(item.get("name")).unwrap_or_else(|| "function_call".to_owned());
                let text = string_field(item.get("arguments")).unwrap_or_default();
                sections.push(section(ResponseSectionKind::Tool, Some(name), text));
            }
            Some("message") => {
                let parts: Vec<&Map<String, Value>> = match item.get("content") {
                    Some(Value::Array(parts)) => {
                        parts.iter().filter_map(Value::as_object).collect()
                    }
                    _ => Vec::new(),
                };
                for part in parts {
                    match part.get("type").and_then(Value::as_str) {
                        Some("output_text") => sections.push(section(
                            ResponseSectionKind::Content,
                            None,
                            content_text_with_default(
                                Some(part),
                                &["text"],
                                Value::String(String::new()),
                            ),
                        )),
                        Some("refusal") => sections.push(section(
                            ResponseSectionKind::Refusal,
                            None,
                            content_text_with_default(
                                Some(part),
                                &["refusal", "text"],
                                Value::String(String::new()),
                            ),
                        )),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    // 流式增量形态（delta 直接挂在根上）。
    if sections.is_empty()
        && let Some(Value::String(output_text)) = root.get("output_text")
        && !output_text.is_empty()
    {
        sections.push(section(
            ResponseSectionKind::Content,
            None,
            output_text.clone(),
        ));
    }
    sections
}

/// 请求 tools 声明（chat/responses/anthropic/gemini 四种形态）。
pub(super) fn preview_tools(
    root: &Map<String, Value>,
    protocol: WireProtocol,
) -> Option<Vec<PreviewTool>> {
    let values = match root.get("tools") {
        Some(Value::Array(items)) => items.as_slice(),
        _ => &[],
    };
    let mut tools = Vec::new();
    for value in values {
        let Some(value) = value.as_object() else {
            continue;
        };
        if protocol == WireProtocol::Gemini {
            // gemini：tools[] 内是 functionDeclarations 数组。
            let declarations: &[Value] = match value.get("functionDeclarations") {
                Some(Value::Array(items)) => items.as_slice(),
                _ => &[],
            };
            for declaration in declarations {
                let Some(declaration) = declaration.as_object() else {
                    continue;
                };
                let Some(name) = string_field(declaration.get("name")) else {
                    continue;
                };
                if name.is_empty() {
                    continue;
                }
                tools.push(PreviewTool {
                    description: string_field(declaration.get("description")).unwrap_or_default(),
                    name,
                    parameters: coalesce_value(Some(declaration), &["parameters"])
                        .cloned()
                        .unwrap_or_else(|| Value::Object(Map::new())),
                });
            }
            continue;
        }
        // chat / responses：{type:"function", function:{...}}；anthropic 顶层平铺。
        let function = value
            .get("function")
            .and_then(Value::as_object)
            .unwrap_or(value);
        let Some(name) = string_field(function.get("name")) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        tools.push(PreviewTool {
            description: string_field(function.get("description")).unwrap_or_default(),
            name,
            parameters: coalesce_value(Some(function), &["parameters", "input_schema"])
                .cloned()
                .unwrap_or_else(|| Value::Object(Map::new())),
        });
    }
    if tools.is_empty() { None } else { Some(tools) }
}

/// 会话级参数（model/max_tokens/stream/tool_choice；gemini 取 toolConfig）。
pub(super) fn preview_params(root: &Map<String, Value>) -> PreviewParams {
    let generation_config = root.get("generationConfig").and_then(Value::as_object);
    let max_tokens = number_value(root.get("max_tokens"))
        .or_else(|| number_value(root.get("max_completion_tokens")))
        .or_else(|| number_value(root.get("maxTokens")))
        .or_else(|| {
            generation_config.and_then(|config| number_value(config.get("maxOutputTokens")))
        });
    let stream = match root.get("stream") {
        Some(Value::Bool(value)) => Some(*value),
        _ => None,
    };
    let tool_choice = root
        .get("tool_choice")
        .filter(|value| !value.is_null())
        .cloned()
        .or_else(|| {
            root.get("toolConfig")
                .and_then(Value::as_object)
                .map(|config| Value::Object(config.clone()))
        });
    PreviewParams {
        max_tokens,
        model: string_field(root.get("model")),
        stream,
        tool_choice,
    }
}
