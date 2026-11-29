//! 路由密钥持久额度门(20261129_01):金额限制与「总共」窗口。
//!
//! 与 [`super::limits`] 的内存估算预扣互补:这里按 `usage_rollup` 的
//! **实际用量**判(金额 = `SUM(cost_usd)`;「总共」Token =
//! `SUM(total_tokens)`),重启不清零、不受估算误差影响;代价是落库异步
//! drain 有秒级滞后、并发在途不计入 —— 单个大请求可以一次性越过限额,
//! 下一请求才被拦。失败/取消行不落用量,天然不计费。
//!
//! - `limits.maxCost`(+`maxCostCurrency`,缺省 CNY):窗口化或「总共」
//!   金额限额;CNY 限额按当前 `usdCnyRate` 换算成 USD 与累计比较,
//!   改汇率不回溯已配限额的数值语义。超限 → 402 `budget_exceeded`。
//! - `limits.quotaLifetime` + `limits.maxTokens`:「总共」Token 限额,
//!   按保留期内实际 token 判;超限 → 429 `rate_limit_exceeded`
//!   (metric 标 `total`)。窗口化 Token 不归这里(仍是内存估算预扣,
//!   见 `limits::api_key_limits_to_rules`)。
//!
//! 两个开关都没配 → 直接放行,不查库(快路径)。**读库失败放行**(fail
//! open)并 `tracing::warn!` —— 统计读故障不应拦死全部流量,但要可观测。

use serde_json::{Map, Value, json};
use wr_app::ports::UsageStore;

use super::limits;

/// `usage_rollup` 的小时桶秒数:窗口化额度按固定窗口起点再向下取整到
/// 小时桶(桶粒度统计,窗口 < 1h 时统计偏宽至多 1h)。
pub const BUCKET_SECONDS: i64 = 3600;

/// 当前毫秒时间戳(转发路径用;窗口起点从这里推)。
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 窗口起点(秒)→ `usage_rollup` 小时桶号:先取固定窗口起点
/// `now - now % window`,再向下取整到小时桶。`window_ms` 非正 → 缺省
/// 日窗口(与 `limits::api_key_limits_to_rules` 的缺省一致)。
pub fn bucket_floor(now_ms: i64, window_ms: i64) -> i64 {
    let now_sec = now_ms.div_euclid(1000);
    let window_sec = if window_ms > 0 {
        window_ms.div_euclid(1000)
    } else {
        86_400
    };
    let start = now_sec - now_sec.rem_euclid(window_sec);
    start - start.rem_euclid(BUCKET_SECONDS)
}

/// 快路径:是否配置了归持久门管的额度(金额 / 「总共」Token)。
/// 只有窗口化 Token(内存预扣管辖)时为 false,不查库。
pub fn has_persistent_limits(key_limits: Option<&Value>) -> bool {
    let Some(map) = key_limits.and_then(Value::as_object) else {
        return false;
    };
    let lifetime = limits::quota_lifetime(map);
    let max_cost = py_float_of(map.get("maxCost")).unwrap_or(0.0);
    let lifetime_tokens = if lifetime {
        py_int_of(map.get("maxTokens")).unwrap_or(0)
    } else {
        0
    };
    max_cost > 0.0 || lifetime_tokens > 0
}

/// 展示/RPC 侧的窗口参数:配置了任一额度字段(`maxTokens`/`maxCost`,
/// 不论窗口化还是「总共」)→ `Some((lifetime, since_bucket))`;否则
/// `None`。窗口化 Token 也算 —— 列表「已用」按实际用量展示,而额度门
/// 对它只走内存预扣(`has_persistent_limits`)。
pub fn quota_window_of(key_limits: Option<&Value>, now_ms: i64) -> Option<(bool, Option<i64>)> {
    let map = key_limits.and_then(Value::as_object)?;
    let max_cost = py_float_of(map.get("maxCost")).unwrap_or(0.0);
    let max_tokens = py_int_of(map.get("maxTokens")).unwrap_or(0);
    if max_cost <= 0.0 && max_tokens <= 0 {
        return None;
    }
    let lifetime = limits::quota_lifetime(map);
    let since_bucket = if lifetime {
        None
    } else {
        let window_ms = py_int_of(map.get("quotaWindowMs")).unwrap_or(0);
        Some(bucket_floor(now_ms, window_ms))
    };
    Some((lifetime, since_bucket))
}

/// 持久额度门。返回 `Some` = 拒绝(复用 `PrecheckFailure` 的形态与
/// 错误体投影);`None` = 放行。
pub async fn quota_gate(
    store: &dyn UsageStore,
    key_limits: Option<&Value>,
    key_id: &str,
    now_ms: i64,
    usd_cny_rate: f64,
) -> Option<limits::PrecheckFailure> {
    if !has_persistent_limits(key_limits) {
        return None;
    }
    let map = key_limits.and_then(Value::as_object)?;

    // 「总共」= 无时间上界;窗口化 = 固定窗口起点所在小时桶(含)之后。
    let (lifetime, since_bucket) = quota_window_of(key_limits, now_ms)?;
    let Ok((used_tokens, used_cost)) = store.key_quota_usage(key_id, since_bucket).await else {
        tracing::warn!(
            target: "wrouter.gateway",
            key_id,
            "key_quota_usage read failed; quota gate fail-open"
        );
        return None;
    };

    let max_cost = max_cost_usd(map, usd_cny_rate);
    if max_cost > 0.0 && used_cost >= max_cost {
        let (currency, configured) = configured_cost(map);
        let mut details = failure_details(
            key_id,
            "cost",
            json!(max_cost),
            json!(used_cost),
            since_bucket,
            lifetime,
        );
        details.insert("currency".to_owned(), json!("USD"));
        details.insert("configuredLimit".to_owned(), json!(configured));
        details.insert("configuredCurrency".to_owned(), json!(currency));
        return Some(limits::PrecheckFailure {
            kind: "budget",
            status: 402,
            code: "budget_exceeded",
            message: format!(
                "Cost quota exceeded for this key (used {used_cost:.4} USD of {max_cost:.4} USD)."
            ),
            details,
        });
    }
    let max_tokens = if lifetime {
        py_int_of(map.get("maxTokens")).unwrap_or(0)
    } else {
        0
    };
    if max_tokens > 0 && used_tokens >= max_tokens {
        return Some(limits::PrecheckFailure {
            kind: "rate_limit",
            status: 429,
            code: "rate_limit_exceeded",
            message: format!(
                "Total token quota exceeded for this key ({used_tokens}/{max_tokens} tokens)."
            ),
            details: failure_details(
                key_id,
                "total",
                json!(max_tokens),
                json!(used_tokens),
                since_bucket,
                lifetime,
            ),
        });
    }
    None
}

/// 限额换算成 USD:`maxCost` × 币种(缺省 CNY → ÷ 汇率;USD 直通)。
/// 未配置 / 非正 → 0(不启用金额额度)。汇率非法回退计价缺省 7.2。
fn max_cost_usd(map: &Map<String, Value>, usd_cny_rate: f64) -> f64 {
    let (currency, configured) = configured_cost(map);
    if configured <= 0.0 {
        return 0.0;
    }
    if currency == "USD" {
        return configured;
    }
    let rate = if usd_cny_rate.is_finite() && usd_cny_rate > 0.0 {
        usd_cny_rate
    } else {
        wr_domain::pricing::DEFAULT_USD_CNY_RATE
    };
    configured / rate
}

/// 录入形态:`(currency, amount)`,币种非 `"USD"` 一律按 CNY 解释。
fn configured_cost(map: &Map<String, Value>) -> (String, f64) {
    let currency = map
        .get("maxCostCurrency")
        .and_then(Value::as_str)
        .unwrap_or("CNY")
        .to_ascii_uppercase();
    let amount = py_float_of(map.get("maxCost")).unwrap_or(0.0);
    (currency, amount)
}

fn failure_details(
    key_id: &str,
    metric: &str,
    limit: Value,
    used: Value,
    since_bucket: Option<i64>,
    lifetime: bool,
) -> Map<String, Value> {
    let mut details = Map::new();
    details.insert("subject".to_owned(), json!(key_id));
    details.insert("scope".to_owned(), json!("key"));
    details.insert("metric".to_owned(), json!(metric));
    details.insert("limit".to_owned(), limit);
    details.insert("used".to_owned(), used);
    if lifetime {
        details.insert("lifetime".to_owned(), json!(true));
    } else if let Some(bucket) = since_bucket {
        details.insert("sinceBucket".to_owned(), json!(bucket));
    }
    details
}

/// Python 语义的数值读取(`limits::field_int` 不对外;这里同口径:
/// 数值/数字字符串,负值夹 0)。
fn py_int_of(value: Option<&Value>) -> Option<i64> {
    wr_domain::python_semantics::py_int(value?).map(|v| v.max(0))
}

fn py_float_of(value: Option<&Value>) -> Option<f64> {
    wr_domain::python_semantics::py_float(value?)
        .map(|v| if v.is_finite() && v > 0.0 { v } else { 0.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits_json(pairs: &[(&str, Value)]) -> Value {
        let mut map = Map::new();
        for (key, value) in pairs {
            map.insert((*key).to_owned(), value.clone());
        }
        Value::Object(map)
    }

    #[test]
    fn bucket_floor_aligns_to_hour_for_common_windows() {
        // 2026-11-29 13:54:56 UTC = 1764424496s;日窗口起点 = 当天 00:00。
        let now = 1_764_424_496_000_i64;
        let day = bucket_floor(now, 86_400_000);
        assert_eq!(day % BUCKET_SECONDS, 0);
        assert_eq!(day, 1_764_374_400); // 当天 00:00 UTC
        // 小时窗口 → 当前小时桶;月窗口同样落小时栅格。
        assert_eq!(bucket_floor(now, 3_600_000), 1_764_421_200);
        assert_eq!(bucket_floor(now, 2_592_000_000) % BUCKET_SECONDS, 0);
        // 非法窗口 → 缺省日窗口。
        assert_eq!(bucket_floor(now, 0), day);
        assert_eq!(bucket_floor(now, -5), day);
    }

    #[test]
    fn quota_gate_skips_when_no_persistent_limits_configured() {
        // 只有窗口化 Token(内存预扣管辖)→ 不触发持久门。
        let limits = limits_json(&[
            ("maxTokens", json!(1000)),
            ("quotaWindowMs", json!(3_600_000)),
        ]);
        assert!(!has_persistent_limits(Some(&limits)));
        // 空 / 缺失同。
        assert!(!has_persistent_limits(None));
        assert!(!has_persistent_limits(Some(&json!({}))));
    }

    #[test]
    fn quota_gate_triggers_on_lifetime_token_and_cost_fields() {
        let lifetime = limits_json(&[("maxTokens", json!(100)), ("quotaLifetime", json!(true))]);
        assert!(has_persistent_limits(Some(&lifetime)));
        let cost = limits_json(&[("maxCost", json!(10)), ("quotaWindowMs", json!(86_400_000))]);
        assert!(has_persistent_limits(Some(&cost)));
    }

    #[test]
    fn max_cost_converts_cny_and_passes_through_usd() {
        let cny = limits_json(&[("maxCost", json!(72)), ("maxCostCurrency", json!("CNY"))]);
        assert!((max_cost_usd(cny.as_object().unwrap(), 7.2) - 10.0).abs() < 1e-9);
        let usd = limits_json(&[("maxCost", json!(10)), ("maxCostCurrency", json!("USD"))]);
        assert!((max_cost_usd(usd.as_object().unwrap(), 7.2) - 10.0).abs() < 1e-9);
        // 缺省币种 = CNY;非法汇率回退 7.2;非正限额不启用。
        let default_cny = limits_json(&[("maxCost", json!(14.4))]);
        assert!((max_cost_usd(default_cny.as_object().unwrap(), 0.0) - 2.0).abs() < 1e-9);
        let zero = limits_json(&[("maxCost", json!(0))]);
        assert_eq!(max_cost_usd(zero.as_object().unwrap(), 7.2), 0.0);
    }

    #[test]
    fn lifetime_flag_uses_python_truthiness() {
        let mut map = Map::new();
        map.insert("quotaLifetime".to_owned(), json!(1));
        assert!(limits::quota_lifetime(&map));
        map.insert("quotaLifetime".to_owned(), json!(false));
        assert!(!limits::quota_lifetime(&map));
        map.insert("quotaLifetime".to_owned(), json!("yes"));
        assert!(limits::quota_lifetime(&map));
    }
}
