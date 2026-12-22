use super::*;

// ---------------------------------------------------------------------------
// 模型元数据映射归一
// ---------------------------------------------------------------------------

pub fn merge_model_display_names(groups: &[Option<&Value>]) -> Option<Value> {
    let mut merged = Map::new();
    for group in groups {
        let Some(entries) = group.and_then(|value| value.as_object()) else {
            continue;
        };
        for (raw_model, raw_display_name) in entries {
            let model = raw_model.trim();
            let display_name = raw_display_name.as_str().map(str::trim).unwrap_or("");
            if model.is_empty() || display_name.is_empty() || model == display_name {
                continue;
            }
            merged.insert(model.to_owned(), Value::String(display_name.to_owned()));
        }
    }
    (!merged.is_empty()).then_some(Value::Object(merged))
}

pub fn merge_model_metadata(groups: &[Option<&Value>]) -> Option<Value> {
    let mut merged = Map::new();
    for group in groups {
        let Some(entries) = group.and_then(|value| value.as_object()) else {
            continue;
        };
        for (raw_model, metadata) in entries {
            let model = raw_model.trim();
            if model.is_empty() || !metadata.is_object() {
                continue;
            }
            merged.insert(model.to_owned(), metadata.clone());
        }
    }
    (!merged.is_empty()).then_some(Value::Object(merged))
}

pub(super) fn model_id_set(models: &[String]) -> HashSet<&str> {
    models.iter().map(String::as_str).collect()
}

pub fn model_metadata_for_models(value: Option<&Value>, models: &[String]) -> Option<Value> {
    let model_ids = model_id_set(models);
    let entries = value.and_then(Value::as_object)?;
    let mut out = Map::new();
    for (raw_model, metadata) in entries {
        let model = raw_model.trim();
        if model.is_empty() || !model_ids.contains(model) || !metadata.is_object() {
            continue;
        }
        out.insert(model.to_owned(), metadata.clone());
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

pub fn model_display_names_for_models(value: Option<&Value>, models: &[String]) -> Option<Value> {
    let model_ids = model_id_set(models);
    let entries = value.and_then(Value::as_object)?;
    let mut out = Map::new();
    for (raw_model, raw_display_name) in entries {
        let model = raw_model.trim();
        let display_name = raw_display_name.as_str().map(str::trim).unwrap_or("");
        if model.is_empty()
            || display_name.is_empty()
            || model == display_name
            || !model_ids.contains(model)
        {
            continue;
        }
        out.insert(model.to_owned(), Value::String(display_name.to_owned()));
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

pub fn model_descriptions_for_models(value: Option<&Value>, models: &[String]) -> Option<Value> {
    let model_ids = model_id_set(models);
    let entries = value.and_then(Value::as_object)?;
    let mut out = Map::new();
    for (raw_model, raw_description) in entries {
        let model = raw_model.trim();
        let description = raw_description.as_str().map(str::trim).unwrap_or("");
        if model.is_empty() || description.is_empty() || !model_ids.contains(model) {
            continue;
        }
        out.insert(model.to_owned(), Value::String(description.to_owned()));
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

pub fn model_context_window_for_models(value: Option<&Value>, models: &[String]) -> Option<Value> {
    let model_ids = model_id_set(models);
    let entries = value.and_then(Value::as_object)?;
    let mut out = Map::new();
    for (raw_model, raw_window) in entries {
        let model = raw_model.trim();
        let valid = raw_window
            .as_f64()
            .is_some_and(|window| window.is_finite() && window > 0.0);
        if model.is_empty() || !valid || !model_ids.contains(model) {
            continue;
        }
        out.insert(model.to_owned(), raw_window.clone());
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

/// 模型输入类型默认值（仅文本）。
pub const DEFAULT_MODEL_INPUT_TYPES: [&str; 1] = ["text"];

const MODEL_INPUT_TYPE_VALUES: [&str; 3] = ["text", "image", "video"];

fn default_model_input_types() -> Vec<String> {
    DEFAULT_MODEL_INPUT_TYPES
        .iter()
        .map(|value| (*value).to_owned())
        .collect()
}

/// 输入类型归一：「文本」恒选（去重保序补回 text），与默认完全一致时 `None`。
pub fn normalize_model_input_types(value: Option<&Value>) -> Option<Vec<String>> {
    let mut types = vec!["text".to_owned()];
    if let Some(items) = value.and_then(Value::as_array) {
        for item in items {
            if let Some(text) = item.as_str()
                && MODEL_INPUT_TYPE_VALUES.contains(&text)
                && !types.iter().any(|existing| existing == text)
            {
                types.push(text.to_owned());
            }
        }
    }
    let same_as_default = types.len() == DEFAULT_MODEL_INPUT_TYPES.len()
        && types
            .iter()
            .zip(DEFAULT_MODEL_INPUT_TYPES.iter())
            .all(|(left, right)| left.as_str() == *right);
    if same_as_default { None } else { Some(types) }
}

pub fn model_input_types_for_models(value: Option<&Value>, models: &[String]) -> Option<Value> {
    let model_ids = model_id_set(models);
    let entries = value.and_then(Value::as_object)?;
    let mut out = Map::new();
    for (raw_model, raw_types) in entries {
        let model = raw_model.trim();
        if model.is_empty() || !model_ids.contains(model) || !raw_types.is_array() {
            continue;
        }
        if let Some(types) = normalize_model_input_types(Some(raw_types)) {
            out.insert(model.to_owned(), json!(types));
        }
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

/// 读模型的输入类型（缺省 = 仅文本）。
pub fn provider_model_input_types(provider: &GatewayProviderConfig, model: &str) -> Vec<String> {
    let raw = provider
        .model_input_types
        .as_ref()
        .and_then(|value| value.get(model))
        .filter(|value| value.as_array().is_some_and(|items| !items.is_empty()));
    let Some(raw_types) = raw else {
        return default_model_input_types();
    };
    normalize_model_input_types(Some(raw_types)).unwrap_or_else(default_model_input_types)
}

/// 模型输出类型默认值（仅文本）。
pub const DEFAULT_MODEL_OUTPUT_TYPES: [&str; 1] = ["text"];

const MODEL_OUTPUT_TYPE_VALUES: [&str; 5] = ["text", "image", "video", "audio", "vector"];

const MODEL_CAPABILITY_VALUES: [&str; 4] =
    ["toolCall", "reasoning", "structuredOutput", "streaming"];

/// 输出类型归一：等于默认值或为空 → `None`。
pub fn normalize_model_output_types(value: Option<&Value>) -> Option<Vec<String>> {
    let mut types: Vec<String> = Vec::new();
    if let Some(items) = value.and_then(Value::as_array) {
        for item in items {
            if let Some(text) = item.as_str()
                && MODEL_OUTPUT_TYPE_VALUES.contains(&text)
                && !types.iter().any(|existing| existing == text)
            {
                types.push(text.to_owned());
            }
        }
    }
    let same_as_default = types.len() == DEFAULT_MODEL_OUTPUT_TYPES.len()
        && types
            .iter()
            .zip(DEFAULT_MODEL_OUTPUT_TYPES.iter())
            .all(|(left, right)| left.as_str() == *right);
    if same_as_default || types.is_empty() {
        None
    } else {
        Some(types)
    }
}

pub fn normalize_model_capabilities(value: Option<&Value>) -> Option<Vec<String>> {
    let mut capabilities: Vec<String> = Vec::new();
    if let Some(items) = value.and_then(Value::as_array) {
        for item in items {
            if let Some(text) = item.as_str()
                && MODEL_CAPABILITY_VALUES.contains(&text)
                && !capabilities.iter().any(|existing| existing == text)
            {
                capabilities.push(text.to_owned());
            }
        }
    }
    (!capabilities.is_empty()).then_some(capabilities)
}

pub fn provider_model_output_types(metadata: Option<&Value>) -> Vec<String> {
    let raw = metadata
        .and_then(Value::as_object)
        .and_then(|map| map.get("outputTypes"));
    normalize_model_output_types(raw).unwrap_or_else(|| {
        DEFAULT_MODEL_OUTPUT_TYPES
            .iter()
            .map(|value| (*value).to_owned())
            .collect()
    })
}

pub fn provider_model_capabilities(metadata: Option<&Value>) -> Vec<String> {
    let raw = metadata
        .and_then(Value::as_object)
        .and_then(|map| map.get("capabilities"));
    normalize_model_capabilities(raw).unwrap_or_default()
}

/// 只 patch 输出类型/能力，保留已有其余元数据。
pub fn apply_provider_model_metadata_patch(
    metadata: Option<&Value>,
    patch: &Value,
) -> Option<Value> {
    let mut next: Map<String, Value> = metadata
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if let Some(patch_map) = patch.as_object() {
        if let Some(raw_output_types) = patch_map.get("outputTypes") {
            match normalize_model_output_types(Some(raw_output_types)) {
                Some(types) => {
                    next.insert("outputTypes".to_owned(), json!(types));
                }
                None => {
                    next.remove("outputTypes");
                }
            }
        }
        if let Some(raw_capabilities) = patch_map.get("capabilities") {
            match normalize_model_capabilities(Some(raw_capabilities)) {
                Some(capabilities) => {
                    next.insert("capabilities".to_owned(), json!(capabilities));
                }
                None => {
                    next.remove("capabilities");
                }
            }
        }
    }
    (!next.is_empty()).then_some(Value::Object(next))
}

pub fn model_max_output_tokens_for_models(
    value: Option<&Value>,
    models: &[String],
) -> Option<Value> {
    let model_ids = model_id_set(models);
    let entries = value.and_then(Value::as_object)?;
    let mut out = Map::new();
    for (raw_model, raw_tokens) in entries {
        let model = raw_model.trim();
        let valid = raw_tokens
            .as_f64()
            .is_some_and(|tokens| tokens.is_finite() && tokens > 0.0);
        if model.is_empty() || !valid || !model_ids.contains(model) {
            continue;
        }
        out.insert(model.to_owned(), raw_tokens.clone());
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

/// 模型行的聊天协议绑定（`modelWires[model]`）。
pub fn provider_model_chat_wire(
    provider: &GatewayProviderConfig,
    model: &str,
) -> Option<ProviderEndpointProtocol> {
    provider
        .model_wires
        .as_ref()
        .and_then(|value| value.get(model))
        .and_then(Value::as_str)
        .and_then(ProviderEndpointProtocol::parse)
}

/// 模型行的决策端点绑定与范围：`(绑定 wire, 是否被决策端点显式包含)`。
pub fn provider_model_decision_flags(
    provider: &GatewayProviderConfig,
    model: &str,
) -> (Option<ProviderEndpointProtocol>, bool) {
    let bound = provider
        .decision_model_wires
        .as_ref()
        .and_then(|value| value.get(model))
        .and_then(Value::as_str)
        .and_then(ProviderEndpointProtocol::parse);
    let in_scope = crate::provider_endpoints::provider_decision_scope(provider, model).explicit;
    (bound, in_scope)
}
