//! 日志正文的展示视图格式化（移植 `pages/home/shared/logs/format.ts` 与
//! `json-tree.ts` 的两个工具函数）。

use serde_json::Value;

use crate::dto::logs::RequestLogBody;

use super::partial_json::{parse_log_json, parse_partial_json};
use super::stream_aggregate::{aggregate_log_stream_payloads, aggregate_parsed_stream_json};

/// 格式化后的日志正文视图（`FormattedLogBody`）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FormattedLogBody {
    pub json: Option<Value>,
    pub text: String,
}

/// `formatLogDateTime`：统一走 [`crate::datetime::format_datetime_seconds`]（L12）。
pub fn format_log_datetime(value: &str) -> String {
    crate::datetime::format_datetime_seconds(value)
}

/// `formatLogBodyView`：完整 JSON → 已聚合流式 JSON → SSE 逐行与单行连排
/// 括号平衡扫描 → 截断 JSON 部分树恢复 → 原文。
pub fn format_log_body_view(body: Option<&RequestLogBody>) -> FormattedLogBody {
    let Some(body) = body else {
        return FormattedLogBody {
            json: None,
            text: "No body".to_owned(),
        };
    };
    if body.text.is_empty() && body.size_bytes == 0 {
        return FormattedLogBody {
            json: None,
            text: "No body".to_owned(),
        };
    }
    if body.encoding == "base64" {
        let text = if body.text.is_empty() {
            "No body".to_owned()
        } else {
            body.text.clone()
        };
        return FormattedLogBody { json: None, text };
    }

    let text = body.text.as_str();
    if let Some(json) = parse_log_json(text) {
        let normalized = aggregate_parsed_stream_json(&json);
        let rendered = pretty_json(&normalized);
        return FormattedLogBody {
            json: Some(normalized),
            text: rendered,
        };
    }

    let stream_payloads = parse_log_stream_payloads(text);
    if !stream_payloads.is_empty() {
        let streamed = Value::Object(aggregate_log_stream_payloads(&stream_payloads));
        let rendered = pretty_json(&streamed);
        return FormattedLogBody {
            json: Some(streamed),
            text: rendered,
        };
    }

    // 捕获截断的 JSON（超 512KB 捕获帽）整体 parse 必败；此前直接回落纯文本，
    // 详情页正文退化为一大坨无结构字符串。这里做「部分树恢复」：丢弃截断处
    // 未完成的值，按已收集条目闭合容器 —— 正文重新可结构化浏览。
    if let Some(partial) = parse_partial_json(text) {
        let rendered = pretty_json(&partial);
        return FormattedLogBody {
            json: Some(partial),
            text: rendered,
        };
    }

    let fallback = if text.is_empty() {
        "No body".to_owned()
    } else {
        text.to_owned()
    };
    FormattedLogBody {
        json: None,
        text: fallback,
    }
}

fn pretty_json(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

/// 单行连排 SSE 的兜底扫描上限（捕获正文本身有截断帽，此处再兜底）。
const STREAM_PAYLOAD_SCAN_CAP: usize = 10_000;

/// `parseLogStreamPayloads`：逐行解析 SSE `data:` 载荷；一行都解析不出时
/// 回落单行连排 `data:` 的括号平衡扫描。
pub fn parse_log_stream_payloads(value: &str) -> Vec<Value> {
    let mut payloads = Vec::new();
    for raw_line in value.split('\n') {
        let line = raw_line.trim();
        let payload = if let Some(rest) = line.strip_prefix("data:") {
            rest.trim()
        } else if line.starts_with('{') || line.starts_with('[') {
            line
        } else {
            ""
        };
        if payload.is_empty() || payload == "[DONE]" {
            continue;
        }
        if let Some(parsed) = parse_log_json(payload) {
            payloads.push(parsed);
        }
    }
    if payloads.is_empty() {
        // 部分上游把 SSE 事件连排在同一行（事件间无换行），按行解析会整行
        // JSON.parse 失败而全军覆没 —— 回落括号平衡扫描，与换行无关。
        return extract_inline_stream_payloads(value);
    }
    payloads
}

fn extract_inline_stream_payloads(value: &str) -> Vec<Value> {
    if !value.contains("data:") {
        return Vec::new();
    }
    let mut payloads = Vec::new();
    let mut from = value.find("data:");
    while let Some(position) = from {
        if payloads.len() >= STREAM_PAYLOAD_SCAN_CAP {
            break;
        }
        let mut cursor = position + 5;
        while cursor < value.len() {
            let Some(ch) = value[cursor..].chars().next() else {
                break;
            };
            if ch.is_whitespace() {
                cursor += ch.len_utf8();
            } else {
                break;
            }
        }
        if value[cursor..].starts_with("[DONE]") {
            from = find_data_after(value, cursor);
            continue;
        }
        let Some(ch) = value[cursor..].chars().next() else {
            from = find_data_after(value, cursor);
            continue;
        };
        if ch != '{' && ch != '[' {
            from = find_data_after(value, cursor);
            continue;
        }
        let Some(end) = scan_balanced_json(value, cursor) else {
            break;
        };
        if let Some(parsed) = parse_log_json(&value[cursor..end]) {
            payloads.push(parsed);
        }
        from = find_data_after(value, end);
    }
    payloads
}

fn find_data_after(value: &str, cursor: usize) -> Option<usize> {
    value[cursor..].find("data:").map(|index| cursor + index)
}

/// 从 `start` 起做括号配平（字符串/转义感知），返回闭合括号之后的下标；
/// 不配平返回 `None`。
fn scan_balanced_json(value: &str, start: usize) -> Option<usize> {
    let bytes = value.as_bytes();
    let mut depth: i32 = 0;
    let mut in_string = false;
    let mut escaped = false;
    let mut index = start;
    while index < bytes.len() {
        let byte = bytes[index];
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            index += 1;
            continue;
        }
        if byte == b'"' {
            in_string = true;
        } else if byte == b'{' || byte == b'[' {
            depth += 1;
        } else if byte == b'}' || byte == b']' {
            depth -= 1;
            if depth == 0 {
                return Some(index + 1);
            }
        }
        index += 1;
    }
    None
}

/// `isJsonContainer`：非 null 对象或数组。
pub fn is_json_container(value: &Value) -> bool {
    matches!(value, Value::Object(_) | Value::Array(_))
}

/// `jsonChildPath`：`${parentPath}/${encodeURIComponent(key)}`。
pub fn json_child_path(parent_path: &str, key: &str) -> String {
    format!("{parent_path}/{}", encode_uri_component(key))
}

/// JS `encodeURIComponent`：未保留字符 `A-Z a-z 0-9 - _ . ! ~ * ' ( )`
/// 原样保留，其余按 UTF-8 字节百分号大写编码。
pub(crate) fn encode_uri_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for &byte in value.as_bytes() {
        let unreserved = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
        if unreserved {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(hex_upper(byte >> 4));
            out.push(hex_upper(byte & 0x0F));
        }
    }
    out
}

fn hex_upper(nibble: u8) -> char {
    char::from(b"0123456789ABCDEF"[usize::from(nibble & 0x0F)])
}

/// JS `decodeURIComponent`：把 `%XX` 还原为字节；畸形编码返回 `None`。
pub(crate) fn decode_uri_component(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'%' {
            let high = *bytes.get(index + 1)?;
            let low = *bytes.get(index + 2)?;
            let high = (high as char).to_digit(16)?;
            let low = (low as char).to_digit(16)?;
            out.push(((high << 4) | low) as u8);
            index += 3;
        } else {
            out.push(byte);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// JS `String(number)`（整数不带 `.0`，`-0` 显示 `0`）。
pub fn format_js_number(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 {
            "Infinity".to_owned()
        } else {
            "-Infinity".to_owned()
        };
    }
    if value == 0.0 {
        return "0".to_owned();
    }
    if value.fract() == 0.0 && value.abs() < 9_007_199_254_740_992.0 {
        return format!("{}", value as i64);
    }
    format!("{value}")
}

/// JSON 数字的 JS `String(n)` 表示（整数优先）。
pub(crate) fn js_number_string(number: &serde_json::Number) -> String {
    if let Some(value) = number.as_i64() {
        return value.to_string();
    }
    if let Some(value) = number.as_u64() {
        return value.to_string();
    }
    format_js_number(number.as_f64().unwrap_or_default())
}

/// JS 字符串的 UTF-16 码元长度（`String#length`）。
pub(crate) fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

/// 按 UTF-16 码元截取前缀（对齐 JS `String#slice(0, max)`）。
pub(crate) fn utf16_prefix(value: &str, max_units: usize) -> &str {
    if utf16_len(value) <= max_units {
        return value;
    }
    let mut units = 0usize;
    for (index, ch) in value.char_indices() {
        let width = ch.len_utf16();
        if units + width > max_units {
            return &value[..index];
        }
        units += width;
    }
    value
}
