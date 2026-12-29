use super::*;

/// 模型表单提交的字段集合（`ModelFormFields`）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelFields {
    pub name: String,
    pub context_window: Option<f64>,
    pub max_output_tokens: Option<f64>,
    pub input_types: Vec<String>,
    pub output_types: Vec<String>,
    pub capabilities: Vec<String>,
    pub api_format: Option<Wire>,
    pub decision_api_format: Option<Wire>,
    /// 是否按「协议绑定」字段的存在条件处理聊天 / 决策绑定（清除 Auto）。
    pub touch_chat_binding: bool,
    pub touch_decision_binding: bool,
    /// `Some` = 写入该价格；`None` = 不写（新增）或清除（编辑）。
    pub price: Option<Value>,
}

/// 同供应商内模型名是否重复（`ignore` 为编辑中的模型自身旧名）。
pub fn model_name_taken(models: &[String], name: &str, ignore: Option<&str>) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return false;
    }
    models
        .iter()
        .any(|model| model == trimmed && Some(model.as_str()) != ignore)
}

/// 模型表单的协议绑定可选列表：已配置的聊天 wire 与已配置的决策 wire。
pub fn binding_wire_options(provider: &GatewayProviderConfig) -> (Vec<Wire>, Vec<Wire>) {
    let chat = configured_provider_chat_wires(provider);
    let decision = decision_wire_order()
        .into_iter()
        .filter(|wire| {
            is_configured_provider_endpoint(
                provider
                    .endpoints
                    .as_ref()
                    .and_then(|map| map.get(wire.as_str())),
            )
        })
        .collect();
    (chat, decision)
}

/// 把 `key` 补入指定聊天端点（wire）的模型白名单（仅当白名单已存在）。
pub(super) fn ensure_chat_wire_whitelist(
    provider: &mut GatewayProviderConfig,
    wire: Wire,
    key: &str,
) {
    let Some(endpoint) = provider
        .endpoints
        .as_ref()
        .and_then(Value::as_object)
        .and_then(|map| map.get(wire.as_str()))
        .cloned()
    else {
        return;
    };
    let Some(endpoint_map) = endpoint.as_object() else {
        return;
    };
    let Some(models) = endpoint_map.get("models").and_then(Value::as_array) else {
        return;
    };
    if models.iter().any(|item| item.as_str() == Some(key)) {
        return;
    }
    let mut next_endpoint = endpoint_map.clone();
    let mut next_models = models.clone();
    next_models.push(Value::String(key.to_owned()));
    next_endpoint.insert("models".to_owned(), Value::Array(next_models));
    if let Some(endpoints) = provider.endpoints.as_mut().and_then(Value::as_object_mut) {
        endpoints.insert(wire.as_str().to_owned(), Value::Object(next_endpoint));
    }
}

pub(super) fn ensure_decision_wire_whitelist(
    provider: &mut GatewayProviderConfig,
    wire: Wire,
    key: &str,
) {
    ensure_chat_wire_whitelist(provider, wire, key);
}

pub(super) fn apply_chat_binding(
    provider: &mut GatewayProviderConfig,
    key: &str,
    api_format: Option<Wire>,
) {
    let allowed = configured_provider_chat_wires(provider);
    let mut wires = provider
        .model_wires
        .as_ref()
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    match api_format {
        Some(wire) if allowed.contains(&wire) => {
            wires.insert(key.to_owned(), Value::String(wire.as_str().to_owned()));
            ensure_chat_wire_whitelist(provider, wire, key);
        }
        _ => {
            wires.remove(key);
        }
    }
    provider.model_wires = (!wires.is_empty()).then_some(Value::Object(wires));
}

pub(super) fn apply_decision_binding(
    provider: &mut GatewayProviderConfig,
    key: &str,
    decision_api_format: Option<Wire>,
) {
    let mut wires = provider
        .decision_model_wires
        .as_ref()
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let configured = decision_api_format.is_some_and(|wire| {
        is_configured_provider_endpoint(
            provider
                .endpoints
                .as_ref()
                .and_then(Value::as_object)
                .and_then(|map| map.get(wire.as_str())),
        )
    });
    match decision_api_format {
        Some(wire) if configured => {
            wires.insert(key.to_owned(), Value::String(wire.as_str().to_owned()));
            ensure_decision_wire_whitelist(provider, wire, key);
        }
        _ => {
            wires.remove(key);
        }
    }
    provider.decision_model_wires = (!wires.is_empty()).then_some(Value::Object(wires));
}

pub(super) fn apply_context_window(
    provider: &mut GatewayProviderConfig,
    key: &str,
    context_window: Option<f64>,
) {
    let Some(window) = context_window else {
        return;
    };
    let mut windows = provider
        .model_context_window
        .as_ref()
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if window.is_finite() && window > 0.0 {
        windows.insert(key.to_owned(), json_number(window));
    } else {
        windows.remove(key);
    }
    let models = provider.models_slice().to_vec();
    let value = Value::Object(windows);
    provider.model_context_window = model_context_window_for_models(Some(&value), &models);
}

pub(super) fn apply_max_output_tokens(
    provider: &mut GatewayProviderConfig,
    key: &str,
    max_output_tokens: Option<f64>,
) {
    let Some(limit) = max_output_tokens else {
        return;
    };
    let mut limits = provider
        .model_max_output_tokens
        .as_ref()
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if limit.is_finite() && limit > 0.0 {
        limits.insert(key.to_owned(), json_number(limit));
    } else {
        limits.remove(key);
    }
    let models = provider.models_slice().to_vec();
    let value = Value::Object(limits);
    provider.model_max_output_tokens = model_max_output_tokens_for_models(Some(&value), &models);
}

pub(super) fn apply_price(provider: &mut GatewayProviderConfig, key: &str, price: Option<&Value>) {
    let mut prices = provider
        .model_prices
        .as_ref()
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    match price {
        Some(value) => {
            prices.insert(key.to_owned(), value.clone());
        }
        None => {
            prices.remove(key);
        }
    }
    let models = provider.models_slice().to_vec();
    let value = Value::Object(prices);
    provider.model_prices = model_prices_for_models(Some(&value), &models);
}

pub(super) fn apply_input_types(
    provider: &mut GatewayProviderConfig,
    key: &str,
    input_types: &[String],
) {
    let mut map = provider
        .model_input_types
        .as_ref()
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let normalized = normalize_model_input_types(Some(&json!(input_types)));
    match normalized {
        Some(types) => {
            map.insert(key.to_owned(), json!(types));
        }
        None => {
            map.remove(key);
        }
    }
    let models = provider.models_slice().to_vec();
    let value = Value::Object(map);
    provider.model_input_types = model_input_types_for_models(Some(&value), &models);
}

pub(super) fn apply_metadata(
    provider: &mut GatewayProviderConfig,
    key: &str,
    fields: &ModelFields,
) {
    apply_output_types_and_capabilities(provider, key, &fields.output_types, &fields.capabilities);
}

pub(super) fn apply_output_types_and_capabilities(
    provider: &mut GatewayProviderConfig,
    key: &str,
    output_types: &[String],
    capabilities: &[String],
) {
    let mut metadata = provider
        .model_metadata
        .as_ref()
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let patch = json!({
        "outputTypes": output_types,
        "capabilities": capabilities,
    });
    let next = apply_provider_model_metadata_patch(metadata.get(key), &patch);
    match next {
        Some(value) => {
            metadata.insert(key.to_owned(), value);
        }
        None => {
            metadata.remove(key);
        }
    }
    let models = provider.models_slice().to_vec();
    let value = Value::Object(metadata);
    provider.model_metadata = model_metadata_for_models(Some(&value), &models);
}

/// 把内置模型目录条目的五组事实写入指定模型（全部走现有归一函数，保持稀疏落键）。
pub(super) fn apply_catalog_model(
    provider: &mut GatewayProviderConfig,
    key: &str,
    entry: &model_catalog::CatalogModel,
) {
    apply_context_window(provider, key, Some(entry.context_window as f64));
    apply_max_output_tokens(provider, key, Some(entry.max_output_tokens as f64));
    apply_input_types(provider, key, &entry.input_types);
    apply_output_types_and_capabilities(provider, key, &entry.output_types, &entry.capabilities);
}

/// 读模型的协议/决策绑定（模型表单回填用）。
pub fn model_initial_price(provider: &GatewayProviderConfig, model: &str) -> Option<Value> {
    wr_viewmodel::providers::provider_model_price(provider, model).cloned()
}

pub fn model_initial_input_types(provider: &GatewayProviderConfig, model: &str) -> Vec<String> {
    wr_viewmodel::providers::provider_model_input_types(provider, model)
}

pub fn model_initial_output_types(provider: &GatewayProviderConfig, model: &str) -> Vec<String> {
    let metadata = provider
        .model_metadata
        .as_ref()
        .and_then(|value| value.get(model));
    normalize_model_output_types(metadata.and_then(|value| value.get("outputTypes")))
        .unwrap_or_else(|| vec!["text".to_owned()])
}

pub fn model_initial_capabilities(provider: &GatewayProviderConfig, model: &str) -> Vec<String> {
    let metadata = provider
        .model_metadata
        .as_ref()
        .and_then(|value| value.get(model));
    normalize_model_capabilities(metadata.and_then(|value| value.get("capabilities")))
        .unwrap_or_default()
}

pub fn model_initial_bindings(
    provider: &GatewayProviderConfig,
    model: &str,
) -> (Option<Wire>, Option<Wire>) {
    let chat = provider
        .model_wires
        .as_ref()
        .and_then(|value| value.get(model))
        .and_then(Value::as_str)
        .and_then(Wire::parse);
    let decision = provider
        .decision_model_wires
        .as_ref()
        .and_then(|value| value.get(model))
        .and_then(Value::as_str)
        .and_then(Wire::parse);
    (chat, decision)
}

/// 读 provider 的决策端点是否对所有模型生效（`providerDecisionScope(provider, "").all`）。
pub fn decision_serves_all_models(provider: &GatewayProviderConfig) -> bool {
    wr_viewmodel::provider_endpoints::provider_decision_scope(provider, "").all
}

/// 模型行的输入 / 输出类型（输入恒含 text，输出缺省 text）。
pub fn model_modalities(
    provider: &GatewayProviderConfig,
    model: &str,
) -> (Vec<String>, Vec<String>) {
    let input = wr_viewmodel::providers::provider_model_input_types(provider, model);
    let metadata = provider
        .model_metadata
        .as_ref()
        .and_then(|value| value.get(model));
    let output = wr_viewmodel::providers::provider_model_output_types(metadata);
    (input, output)
}

/// 模型行是否带决策端点范围 / 绑定（返回 (绑定 wire, 是否在决策范围))。
pub fn model_decision_flags(provider: &GatewayProviderConfig, model: &str) -> (Option<Wire>, bool) {
    wr_viewmodel::providers::provider_model_decision_flags(provider, model)
}

/// 模型行的聊天协议绑定（`modelWires[model]`）。
pub fn model_chat_wire(provider: &GatewayProviderConfig, model: &str) -> Option<Wire> {
    wr_viewmodel::providers::provider_model_chat_wire(provider, model)
}

/// 模型名去 `Value` 帮助（测试与视图共用）。
pub fn json_string(value: &Value) -> String {
    value.as_str().unwrap_or("").to_owned()
}

/// 把 `models` 记录里已删除模型对应的键过滤掉（供上层状态在移除端点后的清理）。
pub fn provider_by_key<'a>(config: &'a AppConfig, key: &str) -> Option<&'a GatewayProviderConfig> {
    find_provider(config, key)
}
