//! 供应商域纯配置变更与校验（移植 `useProvidersState` 的列表 / 详情 / 端点部分
//! 与 `shared/provider-endpoints.ts` 的语义；不触碰界面与 I/O）。
//!
//! 全部以 `provider.id`（缺失时回落名称）定位，不依赖数组下标（修 S4）；
//! 校验只做即时提示，最终合法性以后端保存结果为准（L9）。

use serde_json::{Map, Value};
use wr_viewmodel::common::next_numbered_name;
use wr_viewmodel::dto::config::AppConfig;
use wr_viewmodel::dto::providers::{
    GatewayProviderConfig, ProviderEndpointProtocol as Wire, ProviderUrlMode,
};
use wr_viewmodel::provider_endpoints::{
    configured_provider_chat_wires, provider_endpoint_descriptor,
};
use wr_viewmodel::providers::{
    is_provider_name_duplicate, is_reserved_provider_name, provider_display_icon,
    provider_is_enabled, provider_name_equals, to_provider_protocol, unique_provider_id,
};
use wr_viewmodel::url::{
    normalize_provider_endpoint_base_url, provider_endpoint_url_error,
    provider_endpoint_url_for_mode,
};

use crate::ui::i18n::TextKey;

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

fn find_provider_mut<'a>(
    config: &'a mut AppConfig,
    key: &str,
) -> Option<&'a mut GatewayProviderConfig> {
    let index = find_provider_position(config, key)?;
    config.providers.get_mut(index)
}

fn url_error_key(message: &str) -> TextKey {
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

// ---------------------------------------------------------------------------
// 端点：读写辅助
// ---------------------------------------------------------------------------

pub fn endpoint_map(provider: &GatewayProviderConfig) -> Map<String, Value> {
    provider
        .endpoints
        .as_ref()
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn endpoint_is_object(value: &Value) -> bool {
    value.as_object().is_some()
}

fn endpoint_url_of(value: &Value) -> &str {
    value
        .get("api_base_url")
        .and_then(Value::as_str)
        .unwrap_or("")
}

fn endpoint_mode_of(value: &Value, wire: Wire) -> ProviderUrlMode {
    if provider_endpoint_descriptor(wire).supports_full_url
        && value.get("urlMode").and_then(Value::as_str) == Some("full")
    {
        ProviderUrlMode::Full
    } else {
        ProviderUrlMode::Base
    }
}

/// 端点的模型白名单（`models` 缺失表示全部模型）。
pub fn endpoint_models(provider: &GatewayProviderConfig, wire: Wire) -> Option<Vec<String>> {
    provider
        .endpoints
        .as_ref()?
        .get(wire.as_str())?
        .get("models")?
        .as_array()
        .map(|models| {
            models
                .iter()
                .filter_map(|model| model.as_str().map(str::to_owned))
                .collect()
        })
}

/// 生效 URL 模式：Gemini GenerateContent 固定 Base；默认端点读 `provider.urlMode`，
/// 附加端点读 `endpoints[wire].urlMode`。
pub fn effective_url_mode(
    provider: &GatewayProviderConfig,
    wire: Wire,
    is_default: bool,
) -> ProviderUrlMode {
    if !provider_endpoint_descriptor(wire).supports_full_url {
        return ProviderUrlMode::Base;
    }
    let raw = if is_default {
        provider.url_mode.as_deref()
    } else {
        provider
            .endpoints
            .as_ref()
            .and_then(|map| map.get(wire.as_str()))
            .and_then(|endpoint| endpoint.get("urlMode"))
            .and_then(Value::as_str)
    };
    if raw == Some("full") {
        ProviderUrlMode::Full
    } else {
        ProviderUrlMode::Base
    }
}

pub fn protocol_family(wire: Wire) -> &'static str {
    match wire {
        Wire::AnthropicMessages => "anthropic",
        Wire::GeminiGenerateContent | Wire::GeminiInteractions => "gemini",
        _ => "openai",
    }
}

/// 清理指向不存在或不再被白名单允许的聊天绑定（`pruneInvalidModelWires`）。
fn prune_invalid_model_wires(provider: &mut GatewayProviderConfig) {
    let Some(Value::Object(wires)) = provider.model_wires.clone() else {
        return;
    };
    let allowed = configured_provider_chat_wires(provider);
    let mut next = Map::new();
    for (model, value) in wires {
        let Some(wire) = value.as_str().and_then(Wire::parse) else {
            continue;
        };
        if !allowed.contains(&wire) {
            continue;
        }
        let endpoint = provider
            .endpoints
            .as_ref()
            .and_then(|map| map.get(wire.as_str()));
        if let Some(Value::Array(models)) = endpoint.and_then(|endpoint| endpoint.get("models"))
            && !models
                .iter()
                .any(|item| item.as_str() == Some(model.as_str()))
        {
            continue;
        }
        next.insert(model, value.clone());
    }
    provider.model_wires = if next.is_empty() {
        None
    } else {
        Some(Value::Object(next))
    };
}

/// 清理指向不存在 / 未配置 / 范围不再包含目标的决策绑定。
fn prune_invalid_decision_model_wires(provider: &mut GatewayProviderConfig) {
    let Some(Value::Object(wires)) = provider.decision_model_wires.clone() else {
        return;
    };
    let allowed: Vec<Wire> = Wire::DECISION_WIRE_ORDER
        .into_iter()
        .filter(|wire| {
            let endpoint = provider
                .endpoints
                .as_ref()
                .and_then(|map| map.get(wire.as_str()));
            wr_viewmodel::provider_endpoints::is_configured_provider_endpoint(endpoint)
        })
        .collect();
    let mut next = Map::new();
    for (model, value) in wires {
        let Some(wire) = value.as_str().and_then(Wire::parse) else {
            continue;
        };
        if !allowed.contains(&wire) {
            continue;
        }
        let endpoint = provider
            .endpoints
            .as_ref()
            .and_then(|map| map.get(wire.as_str()));
        if let Some(Value::Array(models)) = endpoint.and_then(|endpoint| endpoint.get("models"))
            && !models
                .iter()
                .any(|item| item.as_str() == Some(model.as_str()))
        {
            continue;
        }
        next.insert(model, value.clone());
    }
    provider.decision_model_wires = if next.is_empty() {
        None
    } else {
        Some(Value::Object(next))
    };
}

fn normalize_endpoint_entry(wire: Wire, object: &Map<String, Value>) -> Map<String, Value> {
    let mode = if provider_endpoint_descriptor(wire).supports_full_url
        && object.get("urlMode").and_then(Value::as_str) == Some("full")
    {
        ProviderUrlMode::Full
    } else {
        ProviderUrlMode::Base
    };
    let mut next = object.clone();
    let url = normalize_provider_endpoint_base_url(
        object
            .get("api_base_url")
            .and_then(Value::as_str)
            .unwrap_or(""),
        wire,
        mode,
    );
    next.insert("api_base_url".to_owned(), Value::String(url));
    next.insert(
        "urlMode".to_owned(),
        Value::String(mode.as_str().to_owned()),
    );
    next
}

/// 校验端点映射里的 URL（Gemini Interactions Full URL 规则等）。
pub fn validate_endpoints(endpoints: &Map<String, Value>) -> Result<(), TextKey> {
    for (raw_wire, endpoint) in endpoints {
        let Some(wire) = Wire::parse(raw_wire) else {
            continue;
        };
        let Some(object) = endpoint.as_object() else {
            continue;
        };
        let mode = endpoint_mode_of(endpoint, wire);
        if let Some(error) =
            provider_endpoint_url_error(endpoint_url_of(&Value::Object(object.clone())), wire, mode)
        {
            return Err(url_error_key(&error));
        }
    }
    Ok(())
}

fn apply_endpoints(provider: &mut GatewayProviderConfig, endpoints: &Map<String, Value>) {
    let mut configured = Map::new();
    for (raw_wire, endpoint) in endpoints {
        if !endpoint_is_object(endpoint)
            || !wr_viewmodel::provider_endpoints::is_configured_provider_endpoint(Some(endpoint))
        {
            continue;
        }
        let Some(wire) = Wire::parse(raw_wire) else {
            continue;
        };
        if let Some(object) = endpoint.as_object() {
            configured.insert(
                wire.as_str().to_owned(),
                Value::Object(normalize_endpoint_entry(wire, object)),
            );
        }
    }
    provider.endpoints = if configured.is_empty() {
        None
    } else {
        Some(Value::Object(configured))
    };
    prune_invalid_model_wires(provider);
    prune_invalid_decision_model_wires(provider);
}

pub fn set_provider_endpoints(
    config: &mut AppConfig,
    key: &str,
    endpoints: &Map<String, Value>,
) -> Result<bool, TextKey> {
    validate_endpoints(endpoints)?;
    let Some(provider) = find_provider_mut(config, key) else {
        return Ok(false);
    };
    apply_endpoints(provider, endpoints);
    Ok(true)
}

// ---------------------------------------------------------------------------
// 端点：主端点地址与 URL 模式
// ---------------------------------------------------------------------------

pub fn set_provider_base_url(
    config: &mut AppConfig,
    key: &str,
    base_url: &str,
) -> Result<bool, TextKey> {
    let Some(provider) = find_provider(config, key) else {
        return Ok(false);
    };
    let Some(protocol) = to_provider_protocol(provider.type_str()) else {
        return Ok(false);
    };
    let supports_full = provider_endpoint_descriptor(protocol).supports_full_url;
    let mode = if supports_full && provider.url_mode.as_deref() == Some("full") {
        ProviderUrlMode::Full
    } else {
        ProviderUrlMode::Base
    };
    if let Some(error) = provider_endpoint_url_error(base_url, protocol, mode) {
        return Err(url_error_key(&error));
    }
    let normalized = normalize_provider_endpoint_base_url(base_url, protocol, mode);
    let Some(provider) = find_provider_mut(config, key) else {
        return Ok(false);
    };
    provider.api_base_url = Some(normalized);
    if !supports_full {
        provider.url_mode = None;
    }
    Ok(true)
}

pub fn set_provider_url_mode(
    config: &mut AppConfig,
    key: &str,
    mode: ProviderUrlMode,
) -> Result<bool, TextKey> {
    let Some(provider) = find_provider(config, key) else {
        return Ok(false);
    };
    let Some(protocol) = to_provider_protocol(provider.type_str()) else {
        return Ok(false);
    };
    if !provider_endpoint_descriptor(protocol).supports_full_url && mode == ProviderUrlMode::Full {
        return Err(TextKey::GeminiGenerateContentEndpointsOnlySupportBaseURLMode);
    }
    let current = provider.api_base_url.clone().unwrap_or_default();
    let next_url = provider_endpoint_url_for_mode(&current, protocol, mode);
    if let Some(error) = provider_endpoint_url_error(&next_url, protocol, mode) {
        return Err(url_error_key(&error));
    }
    let Some(provider) = find_provider_mut(config, key) else {
        return Ok(false);
    };
    provider.api_base_url = Some(next_url);
    provider.url_mode = if mode == ProviderUrlMode::Full {
        Some("full".to_owned())
    } else {
        None
    };
    Ok(true)
}

// ---------------------------------------------------------------------------
// 端点：附加端点更新 / 删除 / 设为默认 / 模型范围
// ---------------------------------------------------------------------------

fn update_endpoint(
    config: &mut AppConfig,
    key: &str,
    wire: Wire,
    mode_patch: Option<ProviderUrlMode>,
    url_patch: Option<&str>,
) -> Result<bool, TextKey> {
    let Some(provider) = find_provider(config, key) else {
        return Ok(false);
    };
    let Some(current) = provider
        .endpoints
        .as_ref()
        .and_then(|map| map.get(wire.as_str()))
        .and_then(Value::as_object)
        .cloned()
    else {
        return Ok(false);
    };
    let supports_full = provider_endpoint_descriptor(wire).supports_full_url;
    let current_mode = endpoint_mode_of(&Value::Object(current.clone()), wire);
    let mode = if supports_full {
        mode_patch.unwrap_or(current_mode)
    } else {
        ProviderUrlMode::Base
    };
    let current_url = current
        .get("api_base_url")
        .and_then(Value::as_str)
        .unwrap_or("");
    let next_url = match url_patch {
        Some(value) => normalize_provider_endpoint_base_url(value, wire, mode),
        None => provider_endpoint_url_for_mode(current_url, wire, mode),
    };
    if let Some(error) = provider_endpoint_url_error(&next_url, wire, mode) {
        return Err(url_error_key(&error));
    }
    let Some(provider) = find_provider_mut(config, key) else {
        return Ok(false);
    };
    let mut endpoints = endpoint_map(provider);
    let mut next = current;
    next.insert("api_base_url".to_owned(), Value::String(next_url));
    next.insert(
        "urlMode".to_owned(),
        Value::String(mode.as_str().to_owned()),
    );
    endpoints.insert(wire.as_str().to_owned(), Value::Object(next));
    apply_endpoints(provider, &endpoints);
    Ok(true)
}

pub fn set_endpoint_url_mode(
    config: &mut AppConfig,
    key: &str,
    wire: Wire,
    mode: ProviderUrlMode,
) -> Result<bool, TextKey> {
    update_endpoint(config, key, wire, Some(mode), None)
}

pub fn set_endpoint_api_base_url(
    config: &mut AppConfig,
    key: &str,
    wire: Wire,
    url: &str,
) -> Result<bool, TextKey> {
    update_endpoint(config, key, wire, None, Some(url))
}

pub fn remove_provider_endpoint(config: &mut AppConfig, key: &str, wire: Wire) -> bool {
    let Some(provider) = find_provider_mut(config, key) else {
        return false;
    };
    let mut endpoints = endpoint_map(provider);
    endpoints.remove(wire.as_str());
    apply_endpoints(provider, &endpoints);
    true
}

/// 设为默认（`setProviderDefaultEndpoint`）：只有已配置聊天 wire 可提升；
/// 旧主端点有地址则降级为附加端点并保留模式；随后清理失效聊天绑定。
pub fn set_provider_default_endpoint(
    config: &mut AppConfig,
    key: &str,
    wire: Wire,
) -> Result<bool, TextKey> {
    let Some(provider) = find_provider(config, key) else {
        return Ok(false);
    };
    let target = provider
        .endpoints
        .as_ref()
        .and_then(|map| map.get(wire.as_str()))
        .cloned();
    if !wr_viewmodel::provider_endpoints::is_configured_provider_endpoint(target.as_ref()) {
        return Ok(false);
    }
    let target_value = target.expect("configured endpoint checked above");
    let target_mode = endpoint_mode_of(&target_value, wire);
    if let Some(error) =
        provider_endpoint_url_error(endpoint_url_of(&target_value), wire, target_mode)
    {
        return Err(url_error_key(&error));
    }
    let current = to_provider_protocol(provider.type_str());
    if current.is_none() || current == Some(wire) || !wire.is_chat() {
        return Ok(false);
    }
    let Some(current) = current else {
        return Ok(false);
    };
    let old_mode = if provider_endpoint_descriptor(current).supports_full_url
        && provider.url_mode.as_deref() == Some("full")
    {
        ProviderUrlMode::Full
    } else {
        ProviderUrlMode::Base
    };
    let old_url = provider
        .api_base_url
        .as_deref()
        .filter(|url| !url.trim().is_empty())
        .map(|url| normalize_provider_endpoint_base_url(url, current, old_mode));
    let target_url =
        normalize_provider_endpoint_base_url(endpoint_url_of(&target_value), wire, target_mode);
    let Some(provider) = find_provider_mut(config, key) else {
        return Ok(false);
    };
    let mut endpoints = endpoint_map(provider);
    endpoints.remove(wire.as_str());
    if let Some(old_url) = old_url {
        let mut old = Map::new();
        old.insert("api_base_url".to_owned(), Value::String(old_url));
        old.insert(
            "urlMode".to_owned(),
            Value::String(old_mode.as_str().to_owned()),
        );
        endpoints.insert(current.as_str().to_owned(), Value::Object(old));
    }
    provider.endpoints = if endpoints.is_empty() {
        None
    } else {
        Some(Value::Object(endpoints))
    };
    provider.provider_type = Some(wire.as_str().to_owned());
    provider.protocol = Some(protocol_family(wire).to_owned());
    provider.api_base_url = Some(target_url);
    provider.url_mode = if target_mode == ProviderUrlMode::Full {
        Some("full".to_owned())
    } else {
        None
    };
    prune_invalid_model_wires(provider);
    Ok(true)
}

/// 原子更新端点模型范围并解除被排除的模型绑定。`None` = 全部模型（摘键）。
pub fn set_provider_endpoint_models(
    config: &mut AppConfig,
    key: &str,
    wire: Wire,
    models: Option<Vec<String>>,
) -> Result<bool, TextKey> {
    let Some(provider) = find_provider(config, key) else {
        return Ok(false);
    };
    let endpoint = provider
        .endpoints
        .as_ref()
        .and_then(|map| map.get(wire.as_str()))
        .filter(|endpoint| {
            wr_viewmodel::provider_endpoints::is_configured_provider_endpoint(Some(*endpoint))
        });
    if endpoint.is_none() {
        return Ok(false);
    }
    let selected: Option<Vec<String>> = models.map(|values| {
        let mut unique: Vec<String> = Vec::new();
        for value in values {
            let trimmed = value.trim();
            if !trimmed.is_empty() && !unique.iter().any(|item| item == trimmed) {
                unique.push(trimmed.to_owned());
            }
        }
        unique
    });
    let descriptor = provider_endpoint_descriptor(wire);
    if descriptor.kind == wr_viewmodel::provider_endpoints::EndpointKind::Decision
        && selected.as_ref().is_some_and(Vec::is_empty)
    {
        return Err(TextKey::SelectAtLeastOneModelForADecisionEndpoint);
    }
    let provider_models = provider.models_slice();
    if let Some(selected) = &selected
        && selected
            .iter()
            .any(|model| !provider_models.iter().any(|item| item == model))
    {
        return Err(TextKey::EndpointModelsMustBeASubsetOfProviderModels);
    }
    let has_selection = selected.as_ref().is_some_and(|items| !items.is_empty());
    let Some(provider) = find_provider_mut(config, key) else {
        return Ok(false);
    };
    let mut endpoints = endpoint_map(provider);
    let mut next = endpoints
        .get(wire.as_str())
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if has_selection {
        if let Some(selected) = &selected {
            next.insert(
                "models".to_owned(),
                Value::Array(
                    selected
                        .iter()
                        .map(|model| Value::String(model.clone()))
                        .collect(),
                ),
            );
        }
    } else {
        next.remove("models");
    }
    endpoints.insert(wire.as_str().to_owned(), Value::Object(next));
    apply_endpoints(provider, &endpoints);
    Ok(true)
}

// ---------------------------------------------------------------------------
// 常用展示辅助
// ---------------------------------------------------------------------------

/// 供应商行在列表里的展示快照（状态变化时计算并缓存）。
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderListEntry {
    pub key: String,
    pub name: String,
    pub icon: String,
    pub enabled: bool,
    pub model_count: usize,
    pub base_url: String,
    pub proxy_label: String,
    pub proxy_icon: &'static str,
}

pub fn provider_list_entry(
    provider: &GatewayProviderConfig,
    index: usize,
    config: &AppConfig,
    translate: &dyn Fn(&str) -> String,
) -> ProviderListEntry {
    use wr_viewmodel::proxy_presets::{
        global_proxy_summary, provider_proxy_override, provider_proxy_summary,
        resolved_proxy_icon_mode,
    };
    let presets = config.proxy.presets.as_deref().unwrap_or(&[]);
    let upstream = config.proxy.upstream.clone().unwrap_or_default();
    let override_ = provider_proxy_override(Some(provider), presets);
    let summary = provider_proxy_summary(override_.as_ref(), presets, translate);
    let proxy_label = match override_ {
        Some(_) => summary,
        None => format!(
            "{} · {}",
            summary,
            global_proxy_summary(&upstream, presets, translate)
        ),
    };
    let proxy_icon = resolved_proxy_icon_mode(override_.as_ref(), &upstream, presets);
    ProviderListEntry {
        key: provider_key(provider, index),
        name: provider.name.clone().unwrap_or_default(),
        icon: provider_display_icon(provider),
        enabled: provider_is_enabled(provider),
        model_count: provider.models_slice().len(),
        base_url: wr_viewmodel::providers::provider_base_url(provider),
        proxy_label,
        proxy_icon,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config_with(providers: Value) -> AppConfig {
        serde_json::from_value(json!({ "Providers": providers })).expect("测试配置可反序列化")
    }

    fn provider(config: &AppConfig, key: &str) -> GatewayProviderConfig {
        find_provider(config, key).cloned().expect("供应商存在")
    }

    #[test]
    fn add_provider_defaults_and_numbering() {
        let mut config = AppConfig::default();
        let first = add_provider(&mut config, "New provider");
        assert_eq!(first, "provider");
        let p = provider(&config, &first);
        assert_eq!(p.name.as_deref(), Some("New provider 1"));
        assert_eq!(p.provider_type.as_deref(), Some("openai_chat_completions"));
        assert_eq!(p.protocol.as_deref(), Some("openai"));
        assert_eq!(p.enabled, Some(true));
        assert_eq!(p.models, Some(Vec::new()));
        assert_eq!(p.api_base_url, None);
        assert_eq!(config.preferred_provider, "New provider 1");

        // 连续添加编号递增、id 不重复；删除中间条目不回收空号。
        let second = add_provider(&mut config, "New provider");
        assert_eq!(second, "provider-2");
        let third = add_provider(&mut config, "New provider");
        assert_eq!(third, "provider-3");
        remove_provider(&mut config, &second);
        let fourth = add_provider(&mut config, "New provider");
        // 名称编号取现存最大 +1（不回收中间空号）；空出的 id 后缀可复用。
        assert_eq!(fourth, "provider-2");
        assert_eq!(
            provider(&config, &fourth).name.as_deref(),
            Some("New provider 4")
        );
        // 中文默认名直接拼编号。
        let zh = add_provider(&mut config, "新增供应商");
        assert_eq!(provider(&config, &zh).name.as_deref(), Some("新增供应商1"));
        // preferredProvider 已有值时不覆盖。
        assert_eq!(config.preferred_provider, "New provider 1");
    }

    #[test]
    fn reorder_and_enable_follow_identity() {
        let mut config = config_with(json!([
            {"id": "p1", "name": "A"},
            {"id": "p2", "name": "B"},
            {"id": "p3", "name": "C"}
        ]));
        let order = vec!["p3".to_owned(), "p1".to_owned(), "p2".to_owned()];
        assert!(reorder_providers(&mut config, &order));
        assert_eq!(provider_keys(&config), order);
        assert!(!reorder_providers(&mut config, &order));
        assert!(set_provider_enabled(&mut config, "p2", false));
        assert_eq!(provider(&config, "p2").enabled, Some(false));
        assert!(!set_provider_enabled(&mut config, "missing", false));
    }

    #[test]
    fn name_validation_rejects_empty_duplicate_and_reserved() {
        let config = config_with(json!([
            {"id": "p1", "name": "Alpha"},
            {"id": "p2", "name": "Beta"}
        ]));
        assert_eq!(
            validate_provider_name(&config.providers, "p1", "  "),
            Err(TextKey::EnterAName)
        );
        assert_eq!(
            validate_provider_name(&config.providers, "p1", " beta "),
            Err(TextKey::ProviderNameAlreadyExists)
        );
        assert_eq!(
            validate_provider_name(&config.providers, "p1", "Alpha"),
            Ok("Alpha".to_owned())
        );
        assert_eq!(
            validate_provider_name(&config.providers, "p1", "WRouter"),
            Err(TextKey::ThisProviderNameIsReserved)
        );
    }

    #[test]
    fn base_url_full_mode_and_normalization() {
        let mut config = config_with(json!([
            {"id": "p1", "name": "A", "type": "openai_chat_completions", "api_base_url": "https://host/v1/chat/completions", "urlMode": "full"},
            {"id": "p2", "name": "B", "type": "openai_chat_completions", "api_base_url": "https://api.test/v1"}
        ]));
        // full 模式原样保留
        assert_eq!(
            set_provider_base_url(&mut config, "p1", " https://host/v1/chat/completions?x=1 "),
            Ok(true)
        );
        let p1 = provider(&config, "p1");
        assert_eq!(
            p1.api_base_url.as_deref(),
            Some("https://host/v1/chat/completions?x=1")
        );
        assert_eq!(p1.url_mode.as_deref(), Some("full"));
        // base 模式：不带匹配端点路径时归一化为根地址；已带匹配端点路径则原样保留
        assert_eq!(
            set_provider_base_url(&mut config, "p2", "https://api.test/v1/responses"),
            Ok(true)
        );
        assert_eq!(
            provider(&config, "p2").api_base_url.as_deref(),
            Some("https://api.test/v1")
        );
        assert_eq!(
            set_provider_base_url(&mut config, "p2", "https://api.test/v1/chat/completions"),
            Ok(true)
        );
        assert_eq!(
            provider(&config, "p2").api_base_url.as_deref(),
            Some("https://api.test/v1/chat/completions")
        );
        // 切换 Full
        assert_eq!(
            set_provider_url_mode(&mut config, "p2", ProviderUrlMode::Full),
            Ok(true)
        );
        assert_eq!(provider(&config, "p2").url_mode.as_deref(), Some("full"));
        assert_eq!(
            set_provider_url_mode(&mut config, "p2", ProviderUrlMode::Base),
            Ok(true)
        );
        assert_eq!(provider(&config, "p2").url_mode, None);
    }

    #[test]
    fn interactions_mode_switch_and_errors() {
        let mut config = config_with(json!([
            {"id": "p1", "name": "G", "type": "gemini_interactions", "api_base_url": "https://host/v1beta"},
            {"id": "p2", "name": "Legacy", "type": "gemini", "api_base_url": "https://host"},
            {"id": "p3", "name": "Interactions", "type": "gemini_interactions", "api_base_url": "https://host/v1/interactions?x=1", "urlMode": "full"}
        ]));
        assert_eq!(
            set_provider_url_mode(&mut config, "p1", ProviderUrlMode::Full),
            Ok(true)
        );
        assert_eq!(
            provider(&config, "p1").api_base_url.as_deref(),
            Some("https://host/v1beta/interactions")
        );
        // legacy 类型只读，不写入
        assert_eq!(
            set_provider_base_url(&mut config, "p2", "https://other"),
            Ok(false)
        );
        assert_eq!(
            provider(&config, "p2").api_base_url.as_deref(),
            Some("https://host")
        );
        // Full 非法路径被拒且不写入
        assert_eq!(
            set_provider_base_url(&mut config, "p3", "https://host/v1/other?x=1"),
            Err(TextKey::GeminiInteractionsFullURLMustEndWithInteractions)
        );
        assert_eq!(
            set_provider_base_url(&mut config, "p3", "https://host/v1/interactions#frag"),
            Err(TextKey::GeminiInteractionsFullURLCannotIncludeAFragment)
        );
        assert_eq!(
            provider(&config, "p3").api_base_url.as_deref(),
            Some("https://host/v1/interactions?x=1")
        );
    }

    #[test]
    fn gemini_generate_content_rejects_full_mode() {
        let mut config = config_with(json!([
            {"id": "p1", "name": "G", "type": "gemini_generate_content", "api_base_url": "https://host/v1beta", "urlMode": "full"}
        ]));
        assert_eq!(
            set_provider_url_mode(&mut config, "p1", ProviderUrlMode::Full),
            Err(TextKey::GeminiGenerateContentEndpointsOnlySupportBaseURLMode)
        );
        assert_eq!(
            effective_url_mode(&provider(&config, "p1"), Wire::GeminiGenerateContent, true),
            ProviderUrlMode::Base
        );
    }

    #[test]
    fn attached_endpoints_drop_empty_slots_and_prune_bindings() {
        let mut config = config_with(json!([
            {
                "id": "p1",
                "name": "A",
                "type": "openai_chat_completions",
                "api_base_url": "https://host/v1",
                "models": ["m1", "m2"],
                "modelWires": {"m1": "gemini_generate_content", "m2": "openai_responses"}
            }
        ]));
        let mut endpoints = Map::new();
        endpoints.insert(
            "gemini_generate_content".to_owned(),
            json!({"api_base_url": "https://g.test/v1beta/models/x:generateContent", "urlMode": "full"}),
        );
        endpoints.insert(
            "openai_responses".to_owned(),
            json!({"api_base_url": "", "urlMode": "base"}),
        );
        assert_eq!(
            set_provider_endpoints(&mut config, "p1", &endpoints),
            Ok(true)
        );
        let p = provider(&config, "p1");
        let map = endpoint_map(&p);
        assert_eq!(map.len(), 1);
        let gemini = map.get("gemini_generate_content").unwrap();
        assert_eq!(gemini["api_base_url"], json!("https://g.test/v1beta"));
        assert_eq!(gemini["urlMode"], json!("base"));
        // 空槽位被清理，指向它的绑定同步移除；合法绑定保留
        assert_eq!(
            p.model_wires,
            Some(json!({"m1": "gemini_generate_content"}))
        );
        // 空映射摘键
        let empty = Map::new();
        assert_eq!(set_provider_endpoints(&mut config, "p1", &empty), Ok(true));
        let p = provider(&config, "p1");
        assert_eq!(p.endpoints, None);
        assert_eq!(p.model_wires, None);
    }

    #[test]
    fn default_endpoint_promotion_downgrades_old_main() {
        let mut config = config_with(json!([
            {
                "id": "p1",
                "name": "A",
                "type": "openai_chat_completions",
                "api_base_url": "https://old.test/v1/chat/completions",
                "urlMode": "full",
                "models": ["m1"],
                "modelWires": {"m1": "gemini_generate_content"},
                "endpoints": {
                    "gemini_generate_content": {"api_base_url": "https://g.test/v1beta", "urlMode": "base"}
                }
            },
            {"id": "p2", "name": "Legacy", "type": "gemini", "api_base_url": "https://legacy"},
            {"id": "p3", "name": "Blank", "type": "openai_chat_completions", "api_base_url": "", "endpoints": {"openai_responses": {"api_base_url": "https://r.test/v1", "urlMode": "base"}}}
        ]));
        assert_eq!(
            set_provider_default_endpoint(&mut config, "p1", Wire::GeminiGenerateContent),
            Ok(true)
        );
        let p = provider(&config, "p1");
        assert_eq!(p.provider_type.as_deref(), Some("gemini_generate_content"));
        assert_eq!(p.protocol.as_deref(), Some("gemini"));
        assert_eq!(p.api_base_url.as_deref(), Some("https://g.test/v1beta"));
        assert_eq!(p.url_mode, None);
        let map = endpoint_map(&p);
        assert_eq!(
            map.get("openai_chat_completions"),
            Some(
                &json!({"api_base_url": "https://old.test/v1/chat/completions", "urlMode": "full"})
            )
        );
        assert!(!map.contains_key("gemini_generate_content"));
        // 新默认端点与降级的旧主端点都仍是已配置聊天端点：绑定合法，保留
        assert_eq!(
            p.model_wires,
            Some(json!({"m1": "gemini_generate_content"}))
        );
        // 未配置端点 / legacy 类型 / 同 wire 不生效
        assert_eq!(
            set_provider_default_endpoint(&mut config, "p2", Wire::OpenAiResponses),
            Ok(false)
        );
        assert_eq!(
            set_provider_default_endpoint(&mut config, "p3", Wire::AnthropicMessages),
            Ok(false)
        );
        // 旧主空白时提升不生成空旧主端点
        assert_eq!(
            set_provider_default_endpoint(&mut config, "p3", Wire::OpenAiResponses),
            Ok(true)
        );
        let p3 = provider(&config, "p3");
        assert_eq!(p3.provider_type.as_deref(), Some("openai_responses"));
        assert_eq!(endpoint_map(&p3).len(), 0);
        assert_eq!(p3.endpoints, None);
    }

    #[test]
    fn interactions_promotion_keeps_full_query_and_gemini_family() {
        let mut config = config_with(json!([
            {
                "id": "p1",
                "name": "A",
                "type": "openai_chat_completions",
                "api_base_url": "https://old.test/v1",
                "endpoints": {
                    "gemini_interactions": {"api_base_url": "https://host/v1/interactions?alt=sse", "urlMode": "full"}
                }
            }
        ]));
        assert_eq!(
            set_provider_default_endpoint(&mut config, "p1", Wire::GeminiInteractions),
            Ok(true)
        );
        let p = provider(&config, "p1");
        assert_eq!(p.provider_type.as_deref(), Some("gemini_interactions"));
        assert_eq!(p.protocol.as_deref(), Some("gemini"));
        assert_eq!(
            p.api_base_url.as_deref(),
            Some("https://host/v1/interactions?alt=sse")
        );
        assert_eq!(p.url_mode.as_deref(), Some("full"));
    }

    #[test]
    fn endpoint_model_scope_validates_and_prunes_atomically() {
        let mut config = config_with(json!([
            {
                "id": "p1",
                "name": "A",
                "type": "openai_chat_completions",
                "api_base_url": "https://host/v1",
                "models": ["m1", "m2"],
                "modelWires": {"m1": "gemini_generate_content", "m2": "gemini_generate_content"},
                "decisionModelWires": {"m1": "openai_decisions"},
                "endpoints": {
                    "gemini_generate_content": {"api_base_url": "https://g.test/v1beta", "models": ["m1", "m2"], "urlMode": "base"},
                    "openai_decisions": {"api_base_url": "https://d.test/decisions", "models": ["m1"], "urlMode": "base"}
                }
            }
        ]));
        // 决策端点拒绝空数组与非子集
        assert_eq!(
            set_provider_endpoint_models(
                &mut config,
                "p1",
                Wire::OpenAiDecisions,
                Some(Vec::new())
            ),
            Err(TextKey::SelectAtLeastOneModelForADecisionEndpoint)
        );
        assert_eq!(
            set_provider_endpoint_models(
                &mut config,
                "p1",
                Wire::OpenAiDecisions,
                Some(vec!["zzz".to_owned()])
            ),
            Err(TextKey::EndpointModelsMustBeASubsetOfProviderModels)
        );
        // 聊天端点收窄白名单并原子清理冲突绑定
        assert_eq!(
            set_provider_endpoint_models(
                &mut config,
                "p1",
                Wire::GeminiGenerateContent,
                Some(vec!["m2".to_owned()])
            ),
            Ok(true)
        );
        let p = provider(&config, "p1");
        assert_eq!(
            endpoint_models(&p, Wire::GeminiGenerateContent),
            Some(vec!["m2".to_owned()])
        );
        assert_eq!(
            p.model_wires,
            Some(json!({"m2": "gemini_generate_content"}))
        );
        // 聊天端点清空范围 → 删除 models 键，合法绑定保留
        assert_eq!(
            set_provider_endpoint_models(&mut config, "p1", Wire::GeminiGenerateContent, None),
            Ok(true)
        );
        let p = provider(&config, "p1");
        assert_eq!(endpoint_models(&p, Wire::GeminiGenerateContent), None);
        assert_eq!(
            p.model_wires,
            Some(json!({"m2": "gemini_generate_content"}))
        );
    }

    #[test]
    fn endpoint_update_and_remove_clean_bindings() {
        let mut config = config_with(json!([
            {
                "id": "p1",
                "name": "A",
                "type": "openai_chat_completions",
                "api_base_url": "https://host/v1",
                "models": ["m1"],
                "decisionModelWires": {"m1": "openai_decisions"},
                "modelWires": {"m1": "openai_responses"},
                "endpoints": {
                    "openai_responses": {"api_base_url": "https://r.test/v1", "urlMode": "base"},
                    "gemini_interactions": {"api_base_url": "https://host/v1beta", "urlMode": "base"},
                    "openai_decisions": {"api_base_url": "https://d.test/decisions", "models": ["m1"], "urlMode": "base"}
                }
            }
        ]));
        // Interactions Base 切 Full 自动补 /interactions
        assert_eq!(
            set_endpoint_url_mode(
                &mut config,
                "p1",
                Wire::GeminiInteractions,
                ProviderUrlMode::Full
            ),
            Ok(true)
        );
        let map = endpoint_map(&provider(&config, "p1"));
        assert_eq!(
            map.get("gemini_interactions"),
            Some(&json!({"api_base_url": "https://host/v1beta/interactions", "urlMode": "full"}))
        );
        // Full 路径非法时拒绝且不改配置
        assert_eq!(
            set_endpoint_api_base_url(
                &mut config,
                "p1",
                Wire::GeminiInteractions,
                "https://host/v1/other"
            ),
            Err(TextKey::GeminiInteractionsFullURLMustEndWithInteractions)
        );
        // 删除聊天端点只清理对应聊天绑定
        assert!(remove_provider_endpoint(
            &mut config,
            "p1",
            Wire::OpenAiResponses
        ));
        let p = provider(&config, "p1");
        assert_eq!(p.model_wires, None);
        assert_eq!(
            p.decision_model_wires,
            Some(json!({"m1": "openai_decisions"}))
        );
        // 删除决策端点清理决策绑定
        assert!(remove_provider_endpoint(
            &mut config,
            "p1",
            Wire::OpenAiDecisions
        ));
        let p = provider(&config, "p1");
        assert_eq!(p.decision_model_wires, None);
    }
}
