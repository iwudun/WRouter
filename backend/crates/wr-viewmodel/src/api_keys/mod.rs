//! 路由密钥纯逻辑（移植 `pages/home/shared/api-keys.ts`）。
//!
//! 包含归一化、额度白名单、草稿工厂、过期档位推断、有效状态与额度计量。
//! 随机 id / 密钥改用 `uuid` 派生（L11：不再用 JS `Math.random`），格式保持
//! `key_...` / `sk-...` 与 base64url 语义。

use std::collections::HashSet;

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::common::{is_plain_record, js_number, string_value, unique_strings};
use crate::dto::config::{ApiKeyConfig, ApiKeyLimitConfig, AppConfig};
use crate::format::DisplayCurrency;

mod draft;
mod normalize;
mod quota;
mod status;
#[cfg(test)]
mod tests;
mod types;
mod utils;

pub use draft::{
    api_key_limits_from_draft, create_api_key_draft, create_api_key_draft_at,
    create_api_key_edit_draft, create_generated_api_key, expires_at_from_api_key_draft,
    inferred_api_key_expiration_preset, update_api_key_editable_config,
};

pub use normalize::{
    api_key_matches_query, create_api_key_list, normalize_api_key_config, normalize_api_key_limits,
    normalize_api_keys,
};

pub use quota::{
    api_key_cost_currency, api_key_quota_exhausted, api_key_quota_meter,
    format_compact_token_count, format_quota_window_duration, limit_window_label,
};

pub use status::{api_key_effective_status, api_key_expiration_status};

pub use types::{
    API_KEY_EXPIRING_SOON_MS, AddApiKeyDraft, ApiKeyEffectiveStatus, ApiKeyExpirationPreset,
    ApiKeyExpirationStatus, ApiKeyListItem, ApiKeyQuotaMeter, ApiKeyQuotaMetric,
    ApiKeyQuotaUsageEntry, MEANINGFUL_CREATED_AT_MS, QUOTA_WINDOW_MS, QuotaWindowChoice,
    QuotaWindowMsTable, QuotaWindowPreset, quota_window_ms_from_preset,
    quota_window_preset_from_ms,
};

pub use utils::{
    format_allowed_ips, generate_api_key_id, generate_api_key_value, mask_api_key,
    parse_allowed_ips, positive_integer, positive_number,
};
