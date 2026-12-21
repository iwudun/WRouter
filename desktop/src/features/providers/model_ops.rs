//! 模型编辑与模型列表的纯配置逻辑（P7，方案 §11）。
//!
//! 移植 `useProvidersState.ts` 的 `addModel` / `addModels` / `updateModel` /
//! `removeModel` 与 `provider-connectivity.ts` 的 `modelCheckRecordsFromReport`，
//! 并按 P7 语义修正：
//! - 「获取模型」批量入库不写任何元数据（L8：上下文 / 输出上限 / 能力保持未知）；
//! - 价格输入即时校验但以后端为最终权威（L9）；
//! - 连通性检测载荷显式携带代理覆盖与客户端指纹（跟随全局 / 关闭时不带字段）。

use serde_json::{Map, Value, json};
use wr_viewmodel::dto::config::AppConfig;
use wr_viewmodel::dto::providers::{
    GatewayProviderConfig, GatewayProviderConnectivityCheckReport, ProviderEndpointProtocol as Wire,
};
use wr_viewmodel::provider_endpoints::{
    EndpointKind, configured_provider_chat_wires, decision_wire_order,
    is_configured_provider_endpoint, provider_endpoint_descriptor,
};
use wr_viewmodel::providers::{
    apply_provider_model_metadata_patch, client_fingerprint_override_from_selection,
    create_provider_draft_from_provider, is_provider_probe_candidate_ready,
    model_context_window_for_models, model_input_types_for_models,
    model_max_output_tokens_for_models, model_metadata_for_models, model_prices_for_models,
    normalize_model_capabilities, normalize_model_input_types, normalize_model_output_types,
    provider_probe_api_key, provider_probe_candidates,
};
use wr_viewmodel::proxy_presets::{probe_proxy_payload, proxy_override_from_selection};

use crate::features::providers::model::{find_provider, provider_key};

/// 数值转 JSON number：整数写成整数（与旧前端 JS 序列化口径一致）。
pub fn json_number(value: f64) -> Value {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 9_007_199_254_740_992.0 {
        json!(value as i64)
    } else {
        json!(value)
    }
}

/// 模型价格字段解析结果（与后端保存期校验同规则的前端即时提示）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PriceField {
    Empty,
    Valid(f64),
    Invalid,
}

/// 单价上限（与后端 `wr-domain::pricing::validate_model_prices` 一致）。
pub const MAX_PRICE_PER_MILLION: f64 = 1_000_000.0;

pub fn parse_price_field(raw: &str) -> PriceField {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return PriceField::Empty;
    }
    match trimmed.parse::<f64>() {
        Ok(value) if value.is_finite() && (0.0..=MAX_PRICE_PER_MILLION).contains(&value) => {
            PriceField::Valid(value)
        }
        _ => PriceField::Invalid,
    }
}

/// 币种切换换算（CNY↔USD 按汇率换数值，保留 6 位小数去尾零；非法输入原样保留）。
pub fn convert_price_text(raw: &str, from: &str, to: &str, rate: f64) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || from == to {
        return raw.to_owned();
    }
    let Ok(value) = trimmed.parse::<f64>() else {
        return raw.to_owned();
    };
    if !value.is_finite() || value < 0.0 {
        return raw.to_owned();
    }
    let safe_rate = if rate.is_finite() && rate > 0.0 {
        rate
    } else {
        7.2
    };
    let converted = if from == "CNY" {
        value / safe_rate
    } else {
        value * safe_rate
    };
    let rounded = (converted * 1_000_000.0).round() / 1_000_000.0;
    let mut text = format!("{rounded:.6}");
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text == "-0" { "0".to_owned() } else { text }
}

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

fn provider_mut<'a>(config: &'a mut AppConfig, key: &str) -> Option<&'a mut GatewayProviderConfig> {
    config
        .providers
        .iter_mut()
        .enumerate()
        .find(|(index, provider)| provider_key(provider, *index) == key)
        .map(|(_, provider)| provider)
}

/// 重命名 per-model 记录里的键（旧键不存在时原样返回）。
fn rename_record_key(record: Option<&Value>, from: &str, to: &str) -> Option<Value> {
    let map = record?.as_object()?;
    if !map.contains_key(from) {
        return Some(Value::Object(map.clone()));
    }
    let mut next = Map::new();
    for (key, value) in map {
        if key == from {
            next.insert(to.to_owned(), value.clone());
        } else {
            next.insert(key.clone(), value.clone());
        }
    }
    Some(Value::Object(next))
}

/// 模型改名：迁移全部按模型记录的键与各端点白名单。
fn rename_model_records(provider: &mut GatewayProviderConfig, from: &str, to: &str) {
    if let Some(models) = provider.models.as_mut() {
        for model in models.iter_mut() {
            if model == from {
                *model = to.to_owned();
            }
        }
    }
    provider.model_descriptions = rename_record_key(provider.model_descriptions.as_ref(), from, to);
    provider.model_display_names =
        rename_record_key(provider.model_display_names.as_ref(), from, to);
    provider.model_context_window =
        rename_record_key(provider.model_context_window.as_ref(), from, to);
    provider.model_input_types = rename_record_key(provider.model_input_types.as_ref(), from, to);
    provider.model_max_output_tokens =
        rename_record_key(provider.model_max_output_tokens.as_ref(), from, to);
    provider.model_metadata = rename_record_key(provider.model_metadata.as_ref(), from, to);
    provider.model_prices = rename_record_key(provider.model_prices.as_ref(), from, to);
    provider.model_wires = rename_record_key(provider.model_wires.as_ref(), from, to);
    provider.decision_model_wires =
        rename_record_key(provider.decision_model_wires.as_ref(), from, to);
    if let Some(endpoints) = provider.endpoints.as_mut().and_then(Value::as_object_mut) {
        for endpoint in endpoints.values_mut() {
            let Some(endpoint_map) = endpoint.as_object_mut() else {
                continue;
            };
            let Some(models) = endpoint_map.get_mut("models").and_then(Value::as_array_mut) else {
                continue;
            };
            let mut seen: Vec<String> = Vec::new();
            let mut next: Vec<Value> = Vec::new();
            for item in models.iter() {
                let mapped = item.as_str().map(|name| {
                    if name == from {
                        to.to_owned()
                    } else {
                        name.to_owned()
                    }
                });
                let Some(name) = mapped else {
                    next.push(item.clone());
                    continue;
                };
                if seen.iter().any(|existing| existing == &name) {
                    continue;
                }
                seen.push(name.clone());
                next.push(Value::String(name));
            }
            *models = next;
        }
    }
}

/// 把 `key` 补入指定聊天端点（wire）的模型白名单（仅当白名单已存在）。
fn ensure_chat_wire_whitelist(provider: &mut GatewayProviderConfig, wire: Wire, key: &str) {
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

fn ensure_decision_wire_whitelist(provider: &mut GatewayProviderConfig, wire: Wire, key: &str) {
    ensure_chat_wire_whitelist(provider, wire, key);
}

fn apply_chat_binding(provider: &mut GatewayProviderConfig, key: &str, api_format: Option<Wire>) {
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

fn apply_decision_binding(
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

fn apply_context_window(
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

fn apply_max_output_tokens(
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

fn apply_price(provider: &mut GatewayProviderConfig, key: &str, price: Option<&Value>) {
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

fn apply_input_types(provider: &mut GatewayProviderConfig, key: &str, input_types: &[String]) {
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

fn apply_metadata(provider: &mut GatewayProviderConfig, key: &str, fields: &ModelFields) {
    let mut metadata = provider
        .model_metadata
        .as_ref()
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let patch = json!({
        "outputTypes": fields.output_types,
        "capabilities": fields.capabilities,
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

/// 新增模型（手填表单）：写入名称、元数据、协议绑定、价格。
pub fn add_model(config: &mut AppConfig, provider_key_value: &str, fields: &ModelFields) -> bool {
    let trimmed = fields.name.trim();
    if trimmed.is_empty() {
        return false;
    }
    let Some(provider) = provider_mut(config, provider_key_value) else {
        return false;
    };
    if model_name_taken(provider.models_slice(), trimmed, None) {
        return false;
    }
    let mut models = provider.models_slice().to_vec();
    models.push(trimmed.to_owned());
    provider.models = Some(models);
    if fields.touch_chat_binding {
        apply_chat_binding(provider, trimmed, fields.api_format);
    }
    if fields.touch_decision_binding {
        apply_decision_binding(provider, trimmed, fields.decision_api_format);
    }
    apply_context_window(provider, trimmed, fields.context_window);
    apply_max_output_tokens(provider, trimmed, fields.max_output_tokens);
    if let Some(price) = fields.price.as_ref() {
        apply_price(provider, trimmed, Some(price));
    }
    apply_input_types(provider, trimmed, &fields.input_types);
    apply_metadata(provider, trimmed, fields);
    true
}

/// 批量添加模型（「获取模型」多选）：只入模型名，不写任何虚构元数据（L8）。
/// 已存在的跳过；全部已存在或无有效名称时返回 `false`（无操作不落库）。
pub fn add_models(config: &mut AppConfig, provider_key_value: &str, names: &[String]) -> bool {
    let Some(provider) = provider_mut(config, provider_key_value) else {
        return false;
    };
    let existing = provider.models_slice().to_vec();
    let mut fresh: Vec<String> = Vec::new();
    for raw in names {
        let name = raw.trim();
        if name.is_empty() || existing.iter().any(|item| item == name) {
            continue;
        }
        if fresh.iter().any(|item| item == name) {
            continue;
        }
        fresh.push(name.to_owned());
    }
    if fresh.is_empty() {
        return false;
    }
    let mut models = existing;
    models.extend(fresh);
    provider.models = Some(models);
    true
}

/// 编辑模型（含改名迁移、协议绑定、元数据、价格、输入输出类型）。
pub fn update_model(
    config: &mut AppConfig,
    provider_key_value: &str,
    model: &str,
    fields: &ModelFields,
) -> bool {
    let Some(provider) = provider_mut(config, provider_key_value) else {
        return false;
    };
    if !provider.models_slice().iter().any(|item| item == model) {
        return false;
    }
    let mut key = model.to_owned();
    let new_name = fields.name.trim();
    if !new_name.is_empty() && new_name != model {
        if model_name_taken(provider.models_slice(), new_name, Some(model)) {
            return false;
        }
        rename_model_records(provider, model, new_name);
        key = new_name.to_owned();
    }
    if fields.touch_chat_binding {
        apply_chat_binding(provider, &key, fields.api_format);
    }
    if fields.touch_decision_binding {
        apply_decision_binding(provider, &key, fields.decision_api_format);
    }
    apply_context_window(provider, &key, fields.context_window);
    apply_max_output_tokens(provider, &key, fields.max_output_tokens);
    apply_price(provider, &key, fields.price.as_ref());
    apply_input_types(provider, &key, &fields.input_types);
    apply_metadata(provider, &key, fields);
    true
}

/// 删除模型：同步清理全部按模型记录，并用端点白名单收尾
/// （决策端点最后一个模型被删时整个端点移除）。模型不存在时不改配置。
pub fn remove_model(config: &mut AppConfig, provider_key_value: &str, model: &str) -> bool {
    {
        let Some(provider) = provider_mut(config, provider_key_value) else {
            return false;
        };
        if !provider.models_slice().iter().any(|item| item == model) {
            return false;
        }
    }
    let Some(provider) = provider_mut(config, provider_key_value) else {
        return false;
    };
    let models: Vec<String> = provider
        .models_slice()
        .iter()
        .filter(|item| item.as_str() != model)
        .cloned()
        .collect();
    provider.models = Some(models.clone());

    let filter_map = |value: Option<&Value>,
                      keep: &dyn Fn(&Value, &[String]) -> Option<Value>|
     -> Option<Value> {
        let map = value?.as_object()?;
        let filtered = Value::Object(map.clone());
        keep(&filtered, &models)
    };
    let _ = filter_map;
    if let Some(windows) = provider.model_context_window.as_ref() {
        provider.model_context_window = model_context_window_for_models(Some(windows), &models);
    }
    if let Some(descriptions) = provider.model_descriptions.as_ref() {
        provider.model_descriptions =
            wr_viewmodel::providers::model_descriptions_for_models(Some(descriptions), &models);
    }
    if let Some(names) = provider.model_display_names.as_ref() {
        provider.model_display_names =
            wr_viewmodel::providers::model_display_names_for_models(Some(names), &models);
    }
    if let Some(types) = provider.model_input_types.as_ref() {
        provider.model_input_types = model_input_types_for_models(Some(types), &models);
    }
    if let Some(limits) = provider.model_max_output_tokens.as_ref() {
        provider.model_max_output_tokens =
            model_max_output_tokens_for_models(Some(limits), &models);
    }
    if let Some(metadata) = provider.model_metadata.as_ref() {
        provider.model_metadata = model_metadata_for_models(Some(metadata), &models);
    }
    if let Some(prices) = provider.model_prices.as_ref() {
        provider.model_prices = model_prices_for_models(Some(prices), &models);
    }
    if let Some(wires) = provider.model_wires.as_ref().and_then(Value::as_object) {
        let mut next = wires.clone();
        next.remove(model);
        provider.model_wires = (!next.is_empty()).then_some(Value::Object(next));
    }
    if let Some(wires) = provider
        .decision_model_wires
        .as_ref()
        .and_then(Value::as_object)
    {
        let mut next = wires.clone();
        next.remove(model);
        provider.decision_model_wires = (!next.is_empty()).then_some(Value::Object(next));
    }
    if let Some(endpoints) = provider.endpoints.as_mut().and_then(Value::as_object_mut) {
        let wires: Vec<String> = endpoints.keys().cloned().collect();
        for wire in wires {
            let Some(endpoint_map) = endpoints.get(&wire).and_then(Value::as_object).cloned()
            else {
                continue;
            };
            let Some(models_array) = endpoint_map.get("models").and_then(Value::as_array) else {
                continue;
            };
            let remaining: Vec<Value> = models_array
                .iter()
                .filter(|item| item.as_str() != Some(model))
                .cloned()
                .collect();
            if remaining.is_empty() {
                let decision = Wire::parse(&wire).is_some_and(|wire| {
                    provider_endpoint_descriptor(wire).kind == EndpointKind::Decision
                });
                if decision {
                    // 决策端点不允许空白名单：最后一个模型被删时移除端点。
                    endpoints.remove(&wire);
                } else {
                    let mut next_map = endpoint_map;
                    next_map.remove("models");
                    endpoints.insert(wire, Value::Object(next_map));
                }
            } else if remaining.len() != models_array.len() {
                let mut next_map = endpoint_map;
                next_map.insert("models".to_owned(), Value::Array(remaining));
                endpoints.insert(wire, Value::Object(next_map));
            }
        }
        if endpoints.is_empty() {
            provider.endpoints = None;
        }
    }
    true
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

/// 生成本次连通性检测的 RPC 载荷；无可用候选 / 无模型时返回 `None`。
///
/// 对齐旧 `checkProviderConnectivity`：只探当前主协议，显式携带代理覆盖与
/// 客户端指纹（follow-global / off 时不带字段）。
pub fn build_connectivity_payload(
    provider: &GatewayProviderConfig,
    models: &[String],
) -> Option<Value> {
    let api_key = provider_probe_api_key(Some(provider));
    let draft = create_provider_draft_from_provider(provider);
    let protocols = [draft.protocol];
    let candidates: Vec<_> = provider_probe_candidates(&draft)
        .into_iter()
        .filter_map(|candidate| {
            let mut candidate = candidate;
            candidate
                .protocols
                .retain(|protocol| protocols.iter().any(|item| item.as_str() == protocol));
            (is_provider_probe_candidate_ready(&candidate) && !candidate.protocols.is_empty())
                .then_some(candidate)
        })
        .collect();
    let models: Vec<String> = models
        .iter()
        .map(|model| model.trim().to_owned())
        .filter(|model| !model.is_empty())
        .collect();
    if candidates.is_empty() || models.is_empty() {
        return None;
    }
    let mut payload = Map::new();
    payload.insert("apiKey".to_owned(), json!(api_key));
    payload.insert(
        "candidates".to_owned(),
        serde_json::to_value(&candidates).ok()?,
    );
    if let Some(fingerprint) = client_fingerprint_override_from_selection(
        &draft.client_fingerprint_mode,
        &draft.client_fingerprint_preset_id,
    ) {
        payload.insert(
            "clientFingerprint".to_owned(),
            serde_json::to_value(&fingerprint).ok()?,
        );
    }
    payload.insert("forceRefresh".to_owned(), json!(true));
    payload.insert("models".to_owned(), json!(models));
    let override_ = proxy_override_from_selection(draft.proxy_mode, &draft.proxy_preset_id);
    if let Some(proxy) = probe_proxy_payload(override_.as_ref()) {
        payload.insert("proxy".to_owned(), serde_json::to_value(&proxy).ok()?);
    }
    payload.insert(
        "protocols".to_owned(),
        Value::Array(
            protocols
                .iter()
                .map(|protocol| json!(protocol.as_str()))
                .collect(),
        ),
    );
    Some(Value::Object(payload))
}

/// 单模型最近一次人工检测结果（模型行「可用 / 不可用」徽标数据源，仅会话内保存）。
#[derive(Clone, Debug, PartialEq)]
pub struct ModelCheckRecord {
    /// 该次检测完成时刻（毫秒时间戳）。
    pub checked_at_ms: f64,
    pub message: Option<String>,
    pub supported: bool,
    pub warning: Option<String>,
}

/// 检测报告 → 每模型的最新记录：同一模型多次探测「任一协议通过即可用」，
/// 警告取首条非空。
pub fn model_check_records_from_report(
    report: &GatewayProviderConnectivityCheckReport,
    checked_at_ms: f64,
) -> Vec<(String, ModelCheckRecord)> {
    let mut records: Vec<(String, ModelCheckRecord)> = Vec::new();
    for item in &report.results {
        let warning = item
            .protocols
            .iter()
            .find_map(|protocol| protocol.warning.clone().filter(|text| !text.is_empty()));
        let previous = records.iter().position(|(model, _)| model == &item.model);
        match previous {
            Some(index) => {
                let existing = &records[index].1;
                let supported = item.supported || existing.supported;
                let message = if supported && !item.supported {
                    existing.message.clone()
                } else {
                    Some(item.message.clone())
                };
                let merged_warning = warning.or_else(|| existing.warning.clone());
                records[index].1 = ModelCheckRecord {
                    checked_at_ms,
                    message,
                    supported,
                    warning: merged_warning,
                };
            }
            None => {
                records.push((
                    item.model.clone(),
                    ModelCheckRecord {
                        checked_at_ms,
                        message: Some(item.message.clone()),
                        supported: item.supported,
                        warning,
                    },
                ));
            }
        }
    }
    records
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
    let bound = provider
        .decision_model_wires
        .as_ref()
        .and_then(|value| value.get(model))
        .and_then(Value::as_str)
        .and_then(Wire::parse);
    let in_scope =
        wr_viewmodel::provider_endpoints::provider_decision_scope(provider, model).explicit;
    (bound, in_scope)
}

/// 模型行的聊天协议绑定（`modelWires[model]`）。
pub fn model_chat_wire(provider: &GatewayProviderConfig, model: &str) -> Option<Wire> {
    provider
        .model_wires
        .as_ref()
        .and_then(|value| value.get(model))
        .and_then(Value::as_str)
        .and_then(Wire::parse)
}

/// 模型名去 `Value` 帮助（测试与视图共用）。
pub fn json_string(value: &Value) -> String {
    value.as_str().unwrap_or("").to_owned()
}

/// 把 `models` 记录里已删除模型对应的键过滤掉（供上层状态在移除端点后的清理）。
pub fn provider_by_key<'a>(config: &'a AppConfig, key: &str) -> Option<&'a GatewayProviderConfig> {
    find_provider(config, key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config_with(providers: Value) -> AppConfig {
        serde_json::from_value(json!({ "Providers": providers })).expect("测试配置可反序列化")
    }

    fn provider(config: &AppConfig) -> &GatewayProviderConfig {
        &config.providers[0]
    }

    fn base_fields(name: &str) -> ModelFields {
        ModelFields {
            name: name.to_owned(),
            context_window: Some(1_000_000.0),
            max_output_tokens: Some(128_000.0),
            input_types: vec!["text".to_owned()],
            output_types: vec!["text".to_owned()],
            capabilities: vec![],
            api_format: None,
            decision_api_format: None,
            touch_chat_binding: false,
            touch_decision_binding: false,
            price: None,
        }
    }

    #[test]
    fn parse_price_field_shapes() {
        assert_eq!(parse_price_field(""), PriceField::Empty);
        assert_eq!(parse_price_field("  "), PriceField::Empty);
        assert_eq!(parse_price_field("9"), PriceField::Valid(9.0));
        assert_eq!(parse_price_field(" 1.25 "), PriceField::Valid(1.25));
        assert_eq!(parse_price_field("0"), PriceField::Valid(0.0));
        assert_eq!(parse_price_field("1000000"), PriceField::Valid(1_000_000.0));
        assert_eq!(parse_price_field("1000000.1"), PriceField::Invalid);
        assert_eq!(parse_price_field("-1"), PriceField::Invalid);
        assert_eq!(parse_price_field("abc"), PriceField::Invalid);
        assert_eq!(parse_price_field("NaN"), PriceField::Invalid);
    }

    #[test]
    fn convert_price_text_rounds_and_preserves_invalid() {
        assert_eq!(convert_price_text("9", "CNY", "USD", 7.2), "1.25");
        assert_eq!(convert_price_text("1.25", "USD", "CNY", 7.2), "9");
        assert_eq!(convert_price_text("", "CNY", "USD", 7.2), "");
        assert_eq!(convert_price_text("9", "CNY", "CNY", 7.2), "9");
        assert_eq!(convert_price_text("abc", "CNY", "USD", 7.2), "abc");
        assert_eq!(convert_price_text("7.2", "CNY", "USD", 0.0), "1");
        assert_eq!(convert_price_text("9", "CNY", "USD", f64::NAN), "1.25");
    }

    #[test]
    fn add_model_writes_defaults_and_bindings() {
        let mut config = config_with(json!([{
            "id": "p1",
            "name": "P",
            "type": "openai_chat_completions",
            "models": [],
            "endpoints": {
                "openai_responses": {"api_base_url": "https://host/responses", "models": ["m0"], "urlMode": "base"},
                "openai_decisions": {"api_base_url": "https://host/decisions", "urlMode": "base"}
            }
        }]));
        let mut fields = base_fields("m1");
        fields.touch_chat_binding = true;
        fields.api_format = Some(Wire::OpenAiResponses);
        fields.touch_decision_binding = true;
        fields.decision_api_format = Some(Wire::OpenAiDecisions);
        fields.input_types = vec!["image".to_owned()];
        fields.output_types = vec!["text".to_owned(), "image".to_owned()];
        fields.capabilities = vec!["toolCall".to_owned()];
        fields.price =
            Some(json!({"currency": "CNY", "inputPerMillion": 9, "outputPerMillion": 72}));
        assert!(add_model(&mut config, "p1", &fields));
        let p = provider(&config);
        assert_eq!(p.models.as_deref(), Some(["m1".to_owned()].as_slice()));
        assert_eq!(p.model_wires, Some(json!({"m1": "openai_responses"})));
        assert_eq!(
            p.decision_model_wires,
            Some(json!({"m1": "openai_decisions"}))
        );
        // 带白名单的端点自动补入模型。
        let responses_models = p
            .endpoints
            .as_ref()
            .and_then(|value| value.get("openai_responses"))
            .and_then(|value| value.get("models"))
            .cloned();
        assert_eq!(responses_models, Some(json!(["m0", "m1"])));
        assert_eq!(p.model_context_window, Some(json!({"m1": 1_000_000})));
        assert_eq!(p.model_max_output_tokens, Some(json!({"m1": 128_000})));
        assert_eq!(p.model_input_types, Some(json!({"m1": ["text", "image"]})));
        assert_eq!(
            p.model_metadata,
            Some(json!({"m1": {"outputTypes": ["text", "image"], "capabilities": ["toolCall"]}}))
        );
        assert_eq!(
            p.model_prices,
            Some(json!({"m1": {"currency": "CNY", "inputPerMillion": 9, "outputPerMillion": 72}}))
        );
        // 重名拒绝。
        assert!(!add_model(&mut config, "p1", &fields));
        // 未知供应商拒绝。
        assert!(!add_model(&mut config, "missing", &fields));
    }

    #[test]
    fn add_models_batch_keeps_metadata_unknown() {
        let mut config = config_with(json!([{"id": "p1", "models": []}]));
        let names = vec![
            " m1 ".to_owned(),
            "m2".to_owned(),
            "m1".to_owned(),
            "".to_owned(),
        ];
        assert!(add_models(&mut config, "p1", &names));
        let p = provider(&config);
        assert_eq!(p.models, Some(vec!["m1".to_owned(), "m2".to_owned()]));
        // L8：批量入库不写虚构的上下文 / 输出上限 / 元数据。
        assert_eq!(p.model_context_window, None);
        assert_eq!(p.model_max_output_tokens, None);
        assert_eq!(p.model_metadata, None);
        assert_eq!(p.model_input_types, None);
        // 全部已存在 → 无操作。
        assert!(!add_models(&mut config, "p1", &["m1".to_owned()]));
        assert!(!add_models(&mut config, "p1", &["  ".to_owned()]));
    }

    #[test]
    fn update_model_renames_and_migrates_records() {
        let mut config = config_with(json!([{
            "id": "p1",
            "models": ["m1", "m2"],
            "modelDescriptions": {"m1": "old"},
            "modelDisplayNames": {"m1": "Old"},
            "modelContextWindow": {"m1": 200000},
            "modelInputTypes": {"m1": ["text", "image"]},
            "modelMaxOutputTokens": {"m1": 8192},
            "modelMetadata": {"m1": {"outputTypes": ["image"], "capabilities": ["reasoning", "toolCall"]}},
            "modelPrices": {"m1": {"currency": "CNY", "inputPerMillion": 1, "outputPerMillion": 2}},
            "modelWires": {"m1": "openai_responses"},
            "decisionModelWires": {"m1": "openai_decisions"},
            "endpoints": {
                "openai_responses": {"api_base_url": "https://host/responses", "urlMode": "base"},
                "openai_decisions": {"api_base_url": "https://host/decisions", "urlMode": "base", "models": ["m1", "m2"]}
            }
        }]));
        let fields = ModelFields {
            name: "m3".to_owned(),
            context_window: None,
            max_output_tokens: None,
            input_types: vec!["text".to_owned()],
            output_types: vec!["text".to_owned()],
            capabilities: vec![],
            api_format: None,
            decision_api_format: None,
            touch_chat_binding: true,
            touch_decision_binding: true,
            price: None,
        };
        assert!(update_model(&mut config, "p1", "m1", &fields));
        let p = provider(&config);
        assert_eq!(p.models, Some(vec!["m3".to_owned(), "m2".to_owned()]));
        assert_eq!(p.model_descriptions, Some(json!({"m3": "old"})));
        assert_eq!(p.model_display_names, Some(json!({"m3": "Old"})));
        // 未提供的上下文 / 输出上限保持原值（旧语义：undefined 不更新）。
        assert_eq!(p.model_context_window, Some(json!({"m3": 200000})));
        assert_eq!(p.model_max_output_tokens, Some(json!({"m3": 8192})));
        // 输入类型回到默认 → 摘键；元数据回到默认 → 摘键；价格被清除。
        assert_eq!(p.model_input_types, None);
        assert_eq!(p.model_metadata, None);
        assert_eq!(p.model_prices, None);
        // 协议绑定被清除（Auto）。
        assert_eq!(p.model_wires, None);
        assert_eq!(p.decision_model_wires, None);
        // 端点白名单迁移。
        let decision_models = p
            .endpoints
            .as_ref()
            .and_then(|value| value.get("openai_decisions"))
            .and_then(|value| value.get("models"))
            .cloned();
        assert_eq!(decision_models, Some(json!(["m3", "m2"])));
    }

    #[test]
    fn update_model_rebinds_and_appends_to_whitelist() {
        let mut config = config_with(json!([{
            "id": "p1",
            "type": "openai_chat_completions",
            "models": ["m1"],
            "endpoints": {
                "openai_responses": {"api_base_url": "https://host/responses", "models": ["m0"], "urlMode": "base"},
                "systemone": {"api_base_url": "https://host/systemone", "models": ["m0"], "urlMode": "base"}
            }
        }]));
        let fields = ModelFields {
            name: "m1".to_owned(),
            context_window: Some(300000.0),
            max_output_tokens: Some(0.0),
            input_types: vec!["text".to_owned(), "image".to_owned()],
            output_types: vec!["text".to_owned()],
            capabilities: vec!["toolCall".to_owned()],
            api_format: Some(Wire::OpenAiResponses),
            decision_api_format: Some(Wire::SystemOne),
            touch_chat_binding: true,
            touch_decision_binding: true,
            price: Some(json!({"inputPerMillion": 1, "outputPerMillion": 2})),
        };
        assert!(update_model(&mut config, "p1", "m1", &fields));
        let p = provider(&config);
        assert_eq!(p.model_wires, Some(json!({"m1": "openai_responses"})));
        assert_eq!(p.decision_model_wires, Some(json!({"m1": "systemone"})));
        let responses = p
            .endpoints
            .as_ref()
            .unwrap()
            .get("openai_responses")
            .unwrap();
        assert_eq!(responses.get("models"), Some(&json!(["m0", "m1"])));
        let systemone = p.endpoints.as_ref().unwrap().get("systemone").unwrap();
        assert_eq!(systemone.get("models"), Some(&json!(["m0", "m1"])));
        assert_eq!(p.model_context_window, Some(json!({"m1": 300000})));
        // 输出上限 0 → 无有效值，映射摘键。
        assert_eq!(p.model_max_output_tokens, None);
        assert_eq!(
            p.model_metadata,
            Some(json!({"m1": {"capabilities": ["toolCall"]}}))
        );
        assert_eq!(
            p.model_prices,
            Some(json!({"m1": {"inputPerMillion": 1, "outputPerMillion": 2}}))
        );
        assert_eq!(p.model_input_types, Some(json!({"m1": ["text", "image"]})));
    }

    #[test]
    fn update_model_rejects_unknown_model_and_duplicate_rename() {
        let mut config = config_with(json!([{"id": "p1", "models": ["m1", "m2"]}]));
        let mut fields = base_fields("m2");
        fields.context_window = None;
        fields.max_output_tokens = None;
        assert!(!update_model(&mut config, "p1", "m1", &fields));
        assert!(!update_model(&mut config, "p1", "m3", &fields));
        let mut ok = base_fields("m1");
        ok.context_window = None;
        ok.max_output_tokens = None;
        assert!(update_model(&mut config, "p1", "m1", &ok));
    }

    #[test]
    fn remove_model_prunes_records_and_decision_endpoint() {
        let mut config = config_with(json!([{
            "id": "p1",
            "models": ["m1", "m2"],
            "modelContextWindow": {"m1": 1000, "m2": 2000},
            "modelDescriptions": {"m1": "a", "m2": "b"},
            "modelDisplayNames": {"m1": "A", "m2": "B"},
            "modelInputTypes": {"m1": ["text", "image"], "m2": ["text", "video"]},
            "modelMaxOutputTokens": {"m1": 100, "m2": 200},
            "modelMetadata": {"m1": {"capabilities": ["toolCall"]}, "m2": {"capabilities": ["reasoning"]}},
            "modelPrices": {"m1": {"inputPerMillion": 1, "outputPerMillion": 2}, "m2": {"inputPerMillion": 1, "outputPerMillion": 2}},
            "modelWires": {"m1": "openai_responses", "m2": "openai_responses"},
            "decisionModelWires": {"m1": "systemone"},
            "endpoints": {
                "openai_responses": {"api_base_url": "https://host/responses", "models": ["m1", "m2"], "urlMode": "base"},
                "systemone": {"api_base_url": "https://host/systemone", "models": ["m1"], "urlMode": "base"}
            }
        }]));
        assert!(remove_model(&mut config, "p1", "m1"));
        let p = provider(&config);
        assert_eq!(p.models, Some(vec!["m2".to_owned()]));
        assert_eq!(p.model_context_window, Some(json!({"m2": 2000})));
        assert_eq!(p.model_descriptions, Some(json!({"m2": "b"})));
        assert_eq!(p.model_display_names, Some(json!({"m2": "B"})));
        assert_eq!(p.model_input_types, Some(json!({"m2": ["text", "video"]})));
        assert_eq!(p.model_max_output_tokens, Some(json!({"m2": 200})));
        assert_eq!(
            p.model_metadata,
            Some(json!({"m2": {"capabilities": ["reasoning"]}}))
        );
        assert!(p.model_prices.as_ref().unwrap().get("m1").is_none());
        assert_eq!(p.model_wires, Some(json!({"m2": "openai_responses"})));
        assert_eq!(p.decision_model_wires, None);
        let endpoints = p.endpoints.as_ref().unwrap().as_object().unwrap();
        // 聊天端点保留并清掉模型引用。
        assert_eq!(
            endpoints.get("openai_responses").unwrap().get("models"),
            Some(&json!(["m2"]))
        );
        // 决策端点最后一个模型被删 → 整个端点移除。
        assert!(!endpoints.contains_key("systemone"));
        // 再删 m2：聊天端点白名单为空 → 摘掉 models 键。
        assert!(remove_model(&mut config, "p1", "m2"));
        let p = provider(&config);
        assert_eq!(p.models, Some(vec![]));
        let endpoints = p.endpoints.as_ref().unwrap().as_object().unwrap();
        assert!(
            endpoints
                .get("openai_responses")
                .unwrap()
                .get("models")
                .is_none()
        );
        assert!(!remove_model(&mut config, "p1", "m2"));
    }

    #[test]
    fn check_records_merge_multi_protocol_results() {
        let report: GatewayProviderConnectivityCheckReport = serde_json::from_value(json!({
            "failed": [],
            "passed": [],
            "results": [
                {
                    "message": "Model not available",
                    "model": "model-a",
                    "protocols": [{"endpoint": "", "message": "Model not available", "protocol": "openai_chat_completions", "supported": false}],
                    "supported": false
                },
                {
                    "message": "HTTP 200",
                    "model": "model-a",
                    "protocols": [{"endpoint": "", "message": "HTTP 200", "protocol": "anthropic_messages", "supported": true}],
                    "supported": true
                },
                {
                    "message": "HTTP 404",
                    "model": "model-b",
                    "protocols": [{"endpoint": "", "message": "HTTP 404", "protocol": "openai_chat_completions", "supported": false}],
                    "supported": false
                }
            ]
        }))
        .unwrap();
        let records = model_check_records_from_report(&report, 1234.0);
        let by_model = |name: &str| {
            records
                .iter()
                .find(|(model, _)| model == name)
                .map(|(_, record)| record.clone())
                .unwrap()
        };
        let a = by_model("model-a");
        assert!(a.supported);
        assert_eq!(a.checked_at_ms, 1234.0);
        assert_eq!(a.message.as_deref(), Some("HTTP 200"));
        let b = by_model("model-b");
        assert!(!b.supported);
        assert_eq!(b.message.as_deref(), Some("HTTP 404"));
    }

    #[test]
    fn connectivity_payload_carries_proxy_and_fingerprint() {
        let provider = provider_from(json!({
            "id": "p1",
            "type": "openai_chat_completions",
            "api_base_url": "https://api.example.com/v1",
            "models": ["m1"],
            "proxy": {"mode": "preset", "presetId": "clash"},
            "clientFingerprint": {"mode": "preset", "presetId": "zcode"}
        }));
        let payload = build_connectivity_payload(&provider, &["m1".to_owned()]).unwrap();
        assert_eq!(payload.get("apiKey").and_then(Value::as_str), Some(""));
        assert_eq!(payload.get("forceRefresh"), Some(&json!(true)));
        assert_eq!(payload.get("models"), Some(&json!(["m1"])));
        assert_eq!(
            payload.get("proxy"),
            Some(&json!({"mode": "preset", "presetId": "clash"}))
        );
        assert_eq!(
            payload.get("clientFingerprint"),
            Some(&json!({"mode": "preset", "presetId": "zcode"}))
        );
        assert_eq!(
            payload.get("protocols"),
            Some(&json!(["openai_chat_completions"]))
        );
        let candidates = payload.get("candidates").and_then(Value::as_array).unwrap();
        assert_eq!(candidates.len(), 1);
        assert_eq!(
            candidates[0].get("protocols"),
            Some(&json!(["openai_chat_completions"]))
        );
        // 候选带 urlMode（Full 模式）。
        let full = provider_from(json!({
            "type": "openai_responses",
            "api_base_url": "https://api.example.com/v1/responses",
            "urlMode": "full",
            "models": []
        }));
        let payload = build_connectivity_payload(&full, &["m1".to_owned()]).unwrap();
        let candidates = payload.get("candidates").and_then(Value::as_array).unwrap();
        assert_eq!(candidates[0].get("urlMode"), Some(&json!("full")));
        // 无模型 → 不生成载荷。
        assert!(build_connectivity_payload(&provider, &[]).is_none());
        // Follow global / off 时不带 proxy / clientFingerprint 字段。
        let plain = provider_from(json!({
            "type": "openai_chat_completions",
            "api_base_url": "https://api.example.com/v1",
            "models": []
        }));
        let payload = build_connectivity_payload(&plain, &["m1".to_owned()]).unwrap();
        assert!(payload.get("proxy").is_none());
        assert!(payload.get("clientFingerprint").is_none());
        // 地址不合法（空）→ 候选被过滤，不发请求。
        let empty = provider_from(json!({
            "type": "openai_chat_completions",
            "api_base_url": "",
            "models": []
        }));
        assert!(build_connectivity_payload(&empty, &["m1".to_owned()]).is_none());
    }

    fn provider_from(value: Value) -> GatewayProviderConfig {
        serde_json::from_value(value).expect("测试供应商可反序列化")
    }

    #[test]
    fn initial_readers_cover_bindings_and_modalities() {
        let provider = provider_from(json!({
            "type": "openai_chat_completions",
            "api_base_url": "https://api.example.com/v1",
            "models": ["m1"],
            "modelWires": {"m1": "openai_responses"},
            "decisionModelWires": {"m1": "systemone"},
            "modelInputTypes": {"m1": ["text", "image"]},
            "modelMetadata": {"m1": {"outputTypes": ["image"], "capabilities": ["toolCall"]}},
            "modelPrices": {"m1": {"inputPerMillion": 1, "outputPerMillion": 2}},
            "endpoints": {
                "openai_decisions": {"api_base_url": "https://host/decisions", "models": ["m1"], "urlMode": "base"}
            }
        }));
        assert_eq!(
            model_initial_bindings(&provider, "m1"),
            (Some(Wire::OpenAiResponses), Some(Wire::SystemOne))
        );
        assert_eq!(
            model_initial_input_types(&provider, "m1"),
            vec!["text", "image"]
        );
        assert_eq!(model_initial_output_types(&provider, "m1"), vec!["image"]);
        assert_eq!(
            model_initial_capabilities(&provider, "m1"),
            vec!["toolCall"]
        );
        assert!(model_initial_price(&provider, "m1").is_some());
        assert!(!decision_serves_all_models(&provider));
        let (input, output) = model_modalities(&provider, "m1");
        assert_eq!(input, vec!["text", "image"]);
        assert_eq!(output, vec!["image"]);
        assert_eq!(
            model_chat_wire(&provider, "m1"),
            Some(Wire::OpenAiResponses)
        );
        assert_eq!(
            model_decision_flags(&provider, "m1"),
            (Some(Wire::SystemOne), true)
        );
        let (chat, decision) = binding_wire_options(&provider);
        assert!(chat.contains(&Wire::OpenAiChatCompletions));
        assert_eq!(decision, vec![Wire::OpenAiDecisions]);
    }

    #[test]
    fn model_name_taken_respects_ignore() {
        let models = vec!["m1".to_owned(), "m2".to_owned()];
        assert!(model_name_taken(&models, "m1", None));
        assert!(!model_name_taken(&models, "m1", Some("m1")));
        assert!(model_name_taken(&models, "m1", Some("m2")));
        assert!(!model_name_taken(&models, "  ", None));
        assert!(!model_name_taken(&models, "m3", None));
    }
}
