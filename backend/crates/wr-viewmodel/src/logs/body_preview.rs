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

/// 详情页展示适配器的协议判定结果（`WireProtocol`）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WireProtocol {
    #[default]
    Unknown,
    OpenAiChat,
    OpenAiResponses,
    Anthropic,
    Gemini,
    Embeddings,
}

impl WireProtocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::OpenAiChat => "openai_chat",
            Self::OpenAiResponses => "openai_responses",
            Self::Anthropic => "anthropic",
            Self::Gemini => "gemini",
            Self::Embeddings => "embeddings",
        }
    }
}

impl std::fmt::Display for WireProtocol {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl PartialEq<&str> for WireProtocol {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<WireProtocol> for &str {
    fn eq(&self, other: &WireProtocol) -> bool {
        *self == other.as_str()
    }
}

/// 预览形态（`RequestBodyPreview.format`）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PreviewFormat {
    #[default]
    Raw,
    Conversation,
    Response,
}

impl PreviewFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Raw => "raw",
            Self::Conversation => "conversation",
            Self::Response => "response",
        }
    }
}

impl std::fmt::Display for PreviewFormat {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl PartialEq<&str> for PreviewFormat {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<PreviewFormat> for &str {
    fn eq(&self, other: &PreviewFormat) -> bool {
        *self == other.as_str()
    }
}

/// 响应内容分节类型（`ResponsePreviewSection.kind`）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ResponseSectionKind {
    #[default]
    Content,
    Reasoning,
    Tool,
    Refusal,
}

impl ResponseSectionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Content => "content",
            Self::Reasoning => "reasoning",
            Self::Tool => "tool",
            Self::Refusal => "refusal",
        }
    }
}

impl std::fmt::Display for ResponseSectionKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl PartialEq<&str> for ResponseSectionKind {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<ResponseSectionKind> for &str {
    fn eq(&self, other: &ResponseSectionKind) -> bool {
        *self == other.as_str()
    }
}

/// 解析出的工具调用（`ParsedToolCall`）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParsedToolCall {
    pub arguments: String,
    pub id: Option<String>,
    pub name: String,
}

/// 解析出的工具结果（`ParsedToolResult`）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParsedToolResult {
    /// 关联的调用 id（协议缺失时为 `None`，由 name 关联）。
    pub call_id: Option<String>,
    pub content: String,
    pub is_error: bool,
    pub name: Option<String>,
}

/// 会话消息（`ConversationMessage`）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConversationMessage {
    pub content: String,
    pub index: usize,
    /// 协议本地标识（Responses item id；其它协议无）。
    pub item_id: Option<String>,
    /// 原始 content 数组（多模态 part 识别用；纯字符串消息无）。
    pub content_parts: Option<Vec<Value>>,
    /// 思考文本（anthropic thinking / gemini thought / openai reasoning_content）。
    pub reasoning: Option<String>,
    /// tool 消息关联的调用 id。
    pub tool_call_id: Option<String>,
    /// 该消息里的工具调用（assistant 消息）。
    pub tool_calls: Option<Vec<ParsedToolCall>>,
    pub role: String,
    /// 该消息里的工具结果（anthropic tool_result / gemini functionResponse）。
    pub tool_results: Option<Vec<ParsedToolResult>>,
    pub raw: Value,
}

/// 请求里声明的工具定义（`PreviewTool`）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PreviewTool {
    pub description: String,
    pub name: String,
    pub parameters: Value,
}

/// 会话级请求参数（`PreviewParams`）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PreviewParams {
    pub max_tokens: Option<f64>,
    pub model: Option<String>,
    pub stream: Option<bool>,
    pub tool_choice: Option<Value>,
}

/// 响应内容分节（`ResponsePreviewSection`）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResponsePreviewSection {
    pub kind: ResponseSectionKind,
    pub name: Option<String>,
    pub text: String,
}

/// 请求 / 响应正文预览（`RequestBodyPreview`）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RequestBodyPreview {
    pub format: PreviewFormat,
    pub messages: Option<Vec<ConversationMessage>>,
    pub params: Option<PreviewParams>,
    pub parsed: bool,
    pub protocol: WireProtocol,
    pub sections: Option<Vec<ResponsePreviewSection>>,
    pub tools: Option<Vec<PreviewTool>>,
    pub text: String,
}

/// 预览可用性守卫：正文非空、非 base64、长度在帽内。帽取捕获帽（512KB）的
/// 4 倍冗余 —— SSE 聚合/部分树恢复都在毫秒级，大正文不再一刀切回退原文
/// （2026-10-25：此前 128KB 帽把典型 ZCode 会话正文（数百 KB）整个拒掉）。
const PREVIEW_TEXT_LIMIT: usize = 2 * 1024 * 1024;

const ANTHROPIC_BLOCK_TYPES: [&str; 7] = [
    "text",
    "image",
    "tool_use",
    "tool_result",
    "thinking",
    "redacted_thinking",
    "document",
];

/// 消息级内容数组里 Anthropic 独占的 block 类型（L7：不含 `text`，
/// 避免 OpenAI 多模态请求的 `{type:"text"}` 块被误判为 Anthropic）。
const ANTHROPIC_MESSAGE_BLOCK_TYPES: [&str; 6] = [
    "image",
    "tool_use",
    "tool_result",
    "thinking",
    "redacted_thinking",
    "document",
];

/// 消息级内容数组里的 OpenAI 特征 block 类型（出现任一即判 `openai_chat`）。
const OPENAI_MESSAGE_BLOCK_TYPES: [&str; 9] = [
    "image_url",
    "input_text",
    "input_image",
    "input_audio",
    "input_file",
    "file",
    "tool_calls",
    "function_call",
    "output_text",
];

/// Responses item 类型（用于把 `input` 数组与普通 chat messages 区分开）。
const RESPONSES_ITEM_TYPES: [&str; 9] = [
    "function_call",
    "function_call_output",
    "reasoning",
    "message",
    "item_reference",
    "computer_call",
    "computer_call_output",
    "web_search_call",
    "file_search_call",
];

/// 请求正文预览（按协议分支解析会话结构）。
pub fn request_body_preview(body: &RequestLogBody) -> RequestBodyPreview {
    let raw = body.text.as_str();
    if !is_previewable(body, raw) {
        return raw_preview(raw, WireProtocol::Unknown);
    }
    let parsed = format_log_body_view(Some(body)).json;
    let Some(Value::Object(root)) = parsed else {
        return raw_preview(raw, WireProtocol::Unknown);
    };
    let protocol = detect_protocol(&root);
    if protocol == WireProtocol::Embeddings {
        return raw_preview(raw, protocol);
    }
    let Some(messages) = extract_messages(&root, protocol) else {
        return raw_preview(raw, protocol);
    };
    if messages.is_empty() {
        return raw_preview(raw, protocol);
    }
    let text = messages
        .iter()
        .map(|message| format!("{}\n{}", message.role, message.content))
        .collect::<Vec<_>>()
        .join("\n\n");
    RequestBodyPreview {
        format: PreviewFormat::Conversation,
        messages: Some(messages),
        params: Some(preview_params(&root)),
        parsed: true,
        protocol,
        sections: None,
        tools: preview_tools(&root, protocol),
        text,
    }
}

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

fn raw_preview(raw: &str, protocol: WireProtocol) -> RequestBodyPreview {
    RequestBodyPreview {
        format: PreviewFormat::Raw,
        messages: None,
        params: None,
        parsed: false,
        protocol,
        sections: None,
        tools: None,
        text: raw.to_owned(),
    }
}

fn is_previewable(body: &RequestLogBody, raw: &str) -> bool {
    !raw.is_empty() && utf16_len(raw) <= PREVIEW_TEXT_LIMIT && body.encoding != "base64"
}

/// 协议判定：按判别字段而不是「像不像」—— 每个分支都要有独占特征。
/// 无法判定返回 `Unknown`，由调用方回退 raw。
pub fn detect_protocol(root: &Map<String, Value>) -> WireProtocol {
    // Gemini：contents / candidates / systemInstruction / usageMetadata。
    if root.get("contents").is_some_and(Value::is_array)
        || root.get("candidates").is_some_and(Value::is_array)
    {
        return WireProtocol::Gemini;
    }
    if root.get("systemInstruction").is_some_and(Value::is_object)
        || root.get("usageMetadata").is_some_and(Value::is_object)
    {
        return WireProtocol::Gemini;
    }
    // Responses：object:"response" / 顶层 type:response.* / instructions /
    // input 为 Responses item 数组（带 function_call 等 type）。
    if root.get("object").and_then(Value::as_str) == Some("response") {
        return WireProtocol::OpenAiResponses;
    }
    if root
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(|value| value.starts_with("response."))
    {
        return WireProtocol::OpenAiResponses;
    }
    if root.contains_key("instructions") {
        return WireProtocol::OpenAiResponses;
    }
    if let Some(Value::Array(output)) = root.get("output")
        && (root.contains_key("input") || !output.is_empty())
    {
        return WireProtocol::OpenAiResponses;
    }
    if let Some(Value::Array(input)) = root.get("input") {
        if input.iter().any(is_responses_item) {
            return WireProtocol::OpenAiResponses;
        }
        // L2：Responses 的 input 可以是对象数组（消息/内容项）——对象项不是
        // embeddings 的合法输入（string | string[] | number[] | number[][]）。
        if input.iter().any(Value::is_object) {
            return WireProtocol::OpenAiResponses;
        }
    }
    if root.get("input").is_some_and(Value::is_object) {
        return WireProtocol::OpenAiResponses;
    }
    // Anthropic：顶层 type:message + content 数组，或 messages + 字符串 system，
    // 或消息内容里出现 anthropic 独占 block 类型（且无 OpenAI 特征），或响应体
    // 只有 content 数组（无 choices/candidates —— 那些已被上面的分支排掉）。
    if root.get("type").and_then(Value::as_str) == Some("message")
        && root.get("content").is_some_and(Value::is_array)
    {
        return WireProtocol::Anthropic;
    }
    if root.get("messages").is_some_and(Value::is_array)
        && root.get("system").is_some_and(Value::is_string)
    {
        return WireProtocol::Anthropic;
    }
    if let Some(Value::Array(messages)) = root.get("messages") {
        // L7：扫描全部消息的全部内容块。OpenAI 特征（image_url / input_text /
        // input_image / tool_calls 等）优先于 Anthropic 独占块；`text` 块
        // 两种协议共用，不再作为 Anthropic 判据。
        let mut has_openai_feature = false;
        let mut has_anthropic_exclusive = false;
        for message in messages {
            let Some(message) = message.as_object() else {
                continue;
            };
            if message.get("tool_calls").is_some_and(Value::is_array)
                || message.get("function_call").is_some_and(Value::is_object)
            {
                has_openai_feature = true;
            }
            if let Some(Value::Array(parts)) = message.get("content") {
                for part in parts {
                    let Some(part) = part.as_object() else {
                        continue;
                    };
                    if let Some(part_type) = part.get("type").and_then(Value::as_str) {
                        if OPENAI_MESSAGE_BLOCK_TYPES.contains(&part_type) {
                            has_openai_feature = true;
                        }
                        if ANTHROPIC_MESSAGE_BLOCK_TYPES.contains(&part_type) {
                            has_anthropic_exclusive = true;
                        }
                    }
                }
            }
        }
        if has_openai_feature {
            return WireProtocol::OpenAiChat;
        }
        if has_anthropic_exclusive {
            return WireProtocol::Anthropic;
        }
        return WireProtocol::OpenAiChat;
    }
    if let Some(Value::Array(content)) = root.get("content")
        && let Some(block) = content.iter().find_map(Value::as_object)
        && let Some(block_type) = block.get("type").and_then(Value::as_str)
        && ANTHROPIC_BLOCK_TYPES.contains(&block_type)
    {
        return WireProtocol::Anthropic;
    }
    // Embeddings：input 存在且没有对话结构。
    if root.contains_key("input") && !matches!(root.get("output"), Some(Value::Array(_))) {
        return WireProtocol::Embeddings;
    }
    if let Some(Value::Array(data)) = root.get("data")
        && data
            .first()
            .and_then(Value::as_object)
            .is_some_and(|item| item.contains_key("embedding"))
    {
        return WireProtocol::Embeddings;
    }
    WireProtocol::Unknown
}

fn is_responses_item(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    record
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(|item_type| RESPONSES_ITEM_TYPES.contains(&item_type))
}

fn extract_messages(
    root: &Map<String, Value>,
    protocol: WireProtocol,
) -> Option<Vec<ConversationMessage>> {
    match protocol {
        WireProtocol::OpenAiChat => Some(chat_messages(root.get("messages"))),
        WireProtocol::Anthropic => Some(anthropic_messages(root)),
        WireProtocol::Gemini => Some(gemini_messages(root)),
        WireProtocol::OpenAiResponses => Some(responses_messages(root)),
        // unknown：仍尝试 messages（容错），但不声称具体协议。
        _ => {
            if root.get("messages").is_some_and(Value::is_array) {
                Some(chat_messages(root.get("messages")))
            } else {
                None
            }
        }
    }
}

fn chat_messages(values: Option<&Value>) -> Vec<ConversationMessage> {
    let Some(Value::Array(items)) = values else {
        return Vec::new();
    };
    let mut messages = Vec::new();
    for (index, value) in items.iter().enumerate() {
        let Some(record) = value.as_object() else {
            continue;
        };
        let role = string_field(record.get("role"))
            .or_else(|| string_field(record.get("type")))
            .unwrap_or_else(|| format!("message {}", index + 1));
        let tool_calls = parse_chat_tool_calls(record.get("tool_calls"));
        let content = coalesce_value(Some(record), &["content", "parts", "text", "input"])
            .cloned()
            .unwrap_or_else(|| Value::String(String::new()));
        let mut message = ConversationMessage {
            content: content_text(&content),
            content_parts: content.as_array().cloned(),
            index,
            item_id: None,
            reasoning: string_field(record.get("reasoning_content"))
                .or_else(|| string_field(record.get("reasoning"))),
            tool_call_id: None,
            tool_calls: if tool_calls.is_empty() {
                None
            } else {
                Some(tool_calls)
            },
            role,
            tool_results: None,
            raw: value.clone(),
        };
        let tool_call_id = string_field(record.get("tool_call_id"));
        if let Some(id) = &tool_call_id
            && !id.is_empty()
        {
            message.tool_call_id = Some(id.clone());
        }
        if let Some(name) = string_field(record.get("name"))
            && !name.is_empty()
            && message.role == "tool"
        {
            message.tool_results = Some(vec![ParsedToolResult {
                call_id: tool_call_id,
                content: message.content.clone(),
                is_error: false,
                name: Some(name),
            }]);
        }
        messages.push(message);
    }
    messages
}

fn parse_chat_tool_calls(value: Option<&Value>) -> Vec<ParsedToolCall> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    let mut calls = Vec::new();
    for item in items {
        let Some(record) = item.as_object() else {
            continue;
        };
        let function = record
            .get("function")
            .and_then(Value::as_object)
            .unwrap_or(record);
        let Some(name) = string_field(function.get("name")) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        calls.push(ParsedToolCall {
            arguments: string_field(function.get("arguments")).unwrap_or_default(),
            id: string_field(record.get("id")),
            name,
        });
    }
    calls
}

fn anthropic_messages(root: &Map<String, Value>) -> Vec<ConversationMessage> {
    let mut messages = Vec::new();
    let system = root.get("system");
    match system {
        Some(Value::String(text)) if !text.is_empty() => {
            messages.push(ConversationMessage {
                content: text.clone(),
                index: 0,
                role: "system".to_owned(),
                raw: json!({ "role": "system", "content": text }),
                ..Default::default()
            });
        }
        Some(Value::Array(_)) => {
            messages.push(ConversationMessage {
                content: content_text(system.unwrap_or(&Value::Null)),
                index: 0,
                role: "system".to_owned(),
                raw: json!({
                    "role": "system",
                    "content": system.cloned().unwrap_or(Value::Null),
                }),
                ..Default::default()
            });
        }
        _ => {}
    }
    let offset = messages.len();
    let values: &[Value] = match root.get("messages") {
        Some(Value::Array(items)) => items,
        _ => &[],
    };
    for (index, value) in values.iter().enumerate() {
        let Some(record) = value.as_object() else {
            continue;
        };
        let role =
            string_field(record.get("role")).unwrap_or_else(|| format!("message {}", index + 1));
        let blocks: Vec<&Map<String, Value>> = match record.get("content") {
            Some(Value::Array(parts)) => parts.iter().filter_map(Value::as_object).collect(),
            _ => Vec::new(),
        };
        let content = record.get("content").cloned().unwrap_or(Value::Null);
        let mut message = ConversationMessage {
            content: content_text(&content),
            content_parts: content.as_array().cloned(),
            index: offset + index,
            item_id: None,
            reasoning: anthropic_reasoning(&blocks),
            tool_call_id: None,
            tool_calls: None,
            role,
            tool_results: None,
            raw: value.clone(),
        };
        let mut calls = Vec::new();
        for block in &blocks {
            if block.get("type").and_then(Value::as_str) != Some("tool_use") {
                continue;
            }
            let Some(name) = string_field(block.get("name")) else {
                continue;
            };
            if name.is_empty() {
                continue;
            }
            calls.push(ParsedToolCall {
                arguments: content_text_with_default(
                    Some(block),
                    &["input"],
                    Value::Object(Map::new()),
                ),
                id: string_field(block.get("id")),
                name,
            });
        }
        if !calls.is_empty() {
            message.tool_calls = Some(calls);
        }
        let mut results = Vec::new();
        for block in &blocks {
            if block.get("type").and_then(Value::as_str) != Some("tool_result") {
                continue;
            }
            results.push(ParsedToolResult {
                call_id: string_field(block.get("tool_use_id")),
                content: content_text_with_default(
                    Some(block),
                    &["content"],
                    Value::String(String::new()),
                ),
                is_error: block.get("is_error") == Some(&Value::Bool(true)),
                name: None,
            });
        }
        if !results.is_empty() {
            message.tool_results = Some(results);
        }
        messages.push(message);
    }
    messages
}

/// anthropic 消息内 thinking / redacted_thinking 块聚合为思考文本。
fn anthropic_reasoning(blocks: &[&Map<String, Value>]) -> Option<String> {
    let mut parts = Vec::new();
    for block in blocks {
        match block.get("type").and_then(Value::as_str) {
            Some("thinking") => {
                parts.push(content_text_with_default(
                    Some(block),
                    &["thinking"],
                    Value::String(String::new()),
                ));
            }
            Some("redacted_thinking") => parts.push("[redacted thinking]".to_owned()),
            _ => {}
        }
    }
    let joined = parts
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    if joined.is_empty() {
        None
    } else {
        Some(joined)
    }
}

fn gemini_messages(root: &Map<String, Value>) -> Vec<ConversationMessage> {
    let mut messages = Vec::new();
    if let Some(system) = root.get("systemInstruction").and_then(Value::as_object) {
        let mut raw = Map::new();
        raw.insert("role".to_owned(), Value::String("system".to_owned()));
        for (key, value) in system {
            raw.insert(key.clone(), value.clone());
        }
        messages.push(ConversationMessage {
            content: content_text_with_default(
                Some(system),
                &["parts"],
                Value::String(String::new()),
            ),
            index: 0,
            role: "system".to_owned(),
            raw: Value::Object(raw),
            ..Default::default()
        });
    }
    let offset = messages.len();
    let contents: &[Value] = match root.get("contents") {
        Some(Value::Array(items)) => items,
        _ => &[],
    };
    for (index, value) in contents.iter().enumerate() {
        let Some(record) = value.as_object() else {
            continue;
        };
        let raw_role = string_field(record.get("role"));
        let role = match raw_role {
            Some(role) if role == "model" => "assistant".to_owned(),
            Some(role) => role,
            None => format!("message {}", index + 1),
        };
        let parts_value = record.get("parts").cloned().unwrap_or(Value::Null);
        let parts: Vec<&Map<String, Value>> = parts_value
            .as_array()
            .map(|items| items.iter().filter_map(Value::as_object).collect())
            .unwrap_or_default();
        let mut message = ConversationMessage {
            content: content_text(&parts_value),
            content_parts: parts_value.as_array().cloned(),
            index: offset + index,
            item_id: None,
            reasoning: gemini_reasoning(&parts),
            tool_call_id: None,
            tool_calls: None,
            role,
            tool_results: None,
            raw: value.clone(),
        };
        let mut calls = Vec::new();
        for part in &parts {
            let Some(call) = part.get("functionCall").and_then(Value::as_object) else {
                continue;
            };
            let Some(name) = string_field(call.get("name")) else {
                continue;
            };
            if name.is_empty() {
                continue;
            }
            calls.push(ParsedToolCall {
                arguments: content_text_with_default(
                    Some(call),
                    &["args"],
                    Value::Object(Map::new()),
                ),
                id: string_field(call.get("id")),
                name,
            });
        }
        if !calls.is_empty() {
            message.tool_calls = Some(calls);
        }
        let mut results = Vec::new();
        for part in &parts {
            let Some(response) = part.get("functionResponse").and_then(Value::as_object) else {
                continue;
            };
            results.push(ParsedToolResult {
                call_id: string_field(response.get("id")),
                content: content_text_with_default(
                    Some(response),
                    &["response"],
                    Value::Object(Map::new()),
                ),
                is_error: false,
                name: string_field(response.get("name")),
            });
        }
        if !results.is_empty() {
            message.tool_results = Some(results);
        }
        messages.push(message);
    }
    messages
}

/// gemini parts 中 `thought:true` 的文本聚合为思考文本。
fn gemini_reasoning(parts: &[&Map<String, Value>]) -> Option<String> {
    let joined = parts
        .iter()
        .filter(|part| part.get("thought") == Some(&Value::Bool(true)))
        .filter_map(|part| part.get("text").and_then(Value::as_str))
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    if joined.is_empty() {
        None
    } else {
        Some(joined)
    }
}

fn responses_messages(root: &Map<String, Value>) -> Vec<ConversationMessage> {
    let mut messages = Vec::new();
    if let Some(Value::String(instructions)) = root.get("instructions")
        && !instructions.is_empty()
    {
        messages.push(ConversationMessage {
            content: instructions.clone(),
            index: 0,
            role: "system".to_owned(),
            raw: json!({ "role": "system", "content": instructions }),
            ..Default::default()
        });
    }
    let input = root.get("input");
    let items: Vec<Value> = match input {
        Some(Value::Array(items)) => items.clone(),
        Some(Value::String(text)) => vec![json!({ "role": "user", "content": text })],
        _ => Vec::new(),
    };
    let offset = messages.len();
    for (index, value) in items.iter().enumerate() {
        if let Value::String(text) = &value {
            messages.push(ConversationMessage {
                content: text.clone(),
                index: offset + index,
                role: "user".to_owned(),
                raw: value.clone(),
                ..Default::default()
            });
            continue;
        }
        let Some(record) = value.as_object() else {
            continue;
        };
        let item_type = string_field(record.get("type"));
        if item_type.as_deref() == Some("function_call") {
            let name = string_field(record.get("name")).unwrap_or_else(|| "tool".to_owned());
            let args = string_field(record.get("arguments")).unwrap_or_default();
            let call_id =
                string_field(record.get("call_id")).or_else(|| string_field(record.get("id")));
            messages.push(ConversationMessage {
                content: args.clone(),
                index: offset + index,
                item_id: string_field(record.get("id")),
                raw: value.clone(),
                role: "assistant".to_owned(),
                tool_calls: Some(vec![ParsedToolCall {
                    arguments: args,
                    id: call_id,
                    name,
                }]),
                ..Default::default()
            });
            continue;
        }
        if item_type.as_deref() == Some("function_call_output") {
            let output =
                content_text_with_default(Some(record), &["output"], Value::String(String::new()));
            let call_id = string_field(record.get("call_id"));
            messages.push(ConversationMessage {
                content: output.clone(),
                index: offset + index,
                item_id: string_field(record.get("id")),
                raw: value.clone(),
                role: "tool".to_owned(),
                tool_call_id: call_id.clone(),
                tool_results: Some(vec![ParsedToolResult {
                    call_id,
                    content: output,
                    is_error: false,
                    name: None,
                }]),
                ..Default::default()
            });
            continue;
        }
        let role = string_field(record.get("role")).unwrap_or_else(|| {
            if item_type.as_deref() == Some("reasoning") {
                "reasoning".to_owned()
            } else {
                format!("message {}", index + 1)
            }
        });
        let content = coalesce_value(Some(record), &["content", "text", "summary"])
            .cloned()
            .unwrap_or_else(|| Value::String(String::new()));
        messages.push(ConversationMessage {
            content: content_text(&content),
            content_parts: content.as_array().cloned(),
            index: offset + index,
            item_id: string_field(record.get("id")),
            raw: value.clone(),
            role,
            ..Default::default()
        });
    }
    messages
}

fn extract_response_sections(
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

fn section(
    kind: ResponseSectionKind,
    name: Option<String>,
    text: String,
) -> ResponsePreviewSection {
    ResponsePreviewSection { kind, name, text }
}

fn chat_response_sections(root: &Map<String, Value>) -> Vec<ResponsePreviewSection> {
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

fn anthropic_response_sections(root: &Map<String, Value>) -> Vec<ResponsePreviewSection> {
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

fn gemini_response_sections(root: &Map<String, Value>) -> Vec<ResponsePreviewSection> {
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

fn responses_response_sections(root: &Map<String, Value>) -> Vec<ResponsePreviewSection> {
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
fn preview_tools(root: &Map<String, Value>, protocol: WireProtocol) -> Option<Vec<PreviewTool>> {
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
fn preview_params(root: &Map<String, Value>) -> PreviewParams {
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

fn number_value(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64().filter(|value| value.is_finite()),
        _ => None,
    }
}

/// `contentText`：字符串原样；数组逐项（字符串 / part.text / part.thinking /
/// 其余 compact JSON）换行拼接；其它非 null 值 pretty JSON。
pub fn content_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .map(|part| match part {
                Value::String(text) => text.clone(),
                Value::Object(record) => {
                    if let Some(Value::String(text)) = record.get("text") {
                        return text.clone();
                    }
                    if let Some(Value::String(thinking)) = record.get("thinking") {
                        return thinking.clone();
                    }
                    serde_json::to_string_pretty(part).unwrap_or_default()
                }
                other => serde_json::to_string(other).unwrap_or_default(),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Null => String::new(),
        other => serde_json::to_string_pretty(other).unwrap_or_default(),
    }
}

fn content_text_with_default(
    record: Option<&Map<String, Value>>,
    keys: &[&str],
    default: Value,
) -> String {
    match coalesce_value(record, keys) {
        Some(value) => content_text(value),
        None => content_text(&default),
    }
}

fn coalesce_value<'a>(record: Option<&'a Map<String, Value>>, keys: &[&str]) -> Option<&'a Value> {
    let record = record?;
    for key in keys {
        if let Some(value) = record.get(*key)
            && !value.is_null()
        {
            return Some(value);
        }
    }
    None
}

/// 本文件 `stringField`：只要是字符串就返回（含空串），不做 trim。
fn string_field(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_owned)
}
