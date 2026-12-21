use super::provider::{find_provider_mut, url_error_key};
use super::*;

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
