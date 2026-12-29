use super::*;

use crate::RequestSource;

/// 后端 `pricing::DEFAULT_USD_CNY_RATE`：汇率非法时的回退值。
pub(super) const DEFAULT_USD_CNY_RATE: f64 = 7.2;

/// 遗留密钥（纯字符串迁移而来）没有创建时间（epoch 0）；早于 2001 年的一律
/// 按「未知」处理。
pub const MEANINGFUL_CREATED_AT_MS: i64 = 978_307_200_000;

/// 临近过期阈值（7 天）。
pub const API_KEY_EXPIRING_SOON_MS: i64 = 7 * 86_400_000;

pub(super) const ONE_DAY_MS: i64 = 86_400_000;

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
    /// 允许的请求来源（`None` = 全部来源，20261226_01）。
    pub allowed_source: Option<RequestSource>,
    /// 允许的调用方 IP/CIDR 输入（逗号/空白分隔；空 = 不限制）。
    pub allowed_ips: String,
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
    /// 允许的请求来源（`None` = 全部来源）。
    pub allowed_source: Option<RequestSource>,
    /// 允许的调用方 IP/CIDR 列表（空 = 不限制）。
    pub allowed_ips: Vec<String>,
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

pub(super) const EXPIRATION_PRESET_DAYS: [(f64, ApiKeyExpirationPreset); 3] = [
    (7.0, ApiKeyExpirationPreset::Days7),
    (30.0, ApiKeyExpirationPreset::Days30),
    (90.0, ApiKeyExpirationPreset::Days90),
];

pub(super) const QUOTA_WINDOW_MS_MINUTE: i64 = QUOTA_WINDOW_MS.minute;

pub(super) const QUOTA_WINDOW_MS_HOUR: i64 = QUOTA_WINDOW_MS.hour;

pub(super) const QUOTA_WINDOW_MS_DAY: i64 = QUOTA_WINDOW_MS.day;

pub(super) const QUOTA_WINDOW_MS_WEEK: i64 = QUOTA_WINDOW_MS.week;

pub(super) const QUOTA_WINDOW_MS_MONTH: i64 = QUOTA_WINDOW_MS.month;

pub fn quota_window_ms_from_preset(preset: QuotaWindowPreset) -> i64 {
    match preset {
        QuotaWindowPreset::Minute => QUOTA_WINDOW_MS.minute,
        QuotaWindowPreset::Hour => QUOTA_WINDOW_MS.hour,
        QuotaWindowPreset::Day => QUOTA_WINDOW_MS.day,
        QuotaWindowPreset::Week => QUOTA_WINDOW_MS.week,
        QuotaWindowPreset::Month => QUOTA_WINDOW_MS.month,
    }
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
