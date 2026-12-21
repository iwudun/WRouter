use super::*;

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
pub(super) const PREVIEW_TEXT_LIMIT: usize = 2 * 1024 * 1024;
