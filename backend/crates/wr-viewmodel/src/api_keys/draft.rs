use super::*;

use crate::RequestSource;

use super::types::*;

use super::utils::*;

/// 按 `expiresAt − createdAt` 推断创建时选的档位（7/30/90 天）。
pub fn inferred_api_key_expiration_preset(
    api_key: &ApiKeyConfig,
) -> Option<ApiKeyExpirationPreset> {
    let expires_at = api_key
        .expires_at
        .as_deref()
        .filter(|value| !value.is_empty())?;
    let created_at = api_key
        .created_at
        .as_deref()
        .filter(|value| !value.is_empty())?;
    let created = parse_js_date_ms(created_at)?;
    let expires = parse_js_date_ms(expires_at)?;
    if created < MEANINGFUL_CREATED_AT_MS {
        return None;
    }
    let days = (expires - created) as f64 / ONE_DAY_MS as f64;
    EXPIRATION_PRESET_DAYS
        .iter()
        .find(|(preset_days, _)| (days - preset_days).abs() < 0.01)
        .map(|(_, preset)| *preset)
}

/// 生成新密钥条目（`createGeneratedApiKey`）。
pub fn create_generated_api_key(draft: &AddApiKeyDraft) -> ApiKeyConfig {
    let limits = api_key_limits_from_draft(draft);
    let expires_at = expires_at_from_api_key_draft(draft, None);
    ApiKeyConfig {
        id: Some(generate_api_key_id()),
        key: Some(generate_api_key_value()),
        name: Some(draft.name.trim().to_owned()),
        created_at: Some(now_iso_ms()),
        expires_at,
        enabled: if draft.enabled { None } else { Some(false) },
        models: if draft.models.is_empty() {
            None
        } else {
            Some(draft.models.clone())
        },
        allowed_source: draft
            .allowed_source
            .map(|source| source.as_str().to_owned()),
        allowed_ips: allowed_ips_from_draft(&draft.allowed_ips),
        limits,
        extra: Map::new(),
    }
}

/// 草稿输入 → `allowedIps`（空输入无限制为 `None`；非法输入不会写入）。
fn allowed_ips_from_draft(text: &str) -> Option<Vec<String>> {
    parse_allowed_ips(text).filter(|items| !items.is_empty())
}

/// 新建密钥草稿（`createApiKeyDraft`）：默认过期时间为 30 天后的本地
/// `datetime-local` 值。
pub fn create_api_key_draft() -> AddApiKeyDraft {
    create_api_key_draft_at(Local::now())
}

pub fn create_api_key_draft_at(now: DateTime<Local>) -> AddApiKeyDraft {
    AddApiKeyDraft {
        allowed_source: None,
        allowed_ips: String::new(),
        enabled: true,
        expiration_preset: ApiKeyExpirationPreset::Never,
        expires_at: to_datetime_local_value(add_days(now, 30)),
        models: Vec::new(),
        name: String::new(),
        quota_tokens: String::new(),
        quota_cost: String::new(),
        quota_cost_currency: DisplayCurrency::Cny,
        quota_window: QuotaWindowChoice::Preset(QuotaWindowPreset::Day),
        quota_window_custom_ms: None,
    }
}

/// 编辑密钥草稿回填（`createApiKeyEditDraft`）。
pub fn create_api_key_edit_draft(api_key: &ApiKeyConfig) -> AddApiKeyDraft {
    let limits = api_key.limits.as_ref();
    let quota_window_ms = limits.and_then(|limits| limits.quota_window_ms);
    let quota_window_preset = quota_window_preset_from_ms(quota_window_ms);
    let quota_lifetime = limits.and_then(|limits| limits.quota_lifetime) == Some(true);
    let expiration_preset = inferred_api_key_expiration_preset(api_key).unwrap_or(
        if api_key
            .expires_at
            .as_deref()
            .is_some_and(|value| !value.is_empty())
        {
            ApiKeyExpirationPreset::Custom
        } else {
            ApiKeyExpirationPreset::Never
        },
    );
    let quota_cost = limits
        .and_then(|limits| limits.max_cost)
        .filter(|value| *value != 0.0)
        .map(format_number_string)
        .unwrap_or_default();
    let quota_cost_currency =
        if limits.and_then(|limits| limits.max_cost_currency.as_deref()) == Some("USD") {
            DisplayCurrency::Usd
        } else {
            DisplayCurrency::Cny
        };
    let quota_tokens = limits
        .and_then(|limits| limits.max_tokens)
        .filter(|value| *value != 0)
        .map(|value| value.to_string())
        .unwrap_or_default();
    let quota_window = if quota_lifetime {
        QuotaWindowChoice::Total
    } else if let Some(preset) = quota_window_preset {
        QuotaWindowChoice::Preset(preset)
    } else if quota_window_ms.is_some_and(|value| value != 0) {
        QuotaWindowChoice::Custom
    } else {
        QuotaWindowChoice::Preset(QuotaWindowPreset::Day)
    };
    let quota_window_custom_ms = if !quota_lifetime && quota_window_preset.is_some() {
        None
    } else {
        quota_window_ms
    };
    AddApiKeyDraft {
        allowed_source: api_key
            .allowed_source
            .as_deref()
            .and_then(RequestSource::parse),
        allowed_ips: format_allowed_ips(api_key.allowed_ips.as_deref().unwrap_or(&[])),
        enabled: api_key.enabled != Some(false),
        expiration_preset,
        expires_at: datetime_local_value_from_iso(api_key.expires_at.as_deref(), Local::now()),
        models: api_key.models.clone().unwrap_or_default(),
        name: api_key.name.clone().unwrap_or_default(),
        quota_tokens,
        quota_cost,
        quota_cost_currency,
        quota_window,
        quota_window_custom_ms,
    }
}

/// 更新已有密钥的可编辑配置（`updateApiKeyEditableConfig`）。
pub fn update_api_key_editable_config(
    api_key: &ApiKeyConfig,
    draft: &AddApiKeyDraft,
) -> ApiKeyConfig {
    let limits = api_key_limits_from_draft(draft);
    let expires_at = expires_at_from_api_key_draft(draft, Some(api_key));
    let trimmed_name = draft.name.trim();
    ApiKeyConfig {
        id: api_key.id.clone(),
        key: api_key.key.clone(),
        name: if trimmed_name.is_empty() {
            None
        } else {
            Some(trimmed_name.to_owned())
        },
        created_at: api_key.created_at.clone(),
        expires_at,
        enabled: if draft.enabled { None } else { Some(false) },
        models: if draft.models.is_empty() {
            None
        } else {
            Some(draft.models.clone())
        },
        allowed_source: draft
            .allowed_source
            .map(|source| source.as_str().to_owned()),
        allowed_ips: allowed_ips_from_draft(&draft.allowed_ips),
        limits,
        extra: Map::new(),
    }
}

/// 草稿 → 额度配置（`apiKeyLimitsFromDraft`）；Token 与金额都留空 = 不限额。
pub fn api_key_limits_from_draft(draft: &AddApiKeyDraft) -> Option<ApiKeyLimitConfig> {
    let quota_tokens =
        positive_integer(&Value::String(draft.quota_tokens.clone())).filter(|value| *value != 0);
    let quota_cost =
        positive_number(&Value::String(draft.quota_cost.clone())).filter(|value| *value != 0.0);
    let mut limits = ApiKeyLimitConfig::default();
    if let Some(max_tokens) = quota_tokens {
        limits.max_tokens = Some(max_tokens);
    }
    if let Some(max_cost) = quota_cost {
        limits.max_cost = Some(max_cost);
        limits.max_cost_currency = Some(draft.quota_cost_currency.as_str().to_owned());
    }
    if quota_tokens.is_some() || quota_cost.is_some() {
        match draft.quota_window {
            QuotaWindowChoice::Total => limits.quota_lifetime = Some(true),
            QuotaWindowChoice::Custom => {
                limits.quota_window_ms =
                    Some(draft.quota_window_custom_ms.unwrap_or(QUOTA_WINDOW_MS.day));
            }
            QuotaWindowChoice::Preset(preset) => {
                limits.quota_window_ms = Some(quota_window_ms_from_preset(preset));
            }
        }
    }
    let has_any = limits.max_tokens.is_some()
        || limits.max_cost.is_some()
        || limits.max_cost_currency.is_some()
        || limits.quota_lifetime.is_some()
        || limits.quota_window_ms.is_some();
    has_any.then_some(limits)
}

/// 草稿 → 过期时间 ISO（`expiresAtFromApiKeyDraft`）。
///
/// 编辑态下档位未改（按创建时间推断的档位与草稿一致）→ 沿用原过期时间，避免
/// 「只改个名字」把有效期顺延。
pub fn expires_at_from_api_key_draft(
    draft: &AddApiKeyDraft,
    current: Option<&ApiKeyConfig>,
) -> Option<String> {
    match draft.expiration_preset {
        ApiKeyExpirationPreset::Never => None,
        ApiKeyExpirationPreset::Custom => parse_js_date_ms(&draft.expires_at).and_then(iso_from_ms),
        preset => {
            if let Some(current) = current
                && let Some(expires_at) = current
                    .expires_at
                    .as_deref()
                    .filter(|value| !value.is_empty())
                && inferred_api_key_expiration_preset(current) == Some(preset)
            {
                return Some(expires_at.to_owned());
            }
            let days = match preset {
                ApiKeyExpirationPreset::Days7 => 7,
                ApiKeyExpirationPreset::Days90 => 90,
                _ => 30,
            };
            iso_from_ms(add_days(Local::now(), days).timestamp_millis())
        }
    }
}
