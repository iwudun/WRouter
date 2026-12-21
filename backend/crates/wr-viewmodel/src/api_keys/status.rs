use super::*;

use super::types::*;

use super::utils::*;

// ---------------------------------------------------------------------------
// 过期 / 额度状态
// ---------------------------------------------------------------------------

/// 过期状态判定（`apiKeyExpirationStatus`）；`now_ms` 为 `None` 时取当前时刻。
pub fn api_key_expiration_status(
    expires_at: Option<&str>,
    now_ms: Option<i64>,
) -> ApiKeyExpirationStatus {
    let Some(expires_at) = expires_at.filter(|value| !value.is_empty()) else {
        return ApiKeyExpirationStatus::None;
    };
    let Some(time) = parse_js_date_ms(expires_at) else {
        return ApiKeyExpirationStatus::None;
    };
    let now = now_ms.unwrap_or_else(|| Utc::now().timestamp_millis());
    if time <= now {
        return ApiKeyExpirationStatus::Expired;
    }
    if time <= now + API_KEY_EXPIRING_SOON_MS {
        return ApiKeyExpirationStatus::Expiring;
    }
    ApiKeyExpirationStatus::Valid
}

/// 列表有效状态（`apiKeyEffectiveStatus`）：禁用 → 过期 → 额度用尽 → 启用。
pub fn api_key_effective_status(
    enabled: bool,
    expires_at: Option<&str>,
    limits: Option<&ApiKeyLimitConfig>,
    usage: Option<&ApiKeyQuotaUsageEntry>,
    usd_cny_rate: f64,
) -> ApiKeyEffectiveStatus {
    if !enabled {
        return ApiKeyEffectiveStatus::Disabled;
    }
    if api_key_expiration_status(expires_at, None) == ApiKeyExpirationStatus::Expired {
        return ApiKeyEffectiveStatus::Expired;
    }
    if api_key_quota_exhausted(limits, usage, usd_cny_rate) {
        return ApiKeyEffectiveStatus::Exhausted;
    }
    ApiKeyEffectiveStatus::Enabled
}
