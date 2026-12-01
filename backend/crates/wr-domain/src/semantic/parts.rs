//! 协议内容块解码共享助手(语义适配器公用)。
//!
//! 全部遵循 Python 值语义(`py_bool`/`py_str`/`py_int`/`py_json_dumps`),
//! 与既有镜像实现保持一致;未知块原样进 `ContentPart::Opaque`。

use serde_json::{Value, json};

use crate::python_semantics::{py_bool, py_str};
use crate::semantic::diagnostic::{ConversionReport, DiagnosticCode};
use crate::semantic::model::ContentPart;

pub(crate) fn opt_str(value: Option<&Value>) -> Option<String> {
    value.and_then(py_str)
}

/// 出站 Opaque 块按目标位置校验/修补。入口 decoder 的类型集不能直接
/// 当作目标合法集：Anthropic system 与 message、Chat 与 Responses 的
/// 合法块不同，未知块也可能只是“带签名的正文”。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OpaqueTargetContext {
    OpenAiChatPart,
    OpenAiResponsesInput,
    AnthropicSystemBlock,
    AnthropicMessageBlock,
    GeminiPart,
}

/// 把源协议 Opaque 块编码成目标可接受的形态。
///
/// - 目标认识的块原样保留（Anthropic 的 cache_control / redacted_thinking）；
/// - 非目标字段显式剥离并记 DroppedField；
/// - 无 type 的 text、带 thoughtSignature 的正文先抢救文本；
/// - 无法表达时整块丢弃并记 DroppedField，不把保留误记为有损。
pub(crate) fn encode_opaque_for_target(
    kind_hint: Option<&str>,
    raw: &Value,
    target: OpaqueTargetContext,
    report: &mut ConversionReport,
    path: &str,
) -> Option<Value> {
    let mut value = raw.clone();

    if !matches!(
        target,
        OpaqueTargetContext::AnthropicSystemBlock
            | OpaqueTargetContext::AnthropicMessageBlock
    ) && let Some(map) = value.as_object_mut()
        && map.remove("cache_control").is_some()
    {
        report.push(
            DiagnosticCode::DroppedField,
            format!("{path}.cache_control"),
            "cache_control 跨协议不迁移".to_owned(),
        );
    }

    if !matches!(target, OpaqueTargetContext::GeminiPart)
        && let Some(map) = value.as_object_mut()
        && map.remove("thoughtSignature").is_some()
    {
        report.push(
            DiagnosticCode::DroppedField,
            format!("{path}.thoughtSignature"),
            "thoughtSignature 跨协议不迁移".to_owned(),
        );
    }

    if kind_hint == Some("redacted_thinking") {
        if matches!(target, OpaqueTargetContext::AnthropicMessageBlock) {
            return Some(value);
        }
        report.push_dropped(
            DiagnosticCode::DroppedField,
            path,
            "redacted_thinking 只保留给 Anthropic message".to_owned(),
            value,
        );
        return None;
    }

    let valid = match target {
        OpaqueTargetContext::OpenAiChatPart => is_valid_openai_chat_block(&value),
        OpaqueTargetContext::OpenAiResponsesInput => {
            value.get("type").and_then(Value::as_str) == Some("input_text")
        }
        OpaqueTargetContext::AnthropicSystemBlock => {
            is_valid_anthropic_block(&value, false)
        }
        OpaqueTargetContext::AnthropicMessageBlock => {
            is_valid_anthropic_block(&value, true)
        }
        OpaqueTargetContext::GeminiPart => is_valid_gemini_block(&value),
    };
    if valid {
        return Some(value);
    }

    if let Some(text) = value.get("text").and_then(Value::as_str) {
        return Some(match target {
            OpaqueTargetContext::OpenAiChatPart => json!({"type": "text", "text": text}),
            OpaqueTargetContext::OpenAiResponsesInput => {
                json!({"type": "input_text", "text": text})
            }
            OpaqueTargetContext::AnthropicSystemBlock
            | OpaqueTargetContext::AnthropicMessageBlock => {
                json!({"type": "text", "text": text})
            }
            OpaqueTargetContext::GeminiPart => json!({"text": text}),
        });
    }

    report.push_dropped(
        DiagnosticCode::DroppedField,
        path,
        "目标协议无法表达该 Opaque 块".to_owned(),
        value,
    );
    None
}

fn is_valid_openai_chat_block(value: &Value) -> bool {
    let Some(map) = value.as_object() else {
        return false;
    };
    match map.get("type").and_then(Value::as_str).unwrap_or("") {
        "text" => map.get("text").and_then(Value::as_str).is_some(),
        "image_url" => map
            .get("image_url")
            .and_then(Value::as_object)
            .and_then(|image| image.get("url"))
            .and_then(Value::as_str)
            .is_some(),
        "input_audio" => map
            .get("input_audio")
            .and_then(Value::as_object)
            .and_then(|audio| audio.get("data"))
            .and_then(Value::as_str)
            .is_some(),
        "file" => map
            .get("file")
            .and_then(Value::as_object)
            .is_some_and(|file| {
                file.get("file_id").and_then(Value::as_str).is_some()
                    || file.get("file_data").and_then(Value::as_str).is_some()
            }),
        "refusal" => map.get("refusal").and_then(Value::as_str).is_some(),
        _ => false,
    }
}

fn is_valid_anthropic_block(value: &Value, message: bool) -> bool {
    let Some(map) = value.as_object() else {
        return false;
    };
    let kind = map.get("type").and_then(Value::as_str).unwrap_or("");
    if !message {
        return kind == "text" && map.get("text").and_then(Value::as_str).is_some();
    }
    match kind {
        "text" => map.get("text").and_then(Value::as_str).is_some(),
        "image" => map
            .get("source")
            .and_then(Value::as_object)
            .is_some_and(|source| match source.get("type").and_then(Value::as_str) {
                Some("url") => source.get("url").and_then(Value::as_str).is_some(),
                Some("base64") => {
                    source.get("media_type").and_then(Value::as_str).is_some()
                        && source.get("data").and_then(Value::as_str).is_some()
                }
                _ => false,
            }),
        "document" => map.get("source").and_then(Value::as_object).is_some(),
        "thinking" => map.get("thinking").and_then(Value::as_str).is_some(),
        "redacted_thinking" => map.get("data").and_then(Value::as_str).is_some(),
        "tool_use" => {
            map.get("id").and_then(Value::as_str).is_some()
                && map.get("name").and_then(Value::as_str).is_some()
                && map.get("input").is_some()
        }
        "tool_result" => map.get("tool_use_id").and_then(Value::as_str).is_some(),
        _ => false,
    }
}

fn is_valid_gemini_block(value: &Value) -> bool {
    let Some(map) = value.as_object() else {
        return false;
    };
    map.get("text").and_then(Value::as_str).is_some()
        || map.get("inlineData").and_then(Value::as_object).is_some()
        || map.get("inline_data").and_then(Value::as_object).is_some()
        || map.get("fileData").and_then(Value::as_object).is_some()
        || map.get("functionCall").and_then(Value::as_object).is_some()
        || map.get("functionResponse").and_then(Value::as_object).is_some()
}


/// openai chat `content`(string | parts 数组 | null)→ 内容块。
pub(crate) fn parts_from_chat_content(value: &Value) -> Vec<ContentPart> {
    match value {
        Value::Null => Vec::new(),
        Value::String(text) => vec![ContentPart::Text {
            text: text.clone(),
        }],
        Value::Array(items) => items.iter().map(part_from_chat_block).collect(),
        other => vec![ContentPart::Opaque {
            kind_hint: None,
            value: other.clone(),
        }],
    }
}

/// openai chat 单个 content part。
pub(crate) fn part_from_chat_block(block: &Value) -> ContentPart {
    let kind = block.get("type").and_then(Value::as_str).unwrap_or("");
    match kind {
        "text" | "input_text" | "output_text" => ContentPart::Text {
            text: opt_str(block.get("text")).unwrap_or_default(),
        },
        "image_url" => {
            let url = block
                .get("image_url")
                .and_then(|v| v.get("url"))
                .or_else(|| block.get("url"))
                .and_then(py_str)
                .unwrap_or_default();
            ContentPart::ImageRef { url }
        }
        "input_image" => ContentPart::ImageRef {
            url: opt_str(block.get("image_url"))
                .or_else(|| opt_str(block.get("file_id")))
                .unwrap_or_default(),
        },
        "refusal" => ContentPart::Refusal {
            text: opt_str(block.get("refusal")).unwrap_or_default(),
        },
        // 带协议特有字段(cache_control 等)的块原样保留。
        _ => ContentPart::Opaque {
            kind_hint: Some(kind.to_owned()),
            value: block.clone(),
        },
    }
}

/// 消息级未知键 → 扩展保留(raw 与 semantic 并存;编码器决定是否
/// 重放,丢弃时记 DroppedField)。
pub(crate) fn preserve_extra_keys(
    message: &Value,
    modeled: &[&str],
    extensions: &mut crate::semantic::model::Extensions,
    report: &mut ConversionReport,
    path: &str,
) {
    let Some(map) = message.as_object() else {
        return;
    };
    for (key, value) in map {
        if !modeled.contains(&key.as_str()) {
            extensions.insert("openai", &format!("extra/{key}"), value.clone());
            report.push(
                DiagnosticCode::OpaquePreserved,
                format!("{path}.{key}"),
                "消息级未识别键以扩展保留".to_owned(),
            );
        }
    }
}

/// 空 content 的文本聚合(与旧实现 text concat 语义一致:仅 Text 块)。
pub(crate) fn joined_text(parts: &[ContentPart]) -> String {
    let mut out = String::new();
    for part in parts {
        if let ContentPart::Text { text } = part {
            out.push_str(text);
        }
    }
    out
}

/// 工具定义 schema 的真值兜底(falsy → `{}`,镜像 `or_default(&json!({}))`)。
pub(crate) fn schema_or_empty(value: Option<&Value>) -> Value {
    match value {
        Some(v) if py_bool(v) => v.clone(),
        _ => json!({}),
    }
}
