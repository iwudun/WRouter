use super::*;

use crate::RequestSource;

use super::types::*;

use super::utils::*;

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
            allowed_source: api_key.allowed_source,
            allowed_ips: api_key.allowed_ips,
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
    // `allowedSource` 仅认 `local` / `external`；缺失或未知值归一为「全部」。
    let allowed_source = value
        .get("allowedSource")
        .and_then(|item| item.as_str())
        .and_then(RequestSource::parse)
        .map(|source| source.as_str().to_owned());
    // `allowedIps`：字符串数组，trim 后去空保留（非法项保留给输入校验提示）。
    let allowed_ips = value
        .get("allowedIps")
        .and_then(|item| item.as_array())
        .map(|items| {
            let mut result: Vec<String> = Vec::new();
            for item in items {
                let Some(text) = item.as_str() else { continue };
                let trimmed = text.trim();
                if trimmed.is_empty() || result.iter().any(|existing| existing == trimmed) {
                    continue;
                }
                result.push(trimmed.to_owned());
            }
            result
        });
    let allowed_ips = allowed_ips.filter(|items| !items.is_empty());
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
        allowed_source,
        allowed_ips,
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
                allowed_source: key.allowed_source.as_deref().and_then(RequestSource::parse),
                allowed_ips: key.allowed_ips.clone().unwrap_or_default(),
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
