use super::*;

/// 供应商的稳定身份键：优先 `id`，其次名称，最后按下标兜底。
pub fn provider_key(provider: &GatewayProviderConfig, index: usize) -> String {
    if let Some(id) = provider
        .id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        return id.to_owned();
    }
    if let Some(name) = provider
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        return name.to_owned();
    }
    format!("provider-{index}")
}

pub fn provider_keys(config: &AppConfig) -> Vec<String> {
    config
        .providers
        .iter()
        .enumerate()
        .map(|(index, provider)| provider_key(provider, index))
        .collect()
}

pub fn find_provider<'a>(config: &'a AppConfig, key: &str) -> Option<&'a GatewayProviderConfig> {
    config
        .providers
        .iter()
        .enumerate()
        .find(|(index, provider)| provider_key(provider, *index) == key)
        .map(|(_, provider)| provider)
}

fn find_provider_position(config: &AppConfig, key: &str) -> Option<usize> {
    config
        .providers
        .iter()
        .enumerate()
        .position(|(index, provider)| provider_key(provider, index) == key)
}

pub(super) fn find_provider_mut<'a>(
    config: &'a mut AppConfig,
    key: &str,
) -> Option<&'a mut GatewayProviderConfig> {
    let index = find_provider_position(config, key)?;
    config.providers.get_mut(index)
}

pub(super) fn url_error_key(message: &str) -> TextKey {
    match message {
        "Gemini Interactions Full URL cannot include a fragment." => {
            TextKey::GeminiInteractionsFullURLCannotIncludeAFragment
        }
        "Gemini Interactions Full URL must end with /interactions." => {
            TextKey::GeminiInteractionsFullURLMustEndWithInteractions
        }
        _ => TextKey::EnterAValidURL,
    }
}

// ---------------------------------------------------------------------------
// 列表：添加 / 删除 / 排序 / 启停 / 名称 / 图标
// ---------------------------------------------------------------------------

/// 点击添加：立即生成默认名（最大编号 + 1，不回收空号）与 path-safe 唯一 id，
/// 空 URL、空模型、启用、`openai_chat_completions`；`preferredProvider` 为空时
/// 一并设为新名称。返回新供应商的 id。
pub fn add_provider(config: &mut AppConfig, base_name: &str) -> String {
    let names: Vec<String> = config
        .providers
        .iter()
        .map(|provider| provider.name.clone().unwrap_or_default())
        .collect();
    let name = next_numbered_name(names, base_name);
    let used_ids: Vec<String> = config
        .providers
        .iter()
        .filter_map(|provider| provider.id.clone())
        .filter(|id| !id.trim().is_empty())
        .collect();
    let id = unique_provider_id("provider", used_ids);
    config.providers.push(GatewayProviderConfig {
        id: Some(id.clone()),
        name: Some(name.clone()),
        enabled: Some(true),
        models: Some(Vec::new()),
        protocol: Some("openai".to_owned()),
        provider_type: Some(Wire::OpenAiChatCompletions.as_str().to_owned()),
        ..Default::default()
    });
    if config.preferred_provider.is_empty() {
        config.preferred_provider = name;
    }
    id
}

pub fn remove_provider(config: &mut AppConfig, key: &str) -> bool {
    let Some(position) = find_provider_position(config, key) else {
        return false;
    };
    config.providers.remove(position);
    true
}

/// 拖拽落位后整序保存：按给定 id 顺序重排；集合不一致或无变化返回 `false`。
pub fn reorder_providers(config: &mut AppConfig, ordered_keys: &[String]) -> bool {
    if ordered_keys.len() != config.providers.len() {
        return false;
    }
    let mut next = Vec::with_capacity(config.providers.len());
    for key in ordered_keys {
        let Some(provider) = find_provider(config, key) else {
            return false;
        };
        next.push(provider.clone());
    }
    let same = next
        .iter()
        .zip(config.providers.iter())
        .all(|(left, right)| provider_name_equals(&provider_key(left, 0), &provider_key(right, 0)));
    if same {
        return false;
    }
    config.providers = next;
    true
}

pub fn set_provider_enabled(config: &mut AppConfig, key: &str, enabled: bool) -> bool {
    let Some(provider) = find_provider_mut(config, key) else {
        return false;
    };
    provider.enabled = Some(enabled);
    true
}

/// 名称校验：空 / 重复 / 保留名（`wrouter` 聚合命名空间）。返回修剪后的名称。
pub fn validate_provider_name(
    providers: &[GatewayProviderConfig],
    key: &str,
    name: &str,
) -> Result<String, TextKey> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(TextKey::EnterAName);
    }
    let ignore_index = providers
        .iter()
        .enumerate()
        .position(|(index, provider)| provider_key(provider, index) == key);
    if is_provider_name_duplicate(providers, trimmed, ignore_index) {
        return Err(TextKey::ProviderNameAlreadyExists);
    }
    if is_reserved_provider_name(trimmed) {
        return Err(TextKey::ThisProviderNameIsReserved);
    }
    Ok(trimmed.to_owned())
}

pub fn set_provider_name(config: &mut AppConfig, key: &str, name: &str) -> bool {
    let Some(provider) = find_provider_mut(config, key) else {
        return false;
    };
    provider.name = Some(name.trim().to_owned());
    true
}

pub fn set_provider_icon(config: &mut AppConfig, key: &str, icon: &str) -> bool {
    let Some(provider) = find_provider_mut(config, key) else {
        return false;
    };
    let trimmed = icon.trim();
    provider.icon = if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    };
    true
}
