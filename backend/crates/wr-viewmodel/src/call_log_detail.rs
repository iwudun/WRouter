//! 日志详情页的纯逻辑（P9）：cURL 重放生成（L2）、正文适配与缓存键、尝试卡
//! 合成、trace 导出与捕获值渲染。
//!
//! 口径来源：`frontend/src/pages/home/components/shared/curl.ts`、
//! `call-log-detail/shared.ts`、`trace-chunks-dialog.tsx`。**L2**：重放命令的
//! origin 取网关展示端点（不取页面源），协议优先取日志记录的 `protocol`
//! （不靠正文猜；Responses 请求不会落到 embeddings 端点）。

use serde_json::{Map, Value};

use crate::dto::logs::{
    CallLogEntry, CallLogRetryAttempt, RequestLogBody, RequestLogDetail, RequestLogTraceItem,
};
use crate::logs::body_preview::{WireProtocol, detect_protocol};

/// 正文预览可用上限（2MB，`PREVIEW_TEXT_LIMIT`）。
pub const PREVIEW_TEXT_LIMIT: usize = 2 * 1024 * 1024;

/// `detectProtocol` / `PROTOCOL_PATHS` 的端点路径映射（旧 `curl.ts`）。
pub fn protocol_path(protocol: WireProtocol) -> &'static str {
    match protocol {
        WireProtocol::Anthropic => "/v1/messages",
        WireProtocol::Embeddings => "/v1/embeddings",
        WireProtocol::Gemini => "/v1beta/models:generateContent",
        WireProtocol::OpenAiChat => "/v1/chat/completions",
        WireProtocol::OpenAiResponses => "/v1/responses",
        WireProtocol::Unknown => "/v1/chat/completions",
    }
}

/// 日志记录的 `protocol` 字段 → 重放端点路径（L2：不从正文猜协议）。
///
/// 后端落库的 `protocol` 是客户端协议线名（`openai` / `openai_responses` /
/// `anthropic_messages` / `gemini_generate_content` / `gemini_interactions` …）。
/// 无法识别的取值返回 `None`，由调用方回落正文判定。
pub fn protocol_path_for_log(protocol: &str) -> Option<&'static str> {
    match protocol.trim().to_lowercase().as_str() {
        "openai"
        | "openai_chat"
        | "openai_chat_completions"
        | "chat_completions"
        | "openai_compatible" => Some("/v1/chat/completions"),
        "openai_responses" | "responses" => Some("/v1/responses"),
        "anthropic" | "anthropic_messages" | "messages" => Some("/v1/messages"),
        "gemini" | "gemini_generate_content" | "generate_content" => {
            Some("/v1beta/models:generateContent")
        }
        "gemini_interactions" | "interactions" => Some("/v1/interactions"),
        "embeddings" | "openai_embeddings" => Some("/v1/embeddings"),
        _ => None,
    }
}

/// 日志 `protocol` → 粗粒度线协议（供正文模型推断用）。
pub fn wire_protocol_for_log(protocol: &str) -> WireProtocol {
    match protocol.trim().to_lowercase().as_str() {
        "openai_responses" | "responses" => WireProtocol::OpenAiResponses,
        "anthropic" | "anthropic_messages" | "messages" => WireProtocol::Anthropic,
        "gemini" | "gemini_generate_content" | "gemini_interactions" | "generate_content" => {
            WireProtocol::Gemini
        }
        "embeddings" | "openai_embeddings" => WireProtocol::Embeddings,
        "openai"
        | "openai_chat"
        | "openai_chat_completions"
        | "chat_completions"
        | "openai_compatible" => WireProtocol::OpenAiChat,
        _ => WireProtocol::Unknown,
    }
}

/// `generateCurl` 的输入（`CurlSource`）。
#[derive(Debug, Clone, Default)]
pub struct CurlSource<'a> {
    /// 请求体：对象/数组（序列化为紧凑 JSON）或字符串（原文），解析失败或缺省按无处理。
    pub body: Option<&'a Value>,
    /// 请求头（视为已脱敏；认证字段缺失时以 `$WR_API_KEY` 占位）。
    pub headers: Option<&'a Map<String, Value>>,
    /// gemini 请求体含 `model` 时按 path 参数拼接。
    pub infer_model_path: bool,
    /// 目标 origin（客户端重放传网关展示端点；上游重放缺省 `https://<host>`）。
    pub origin: Option<&'a str>,
    /// 显式协议（日志记录的 protocol 映射；缺省时按正文判定）。
    pub protocol: Option<WireProtocol>,
    /// 直接指定的端点路径（优先于协议路径映射）。
    pub path: Option<&'a str>,
}

const SKIP_HEADERS: [&str; 5] = [
    "accept-encoding",
    "connection",
    "content-length",
    "host",
    "transfer-encoding",
];

fn header_value_text(value: &Value) -> String {
    match value {
        Value::Array(items) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| item.to_string())
            })
            .collect::<Vec<_>>()
            .join(", "),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn escape_shell(value: &str) -> String {
    value.replace('\'', "'\\''")
}

/// 解析「可能是字符串的 JSON 正文」：字符串尝试 parse，其余原样。
fn parsed_body(body: Option<&Value>) -> Option<Value> {
    match body? {
        Value::String(text) => serde_json::from_str::<Value>(text).ok(),
        other => Some(other.clone()),
    }
}

/// 生成可重放的 curl 命令（`generateCurl`）。
pub fn generate_curl(source: &CurlSource<'_>) -> String {
    let parsed = parsed_body(source.body);
    let detected = parsed
        .as_ref()
        .and_then(Value::as_object)
        .map(detect_protocol);
    let protocol = source
        .protocol
        .filter(|protocol| *protocol != WireProtocol::Unknown)
        .or(detected)
        .unwrap_or(WireProtocol::Unknown);
    let mut path = source
        .path
        .map(str::to_owned)
        .unwrap_or_else(|| protocol_path(protocol).to_owned());
    if source.infer_model_path
        && protocol == WireProtocol::Gemini
        && let Some(model) = parsed
            .as_ref()
            .and_then(Value::as_object)
            .and_then(|object| object.get("model"))
            .and_then(Value::as_str)
    {
        path = format!("/v1beta/models/{model}:generateContent");
    }
    let origin = source
        .origin
        .unwrap_or("https://<host>")
        .trim_end_matches('/');
    let mut parts = vec![format!("curl '{origin}{path}'")];
    let mut has_auth = false;
    if let Some(headers) = source.headers {
        for (name, value) in headers {
            let lowered = name.to_lowercase();
            if SKIP_HEADERS.contains(&lowered.as_str()) {
                continue;
            }
            let joined = header_value_text(value);
            if joined.is_empty() {
                continue;
            }
            if lowered == "authorization" || lowered.contains("api-key") {
                has_auth = true;
            }
            parts.push(format!("  -H '{name}: {}'", escape_shell(&joined)));
        }
    }
    if !has_auth {
        parts.push("  -H 'Authorization: Bearer $WR_API_KEY'".to_owned());
    }
    if let Some(body) = source.body {
        let text = match body {
            Value::String(text) => text.clone(),
            other => serde_json::to_string(other).unwrap_or_else(|_| other.to_string()),
        };
        if !text.is_empty() {
            parts.push(format!("  -d '{}'", escape_shell(&text)));
        }
    }
    parts.join(" \\\n")
}

/// 尝试卡的上游 cURL（仅带捕获的请求体；无捕获返回空串）。
pub fn attempt_upstream_curl(attempt: &CallLogRetryAttempt) -> String {
    let Some(body) = attempt.upstream_request.as_ref() else {
        return String::new();
    };
    generate_curl(&CurlSource {
        body: Some(body),
        ..Default::default()
    })
}

/// curl 的非流式变体（去掉 `"stream": true|false` 字段及悬空逗号）。
pub fn strip_stream_field(curl: &str) -> String {
    let bytes = curl.as_bytes();
    let needle = "\"stream\"";
    let mut without = String::with_capacity(curl.len());
    let mut index = 0;
    while index < bytes.len() {
        if curl[index..].starts_with(needle) {
            let mut cursor = skip_ws(curl, index + needle.len());
            if cursor < bytes.len() && bytes[cursor] == b':' {
                cursor = skip_ws(curl, cursor + 1);
                let rest = &curl[cursor..];
                let value_len = if rest.starts_with("true") {
                    Some(4)
                } else if rest.starts_with("false") {
                    Some(5)
                } else {
                    None
                };
                if let Some(value_len) = value_len {
                    let mut end = skip_ws(curl, cursor + value_len);
                    // `"stream": true,` —— 连同逗号与尾随空白一起删。
                    if end < bytes.len() && bytes[end] == b',' {
                        end = skip_ws(curl, end + 1);
                    }
                    index = end;
                    continue;
                }
            }
        }
        let Some(ch) = curl[index..].chars().next() else {
            break;
        };
        without.push(ch);
        index += ch.len_utf8();
    }
    // 清理 `, }` → ` }`（字符串内若有极少见形态同样处理，与旧正则一致）。
    let chars: Vec<char> = without.chars().collect();
    let mut cleaned = String::with_capacity(without.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == ','
            && let Some(next) = next_non_ws(&chars, i + 1)
            && chars[next] == '}'
        {
            i += 1;
            continue;
        }
        cleaned.push(chars[i]);
        i += 1;
    }
    // 清理 `{ ,` → `{`。
    let chars: Vec<char> = cleaned.chars().collect();
    let mut out = String::with_capacity(cleaned.len());
    let mut i = 0;
    while i < chars.len() {
        out.push(chars[i]);
        if chars[i] == '{'
            && let Some(next) = next_non_ws(&chars, i + 1)
            && chars[next] == ','
        {
            for ch in &chars[i + 1..next] {
                out.push(*ch);
            }
            i = next + 1;
            continue;
        }
        i += 1;
    }
    out
}

fn skip_ws(text: &str, from: usize) -> usize {
    let mut cursor = from;
    while cursor < text.len() {
        let Some(ch) = text[cursor..].chars().next() else {
            break;
        };
        if ch.is_whitespace() {
            cursor += ch.len_utf8();
        } else {
            break;
        }
    }
    cursor
}

fn next_non_ws(chars: &[char], from: usize) -> Option<usize> {
    let mut index = from;
    while index < chars.len() {
        if !chars[index].is_whitespace() {
            return Some(index);
        }
        index += 1;
    }
    None
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn utf16_prefix(text: &str, max_units: usize) -> &str {
    if utf16_len(text) <= max_units {
        return text;
    }
    let mut units = 0usize;
    for (index, ch) in text.char_indices() {
        let width = ch.len_utf16();
        if units + width > max_units {
            return &text[..index];
        }
        units += width;
    }
    text
}

fn utf16_suffix(text: &str, max_units: usize) -> &str {
    let total = utf16_len(text);
    if total <= max_units {
        return text;
    }
    let skip = total - max_units;
    let mut units = 0usize;
    for (index, ch) in text.char_indices() {
        if units >= skip {
            return &text[index..];
        }
        units += ch.len_utf16();
    }
    ""
}

/// 正文解析缓存键（`logBodyCacheKey`）：encoding + contentType + size +
/// truncated + 长度 + 首尾 96 字符，以 `\u{1f}` 连接。
pub fn log_body_cache_key(body: Option<&RequestLogBody>) -> String {
    let Some(body) = body else {
        return "missing".to_owned();
    };
    let text = body.text.as_str();
    [
        body.encoding.clone(),
        body.content_type.clone().unwrap_or_default(),
        body.size_bytes.to_string(),
        if body.truncated {
            "truncated".to_owned()
        } else {
            "complete".to_owned()
        },
        utf16_len(text).to_string(),
        utf16_prefix(text, 96).to_owned(),
        utf16_suffix(text, 96).to_owned(),
    ]
    .join("\u{1f}")
}

/// 从响应头中取 `content-type`（大小写不敏感；数组取首项）。
pub fn content_type_from_headers(headers: Option<&Value>) -> Option<String> {
    let map = headers?.as_object()?;
    let (_, value) = map
        .iter()
        .find(|(name, _)| name.to_lowercase() == "content-type")?;
    match value {
        Value::Array(items) => items
            .first()
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_owned),
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

/// `toRequestLogBody`：把详情 RPC 的正文文本包装成 `RequestLogBody`；
/// 空文本或缺省返回 `None`（调用方显示「未捕获 / 无正文」态）。
pub fn to_request_log_body(
    text: Option<&str>,
    size_bytes: Option<i64>,
    truncated: Option<bool>,
    content_type: Option<&str>,
) -> Option<RequestLogBody> {
    let text = text.filter(|value| !value.is_empty())?;
    Some(RequestLogBody {
        content_type: content_type.map(str::to_owned),
        encoding: "utf8".to_owned(),
        size_bytes: size_bytes.unwrap_or(text.encode_utf16().count() as i64),
        text: text.to_owned(),
        truncated: truncated.unwrap_or(false),
        ..Default::default()
    })
}

/// 详情页尝试列表：详情 RPC 的 `retryAttempts` 非空时优先，否则回落列表项
/// 自带的 `retryAttempts`；都没有但有错误信息时合成一行承载错误。
pub fn detail_attempts(
    item: &CallLogEntry,
    detail: Option<&RequestLogDetail>,
) -> Vec<CallLogRetryAttempt> {
    let listed: &[CallLogRetryAttempt] = detail
        .and_then(|detail| detail.retry_attempts.as_deref())
        .filter(|attempts| !attempts.is_empty())
        .unwrap_or(&item.retry_attempts);
    if !listed.is_empty() {
        return listed.to_vec();
    }
    let Some(error) = item.error.as_deref().filter(|value| !value.is_empty()) else {
        return Vec::new();
    };
    vec![CallLogRetryAttempt {
        attempt: 1,
        delay_ms: 0.0,
        duration_ms: Some(Some(item.duration_ms)),
        error: Some(Some(error.to_owned())),
        r#final: true,
        provider: item.provider.clone().map(Some),
        status_code: if item.status_code != 0 {
            Some(item.status_code)
        } else {
            None
        },
        ..Default::default()
    }]
}

/// `renderCaptured`：捕获值为字符串时原样输出，否则 pretty JSON。
pub fn render_captured(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => pretty_json(other),
    }
}

/// `JSON.stringify(value, null, 2)`（失败时退化为紧凑文本）。
pub fn pretty_json(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

/// 流事件全量导出文本（`TraceChunksDialog` 的 `allText`）：
/// 每条 `{kind, ...payload}`（payload 为对象时展开；否则 `{kind, payload}`）。
pub fn trace_export_text(items: &[RequestLogTraceItem]) -> String {
    let merged: Vec<Value> = items
        .iter()
        .map(|item| {
            let mut map = Map::new();
            map.insert("kind".to_owned(), Value::String(item.kind.clone()));
            match &item.payload {
                Value::Object(payload) => {
                    for (key, value) in payload {
                        map.insert(key.clone(), value.clone());
                    }
                }
                other => {
                    map.insert("payload".to_owned(), other.clone());
                }
            }
            Value::Object(map)
        })
        .collect();
    serde_json::to_string_pretty(&Value::Array(merged)).unwrap_or_else(|_| "[]".to_owned())
}

/// 单条 trace 事件的展示文本（`JSON.stringify(payload, null, 2)`）。
pub fn trace_item_text(item: &RequestLogTraceItem) -> String {
    pretty_json(&item.payload)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn curl_for_responses_uses_gateway_origin_and_log_protocol() {
        // L2：Responses 的正文字段含 `input`，不能因缺 `output` 被误判为
        // embeddings；协议取日志记录的 protocol，origin 取网关展示端点。
        let body = json!({"model": "gpt-4.1", "input": "hello"});
        let mut headers = Map::new();
        headers.insert("content-type".to_owned(), json!("application/json"));
        headers.insert("accept-encoding".to_owned(), json!("gzip"));
        headers.insert("authorization".to_owned(), json!("Bearer sk-test"));
        let curl = generate_curl(&CurlSource {
            body: Some(&body),
            headers: Some(&headers),
            infer_model_path: false,
            origin: Some("http://127.0.0.1:3460/"),
            protocol: Some(wire_protocol_for_log("openai_responses")),
            path: protocol_path_for_log("openai_responses"),
        });
        assert!(
            curl.starts_with("curl 'http://127.0.0.1:3460/v1/responses'"),
            "{curl}"
        );
        assert!(!curl.contains("embeddings"), "{curl}");
        assert!(
            curl.contains("-H 'content-type: application/json'"),
            "{curl}"
        );
        assert!(!curl.contains("accept-encoding"), "跳过传输层头: {curl}");
        assert!(
            !curl.contains("$WR_API_KEY"),
            "已有认证头不再加占位: {curl}"
        );
        assert!(
            curl.contains("-d '{\"model\":\"gpt-4.1\",\"input\":\"hello\"}'"),
            "{curl}"
        );

        // 未给日志协议时按正文独占特征判定：对象数组 input 是 Responses
        // （L2），不会被判成 embeddings。
        let body = json!({"model": "gpt-4.1", "input": [{"role": "user", "content": "hello"}]});
        let detected = generate_curl(&CurlSource {
            body: Some(&body),
            origin: Some("http://127.0.0.1:3460"),
            ..Default::default()
        });
        assert!(
            detected.starts_with("curl 'http://127.0.0.1:3460/v1/responses'"),
            "{detected}"
        );
        assert!(detected.contains("-H 'Authorization: Bearer $WR_API_KEY'"));
    }

    #[test]
    fn curl_escapes_quotes_skips_headers_and_infers_gemini_model_path() {
        let body = json!({"model": "gemini-2.5-pro", "contents": []});
        let mut headers = Map::new();
        headers.insert("host".to_owned(), json!("example.com"));
        headers.insert("x-goog-api-key".to_owned(), json!("k'1"));
        headers.insert("content-length".to_owned(), json!("123"));
        headers.insert("empty".to_owned(), json!(""));
        let curl = generate_curl(&CurlSource {
            body: Some(&body),
            headers: Some(&headers),
            infer_model_path: true,
            origin: Some("http://127.0.0.1:3460"),
            protocol: Some(WireProtocol::Gemini),
            path: None,
        });
        assert!(
            curl.starts_with(
                "curl 'http://127.0.0.1:3460/v1beta/models/gemini-2.5-pro:generateContent'"
            ),
            "{curl}"
        );
        assert!(
            curl.contains("-H 'x-goog-api-key: k'\\''1'"),
            "单引号转义: {curl}"
        );
        assert!(!curl.contains("host"), "{curl}");
        assert!(!curl.contains("content-length"), "{curl}");
        assert!(
            !curl.contains("$WR_API_KEY"),
            "api-key 已视为认证头: {curl}"
        );
        assert!(!curl.contains("empty"), "{curl}");
    }

    #[test]
    fn curl_string_body_stays_raw_and_unknown_origin_placeholder() {
        let body = Value::String("not json {".to_owned());
        let curl = generate_curl(&CurlSource {
            body: Some(&body),
            ..Default::default()
        });
        assert!(
            curl.starts_with("curl 'https://<host>/v1/chat/completions'"),
            "{curl}"
        );
        assert!(curl.ends_with("-d 'not json {'"), "{curl}");
        // 字符串形态的合法 JSON 正文也按原文输出（不重新序列化）。
        let raw = "{\"model\": \"m\",  \"input\": [{\"role\": \"user\"}]}";
        let body = Value::String(raw.to_owned());
        let curl = generate_curl(&CurlSource {
            body: Some(&body),
            origin: Some("http://127.0.0.1:3460"),
            ..Default::default()
        });
        assert!(curl.contains("/v1/responses"), "{curl}");
        assert!(curl.ends_with(&format!("-d '{raw}'")), "{curl}");
    }

    #[test]
    fn log_protocol_paths_cover_all_wire_names() {
        assert_eq!(
            protocol_path_for_log("openai"),
            Some("/v1/chat/completions")
        );
        assert_eq!(
            protocol_path_for_log("openai_responses"),
            Some("/v1/responses")
        );
        assert_eq!(
            protocol_path_for_log("anthropic_messages"),
            Some("/v1/messages")
        );
        assert_eq!(
            protocol_path_for_log("gemini_generate_content"),
            Some("/v1beta/models:generateContent")
        );
        assert_eq!(
            protocol_path_for_log("gemini_interactions"),
            Some("/v1/interactions")
        );
        assert_eq!(protocol_path_for_log("embeddings"), Some("/v1/embeddings"));
        assert_eq!(protocol_path_for_log("something_else"), None);
        assert_eq!(
            wire_protocol_for_log("anthropic_messages"),
            WireProtocol::Anthropic
        );
        assert_eq!(wire_protocol_for_log("weird"), WireProtocol::Unknown);
    }

    #[test]
    fn strip_stream_field_removes_stream_boolean_and_trailing_commas() {
        let curl = "curl 'http://127.0.0.1:3460/v1/chat/completions' \\\n  -d '{\"model\":\"m\",\"stream\":true,\"messages\":[]}'";
        assert_eq!(
            strip_stream_field(curl),
            "curl 'http://127.0.0.1:3460/v1/chat/completions' \\\n  -d '{\"model\":\"m\",\"messages\":[]}'"
        );
        let last = "{\"stream\": false, \"messages\": []}";
        assert_eq!(strip_stream_field(last), "{\"messages\": []}");
        let only = "{\"stream\":true}";
        assert_eq!(strip_stream_field(only), "{}");
        assert_eq!(
            strip_stream_field("{\"messages\": []}"),
            "{\"messages\": []}"
        );
    }

    #[test]
    fn cache_key_tracks_encoding_content_type_size_and_edges() {
        assert_eq!(log_body_cache_key(None), "missing");
        let long = format!("{}middle{}", "a".repeat(100), "z".repeat(100));
        let mut body = RequestLogBody {
            content_type: Some("application/json".to_owned()),
            encoding: "utf8".to_owned(),
            size_bytes: 220,
            text: long.clone(),
            truncated: false,
            ..Default::default()
        };
        let key = log_body_cache_key(Some(&body));
        assert!(
            key.starts_with("utf8\u{1f}application/json\u{1f}220\u{1f}complete\u{1f}206\u{1f}")
        );
        assert!(key.contains(&"a".repeat(96)));
        assert!(key.ends_with(&"z".repeat(96)));
        body.truncated = true;
        assert_ne!(log_body_cache_key(Some(&body)), key);
        body.text = long.replacen("middle", "MIDDLE", 1);
        body.truncated = false;
        // 首尾 96 字符相同、长度相同、中间不同 → 同一键（按内容键缓存的已知边界）。
        assert_eq!(log_body_cache_key(Some(&body)), key);
    }

    #[test]
    fn body_adapters_handle_empty_and_content_type_headers() {
        assert!(to_request_log_body(None, None, None, None).is_none());
        assert!(to_request_log_body(Some(""), Some(0), Some(false), None).is_none());
        let body = to_request_log_body(Some("hello"), None, None, Some("text/plain")).unwrap();
        assert_eq!(body.size_bytes, 5);
        assert_eq!(body.encoding, "utf8");
        assert_eq!(body.content_type.as_deref(), Some("text/plain"));
        assert!(!body.truncated);

        let headers = json!({"Content-Type": ["application/json", "charset=utf-8"], "x": "1"});
        assert_eq!(
            content_type_from_headers(Some(&headers)).as_deref(),
            Some("application/json")
        );
        assert_eq!(
            content_type_from_headers(Some(&json!({"content-type": "text/event-stream"})))
                .as_deref(),
            Some("text/event-stream")
        );
        assert_eq!(content_type_from_headers(None), None);
        assert_eq!(content_type_from_headers(Some(&json!({}))), None);
    }

    #[test]
    fn detail_attempts_prefer_detail_then_item_then_synthesize() {
        let mut item = CallLogEntry {
            request_id: "req-1".to_owned(),
            duration_ms: 42.0,
            error: Some("Unauthorized".to_owned()),
            provider: Some("p1".to_owned()),
            status_code: 401,
            ..Default::default()
        };
        // 无 attempt 但有错误 → 合成一行。
        let rows = detail_attempts(&item, None);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].attempt, 1);
        assert!(rows[0].r#final);
        assert_eq!(
            rows[0].error.as_ref().and_then(|v| v.as_deref()),
            Some("Unauthorized")
        );
        assert_eq!(
            rows[0].provider.as_ref().and_then(|v| v.as_deref()),
            Some("p1")
        );
        assert_eq!(rows[0].duration_ms, Some(Some(42.0)));
        assert_eq!(rows[0].status_code, Some(401));

        // 列表项自带 attempt 优先于合成。
        item.retry_attempts = serde_json::from_value::<Vec<CallLogRetryAttempt>>(json!([
            {"attempt": 1, "delayMs": 0.0, "final": true, "statusCode": 500, "error": "boom"}
        ]))
        .unwrap();
        let rows = detail_attempts(&item, None);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].status_code, Some(500));

        // 详情回的 retryAttempts 非空时覆盖列表项。
        let detail: RequestLogDetail = serde_json::from_value(json!({
            "retryAttempts": [
                {"attempt": 1, "delayMs": 0.0, "final": false, "statusCode": 429},
                {"attempt": 2, "delayMs": 10.0, "final": true, "statusCode": 200, "upstreamRequest": {"model": "m"}}
            ]
        }))
        .unwrap();
        let rows = detail_attempts(&item, Some(&detail));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].status_code, Some(200));
        // 失败的 attempt 有 cURL；无 upstreamRequest 的空。
        assert!(attempt_upstream_curl(&rows[1]).contains("-d '{\"model\":\"m\"}'"));
        assert!(attempt_upstream_curl(&rows[0]).is_empty());
    }

    #[test]
    fn trace_export_merges_kind_with_object_payload_and_wraps_scalars() {
        let items: Vec<RequestLogTraceItem> = serde_json::from_value(json!([
            {"createdAt": "2026-12-20T00:00:00Z", "kind": "sse_event", "payload": {"ordinal": 0, "kind": "payload-kind"}},
            {"kind": "attempt", "payload": "scalar"},
            {"kind": "note", "payload": null}
        ]))
        .unwrap();
        let text = trace_export_text(&items);
        let parsed: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            parsed[0]["kind"], "payload-kind",
            "payload 的 kind 覆盖条目 kind（与旧展开顺序一致）"
        );
        assert_eq!(parsed[0]["ordinal"], 0);
        assert_eq!(parsed[1]["kind"], "attempt");
        assert_eq!(parsed[1]["payload"], "scalar");
        assert_eq!(parsed[2]["kind"], "note");
        assert!(parsed[2]["payload"].is_null());
        assert!(text.contains("\"ordinal\": 0"));
    }

    #[test]
    fn render_captured_passes_strings_through_and_pretty_prints_json() {
        assert_eq!(render_captured(&json!("{\"ok\":true}")), "{\"ok\":true}");
        let pretty = render_captured(&json!({"ok": true}));
        assert!(pretty.contains("\"ok\": true"), "{pretty}");
        assert_eq!(trace_item_text(&items_first()), "{\n  \"ordinal\": 0\n}");
    }

    fn items_first() -> RequestLogTraceItem {
        serde_json::from_value(json!({"kind": "sse_event", "payload": {"ordinal": 0}})).unwrap()
    }
}
