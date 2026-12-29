use super::metadata::{
    apply_catalog_model, apply_chat_binding, apply_context_window, apply_decision_binding,
    apply_input_types, apply_max_output_tokens, apply_metadata, apply_price,
};
use super::*;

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

/// 批量添加模型（「获取模型」多选）：命中内置模型目录的写入目录元数据，未命中只写模型名
///（延续 L8：无目录依据不写虚构值）。已存在的跳过且不自动回填其元数据；
/// 全部已存在或无有效名称时返回 `false`（无操作不落库）。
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
    models.extend(fresh.iter().cloned());
    provider.models = Some(models);
    // 先并入 models 列表再按模型写元数据：各 apply_* 内部按当前 models 归一落键。
    for name in &fresh {
        if let Some(entry) = model_catalog::resolve_model_catalog(name) {
            apply_catalog_model(provider, name, entry);
        }
    }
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
