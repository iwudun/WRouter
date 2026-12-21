//! 路由密钥纯逻辑（移植 `pages/home/shared/api-keys.ts`）。
//!
//! 包含归一化、额度白名单、草稿工厂、过期档位推断、有效状态与额度计量。
//! 随机 id / 密钥改用 `uuid` 派生（L11：不再用 JS `Math.random`），格式保持
//! `key_...` / `sk-...` 与 base64url 语义。

use std::collections::HashSet;

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::common::{is_plain_record, string_value, unique_strings};
use crate::dto::config::{ApiKeyConfig, ApiKeyLimitConfig, AppConfig};
use crate::format::DisplayCurrency;

/// 后端 `pricing::DEFAULT_USD_CNY_RATE`：汇率非法时的回退值。
const DEFAULT_USD_CNY_RATE: f64 = 7.2;

/// 遗留密钥（纯字符串迁移而来）没有创建时间（epoch 0）；早于 2001 年的一律
/// 按「未知」处理。
pub const MEANINGFUL_CREATED_AT_MS: i64 = 978_307_200_000;

/// 临近过期阈值（7 天）。
pub const API_KEY_EXPIRING_SOON_MS: i64 = 7 * 86_400_000;

const ONE_DAY_MS: i64 = 86_400_000;

/// 配额统计窗口已知档位 ↔ 后端 `quotaWindowMs` 的毫秒值（`QUOTA_WINDOW_MS`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuotaWindowMsTable {
    pub minute: i64,
    pub hour: i64,
    pub day: i64,
    pub week: i64,
    pub month: i64,
}

pub const QUOTA_WINDOW_MS: QuotaWindowMsTable = QuotaWindowMsTable {
    minute: 60_000,
    hour: 3_600_000,
    day: 86_400_000,
    week: 604_800_000,
    month: 2_592_000_000,
};

/// 过期档位（`ApiKeyExpirationPreset`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApiKeyExpirationPreset {
    Days7,
    Days30,
    Days90,
    Custom,
    Never,
}

impl ApiKeyExpirationPreset {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Days7 => "7d",
            Self::Days30 => "30d",
            Self::Days90 => "90d",
            Self::Custom => "custom",
            Self::Never => "never",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "7d" => Some(Self::Days7),
            "30d" => Some(Self::Days30),
            "90d" => Some(Self::Days90),
            "custom" => Some(Self::Custom),
            "never" => Some(Self::Never),
            _ => None,
        }
    }
}

/// 配额统计窗口档位（`QuotaWindowPreset`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuotaWindowPreset {
    Minute,
    Hour,
    Day,
    Week,
    Month,
}

impl QuotaWindowPreset {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Minute => "minute",
            Self::Hour => "hour",
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "minute" => Some(Self::Minute),
            "hour" => Some(Self::Hour),
            "day" => Some(Self::Day),
            "week" => Some(Self::Week),
            "month" => Some(Self::Month),
            _ => None,
        }
    }
}

/// 表单窗口选择（`QuotaWindowChoice`）：已知档位 / 「总共」/ 自定义保留原值。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuotaWindowChoice {
    Preset(QuotaWindowPreset),
    Total,
    Custom,
}

impl QuotaWindowChoice {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Preset(preset) => preset.as_str(),
            Self::Total => "total",
            Self::Custom => "custom",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "total" => Some(Self::Total),
            "custom" => Some(Self::Custom),
            _ => QuotaWindowPreset::parse(value).map(Self::Preset),
        }
    }
}

/// 过期状态（`ApiKeyExpirationStatus`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApiKeyExpirationStatus {
    Expired,
    Expiring,
    None,
    Valid,
}

impl ApiKeyExpirationStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Expired => "expired",
            Self::Expiring => "expiring",
            Self::None => "none",
            Self::Valid => "valid",
        }
    }
}

/// 列表「有效状态」口径（状态列与筛选共用，互斥）：禁用 → 过期 → 额度用尽 → 启用。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApiKeyEffectiveStatus {
    Enabled,
    Disabled,
    Expired,
    Exhausted,
}

impl ApiKeyEffectiveStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Enabled => "enabled",
            Self::Disabled => "disabled",
            Self::Expired => "expired",
            Self::Exhausted => "exhausted",
        }
    }
}

/// 额度计量指标。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApiKeyQuotaMetric {
    Tokens,
    Cost,
}

/// 列表 Token / 成本列的额度计量（`ApiKeyQuotaMeter`）。
#[derive(Clone, Debug, PartialEq)]
pub struct ApiKeyQuotaMeter {
    pub limit: f64,
    pub ratio: Option<f64>,
    pub used: Option<f64>,
    pub window_label: String,
}

/// 密钥统计窗口用量（`ApiKeyQuotaUsageEntry`；`totals` 等未建模字段入 `extra`）。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiKeyQuotaUsageEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_tokens: Option<f64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl From<&crate::dto::usage::ApiKeyQuotaUsageEntry> for ApiKeyQuotaUsageEntry {
    /// 管理面 DTO（含 `totals`/`windowMs`/`lifetime` 全字段）→ 状态与额度计量用的精简条目。
    fn from(entry: &crate::dto::usage::ApiKeyQuotaUsageEntry) -> Self {
        Self {
            cost_usd: entry.cost_usd,
            total_tokens: entry.total_tokens.map(|value| value as f64),
            extra: entry.extra.clone(),
        }
    }
}

/// 新增 / 编辑密钥草稿（`AddApiKeyDraft`）。
#[derive(Clone, Debug, PartialEq)]
pub struct AddApiKeyDraft {
    pub enabled: bool,
    pub expiration_preset: ApiKeyExpirationPreset,
    /// 录入态 `datetime-local` 值（`YYYY-MM-DDTHH:MM`，本地时区）。
    pub expires_at: String,
    pub models: Vec<String>,
    pub name: String,
    /// Token 额度（录入态字符串；空 = 不限）。
    pub quota_tokens: String,
    /// 金额限额（录入态字符串；空 = 不限）。
    pub quota_cost: String,
    pub quota_cost_currency: DisplayCurrency,
    pub quota_window: QuotaWindowChoice,
    pub quota_window_custom_ms: Option<i64>,
}

/// 列表项（`ApiKeyListItem`）。
#[derive(Clone, Debug, PartialEq)]
pub struct ApiKeyListItem {
    pub created_at: Option<String>,
    pub enabled: bool,
    pub expires_at: Option<String>,
    pub index: usize,
    pub key: ApiKeyConfig,
    pub key_value: String,
    pub limits: Option<ApiKeyLimitConfig>,
    pub masked: String,
    pub models: Vec<String>,
    pub name: String,
}

// ---------------------------------------------------------------------------
// JS 语义辅助
// ---------------------------------------------------------------------------

/// JS `Number(value)` 的 JSON 值语义近似。
fn js_number(value: &Value) -> f64 {
    match value {
        Value::Null => 0.0,
        Value::Bool(flag) => {
            if *flag {
                1.0
            } else {
                0.0
            }
        }
        Value::Number(number) => number.as_f64().unwrap_or(f64::NAN),
        Value::String(text) => js_number_str(text),
        Value::Array(items) => {
            if items.is_empty() {
                0.0
            } else if items.len() == 1 {
                js_number(&items[0])
            } else {
                f64::NAN
            }
        }
        Value::Object(_) => f64::NAN,
    }
}

fn js_number_str(text: &str) -> f64 {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        0.0
    } else {
        trimmed.parse::<f64>().unwrap_or(f64::NAN)
    }
}

/// JS `String(value)` 的 JSON 值语义近似。
fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => match number.as_i64() {
            Some(value) => value.to_string(),
            None => match number.as_u64() {
                Some(value) => value.to_string(),
                None => format!("{}", number.as_f64().unwrap_or(0.0)),
            },
        },
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Null => String::new(),
                other => js_string(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

fn format_number_string(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{value:.0}")
    } else {
        format!("{value}")
    }
}

/// JS `new Date(value)` 的常见形态解析（返回毫秒时间戳）。
fn parse_js_date_ms(value: &str) -> Option<i64> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(parsed) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(parsed.timestamp_millis());
    }
    for format in [
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M:%S",
    ] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(trimmed, format)
            && let Some(local) = Local.from_local_datetime(&naive).earliest()
        {
            return Some(local.timestamp_millis());
        }
    }
    // JS 纯日期串按 UTC 零点解析。
    if let Ok(date) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        && let Some(naive) = date.and_hms_opt(0, 0, 0)
    {
        return Some(Utc.from_utc_datetime(&naive).timestamp_millis());
    }
    None
}

/// 毫秒时间戳 → `toISOString` 形态（UTC、毫秒 3 位）。
fn iso_from_ms(ms: i64) -> Option<String> {
    DateTime::<Utc>::from_timestamp_millis(ms)
        .map(|date| date.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
}

fn now_iso_ms() -> String {
    iso_from_ms(Utc::now().timestamp_millis()).unwrap_or_default()
}

/// JS `toDatetimeLocalValue`：本地时间 `YYYY-MM-DDTHH:MM`。
fn to_datetime_local_value(date: DateTime<Local>) -> String {
    date.naive_local().format("%Y-%m-%dT%H:%M").to_string()
}

fn add_days(date: DateTime<Local>, days: i64) -> DateTime<Local> {
    date + chrono::Duration::days(days)
}

fn datetime_local_value_from_iso(value: Option<&str>, now: DateTime<Local>) -> String {
    let Some(value) = value.filter(|text| !text.is_empty()) else {
        return to_datetime_local_value(add_days(now, 30));
    };
    match parse_js_date_ms(value).and_then(|ms| Local.timestamp_millis_opt(ms).single()) {
        Some(date) => to_datetime_local_value(date),
        None => to_datetime_local_value(add_days(now, 30)),
    }
}

// ---------------------------------------------------------------------------
// 归一化
// ---------------------------------------------------------------------------

/// 路由密钥归一（`normalizeApiKeys`）：字符串 / 对象形态、按 key 去重首见胜出，
/// 末尾追加旧版单密钥遗留键。
pub fn normalize_api_keys(values: &Value, legacy_key: Option<&str>) -> Vec<ApiKeyConfig> {
    let empty = Vec::new();
    let items = values.as_array().unwrap_or(&empty);
    let legacy = Value::String(legacy_key.unwrap_or("").to_owned());
    let mut seen: HashSet<String> = HashSet::new();
    let mut result: Vec<ApiKeyConfig> = Vec::new();
    for (index, value) in items.iter().chain(std::iter::once(&legacy)).enumerate() {
        let Some(api_key) = normalize_api_key_config(value, index) else {
            continue;
        };
        let trimmed = api_key.key.clone().unwrap_or_default().trim().to_owned();
        if trimmed.is_empty() || !seen.insert(trimmed.clone()) {
            continue;
        }
        let enabled = if api_key.enabled == Some(false) {
            Some(false)
        } else {
            None
        };
        let expires_at = api_key.expires_at.filter(|value| !value.is_empty());
        let models = api_key.models.filter(|models| !models.is_empty());
        let name = api_key.name.filter(|name| !name.is_empty());
        result.push(ApiKeyConfig {
            id: api_key.id,
            key: Some(trimmed),
            name,
            created_at: api_key.created_at,
            expires_at,
            enabled,
            models,
            limits: api_key.limits,
            extra: Map::new(),
        });
    }
    result
}

/// 单条密钥归一（`normalizeApiKeyConfig`）：字符串或普通对象；无有效密钥返回 `None`。
pub fn normalize_api_key_config(value: &Value, index: usize) -> Option<ApiKeyConfig> {
    if let Some(text) = value.as_str() {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return None;
        }
        return Some(ApiKeyConfig {
            id: Some(format!("key-{}", index + 1)),
            key: Some(trimmed.to_owned()),
            name: Some(format!("Routing Key {}", index + 1)),
            created_at: Some("1970-01-01T00:00:00.000Z".to_owned()),
            ..Default::default()
        });
    }
    if !is_plain_record(value) {
        return None;
    }
    let key = string_value(value.get("key").unwrap_or(&Value::Null))
        .or_else(|| string_value(value.get("value").unwrap_or(&Value::Null)))
        .or_else(|| string_value(value.get("APIKEY").unwrap_or(&Value::Null)))?;
    let limits = normalize_api_key_limits(value.get("limits"));
    let name = string_value(value.get("name").unwrap_or(&Value::Null));
    let models = match value.get("models") {
        Some(Value::Array(items)) => {
            let converted: Vec<String> = items
                .iter()
                .map(|item| js_string(item).trim().to_owned())
                .filter(|item| !item.is_empty())
                .collect();
            unique_strings(converted)
        }
        _ => Vec::new(),
    };
    let created_at = string_value(value.get("createdAt").unwrap_or(&Value::Null))
        .unwrap_or_else(|| "1970-01-01T00:00:00.000Z".to_owned());
    let expires_at = string_value(value.get("expiresAt").unwrap_or(&Value::Null));
    let id = string_value(value.get("id").unwrap_or(&Value::Null))
        .unwrap_or_else(|| format!("key-{}", index + 1));
    let enabled = if value.get("enabled") == Some(&Value::Bool(false)) {
        Some(false)
    } else {
        None
    };
    Some(ApiKeyConfig {
        id: Some(id),
        key: Some(key),
        name,
        created_at: Some(created_at),
        expires_at,
        enabled,
        models: if models.is_empty() {
            None
        } else {
            Some(models)
        },
        limits,
        extra: Map::new(),
    })
}

/// 额度白名单（`normalizeApiKeyLimits`）：只保留 Token 额度 / 金额额度 / 统计窗口；
/// 已下线的速率限制键读到即丢弃。
pub fn normalize_api_key_limits(value: Option<&Value>) -> Option<ApiKeyLimitConfig> {
    let value = value.filter(|value| is_plain_record(value))?;
    let field = |name: &str| value.get(name).unwrap_or(&Value::Null);
    let mut limits = ApiKeyLimitConfig::default();
    if let Some(max_tokens) = positive_integer(field("maxTokens"))
        && max_tokens != 0
    {
        limits.max_tokens = Some(max_tokens);
    }
    if let Some(max_cost) = positive_number(field("maxCost"))
        && max_cost != 0.0
    {
        limits.max_cost = Some(max_cost);
        let currency = field("maxCostCurrency")
            .as_str()
            .map(str::to_uppercase)
            .unwrap_or_default();
        limits.max_cost_currency = Some(if currency == "USD" { "USD" } else { "CNY" }.to_owned());
    }
    if field("quotaLifetime").as_bool() == Some(true) {
        limits.quota_lifetime = Some(true);
    } else if let Some(quota_window_ms) = positive_integer(field("quotaWindowMs"))
        && quota_window_ms != 0
    {
        limits.quota_window_ms = Some(quota_window_ms);
    }
    let has_any = limits.max_tokens.is_some()
        || limits.max_cost.is_some()
        || limits.max_cost_currency.is_some()
        || limits.quota_lifetime.is_some()
        || limits.quota_window_ms.is_some();
    has_any.then_some(limits)
}

// ---------------------------------------------------------------------------
// 列表 / 草稿 / 生成 / 编辑
// ---------------------------------------------------------------------------

pub fn create_api_key_list(config: &AppConfig) -> Vec<ApiKeyListItem> {
    let values = serde_json::to_value(&config.api_keys).unwrap_or(Value::Array(Vec::new()));
    normalize_api_keys(&values, config.api_key.as_deref())
        .into_iter()
        .enumerate()
        .map(|(index, key)| {
            let key_value = key.key.clone().unwrap_or_default();
            let name = key
                .name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("Routing Key {}", index + 1));
            ApiKeyListItem {
                created_at: key.created_at.clone(),
                enabled: key.enabled != Some(false),
                expires_at: key.expires_at.clone(),
                index,
                key_value: key_value.clone(),
                masked: mask_api_key(&key_value),
                limits: key.limits.clone(),
                models: key.models.clone().unwrap_or_default(),
                name,
                key,
            }
        })
        .collect()
}

/// 新建密钥草稿（`createApiKeyDraft`）：默认过期时间为 30 天后的本地
/// `datetime-local` 值。
pub fn create_api_key_draft() -> AddApiKeyDraft {
    create_api_key_draft_at(Local::now())
}

pub fn create_api_key_draft_at(now: DateTime<Local>) -> AddApiKeyDraft {
    AddApiKeyDraft {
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

/// 列表搜索匹配（`apiKeyMatchesQuery`）：空查询全命中；值转小写后包含查询串。
pub fn api_key_matches_query(api_key: &ApiKeyListItem, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let key_id = api_key.key.id.clone().unwrap_or_default();
    [
        api_key.name.as_str(),
        api_key.key_value.as_str(),
        api_key.masked.as_str(),
        key_id.as_str(),
    ]
    .iter()
    .any(|value| value.to_lowercase().contains(query))
}

const EXPIRATION_PRESET_DAYS: [(f64, ApiKeyExpirationPreset); 3] = [
    (7.0, ApiKeyExpirationPreset::Days7),
    (30.0, ApiKeyExpirationPreset::Days30),
    (90.0, ApiKeyExpirationPreset::Days90),
];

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
        limits,
        extra: Map::new(),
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

/// 已知档位 → preset；未知窗口值返回 `None`（不回落到 day，20261105 C-9）。
pub fn quota_window_preset_from_ms(value: Option<i64>) -> Option<QuotaWindowPreset> {
    match value? {
        QUOTA_WINDOW_MS_MINUTE => Some(QuotaWindowPreset::Minute),
        QUOTA_WINDOW_MS_HOUR => Some(QuotaWindowPreset::Hour),
        QUOTA_WINDOW_MS_DAY => Some(QuotaWindowPreset::Day),
        QUOTA_WINDOW_MS_WEEK => Some(QuotaWindowPreset::Week),
        QUOTA_WINDOW_MS_MONTH => Some(QuotaWindowPreset::Month),
        _ => None,
    }
}

const QUOTA_WINDOW_MS_MINUTE: i64 = QUOTA_WINDOW_MS.minute;
const QUOTA_WINDOW_MS_HOUR: i64 = QUOTA_WINDOW_MS.hour;
const QUOTA_WINDOW_MS_DAY: i64 = QUOTA_WINDOW_MS.day;
const QUOTA_WINDOW_MS_WEEK: i64 = QUOTA_WINDOW_MS.week;
const QUOTA_WINDOW_MS_MONTH: i64 = QUOTA_WINDOW_MS.month;

pub fn quota_window_ms_from_preset(preset: QuotaWindowPreset) -> i64 {
    match preset {
        QuotaWindowPreset::Minute => QUOTA_WINDOW_MS.minute,
        QuotaWindowPreset::Hour => QUOTA_WINDOW_MS.hour,
        QuotaWindowPreset::Day => QUOTA_WINDOW_MS.day,
        QuotaWindowPreset::Week => QUOTA_WINDOW_MS.week,
        QuotaWindowPreset::Month => QUOTA_WINDOW_MS.month,
    }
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

/// 正整数（`positiveInteger`）：`Number(value)` 有限且 > 0 时截断为整数。
pub fn positive_integer(value: &Value) -> Option<i64> {
    let number = js_number(value);
    if number.is_finite() && number > 0.0 {
        Some(number.trunc() as i64)
    } else {
        None
    }
}

/// 正数（可带小数，`positiveNumber`）。
pub fn positive_number(value: &Value) -> Option<f64> {
    let number = js_number(value);
    if number.is_finite() && number > 0.0 {
        Some(number)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// 掩码与随机生成
// ---------------------------------------------------------------------------

/// 密钥掩码（`maskApiKey`）：≤12 字符全掩；否则保留头 6 尾 4。
pub fn mask_api_key(value: &str) -> String {
    let trimmed = value.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 12 {
        return "****".to_owned();
    }
    let head: String = chars[..6].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}******{tail}")
}

fn base64_url_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0] as u32;
        let second = chunk.get(1).copied().unwrap_or(0) as u32;
        let third = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (first << 16) | (second << 8) | third;
        out.push(ALPHABET[((triple >> 18) & 0x3f) as usize] as char);
        out.push(ALPHABET[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[((triple >> 6) & 0x3f) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(triple & 0x3f) as usize] as char);
        }
    }
    out
}

/// 随机 base64url 串（无填充）；随机源为 `uuid::Uuid::new_v4`（L11）。
fn random_base64_url(byte_length: usize) -> String {
    let mut bytes = Vec::with_capacity(byte_length.max(16));
    while bytes.len() < byte_length {
        bytes.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    }
    bytes.truncate(byte_length);
    base64_url_encode(&bytes)
}

/// 生成路由密钥值（`sk-` + 24 字节 base64url）。
pub fn generate_api_key_value() -> String {
    format!("sk-{}", random_base64_url(24))
}

/// 生成路由密钥 id（`key_` + 9 字节 base64url）。
pub fn generate_api_key_id() -> String {
    format!("key_{}", random_base64_url(9))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn key_with_limits(limits: Value, extra: Value) -> ApiKeyConfig {
        let mut base = json!({
            "createdAt": "2026-11-29T00:00:00Z",
            "id": "key_1",
            "key": "sk-test",
            "name": "Key One",
            "limits": limits,
        });
        if let (Some(target), Some(extra_map)) = (base.as_object_mut(), extra.as_object()) {
            for (key, value) in extra_map {
                target.insert(key.clone(), value.clone());
            }
        }
        serde_json::from_value(base).expect("测试密钥配置可反序列化")
    }

    fn usage(cost_usd: Option<f64>, total_tokens: Option<f64>) -> ApiKeyQuotaUsageEntry {
        ApiKeyQuotaUsageEntry {
            cost_usd,
            total_tokens,
            extra: Map::new(),
        }
    }

    fn approx(left: Option<f64>, right: f64) {
        let left = left.expect("比例应存在");
        assert!((left - right).abs() < 1e-9, "{left} ≉ {right}");
    }

    #[test]
    fn total_window_edit_and_submit() {
        let draft = create_api_key_edit_draft(&key_with_limits(
            json!({"maxTokens": 1000, "quotaLifetime": true}),
            json!({}),
        ));
        assert_eq!(draft.quota_window, QuotaWindowChoice::Total);
        assert_eq!(draft.quota_tokens, "1000");

        let mut draft = create_api_key_draft();
        draft.quota_tokens = "1000".to_owned();
        draft.quota_window = QuotaWindowChoice::Total;
        let limits = api_key_limits_from_draft(&draft).expect("应产生额度");
        assert_eq!(limits.quota_lifetime, Some(true));
        assert_eq!(limits.quota_window_ms, None);
        assert_eq!(limits.max_tokens, Some(1000));

        let mut draft = create_api_key_draft();
        draft.quota_tokens = String::new();
        draft.quota_cost = "10".to_owned();
        draft.quota_window = QuotaWindowChoice::Total;
        let limits = api_key_limits_from_draft(&draft).expect("应产生额度");
        assert_eq!(limits.quota_lifetime, Some(true));
        assert_eq!(limits.max_cost, Some(10.0));
        assert_eq!(limits.max_tokens, None);
    }

    #[test]
    fn cost_limits_draft_pipeline() {
        let mut draft = create_api_key_draft();
        draft.quota_cost = "12.5".to_owned();
        draft.quota_cost_currency = DisplayCurrency::Usd;
        let limits = api_key_limits_from_draft(&draft).expect("应产生额度");
        assert_eq!(limits.max_cost, Some(12.5));
        assert_eq!(limits.max_cost_currency.as_deref(), Some("USD"));
        assert_eq!(limits.quota_window_ms, Some(86_400_000));

        let draft = create_api_key_edit_draft(&key_with_limits(
            json!({"maxCost": 100, "maxCostCurrency": "CNY", "quotaWindowMs": 86_400_000}),
            json!({}),
        ));
        assert_eq!(draft.quota_cost, "100");
        assert_eq!(draft.quota_cost_currency, DisplayCurrency::Cny);
        let limits = api_key_limits_from_draft(&draft).expect("应产生额度");
        assert_eq!(limits.max_cost, Some(100.0));
        assert_eq!(limits.max_cost_currency.as_deref(), Some("CNY"));

        assert_eq!(api_key_limits_from_draft(&create_api_key_draft()), None);

        let mut invalid = create_api_key_draft();
        invalid.quota_cost = "-5".to_owned();
        assert_eq!(api_key_limits_from_draft(&invalid), None);
        invalid.quota_cost = "abc".to_owned();
        assert_eq!(api_key_limits_from_draft(&invalid), None);
    }

    #[test]
    fn normalize_limits_whitelist() {
        let limits = normalize_api_key_limits(Some(
            &json!({"maxCost": 7.5, "maxCostCurrency": "USD", "quotaLifetime": true}),
        ))
        .expect("有效额度");
        assert!(crate::equality::deep_equal(
            &serde_json::to_value(&limits).unwrap(),
            &json!({"maxCost": 7.5, "maxCostCurrency": "USD", "quotaLifetime": true})
        ));

        let usd = normalize_api_key_limits(Some(&json!({"maxCost": 1, "maxCostCurrency": "usd"})))
            .unwrap();
        assert_eq!(usd.max_cost_currency.as_deref(), Some("USD"));
        let eur = normalize_api_key_limits(Some(&json!({"maxCost": 1, "maxCostCurrency": "EUR"})))
            .unwrap();
        assert_eq!(eur.max_cost_currency.as_deref(), Some("CNY"));
        let missing = normalize_api_key_limits(Some(&json!({"maxCost": 1}))).unwrap();
        assert_eq!(missing.max_cost_currency.as_deref(), Some("CNY"));

        assert_eq!(
            normalize_api_key_limits(Some(&json!({"maxCost": -1}))),
            None
        );
        let string_number = normalize_api_key_limits(Some(&json!({"maxCost": "3.5"}))).unwrap();
        assert_eq!(string_number.max_cost, Some(3.5));
        assert_eq!(
            normalize_api_key_limits(Some(&json!({"maxTokens": -9, "quotaLifetime": "yes"}))),
            None
        );

        assert_eq!(
            normalize_api_key_limits(Some(&json!({
                "rpm": 60, "rph": 100, "tpm": 5000, "tph": 10_000, "tpd": 50_000,
                "rpd": 9, "maxRequests": 5, "windowMs": 60_000, "ipm": 3
            }))),
            None
        );
        let kept = normalize_api_key_limits(Some(
            &json!({"rpm": 60, "maxTokens": 1000, "quotaWindowMs": 3_600_000}),
        ))
        .unwrap();
        assert!(crate::equality::deep_equal(
            &serde_json::to_value(&kept).unwrap(),
            &json!({"maxTokens": 1000, "quotaWindowMs": 3_600_000})
        ));
    }

    #[test]
    fn quota_meter_reads_window_usage_and_labels() {
        assert_eq!(
            api_key_quota_meter(
                None,
                Some(&usage(Some(1.0), Some(1.0))),
                ApiKeyQuotaMetric::Tokens,
                7.2
            ),
            None
        );
        let tokens_only =
            serde_json::from_value::<ApiKeyLimitConfig>(json!({"maxTokens": 100})).unwrap();
        assert_eq!(
            api_key_quota_meter(Some(&tokens_only), None, ApiKeyQuotaMetric::Cost, 7.2),
            None
        );

        let limits = serde_json::from_value::<ApiKeyLimitConfig>(
            json!({"maxTokens": 10_000, "quotaWindowMs": 3_600_000}),
        )
        .unwrap();
        let meter = api_key_quota_meter(
            Some(&limits),
            Some(&usage(Some(0.0), Some(3000.0))),
            ApiKeyQuotaMetric::Tokens,
            7.2,
        )
        .expect("应产生计量");
        assert_eq!(meter.limit, 10_000.0);
        approx(meter.ratio, 0.3);
        assert_eq!(meter.used, Some(3000.0));
        assert_eq!(meter.window_label, "per hour");

        let limits = serde_json::from_value::<ApiKeyLimitConfig>(
            json!({"maxCost": 10, "maxCostCurrency": "USD", "quotaLifetime": true}),
        )
        .unwrap();
        let meter = api_key_quota_meter(
            Some(&limits),
            Some(&usage(Some(4.0), Some(0.0))),
            ApiKeyQuotaMetric::Cost,
            7.2,
        )
        .expect("应产生计量");
        assert_eq!(meter.limit, 10.0);
        approx(meter.ratio, 0.4);
        assert_eq!(meter.used, Some(4.0));
        assert_eq!(meter.window_label, "All time");

        let limits = serde_json::from_value::<ApiKeyLimitConfig>(
            json!({"maxCost": 72, "maxCostCurrency": "CNY"}),
        )
        .unwrap();
        let meter = api_key_quota_meter(
            Some(&limits),
            Some(&usage(Some(3.6), None)),
            ApiKeyQuotaMetric::Cost,
            7.2,
        )
        .expect("应产生计量");
        assert_eq!(meter.limit, 72.0);
        approx(meter.ratio, 0.36);
        assert_eq!(meter.used, Some(3.6));
        assert_eq!(meter.window_label, "per day");
        let fallback_rate = api_key_quota_meter(
            Some(&limits),
            Some(&usage(Some(3.6), None)),
            ApiKeyQuotaMetric::Cost,
            0.0,
        )
        .expect("应产生计量");
        approx(fallback_rate.ratio, 0.36);

        let limits = serde_json::from_value::<ApiKeyLimitConfig>(json!({"maxCost": 10})).unwrap();
        let totals_only = ApiKeyQuotaUsageEntry {
            cost_usd: None,
            total_tokens: None,
            extra: Map::new(),
        };
        let meter = api_key_quota_meter(
            Some(&limits),
            Some(&totals_only),
            ApiKeyQuotaMetric::Cost,
            7.2,
        )
        .expect("应产生计量");
        assert_eq!(meter.limit, 10.0);
        assert_eq!(meter.ratio, None);
        assert_eq!(meter.used, None);
        assert_eq!(meter.window_label, "per day");
    }

    #[test]
    fn quota_exhausted_and_effective_status() {
        let limits = serde_json::from_value::<ApiKeyLimitConfig>(
            json!({"maxCost": 72, "maxCostCurrency": "CNY", "quotaLifetime": true}),
        )
        .unwrap();
        assert!(!api_key_quota_exhausted(
            Some(&limits),
            Some(&usage(Some(9.99), None)),
            7.2
        ));
        assert!(api_key_quota_exhausted(
            Some(&limits),
            Some(&usage(Some(10.0), None)),
            7.2
        ));
        assert!(api_key_quota_exhausted(
            Some(&limits),
            Some(&usage(Some(10.0), None)),
            0.0
        ));
        let usd_limits = serde_json::from_value::<ApiKeyLimitConfig>(
            json!({"maxCost": 1, "maxCostCurrency": "USD"}),
        )
        .unwrap();
        assert!(api_key_quota_exhausted(
            Some(&usd_limits),
            Some(&usage(Some(1.0), None)),
            7.2
        ));

        let lifetime_tokens = serde_json::from_value::<ApiKeyLimitConfig>(
            json!({"maxTokens": 100, "quotaLifetime": true}),
        )
        .unwrap();
        assert!(api_key_quota_exhausted(
            Some(&lifetime_tokens),
            Some(&usage(None, Some(100.0))),
            7.2
        ));
        let window_tokens = serde_json::from_value::<ApiKeyLimitConfig>(
            json!({"maxTokens": 100, "quotaWindowMs": 86_400_000}),
        )
        .unwrap();
        assert!(!api_key_quota_exhausted(
            Some(&window_tokens),
            Some(&usage(None, Some(500.0))),
            7.2
        ));
        assert!(!api_key_quota_exhausted(Some(&lifetime_tokens), None, 7.2));

        let exhausted_usage = usage(Some(10.0), None);
        let exhausted_limits = serde_json::from_value::<ApiKeyLimitConfig>(
            json!({"maxCost": 72, "maxCostCurrency": "CNY"}),
        )
        .unwrap();
        let past = "2000-01-01T00:00:00.000Z";
        assert_eq!(
            api_key_effective_status(
                false,
                Some(past),
                Some(&exhausted_limits),
                Some(&exhausted_usage),
                7.2
            ),
            ApiKeyEffectiveStatus::Disabled
        );
        assert_eq!(
            api_key_effective_status(
                true,
                Some(past),
                Some(&exhausted_limits),
                Some(&exhausted_usage),
                7.2
            ),
            ApiKeyEffectiveStatus::Expired
        );
        assert_eq!(
            api_key_effective_status(
                true,
                None,
                Some(&exhausted_limits),
                Some(&exhausted_usage),
                7.2
            ),
            ApiKeyEffectiveStatus::Exhausted
        );
        assert_eq!(
            api_key_effective_status(true, None, Some(&exhausted_limits), None, 7.2),
            ApiKeyEffectiveStatus::Enabled
        );
        assert_eq!(
            api_key_effective_status(true, None, None, None, 7.2),
            ApiKeyEffectiveStatus::Enabled
        );
    }

    #[test]
    fn inferred_expiration_preset_from_created_delta() {
        let created = "2026-11-05T10:00:00.000Z";
        let with_created = |expires_at: Option<&str>| ApiKeyConfig {
            created_at: Some(created.to_owned()),
            expires_at: expires_at.map(str::to_owned),
            ..Default::default()
        };
        assert_eq!(
            inferred_api_key_expiration_preset(&with_created(Some("2026-11-12T10:00:00.000Z"))),
            Some(ApiKeyExpirationPreset::Days7)
        );
        assert_eq!(
            inferred_api_key_expiration_preset(&with_created(Some("2026-12-05T10:00:00.000Z"))),
            Some(ApiKeyExpirationPreset::Days30)
        );
        assert_eq!(
            inferred_api_key_expiration_preset(&with_created(Some("2027-02-03T10:00:00.000Z"))),
            Some(ApiKeyExpirationPreset::Days90)
        );
        assert_eq!(
            inferred_api_key_expiration_preset(&with_created(Some("2026-12-31T00:00:00.000Z"))),
            None
        );
        let legacy = ApiKeyConfig {
            created_at: Some("1970-01-01T00:00:00.000Z".to_owned()),
            expires_at: Some("2026-12-05T10:00:00.000Z".to_owned()),
            ..Default::default()
        };
        assert_eq!(inferred_api_key_expiration_preset(&legacy), None);
        assert_eq!(
            inferred_api_key_expiration_preset(&with_created(None)),
            None
        );
    }

    #[test]
    fn edit_draft_echoes_expiration_preset() {
        let created_expires = json!({
            "createdAt": "2026-11-05T10:00:00.000Z",
            "expiresAt": "2026-12-05T10:00:00.000Z",
        });
        assert_eq!(
            create_api_key_edit_draft(&key_with_limits(json!({}), created_expires.clone()))
                .expiration_preset,
            ApiKeyExpirationPreset::Days30
        );
        assert_eq!(
            create_api_key_edit_draft(&key_with_limits(
                json!({}),
                json!({
                    "createdAt": "2026-11-05T10:00:00.000Z",
                    "expiresAt": "2026-12-31T00:00:00.000Z",
                })
            ))
            .expiration_preset,
            ApiKeyExpirationPreset::Custom
        );
        assert_eq!(
            create_api_key_edit_draft(&key_with_limits(json!({}), json!({}))).expiration_preset,
            ApiKeyExpirationPreset::Never
        );
    }

    #[test]
    fn expires_at_draft_keeps_existing_when_preset_unchanged() {
        let current = key_with_limits(
            json!({}),
            json!({
                "createdAt": "2026-11-05T10:00:00.000Z",
                "expiresAt": "2026-12-05T10:00:00.000Z",
            }),
        );
        let mut draft = create_api_key_draft();
        draft.expiration_preset = ApiKeyExpirationPreset::Days30;
        assert_eq!(
            expires_at_from_api_key_draft(&draft, Some(&current)).as_deref(),
            Some("2026-12-05T10:00:00.000Z")
        );
        draft.expiration_preset = ApiKeyExpirationPreset::Never;
        assert_eq!(expires_at_from_api_key_draft(&draft, Some(&current)), None);

        let before = Utc::now().timestamp_millis();
        draft.expiration_preset = ApiKeyExpirationPreset::Days7;
        let renewed =
            expires_at_from_api_key_draft(&draft, Some(&current)).expect("应生成新过期时间");
        let renewed_ms = parse_js_date_ms(&renewed).expect("生成值可解析");
        assert!(renewed_ms >= before + 7 * ONE_DAY_MS - 1000);
        let fresh = expires_at_from_api_key_draft(&draft, None).expect("应生成新过期时间");
        let fresh_ms = parse_js_date_ms(&fresh).expect("生成值可解析");
        assert!(fresh_ms >= before + 7 * ONE_DAY_MS - 1000);
    }

    #[test]
    fn editing_drops_retired_rate_limits_and_keeps_identity() {
        let current = key_with_limits(
            json!({
                "rpm": 60, "tpm": 5000, "maxRequests": 5, "windowMs": 60_000,
                "maxCost": 10, "quotaLifetime": true
            }),
            json!({
                "createdAt": "2026-11-05T10:00:00.000Z",
                "expiresAt": "2026-12-05T10:00:00.000Z",
            }),
        );
        let mut draft = create_api_key_edit_draft(&current);
        draft.name = "Renamed".to_owned();
        let saved = update_api_key_editable_config(&current, &draft);
        let limits = saved.limits.clone().expect("应保留额度");
        assert!(crate::equality::deep_equal(
            &serde_json::to_value(&limits).unwrap(),
            &json!({"maxCost": 10, "maxCostCurrency": "CNY", "quotaLifetime": true})
        ));
        assert_eq!(saved.created_at, current.created_at);
        assert_eq!(saved.id.as_deref(), Some("key_1"));
        assert_eq!(saved.key.as_deref(), Some("sk-test"));
        assert_eq!(saved.name.as_deref(), Some("Renamed"));
        assert_eq!(
            saved.expires_at.as_deref(),
            Some("2026-12-05T10:00:00.000Z")
        );
        assert_eq!(saved.models, None);
    }

    fn key_with_quota_window(quota_window_ms: Option<i64>) -> ApiKeyConfig {
        ApiKeyConfig {
            id: Some("key_1".to_owned()),
            key: Some("sk-test".to_owned()),
            name: Some("Key One".to_owned()),
            created_at: Some("2026-11-05T00:00:00Z".to_owned()),
            limits: Some(ApiKeyLimitConfig {
                max_tokens: Some(1000),
                quota_window_ms,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn quota_window_presets_map_one_to_one() {
        assert_eq!(
            quota_window_preset_from_ms(Some(QUOTA_WINDOW_MS.minute)),
            Some(QuotaWindowPreset::Minute)
        );
        assert_eq!(
            quota_window_preset_from_ms(Some(QUOTA_WINDOW_MS.hour)),
            Some(QuotaWindowPreset::Hour)
        );
        assert_eq!(
            quota_window_preset_from_ms(Some(QUOTA_WINDOW_MS.day)),
            Some(QuotaWindowPreset::Day)
        );
        assert_eq!(
            quota_window_preset_from_ms(Some(QUOTA_WINDOW_MS.week)),
            Some(QuotaWindowPreset::Week)
        );
        assert_eq!(
            quota_window_preset_from_ms(Some(QUOTA_WINDOW_MS.month)),
            Some(QuotaWindowPreset::Month)
        );
        assert_eq!(quota_window_preset_from_ms(Some(7_200_000)), None);
        assert_eq!(quota_window_preset_from_ms(Some(90_000)), None);
        assert_eq!(quota_window_preset_from_ms(None), None);

        assert_eq!(
            quota_window_ms_from_preset(QuotaWindowPreset::Minute),
            60_000
        );
        assert_eq!(
            quota_window_ms_from_preset(QuotaWindowPreset::Hour),
            3_600_000
        );
        assert_eq!(
            quota_window_ms_from_preset(QuotaWindowPreset::Day),
            86_400_000
        );
        assert_eq!(
            quota_window_ms_from_preset(QuotaWindowPreset::Week),
            604_800_000
        );
        assert_eq!(
            quota_window_ms_from_preset(QuotaWindowPreset::Month),
            2_592_000_000
        );
    }

    #[test]
    fn quota_window_edit_roundtrip_preserves_unknown_values() {
        let draft = create_api_key_edit_draft(&key_with_quota_window(Some(QUOTA_WINDOW_MS.week)));
        assert_eq!(
            draft.quota_window,
            QuotaWindowChoice::Preset(QuotaWindowPreset::Week)
        );
        assert_eq!(draft.quota_window_custom_ms, None);
        assert_eq!(
            api_key_limits_from_draft(&draft).and_then(|limits| limits.quota_window_ms),
            Some(604_800_000)
        );

        let draft = create_api_key_edit_draft(&key_with_quota_window(Some(QUOTA_WINDOW_MS.month)));
        assert_eq!(
            draft.quota_window,
            QuotaWindowChoice::Preset(QuotaWindowPreset::Month)
        );
        assert_eq!(
            api_key_limits_from_draft(&draft).and_then(|limits| limits.quota_window_ms),
            Some(2_592_000_000)
        );

        let draft = create_api_key_edit_draft(&key_with_quota_window(Some(7_200_000)));
        assert_eq!(draft.quota_window, QuotaWindowChoice::Custom);
        assert_eq!(draft.quota_window_custom_ms, Some(7_200_000));
        let limits = api_key_limits_from_draft(&draft).expect("应保留额度");
        assert_eq!(limits.quota_window_ms, Some(7_200_000));
        assert_ne!(limits.quota_window_ms, Some(QUOTA_WINDOW_MS.day));
        assert_eq!(limits.max_tokens, Some(1000));

        let mut switched = create_api_key_edit_draft(&key_with_quota_window(Some(7_200_000)));
        switched.quota_window = QuotaWindowChoice::Preset(QuotaWindowPreset::Week);
        switched.quota_window_custom_ms = None;
        assert_eq!(
            api_key_limits_from_draft(&switched).and_then(|limits| limits.quota_window_ms),
            Some(604_800_000)
        );

        let draft = create_api_key_edit_draft(&key_with_quota_window(None));
        assert_eq!(
            draft.quota_window,
            QuotaWindowChoice::Preset(QuotaWindowPreset::Day)
        );
        assert_eq!(draft.quota_window_custom_ms, None);
        assert_eq!(
            api_key_limits_from_draft(&draft).and_then(|limits| limits.quota_window_ms),
            Some(86_400_000)
        );
    }

    #[test]
    fn format_quota_window_duration_handles_whole_units_and_remainders() {
        assert_eq!(format_quota_window_duration(Some(7_200_000)), "2h");
        assert_eq!(format_quota_window_duration(Some(5_400_000)), "90m");
        assert_eq!(format_quota_window_duration(Some(90_000)), "90000ms");
        assert_eq!(format_quota_window_duration(Some(1_500)), "1500ms");
        assert_eq!(format_quota_window_duration(None), "");
    }

    #[test]
    fn normalize_keys_applies_defaults_and_dedupes() {
        let values = json!([
            " sk-one ",
            {"id": "custom", "key": "sk-two", "name": " Second ", "models": [" m1 ", "m1", ""], "enabled": false},
            {"value": "sk-treble", "APIKEY": "sk-ignored"},
            {"key": "sk-one"},
            {"key": "   "}
        ]);
        let keys = normalize_api_keys(&values, Some("sk-legacy"));
        let key_values: Vec<&str> = keys
            .iter()
            .map(|key| key.key.as_deref().unwrap_or(""))
            .collect();
        assert_eq!(
            key_values,
            vec!["sk-one", "sk-two", "sk-treble", "sk-legacy"]
        );
        assert_eq!(
            keys[0].created_at.as_deref(),
            Some("1970-01-01T00:00:00.000Z")
        );
        assert_eq!(keys[0].id.as_deref(), Some("key-1"));
        assert_eq!(keys[0].name.as_deref(), Some("Routing Key 1"));
        assert_eq!(keys[1].id.as_deref(), Some("custom"));
        assert_eq!(keys[1].name.as_deref(), Some("Second"));
        assert_eq!(keys[1].enabled, Some(false));
        assert_eq!(keys[1].models, Some(vec!["m1".to_owned()]));
        assert_eq!(keys[2].id.as_deref(), Some("key-3"));
        assert_eq!(keys[3].id.as_deref(), Some("key-6"));
    }

    #[test]
    fn key_list_mask_query_and_generation() {
        let config = AppConfig {
            api_keys: vec![
                serde_json::from_value(json!({
                    "id": "key_1",
                    "key": "sk-1234567890abcdef",
                    "name": "",
                    "createdAt": "2026-01-01T00:00:00.000Z"
                }))
                .unwrap(),
            ],
            ..Default::default()
        };
        let list = create_api_key_list(&config);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Routing Key 1");
        assert_eq!(list[0].masked, "sk-123******cdef");
        assert!(api_key_matches_query(&list[0], ""));
        assert!(api_key_matches_query(&list[0], "routing"));
        assert!(!api_key_matches_query(&list[0], "missing"));
        assert_eq!(mask_api_key("short"), "****");

        let generated = create_generated_api_key(&create_api_key_draft());
        let value = generated.key.clone().unwrap();
        assert!(value.starts_with("sk-"));
        assert_eq!(value.len(), 3 + 32);
        assert!(generated.id.clone().unwrap().starts_with("key_"));
        assert!(generated.limits.is_none());
        assert_eq!(generated.created_at.as_deref().map(str::len), Some(24));

        let draft = create_api_key_draft();
        let parsed = chrono::NaiveDateTime::parse_from_str(&draft.expires_at, "%Y-%m-%dT%H:%M");
        assert!(parsed.is_ok(), "默认草稿过期时间应为 datetime-local 形态");
        let parsed = parsed.unwrap();
        let days = (parsed.date() - Local::now().date_naive()).num_days();
        assert!((29..=31).contains(&days), "应约为 30 天后，实际 {days}");
    }
}
