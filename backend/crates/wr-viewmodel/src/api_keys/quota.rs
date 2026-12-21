use super::*;

use super::types::*;

/// 持久额度门（金额 / 「总共」Token）是否已用尽 —— 与后端 `quota_gate` 同口径
/// （`used >= limit` 即拒）。窗口化 Token 额度不参与该判定。
pub fn api_key_quota_exhausted(
    limits: Option<&ApiKeyLimitConfig>,
    usage: Option<&ApiKeyQuotaUsageEntry>,
    usd_cny_rate: f64,
) -> bool {
    let (Some(limits), Some(usage)) = (limits, usage) else {
        return false;
    };
    if let Some(max_cost) = limits.max_cost.filter(|value| *value != 0.0)
        && let Some(cost_usd) = usage.cost_usd
    {
        let rate = if usd_cny_rate.is_finite() && usd_cny_rate > 0.0 {
            usd_cny_rate
        } else {
            DEFAULT_USD_CNY_RATE
        };
        let limit_usd = if limits.max_cost_currency.as_deref() == Some("USD") {
            max_cost
        } else {
            max_cost / rate
        };
        if cost_usd >= limit_usd {
            return true;
        }
    }
    if limits.quota_lifetime == Some(true)
        && let Some(max_tokens) = limits.max_tokens.filter(|value| *value != 0)
        && let Some(total_tokens) = usage.total_tokens
        && total_tokens >= max_tokens as f64
    {
        return true;
    }
    false
}

/// 列表 Token / 成本列的额度计量（`apiKeyQuotaMeter`）。
pub fn api_key_quota_meter(
    limits: Option<&ApiKeyLimitConfig>,
    usage: Option<&ApiKeyQuotaUsageEntry>,
    metric: ApiKeyQuotaMetric,
    usd_cny_rate: f64,
) -> Option<ApiKeyQuotaMeter> {
    let limits = limits?;
    let (limit, is_tokens) = match metric {
        ApiKeyQuotaMetric::Tokens => (limits.max_tokens.filter(|value| *value != 0)? as f64, true),
        ApiKeyQuotaMetric::Cost => (limits.max_cost.filter(|value| *value != 0.0)?, false),
    };
    let raw = usage.and_then(|entry| match metric {
        ApiKeyQuotaMetric::Tokens => entry.total_tokens,
        ApiKeyQuotaMetric::Cost => entry.cost_usd,
    });
    let rate = if usd_cny_rate.is_finite() && usd_cny_rate > 0.0 {
        usd_cny_rate
    } else {
        DEFAULT_USD_CNY_RATE
    };
    let limit_base = if is_tokens || limits.max_cost_currency.as_deref() == Some("USD") {
        limit
    } else {
        limit / rate
    };
    let ratio = raw.map(|used| used / limit_base);
    let window_label = if limits.quota_lifetime == Some(true) {
        "All time".to_owned()
    } else {
        limit_window_label(limits.quota_window_ms)
    };
    Some(ApiKeyQuotaMeter {
        limit,
        ratio,
        used: raw,
        window_label,
    })
}

/// 金额限额录入币种（缺省 CNY）。
pub fn api_key_cost_currency(limits: Option<&ApiKeyLimitConfig>) -> DisplayCurrency {
    if limits.and_then(|limits| limits.max_cost_currency.as_deref()) == Some("USD") {
        DisplayCurrency::Usd
    } else {
        DisplayCurrency::Cny
    }
}

/// 统计窗口标签（`limitWindowLabel`）。
pub fn limit_window_label(quota_window_ms: Option<i64>) -> String {
    if let Some(preset) = quota_window_preset_from_ms(quota_window_ms) {
        return format!("per {}", preset.as_str());
    }
    let custom = format_quota_window_duration(quota_window_ms);
    if custom.is_empty() {
        "per day".to_owned()
    } else {
        format!("per {custom}")
    }
}

/// 紧凑 Token 数（`formatCompactTokenCount`）。
pub fn format_compact_token_count(value: f64, locale: crate::format::NumberUnitLocale) -> String {
    crate::format::format_compact_number(value, locale)
}

/// 自定义窗口的可读时长（7_200_000 → "2h"）；非整分/整小时则给毫秒。
pub fn format_quota_window_duration(ms: Option<i64>) -> String {
    let Some(ms) = ms.filter(|value| *value > 0) else {
        return String::new();
    };
    if ms % 3_600_000 == 0 {
        return format!("{}h", ms / 3_600_000);
    }
    if ms % 60_000 == 0 {
        return format!("{}m", ms / 60_000);
    }
    format!("{ms}ms")
}
