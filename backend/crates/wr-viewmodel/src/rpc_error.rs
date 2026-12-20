//! RPC 错误信封解析（移植 `lib/rpc-error.ts`，随 P2 新错误模型重写）。
//!
//! P2 起管理面失败响应统一为 JSON 信封：
//! `{"detail":{"ok":false,"error":{"code","message","method"}}}`（HTTP 状态
//! 不变：普通 handler 失败 500、`applyGatewayAddress` 400、未实现 501）。
//! 解析同时兼容旧形状（顶层 `error.message`、`detail` 字符串、纯文本 500），
//! 保证界面侧永远能拿到可读原因（修 L10）。

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 统一失败信封的 `detail` 节点（新错误模型）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcErrorDetail {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub error: RpcErrorBody,
}

/// 信封里的 `error` 节点。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcErrorBody {
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
}

/// 解析后的失败信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RpcFailure {
    pub status: u16,
    pub code: Option<String>,
    pub message: String,
    pub method: Option<String>,
}

/// 从一个错误节点抽出人类可读消息：字符串本身 / `node.error.message` /
/// `node.message`（`readErrorMessage`）。
pub fn read_error_message(node: &Value) -> Option<String> {
    match node {
        Value::String(text) => {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| text.clone())
        }
        Value::Object(map) => {
            if let Some(message) = map
                .get("error")
                .and_then(Value::as_object)
                .and_then(|error| error.get("message"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|message| !message.is_empty())
            {
                return Some(message.to_owned());
            }
            map.get("message")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|message| !message.is_empty())
                .map(str::to_owned)
        }
        _ => None,
    }
}

/// 统一错误消息提取；无法解析时回退到 HTTP 状态描述（`rpcErrorMessage`）。
pub fn rpc_error_message(payload: Option<&Value>, status: u16) -> String {
    if let Some(payload) = payload {
        if let Some(direct) = read_error_message(payload) {
            return direct;
        }
        if let Some(detail) = payload.get("detail")
            && !detail.is_null()
        {
            if let Some(from_detail) = read_error_message(detail) {
                return from_detail;
            }
            return serde_json::to_string(detail).unwrap_or_default();
        }
    }
    format!("WRouter web API failed with HTTP {status}")
}

/// 解析一次失败响应（状态 + 响应体文本）为新错误模型；不是 JSON 或没有
/// 可读原因时返回 `None`（调用方回落 `rpc_error_message`）。
pub fn parse_rpc_failure(status: u16, body: &str) -> Option<RpcFailure> {
    let payload: Value = serde_json::from_str(body).ok()?;
    parse_rpc_failure_value(status, &payload)
}

/// 从已解析的响应体提取失败信封（兼容顶层与 `detail` 两种包装）。
pub fn parse_rpc_failure_value(status: u16, payload: &Value) -> Option<RpcFailure> {
    let node = match payload.get("detail") {
        Some(detail) if detail.is_object() && detail.get("error").is_some() => detail.clone(),
        _ if payload.get("error").is_some() => payload.clone(),
        _ => return None,
    };
    let error = node.get("error")?;
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|message| !message.is_empty())
        .map(str::to_owned)
        .or_else(|| read_error_message(payload))?;
    let code = error.get("code").and_then(Value::as_str).map(str::to_owned);
    let method = error
        .get("method")
        .and_then(Value::as_str)
        .map(str::to_owned);
    Some(RpcFailure {
        status,
        code,
        message,
        method,
    })
}

/// 统一失败响应的信封构造（与服务端 `rpc_error_response` 同形；供测试与
/// 客户端桩使用）。
pub fn rpc_failure_envelope(code: &str, message: &str, method: &str) -> Value {
    serde_json::json!({
        "detail": {
            "ok": false,
            "error": {"code": code, "message": message, "method": method},
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unwraps_501_not_implemented_detail_envelope() {
        let payload = json!({
            "detail": {
                "error": {
                    "code": "NOT_IMPLEMENTED",
                    "message": "Method 'testApiEndpoints' is not implemented in WRouter. Tracked for P13/P14.",
                    "method": "testApiEndpoints"
                },
                "ok": false
            }
        });
        assert_eq!(
            rpc_error_message(Some(&payload), 501),
            "Method 'testApiEndpoints' is not implemented in WRouter. Tracked for P13/P14."
        );
    }

    #[test]
    fn unwraps_string_detail_envelope() {
        assert_eq!(
            rpc_error_message(Some(&json!({"detail": "Unauthorized"})), 401),
            "Unauthorized"
        );
    }

    #[test]
    fn unwraps_top_level_error_message() {
        let payload = json!({"error": {"message": "boom"}, "ok": false});
        assert_eq!(rpc_error_message(Some(&payload), 500), "boom");
    }

    #[test]
    fn serializes_detail_object_without_message() {
        assert_eq!(
            rpc_error_message(Some(&json!({"detail": {"code": "X"}})), 400),
            "{\"code\":\"X\"}"
        );
    }

    #[test]
    fn non_json_falls_back_to_http_status_description() {
        assert_eq!(
            rpc_error_message(None, 500),
            "WRouter web API failed with HTTP 500"
        );
    }

    #[test]
    fn parses_unified_failure_envelope_with_handler_message() {
        let body = rpc_failure_envelope(
            "BAD_REQUEST",
            "providers[0].modelPrices.m-a: 非法价格条目",
            "saveConfig",
        );
        let failure = parse_rpc_failure_value(500, &body).unwrap();
        assert_eq!(failure.status, 500);
        assert_eq!(failure.code.as_deref(), Some("BAD_REQUEST"));
        assert_eq!(failure.method.as_deref(), Some("saveConfig"));
        assert_eq!(
            failure.message,
            "providers[0].modelPrices.m-a: 非法价格条目"
        );
        // 可读原因与旧入口一致。
        assert_eq!(
            rpc_error_message(Some(&body), 500),
            "providers[0].modelPrices.m-a: 非法价格条目"
        );
        // 文本入口。
        let failure = parse_rpc_failure(500, &body.to_string()).unwrap();
        assert_eq!(
            failure.message,
            "providers[0].modelPrices.m-a: 非法价格条目"
        );
    }

    #[test]
    fn plain_text_500_has_no_failure_envelope() {
        assert!(parse_rpc_failure(500, "Internal Server Error").is_none());
        assert_eq!(
            rpc_error_message(None, 500),
            "WRouter web API failed with HTTP 500"
        );
    }
}
