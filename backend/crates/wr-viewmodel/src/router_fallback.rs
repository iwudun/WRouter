//! 全局失败回退归一（移植 `pages/home/shared/router-fallback.ts`）。
//!
//! 20261101_02 T3：路由规则域下线后 Router 块仅存 `fallback`。

use serde_json::{Map, Value};

use crate::common::{
    clamp_number, is_plain_record, normalize_provider_model_selector, string_value, unique_strings,
};
use crate::dto::config::{ROUTER_FALLBACK_MAX_RETRY_COUNT, RouterConfig, RouterFallbackConfig};

const FALLBACK_MODES: [&str; 3] = ["off", "retry", "model-chain"];

/// `parseRouterFallbackMode`：白名单 `off` / `retry` / `model-chain`。
pub fn parse_router_fallback_mode(value: Option<&Value>) -> Option<&'static str> {
    let text = value?.as_str()?.trim().to_lowercase();
    FALLBACK_MODES.into_iter().find(|mode| *mode == text)
}

/// `normalizeRouterFallbackConfig`（宽容输入：非对象按空对象）。
pub fn normalize_router_fallback_config(value: Option<&Value>) -> RouterFallbackConfig {
    let record = value
        .filter(|value| is_plain_record(value))
        .and_then(Value::as_object);
    let mode = record
        .and_then(|record| parse_router_fallback_mode(record.get("mode")))
        .unwrap_or("off")
        .to_owned();
    let retry_count = record
        .and_then(|record| record.get("retryCount"))
        .and_then(js_number)
        .map(|value| clamp_number(value, 0.0, ROUTER_FALLBACK_MAX_RETRY_COUNT as f64))
        .filter(|value| value.is_finite())
        .map(|value| value.trunc() as i64)
        .unwrap_or(1);
    let models = record
        .and_then(|record| record.get("models"))
        .and_then(Value::as_array)
        .map(|items| {
            unique_strings(
                items
                    .iter()
                    .filter_map(string_value)
                    .map(|model| normalize_provider_model_selector(Some(&model)))
                    .filter(|model| !model.is_empty())
                    .collect::<Vec<_>>(),
            )
        })
        .unwrap_or_default();
    let mut extra = Map::new();
    if let Some(record) = record {
        for (key, value) in record {
            if !matches!(key.as_str(), "mode" | "models" | "retryCount") {
                extra.insert(key.clone(), value.clone());
            }
        }
    }
    RouterFallbackConfig {
        mode: Some(mode),
        models: Some(models),
        retry_count: Some(retry_count),
        extra,
    }
}

/// `normalizeRouterConfig`：`fallback` 归一，旧 `default` 键丢弃，其余键保留。
pub fn normalize_router_config(value: Option<&Value>) -> RouterConfig {
    let record = value.and_then(Value::as_object);
    let fallback = normalize_router_fallback_config(record.and_then(|r| r.get("fallback")));
    let mut extra = Map::new();
    if let Some(record) = record {
        for (key, value) in record {
            if !matches!(key.as_str(), "fallback" | "default") {
                extra.insert(key.clone(), value.clone());
            }
        }
    }
    RouterConfig { fallback, extra }
}

/// 对齐 JS `Number(value)`：数字直接取，字符串按数值解析（空白串按 0），
/// 布尔 true → 1 / false → 0，其余（含缺失 / null / 对象）为 NaN/None。
fn js_number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                Some(0.0)
            } else {
                trimmed.parse::<f64>().ok()
            }
        }
        Value::Bool(true) => Some(1.0),
        Value::Bool(false) => Some(0.0),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fallback_defaults_and_clamps() {
        let config = normalize_router_config(None);
        assert_eq!(config.fallback.mode.as_deref(), Some("off"));
        assert_eq!(config.fallback.retry_count, Some(1));
        assert!(config.fallback.models.as_deref().unwrap_or(&[]).is_empty());

        let config = normalize_router_config(Some(&json!({
            "fallback": {
                "mode": " Model-Chain ",
                "models": [" p1 , m1 ", "p1/m1", "", 3],
                "retryCount": 20000,
                "extraField": "keep"
            },
            "default": {"legacy": true},
            "otherField": 1
        })));
        assert_eq!(config.fallback.mode.as_deref(), Some("model-chain"));
        assert_eq!(config.fallback.models, Some(vec!["p1/m1".to_owned()]));
        assert_eq!(
            config.fallback.retry_count,
            Some(ROUTER_FALLBACK_MAX_RETRY_COUNT)
        );
        assert_eq!(
            config.fallback.extra.get("extraField"),
            Some(&json!("keep"))
        );
        assert!(!config.extra.contains_key("default"));
        assert_eq!(config.extra.get("otherField"), Some(&json!(1)));
    }

    #[test]
    fn invalid_retry_count_falls_back_to_one() {
        let config = normalize_router_fallback_config(Some(&json!({"retryCount": "abc"})));
        assert_eq!(config.retry_count, Some(1));
        let config = normalize_router_fallback_config(Some(&json!({"retryCount": -3})));
        assert_eq!(config.retry_count, Some(0));
        let config = normalize_router_fallback_config(Some(&json!({"retryCount": "2"})));
        assert_eq!(config.retry_count, Some(2));
        assert_eq!(
            parse_router_fallback_mode(Some(&json!("RETRY"))),
            Some("retry")
        );
        assert_eq!(parse_router_fallback_mode(Some(&json!("bogus"))), None);
    }
}
