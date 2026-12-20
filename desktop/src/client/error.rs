//! 管理面客户端的错误模型（方案 §5.1）：超时、传输失败、HTTP 失败、
//! 信封解析失败、业务拒绝原因。
//!
//! P2 起后端失败响应统一为 JSON 信封并带上 handler 的 message（L10），
//! HTTP 状态不变：
//! - 普通 handler 失败：HTTP 500 + `{"detail":{"ok":false,"error":{"code":"INTERNAL_ERROR","message","method"}}}`；
//! - `applyGatewayAddress` 失败：HTTP 400 + 同样形状（`code":"BAD_REQUEST"`）；
//! - 未实现方法：HTTP 501 + 同样形状（`code":"NOT_IMPLEMENTED"`）；
//! - 正常回包：HTTP 200 + `{"ok":true,"value":...}`。
//!
//! 解析仍兼容旧形状（顶层 `error.message`、`detail` 字符串、纯文本 500）。

use serde_json::Value;

use crate::client::management::ApiMethod;

/// 一次管理面 RPC 调用失败的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManagementError {
    /// 请求超时（`client` 层设置的超时）。
    Timeout { method: ApiMethod, after_ms: u64 },
    /// 连接失败 / 读写失败（后端没起来、连接被拒等）。
    Transport { method: ApiMethod, message: String },
    /// HTTP 非 2xx。
    Http {
        method: ApiMethod,
        status: u16,
        message: String,
    },
    /// 响应不是合法 JSON，或缺少信封字段。
    Envelope { method: ApiMethod, message: String },
    /// HTTP 成功但 `ok != true`：被后端拒绝，并带有原因。
    Rejected { method: ApiMethod, reason: String },
}

impl ManagementError {
    pub fn method(&self) -> ApiMethod {
        match self {
            ManagementError::Timeout { method, .. }
            | ManagementError::Transport { method, .. }
            | ManagementError::Http { method, .. }
            | ManagementError::Envelope { method, .. }
            | ManagementError::Rejected { method, .. } => *method,
        }
    }

    /// 给日志用的类别名。
    pub fn kind(&self) -> &'static str {
        match self {
            ManagementError::Timeout { .. } => "timeout",
            ManagementError::Transport { .. } => "transport",
            ManagementError::Http { .. } => "http",
            ManagementError::Envelope { .. } => "envelope",
            ManagementError::Rejected { .. } => "rejected",
        }
    }

    /// 给用户/日志看的原因文本。
    pub fn reason(&self) -> String {
        match self {
            ManagementError::Timeout { after_ms, .. } => format!("请求超时（{after_ms} ms）"),
            ManagementError::Transport { message, .. } => {
                format!("连接管理面失败：{message}")
            }
            ManagementError::Http {
                status, message, ..
            } => {
                if message.is_empty() {
                    format!("管理面返回 HTTP {status}")
                } else {
                    format!("管理面返回 HTTP {status}：{message}")
                }
            }
            ManagementError::Envelope { message, .. } => {
                format!("管理面响应格式异常：{message}")
            }
            ManagementError::Rejected { reason, .. } => reason.clone(),
        }
    }
}

impl std::fmt::Display for ManagementError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}（{}）", self.reason(), self.method().name())
    }
}

impl std::error::Error for ManagementError {}

/// 解析一次 RPC 响应：HTTP 状态 + 响应体文本 → `value`。
pub fn parse_envelope(
    method: ApiMethod,
    status: u16,
    body: &str,
) -> Result<Value, ManagementError> {
    let parsed = serde_json::from_str::<Value>(body).ok();
    if !(200..300).contains(&status) {
        let message = parsed
            .as_ref()
            .and_then(extract_reason)
            .unwrap_or_else(|| body.trim().to_owned());
        return Err(ManagementError::Http {
            method,
            status,
            message,
        });
    }
    let Some(envelope) = parsed else {
        let preview: String = body.chars().take(120).collect();
        return Err(ManagementError::Envelope {
            method,
            message: format!("响应不是合法 JSON：{preview}"),
        });
    };
    let ok = envelope.get("ok").and_then(Value::as_bool);
    match ok {
        Some(true) => match envelope.get("value") {
            Some(value) => Ok(value.clone()),
            None => Err(ManagementError::Envelope {
                method,
                message: "响应缺少 value 字段".to_owned(),
            }),
        },
        Some(false) => {
            let reason = extract_reason(&envelope)
                .unwrap_or_else(|| "后端拒绝了本次操作（未提供原因）".to_owned());
            Err(ManagementError::Rejected { method, reason })
        }
        None => Err(ManagementError::Envelope {
            method,
            message: "响应缺少 ok 字段".to_owned(),
        }),
    }
}

/// 从错误信封里取可读原因：兼容 `error.message` / `detail.error.message` /
/// `detail`（字符串）/ `message` 几种形状。
fn extract_reason(value: &Value) -> Option<String> {
    let non_empty = |text: Option<&str>| {
        text.map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    if let Some(reason) = non_empty(value.get("error").and_then(|error| {
        error
            .get("message")
            .and_then(Value::as_str)
            .or_else(|| error.as_str())
    })) {
        return Some(reason);
    }
    if let Some(detail) = value.get("detail") {
        if let Some(reason) = non_empty(detail.as_str()) {
            return Some(reason);
        }
        if let Some(reason) = non_empty(detail.get("error").and_then(|error| {
            error
                .get("message")
                .and_then(Value::as_str)
                .or_else(|| error.as_str())
        })) {
            return Some(reason);
        }
        if let Some(reason) = non_empty(
            detail
                .get("message")
                .and_then(Value::as_str)
                .or_else(|| detail.as_str()),
        ) {
            return Some(reason);
        }
    }
    non_empty(value.get("message").and_then(Value::as_str))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn method() -> ApiMethod {
        ApiMethod::SaveConfig
    }

    #[test]
    fn ok_envelope_returns_value() {
        let value = parse_envelope(method(), 200, r#"{"ok":true,"value":{"a":1}}"#).unwrap();
        assert_eq!(value, serde_json::json!({"a": 1}));
    }

    #[test]
    fn rejected_envelope_keeps_reason() {
        let error = parse_envelope(
            method(),
            200,
            r#"{"ok":false,"error":{"code":"BAD_REQUEST","message":"价格必须是非负整数"}}"#,
        )
        .unwrap_err();
        assert_eq!(
            error,
            ManagementError::Rejected {
                method: method(),
                reason: "价格必须是非负整数".to_owned(),
            }
        );
    }

    #[test]
    fn apply_gateway_address_400_detail_envelope_is_readable() {
        let body = r#"{"detail":{"ok":false,"error":{"code":"BAD_REQUEST","message":"port 3462 是管理面端口","method":"applyGatewayAddress"}}}"#;
        let error = parse_envelope(ApiMethod::ApplyGatewayAddress, 400, body).unwrap_err();
        assert_eq!(
            error,
            ManagementError::Http {
                method: ApiMethod::ApplyGatewayAddress,
                status: 400,
                message: "port 3462 是管理面端口".to_owned(),
            }
        );
        assert!(error.reason().contains("3462"));
    }

    #[test]
    fn plain_text_500_is_kept_as_http_message() {
        let error = parse_envelope(method(), 500, "Internal Server Error").unwrap_err();
        assert_eq!(
            error,
            ManagementError::Http {
                method: method(),
                status: 500,
                message: "Internal Server Error".to_owned(),
            }
        );
    }

    #[test]
    fn invalid_json_on_200_is_envelope_error() {
        let error = parse_envelope(method(), 200, "<html>oops</html>").unwrap_err();
        assert!(matches!(error, ManagementError::Envelope { .. }));
    }

    #[test]
    fn internal_error_500_envelope_keeps_handler_reason() {
        let body = r#"{"detail":{"ok":false,"error":{"code":"INTERNAL_ERROR","message":"读取配置失败: app_config payload is not valid JSON","method":"getConfig"}}}"#;
        let error = parse_envelope(ApiMethod::GetConfig, 500, body).unwrap_err();
        assert_eq!(
            error,
            ManagementError::Http {
                method: ApiMethod::GetConfig,
                status: 500,
                message: "读取配置失败: app_config payload is not valid JSON".to_owned(),
            }
        );
        assert!(error.reason().contains("读取配置失败"));
    }

    #[test]
    fn missing_value_or_ok_is_envelope_error() {
        assert!(matches!(
            parse_envelope(method(), 200, r#"{"ok":true}"#),
            Err(ManagementError::Envelope { .. })
        ));
        assert!(matches!(
            parse_envelope(method(), 200, r#"{"value":1}"#),
            Err(ManagementError::Envelope { .. })
        ));
    }
}
