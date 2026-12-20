//! 响应终态与 usage 摘要（移植 `pages/home/shared/response-summary.ts`）。
//!
//! 响应终态（D7）：正常结束 / 不完整 / 失败 / 未知。「未知」是真实状态：
//! 没有 terminal 证据时不得显示为完成。usage 只来自实际捕获的数据，正文
//! 不可解析时返回空 summary（调用方显示「未捕获」而不是 0）。

use serde_json::{Map, Value};

use crate::dto::logs::{RequestLogBody, RequestLogTraceItem};

use super::body_preview::{WireProtocol, detect_protocol};
use super::format::format_log_body_view;

/// 响应终态（`ResponseTerminal`）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ResponseTerminal {
    Complete,
    Incomplete,
    Failed,
    #[default]
    Unknown,
}

impl ResponseTerminal {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Incomplete => "incomplete",
            Self::Failed => "failed",
            Self::Unknown => "unknown",
        }
    }
}

impl std::fmt::Display for ResponseTerminal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl PartialEq<&str> for ResponseTerminal {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<ResponseTerminal> for &str {
    fn eq(&self, other: &ResponseTerminal) -> bool {
        *self == other.as_str()
    }
}

/// 响应用量（`ResponseUsage`）：TS 未出现的字段保持 `None`，不伪造 0。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResponseUsage {
    pub cache_read: Option<f64>,
    pub cache_write: Option<f64>,
    pub input: Option<f64>,
    pub output: Option<f64>,
    pub reasoning: Option<f64>,
    pub total: Option<f64>,
}

/// 响应摘要（`ResponseSummary`）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResponseSummary {
    pub finish_reason: Option<String>,
    /// 不完整原因（如 `upstream_stream_incomplete`）。
    pub incomplete_reason: Option<String>,
    pub protocol: WireProtocol,
    pub terminal: ResponseTerminal,
    pub usage: Option<ResponseUsage>,
}

/// 从响应正文 + 已捕获 trace 推导终态与 usage。
pub fn response_summary(
    body: Option<&RequestLogBody>,
    trace_items: &[RequestLogTraceItem],
) -> ResponseSummary {
    let raw = body.map(|body| body.text.as_str()).unwrap_or("");
    let parsed = if !raw.is_empty() && body.is_some_and(|body| body.encoding != "base64") {
        format_log_body_view(body).json
    } else {
        None
    };
    let root = parsed.as_ref().and_then(Value::as_object);
    let protocol = root.map(detect_protocol).unwrap_or(WireProtocol::Unknown);
    let from_body = root.map(|root| summary_from_json(root, protocol));
    let from_trace = summary_from_trace(trace_items);

    let ResponseSummary {
        finish_reason: trace_finish,
        incomplete_reason: trace_incomplete,
        terminal: trace_terminal,
        usage: trace_usage,
        ..
    } = from_trace;
    let body_finish = from_body
        .as_ref()
        .and_then(|summary| summary.finish_reason.clone());
    let body_incomplete = from_body
        .as_ref()
        .and_then(|summary| summary.incomplete_reason.clone());
    let body_terminal = from_body
        .as_ref()
        .map(|summary| summary.terminal)
        .unwrap_or(ResponseTerminal::Unknown);
    let body_usage = from_body.and_then(|summary| summary.usage);

    ResponseSummary {
        finish_reason: body_finish.or(trace_finish),
        incomplete_reason: trace_incomplete.or(body_incomplete),
        protocol,
        terminal: if trace_terminal != ResponseTerminal::Unknown {
            trace_terminal
        } else {
            body_terminal
        },
        usage: body_usage.or(trace_usage),
    }
}

fn summary_from_json(root: &Map<String, Value>, protocol: WireProtocol) -> ResponseSummary {
    let usage = usage_from_json(root, protocol);
    let (finish_reason, incomplete_reason) = finish_from_json(root, protocol);
    let mut terminal = ResponseTerminal::Unknown;
    if incomplete_reason.is_some() {
        terminal = ResponseTerminal::Incomplete;
    } else if root.contains_key("error")
        || root.get("type").and_then(Value::as_str) == Some("error")
        || root.get("type").and_then(Value::as_str) == Some("response.failed")
    {
        terminal = ResponseTerminal::Failed;
    } else if root.get("status").and_then(Value::as_str) == Some("incomplete") {
        terminal = ResponseTerminal::Incomplete;
    } else if root.get("status").and_then(Value::as_str) == Some("failed") {
        terminal = ResponseTerminal::Failed;
    } else if root.get("status").and_then(Value::as_str) == Some("completed") {
        terminal = ResponseTerminal::Complete;
    } else if let Some(reason) = &finish_reason {
        // Gemini 的 finishReason 里只有 STOP/MAX_TOKENS 是正常结束；
        // SAFETY/RECITATION 等是内容被截断，必须显示为不完整而不是完成。
        let is_gemini = protocol == WireProtocol::Gemini;
        terminal = if is_gemini && reason != "STOP" && reason != "MAX_TOKENS" {
            ResponseTerminal::Incomplete
        } else {
            ResponseTerminal::Complete
        };
    }
    ResponseSummary {
        finish_reason,
        incomplete_reason,
        protocol,
        terminal,
        usage,
    }
}

fn finish_from_json(
    root: &Map<String, Value>,
    protocol: WireProtocol,
) -> (Option<String>, Option<String>) {
    let choice = root
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .and_then(Value::as_object);
    let finish_reason = non_empty_string(choice.and_then(|choice| choice.get("finish_reason")))
        .or_else(|| non_empty_string(root.get("stop_reason")))
        .or_else(|| {
            non_empty_string(
                root.get("delta")
                    .and_then(Value::as_object)
                    .and_then(|delta| delta.get("stop_reason")),
            )
        });
    let candidate = root
        .get("candidates")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .and_then(Value::as_object);
    let gemini_finish =
        non_empty_string(candidate.and_then(|candidate| candidate.get("finishReason")));
    let incomplete_details = root.get("incomplete_details").and_then(Value::as_object);
    let incomplete_reason =
        non_empty_string(incomplete_details.and_then(|details| details.get("reason")));
    let finish_reason = finish_reason.or(gemini_finish);
    let incomplete_reason = incomplete_reason.or_else(|| {
        if protocol == WireProtocol::OpenAiResponses
            && root.get("status").and_then(Value::as_str) == Some("incomplete")
        {
            Some("incomplete".to_owned())
        } else {
            None
        }
    });
    (finish_reason, incomplete_reason)
}

/// 取 usage 原始对象（TS 的三级回落链）。
fn usage_source(root: &Map<String, Value>) -> Option<&Value> {
    root.get("usage")
        .filter(|value| value.is_object())
        .or_else(|| root.get("usageMetadata").filter(|value| value.is_object()))
        .or_else(|| {
            root.get("response")
                .and_then(Value::as_object)
                .and_then(|response| response.get("usage"))
                .filter(|value| value.is_object())
        })
}

/// 从 JSON 根推导 usage。
///
/// 复用 `wr_domain::usage::normalize_usage` 提取六项数值，但「字段是否出现」
/// 以 TS 的 `numberField` 键表为准：
/// - 原始 usage 对象缺少某字段对应的数值键 → 该字段为 `None`（不伪造 0；
///   也不采纳 `normalize_usage` 为缺失 total 补算的 input+output）；
/// - TS 键表命中且值为 0 时仍返回 `Some(0)`；
/// - `normalize_usage` 不认识的 camelCase（`cacheReadInputTokens` /
///   `cacheCreationInputTokens`）回退 TS 键值；
/// - 差异说明：`normalize_usage` 的键优先级为 `input_tokens > prompt_tokens`
///   且会读取 `*_tokens_details.*` 嵌套键，与 TS 键表不完全一致；当两边同时
///   命中且非零时取 `normalize_usage` 的归一值（这是唯一的权威口径）。
fn usage_from_json(root: &Map<String, Value>, _protocol: WireProtocol) -> Option<ResponseUsage> {
    let raw_value = usage_source(root)?;
    let raw = raw_value.as_object()?;
    let normalized = wr_domain::usage::normalize_usage(Some(raw_value));

    let pick = |ts_value: Option<f64>, normalized_value: i64| -> Option<f64> {
        ts_value.map(|value| {
            if normalized_value != 0 {
                normalized_value as f64
            } else {
                value
            }
        })
    };

    let input = pick(
        number_field(raw, &["prompt_tokens", "input_tokens", "promptTokenCount"]),
        normalized.input_tokens,
    );
    let output = pick(
        number_field(
            raw,
            &["completion_tokens", "output_tokens", "candidatesTokenCount"],
        ),
        normalized.output_tokens,
    );
    let total = pick(
        number_field(raw, &["total_tokens", "totalTokenCount"]),
        normalized.total_tokens,
    );
    let reasoning_ts =
        number_field(raw, &["reasoning_tokens", "thoughtsTokenCount"]).or_else(|| {
            raw.get("completion_tokens_details")
                .and_then(Value::as_object)
                .and_then(|details| number_field(details, &["reasoning_tokens"]))
        });
    let reasoning = pick(reasoning_ts, normalized.reasoning_tokens);
    let cache_read = pick(
        number_field(
            raw,
            &[
                "cache_read_input_tokens",
                "cacheReadInputTokens",
                "cached_tokens",
            ],
        ),
        normalized.cache_read_tokens,
    );
    let cache_write = pick(
        number_field(
            raw,
            &["cache_creation_input_tokens", "cacheCreationInputTokens"],
        ),
        normalized.cache_write_tokens,
    );

    let usage = ResponseUsage {
        cache_read,
        cache_write,
        input,
        output,
        reasoning,
        total,
    };
    let has_any = usage.input.is_some()
        || usage.output.is_some()
        || usage.total.is_some()
        || usage.reasoning.is_some()
        || usage.cache_read.is_some()
        || usage.cache_write.is_some();
    if has_any { Some(usage) } else { None }
}

/// 从已捕获 trace 推导终态与 usage（流式场景：正文是原始 SSE，JSON 解析
/// 不了，但 trace 里有逐事件 payload）。
fn summary_from_trace(items: &[RequestLogTraceItem]) -> ResponseSummary {
    let mut terminal = ResponseTerminal::Unknown;
    let mut finish_reason: Option<String> = None;
    let mut incomplete_reason: Option<String> = None;
    let mut usage: Option<ResponseUsage> = None;
    for item in items {
        let Some(payload) = item.payload.as_object() else {
            continue;
        };
        let event_type = non_empty_string(payload.get("type")).unwrap_or_else(|| item.kind.clone());
        if event_type == "response.completed" || event_type == "message_stop" {
            terminal = ResponseTerminal::Complete;
        }
        if event_type == "response.incomplete" {
            terminal = ResponseTerminal::Incomplete;
            let details = payload
                .get("response")
                .and_then(Value::as_object)
                .and_then(|response| response.get("incomplete_details"))
                .and_then(Value::as_object);
            incomplete_reason = Some(
                non_empty_string(details.and_then(|details| details.get("reason")))
                    .unwrap_or_else(|| "incomplete".to_owned()),
            );
        }
        if event_type == "response.failed" || event_type == "error" {
            terminal = ResponseTerminal::Failed;
        }
        if event_type == "message_delta" {
            let delta = payload.get("delta").and_then(Value::as_object);
            if let Some(reason) = non_empty_string(delta.and_then(|delta| delta.get("stop_reason")))
            {
                finish_reason = Some(reason);
            }
        }
        if let Some(Value::Array(choices)) = payload.get("choices") {
            for choice in choices {
                let Some(choice) = choice.as_object() else {
                    continue;
                };
                if let Some(reason) = non_empty_string(choice.get("finish_reason")) {
                    finish_reason = Some(reason);
                    terminal = ResponseTerminal::Complete;
                }
            }
        }
        if let Some(Value::Array(candidates)) = payload.get("candidates") {
            for candidate in candidates {
                let Some(candidate) = candidate.as_object() else {
                    continue;
                };
                if let Some(reason) = non_empty_string(candidate.get("finishReason")) {
                    finish_reason = Some(reason.clone());
                    terminal = if reason != "STOP" && reason != "MAX_TOKENS" {
                        ResponseTerminal::Incomplete
                    } else {
                        ResponseTerminal::Complete
                    };
                }
            }
        }
        let found = usage_from_json(payload, WireProtocol::Unknown).or_else(|| {
            payload
                .get("response")
                .and_then(Value::as_object)
                .and_then(|response| usage_from_json(response, WireProtocol::Unknown))
        });
        if found.is_some() {
            usage = found;
        }
    }
    ResponseSummary {
        finish_reason,
        incomplete_reason,
        protocol: WireProtocol::Unknown,
        terminal,
        usage,
    }
}

fn number_field(source: &Map<String, Value>, keys: &[&str]) -> Option<f64> {
    for key in keys {
        if let Some(Value::Number(number)) = source.get(*key)
            && let Some(value) = number.as_f64()
            && value.is_finite()
        {
            return Some(value);
        }
    }
    None
}

/// 本文件 `stringField`：非空字符串（不 trim）。
fn non_empty_string(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}
