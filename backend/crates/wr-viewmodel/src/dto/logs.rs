//! 请求日志契约 DTO（`getCallLogs`、`getRequestLogDetail`、
//! `getRequestLogTrace` 的实际回包形状）。
//!
//! 可选且可空的字段（TS `x?: T | null`）用 `Option<Option<T>>` 表达：
//! 外层 `None` = 键缺失（不写出），`Some(None)` = 显式 `null`。非空可选
//! 字段用 `Option<T>` + `skip_serializing_if`。

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// 网络正文（请求体 / 响应体，`ProxyNetworkBody`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyNetworkBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decoded_from: Option<String>,
    /// `base64` | `utf8`。
    #[serde(default)]
    pub encoding: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub size_bytes: i64,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub truncated: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 请求体 / 响应体（`RequestLogBody` 是 `ProxyNetworkBody` 的别名）。
pub type RequestLogBody = ProxyNetworkBody;

/// 单个尝试的端点标识（`{source, key, wire}`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProviderEndpointRef {
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub wire: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 转换诊断条目。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallLogConversionDiagnostic {
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dropped: Option<Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 出站转换报告。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallLogConversion {
    #[serde(default)]
    pub strategy: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<Vec<CallLogConversionDiagnostic>>,
    #[serde(default)]
    pub elapsed_us: Option<Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 重试 / 尝试明细（`CallLogRetryAttempt`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallLogRetryAttempt {
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub account: Option<Option<String>>,
    #[serde(default)]
    pub attempt: i64,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub attempt_id: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversion: Option<Value>,
    #[serde(default)]
    pub delay_ms: f64,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub duration_ms: Option<Option<f64>>,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub queued_ms: Option<Option<f64>>,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub sent_offset_ms: Option<Option<f64>>,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub error: Option<Option<String>>,
    #[serde(default)]
    pub r#final: bool,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub model: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub provider: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_endpoint: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_code: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub wait_source: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub started_at: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub captured: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_request: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_request_headers: Option<Value>,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub upstream_response: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_headers: Option<Value>,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub upstream_response_size: Option<Option<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_response_truncated: Option<bool>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 费用分项（`CallLogCostBreakdown`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallLogCostBreakdown {
    #[serde(default)]
    pub billable_input_tokens: i64,
    #[serde(default)]
    pub billable_output_tokens: i64,
    #[serde(default)]
    pub cache_in_input: bool,
    #[serde(default)]
    pub cache_read_usd: f64,
    #[serde(default)]
    pub cache_write_usd: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clamped: Option<bool>,
    #[serde(default)]
    pub input_usd: f64,
    #[serde(default)]
    pub output_usd: f64,
    #[serde(default)]
    pub price_currency: String,
    #[serde(default)]
    pub rate: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier_above_tokens: Option<f64>,
    #[serde(default)]
    pub unit_prices: Value,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 调用日志条目（`CallLogEntry`，列表行）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallLogEntry {
    #[serde(default)]
    pub api_key_id: Option<String>,
    #[serde(default)]
    pub api_key_name: Option<String>,
    /// 请求来源（`local` / `external`；旧行缺失为 `None`，20261226_01）。
    #[serde(default)]
    pub request_source: Option<String>,
    /// 调用方 TCP 对端 IP（旧行缺失为 `None`，20261228）。
    #[serde(default)]
    pub caller_ip: Option<String>,
    #[serde(default)]
    pub base_model: String,
    #[serde(default)]
    pub cache_read_tokens: i64,
    #[serde(default)]
    pub cache_write_tokens: i64,
    #[serde(default)]
    pub conversion_chain: Option<String>,
    #[serde(default)]
    pub cost_source: Option<String>,
    #[serde(default)]
    pub cost_unpriced: Option<bool>,
    #[serde(default)]
    pub cost_breakdown: Option<Value>,
    #[serde(default)]
    pub cost_usd: Option<f64>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub duration_ms: f64,
    #[serde(default)]
    pub end_reason: Option<String>,
    #[serde(default)]
    pub endpoint_path: String,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub first_byte_ms: Option<f64>,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub sent_ms: Option<Option<f64>>,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub queued_ms: Option<Option<f64>>,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub retried_ms: Option<Option<f64>>,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub flow_ms: Option<Option<f64>>,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub answer_end_ms: Option<Option<f64>>,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub first_answer_byte_ms: Option<Option<f64>>,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub answer_flow_ms: Option<Option<f64>>,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub reasoning_decode_ms: Option<Option<f64>>,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub stream_tail_ms: Option<Option<f64>>,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub decode_tps: Option<Option<f64>>,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub output_tps: Option<Option<f64>>,
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub decode_source: Option<Option<String>>,
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub input_tokens: i64,
    #[serde(default)]
    pub is_stream: bool,
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub model_label: String,
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub output_tokens: i64,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub protocol: String,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub provider_name: Option<String>,
    #[serde(default)]
    pub proxy: Option<String>,
    #[serde(default)]
    pub provider_attempts: Vec<String>,
    #[serde(default)]
    pub reasoning_tokens: i64,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    /// `pending` | `processing` | `completed` | `failed` | `canceled`。
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub request_id: String,
    #[serde(default)]
    pub requested_model: Option<String>,
    #[serde(default)]
    pub retry_attempts: Vec<CallLogRetryAttempt>,
    #[serde(default)]
    pub status_code: i64,
    #[serde(default)]
    pub total_tokens: i64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 凭据筛选项（`CallLogCredentialOption`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CallLogCredentialOption {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 调用日志筛选项（`CallLogFilterOptions`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CallLogFilterOptions {
    #[serde(default)]
    pub credentials: Vec<CallLogCredentialOption>,
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 五档状态计数。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CallLogStatusCounts {
    #[serde(default)]
    pub all: i64,
    #[serde(default)]
    pub canceled: i64,
    #[serde(default)]
    pub completed: i64,
    #[serde(default)]
    pub failed: i64,
    #[serde(default)]
    pub pending: i64,
    #[serde(default)]
    pub processing: i64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `getCallLogs` 回包（`CallLogPage`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallLogPage {
    #[serde(default)]
    pub generated_at: String,
    #[serde(default)]
    pub items: Vec<CallLogEntry>,
    #[serde(default)]
    pub options: CallLogFilterOptions,
    #[serde(default)]
    pub page: i64,
    #[serde(default)]
    pub page_size: i64,
    #[serde(default)]
    pub status_counts: CallLogStatusCounts,
    #[serde(default)]
    pub total: i64,
    #[serde(default)]
    pub total_rows: i64,
    #[serde(default)]
    pub total_pages: i64,
    #[serde(default)]
    pub window_size: i64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `getRequestLogDetail` 回包（`RequestLogDetail`；Rust 后端返回完整行 +
/// 并回的尝试表与详情字段）。键名与现版契约一致：正文/头字段为
/// snake_case，`retryAttempts` 为 camelCase。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RequestLogDetail {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_body_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_body_size_bytes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_body_truncated: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_body_capture_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_headers: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_body_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_body_size_bytes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_body_truncated: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_body_capture_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_headers: Option<Value>,
    #[serde(
        rename = "retryAttempts",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub retry_attempts: Option<Vec<CallLogRetryAttempt>>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// trace 条目（`RequestLogTraceItem`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestLogTraceItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub payload: Value,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `getRequestLogTrace` 回包（`RequestLogTracePage`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestLogTracePage {
    #[serde(default)]
    pub items: Vec<RequestLogTraceItem>,
    /// 后端恒写出该键（无下一页时为 `null`），故 `None` 序列化为 `null`。
    #[serde(default)]
    pub next_offset: Option<i64>,
    #[serde(default)]
    pub total: i64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn call_log_page_roundtrips_full_field_sample() {
        let sample = json!({
            "generatedAt": "2026-12-20T12:00:00Z",
            "items": [{
                "id": 42,
                "requestId": "req-1",
                "createdAt": "2026-12-20T11:59:00Z",
                "method": "POST",
                "path": "/v1/chat/completions",
                "endpointPath": "/v1/chat/completions",
                "protocol": "openai_chat_completions",
                "baseModel": "gpt-4o",
                "modelLabel": "OpenAI/gpt-4o",
                "requestedModel": "gpt-4o-mini",
                "provider": "p1",
                "providerName": "P1",
                "providerAttempts": ["p1", "p2"],
                "status": "completed",
                "statusCode": 200,
                "ok": true,
                "isStream": true,
                "durationMs": 1234.5,
                "firstByteMs": 321.5,
                "sentMs": 10.0,
                "queuedMs": null,
                "retriedMs": 0.0,
                "flowMs": 900.0,
                "answerEndMs": 1200.0,
                "firstAnswerByteMs": 400.0,
                "answerFlowMs": 800.0,
                "reasoningDecodeMs": 100.0,
                "streamTailMs": 34.5,
                "decodeTps": 55.5,
                "outputTps": 40.0,
                "decodeSource": "answer_flow",
                "inputTokens": 100,
                "outputTokens": 50,
                "reasoningTokens": 10,
                "cacheReadTokens": 20,
                "cacheWriteTokens": 5,
                "totalTokens": 150,
                "costUsd": 0.0123,
                "costSource": "model",
                "costBreakdown": {"billableInputTokens": 100, "inputUsd": 0.001},
                "costUnpriced": false,
                "conversionChain": "openai_chat_completions->anthropic_messages",
                "proxy": "direct",
                "apiKeyId": "key-1",
                "apiKeyName": "Key One",
                "requestSource": "local",
                "callerIp": "127.0.0.1",
                "reasoningEffort": "high",
                "error": null,
                "endReason": "stop",
                "retryAttempts": [{
                    "attempt": 1,
                    "delayMs": 0,
                    "final": true,
                    "statusCode": 200,
                    "account": null,
                    "attemptId": "p1#1",
                    "durationMs": 1200.0,
                    "queuedMs": 0.0,
                    "sentOffsetMs": 10.0,
                    "error": null,
                    "model": "gpt-4o",
                    "provider": "p1",
                    "providerEndpoint": {"source": "main", "key": "openai_chat_completions", "wire": "openai_chat_completions"},
                    "waitSource": null,
                    "startedAt": "2026-12-20T11:59:00Z",
                    "captured": true,
                    "upstreamRequest": {"model": "gpt-4o"},
                    "upstreamRequestHeaders": {"authorization": "***"},
                    "upstreamResponse": "ok",
                    "upstreamHeaders": {"content-type": "application/json"},
                    "upstreamResponseSize": 2,
                    "upstreamResponseTruncated": false
                }],
                "extraEntryField": "keep"
            }],
            "options": {
                "credentials": [{"id": "key-1", "name": "Key One"}],
                "models": ["gpt-4o"],
                "extraOptionField": 1
            },
            "page": 1,
            "pageSize": 25,
            "statusCounts": {"all": 1, "canceled": 0, "completed": 1, "failed": 0, "pending": 0, "processing": 0},
            "total": 1,
            "totalRows": 1,
            "totalPages": 1,
            "windowSize": 1
        });
        let page: CallLogPage = serde_json::from_value(sample.clone()).unwrap();
        let entry = &page.items[0];
        assert_eq!(entry.id, 42);
        assert_eq!(entry.request_id, "req-1");
        assert_eq!(entry.request_source.as_deref(), Some("local"));
        assert_eq!(entry.caller_ip.as_deref(), Some("127.0.0.1"));
        assert_eq!(entry.status, "completed");
        assert_eq!(entry.sent_ms, Some(Some(10.0)));
        assert_eq!(entry.queued_ms, Some(None));
        assert_eq!(entry.error, None);
        assert_eq!(entry.retry_attempts[0].attempt, 1);
        assert_eq!(page.options.credentials[0].name, "Key One");
        assert!(
            crate::equality::deep_equal(&serde_json::to_value(&page).unwrap(), &sample),
            "反序列化 → 序列化必须逐字段等价"
        );
    }

    #[test]
    fn request_log_trace_page_roundtrips() {
        let sample = json!({
            "items": [
                {"createdAt": "2026-12-20T11:59:00Z", "kind": "sse_event", "payload": {"choices": []}},
                {"kind": "attempt", "payload": {"attempt": 1}}
            ],
            "nextOffset": 2,
            "total": 5
        });
        let page: RequestLogTracePage = serde_json::from_value(sample.clone()).unwrap();
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].kind, "sse_event");
        assert_eq!(page.next_offset, Some(2));
        assert_eq!(page.total, 5);
        assert_eq!(serde_json::to_value(&page).unwrap(), sample);
    }

    #[test]
    fn request_log_body_and_detail_roundtrip() {
        let body = json!({
            "contentType": "application/json",
            "decodedFrom": "gzip",
            "encoding": "utf8",
            "sizeBytes": 12,
            "text": "{\"a\":1}",
            "truncated": false,
            "extraField": 1
        });
        let parsed: RequestLogBody = serde_json::from_value(body.clone()).unwrap();
        assert_eq!(parsed.encoding, "utf8");
        assert_eq!(parsed.size_bytes, 12);
        assert_eq!(serde_json::to_value(&parsed).unwrap(), body);

        let detail = json!({
            "request_body_text": "{\"a\":1}",
            "request_body_size_bytes": 7,
            "request_body_truncated": false,
            "request_body_capture_status": "captured",
            "request_headers": {"content-type": "application/json"},
            "response_body_text": "{}",
            "response_body_size_bytes": 2,
            "response_body_truncated": false,
            "response_body_capture_status": "captured",
            "response_headers": {},
            "retryAttempts": [],
            "id": 42
        });
        let parsed: RequestLogDetail = serde_json::from_value(detail.clone()).unwrap();
        assert_eq!(parsed.request_body_text.as_deref(), Some("{\"a\":1}"));
        assert_eq!(parsed.retry_attempts.as_ref().unwrap().len(), 0);
        assert_eq!(serde_json::to_value(&parsed).unwrap(), detail);
    }
}
