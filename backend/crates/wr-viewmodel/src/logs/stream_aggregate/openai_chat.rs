use super::*;

// ---------------------------------------------------------------------------
// OpenAI chat completions 流
// ---------------------------------------------------------------------------

#[derive(Default)]
pub(super) struct OpenAiStreamToolCallState {
    function_arguments_parts: Vec<String>,
    function_arguments_value: Option<Value>,
    function_name: Option<String>,
    id: Option<String>,
    index: Option<Value>,
    order: usize,
    r#type: Option<String>,
}

#[derive(Default)]
pub(super) struct OpenAiStreamChoiceState {
    delta_text_parts: Vec<(String, Vec<String>)>,
    delta_values: Vec<(String, Value)>,
    finish_reason: Option<Value>,
    function_arguments_parts: Vec<String>,
    function_arguments_value: Option<Value>,
    function_name: Option<String>,
    index: Value,
    logprobs: Option<Value>,
    order: usize,
    role: Option<String>,
    tool_call_index_keys: HashMap<String, String>,
    tool_call_order: Vec<String>,
    tool_calls: HashMap<String, OpenAiStreamToolCallState>,
}

pub(super) fn aggregate_openai_stream_payloads(payloads: &[Value]) -> Option<Record> {
    let mut choices: HashMap<String, OpenAiStreamChoiceState> = HashMap::new();
    let mut created: Option<Value> = None;
    let mut id: Option<String> = None;
    let mut model: Option<String> = None;
    let mut object: Option<String> = None;
    let mut saw_choices = false;
    let mut service_tier: Option<String> = None;
    let mut system_fingerprint: Option<String> = None;
    let mut usage: Option<Value> = None;

    for payload in payloads {
        let Some(record) = payload.as_object() else {
            continue;
        };

        if id.is_none() {
            id = field_string(record, "id");
        }
        if model.is_none() {
            model = field_string(record, "model");
        }
        if object.is_none() {
            object = field_string(record, "object");
        }
        if service_tier.is_none() {
            service_tier = field_string(record, "service_tier");
        }
        if system_fingerprint.is_none() {
            system_fingerprint = field_string(record, "system_fingerprint");
        }
        if created.is_none()
            && let Some(Value::Number(number)) = record.get("created")
            && number.as_f64().is_some_and(f64::is_finite)
        {
            created = Some(Value::Number(number.clone()));
        }
        if let Some(Value::Object(usage_record)) = record.get("usage") {
            usage = Some(Value::Object(usage_record.clone()));
        }

        let Some(Value::Array(choice_items)) = record.get("choices") else {
            continue;
        };

        saw_choices = true;
        for (index, choice) in choice_items.iter().enumerate() {
            if let Some(choice_record) = choice.as_object() {
                collect_openai_stream_choice(choice_record, &mut choices, index);
            }
        }
    }

    if !saw_choices {
        return None;
    }

    let mut aggregated = Record::new();
    if let Some(id) = id {
        aggregated.insert("id".to_owned(), Value::String(id));
    }
    if let Some(normalized_object) = normalize_openai_stream_object(object.as_deref()) {
        aggregated.insert("object".to_owned(), Value::String(normalized_object));
    }
    if let Some(created) = created {
        aggregated.insert("created".to_owned(), created);
    }
    if let Some(model) = model {
        aggregated.insert("model".to_owned(), Value::String(model));
    }
    if let Some(system_fingerprint) = system_fingerprint {
        aggregated.insert(
            "system_fingerprint".to_owned(),
            Value::String(system_fingerprint),
        );
    }
    if let Some(service_tier) = service_tier {
        aggregated.insert("service_tier".to_owned(), Value::String(service_tier));
    }
    let mut states: Vec<&OpenAiStreamChoiceState> = choices.values().collect();
    states.sort_by_key(|state| state.order);
    aggregated.insert(
        "choices".to_owned(),
        Value::Array(
            states
                .iter()
                .map(|state| Value::Object(format_openai_stream_choice(state)))
                .collect(),
        ),
    );
    if let Some(usage) = usage {
        aggregated.insert("usage".to_owned(), usage);
    }
    Some(aggregated)
}

pub(super) fn collect_openai_stream_choice(
    choice: &Record,
    choices: &mut HashMap<String, OpenAiStreamChoiceState>,
    fallback_index: usize,
) {
    let index_value = choice.get("index");
    let key = stream_index_key(index_value).unwrap_or_else(|| format!("position:{fallback_index}"));
    let raw_index = index_value
        .filter(|value| !value.is_null())
        .cloned()
        .unwrap_or_else(|| Value::from(fallback_index as u64));

    let state = ensure_openai_stream_choice(choices, &key, &raw_index);

    if let Some(finish_reason) = choice.get("finish_reason")
        && !finish_reason.is_null()
    {
        state.finish_reason = Some(finish_reason.clone());
    }
    if let Some(logprobs) = choice.get("logprobs")
        && !logprobs.is_null()
    {
        state.logprobs = Some(logprobs.clone());
    }
    if let Some(Value::String(text)) = choice.get("text") {
        push_text_part(&mut state.delta_text_parts, "text", text.clone());
    }

    if let Some(delta) = as_record(choice.get("delta")) {
        collect_openai_delta(delta, state);
    }
    if let Some(message) = as_record(choice.get("message")) {
        collect_openai_delta(message, state);
    }
}

pub(super) fn collect_openai_delta(delta: &Record, state: &mut OpenAiStreamChoiceState) {
    if let Some(role) = field_string(delta, "role") {
        state.role = Some(role);
    }

    for (key, value) in delta {
        if key == "role" || key == "tool_calls" || key == "function_call" {
            continue;
        }
        if let Value::String(text) = value
            && OPENAI_DELTA_TEXT_FIELDS.contains(&key.as_str())
        {
            push_text_part(&mut state.delta_text_parts, key, text.clone());
            continue;
        }
        if !value.is_null() {
            set_delta_value(&mut state.delta_values, key, value.clone());
        }
    }

    if let Some(tool_calls) = delta.get("tool_calls") {
        collect_openai_stream_tool_calls(tool_calls, state);
    }
    if let Some(function_call) = delta.get("function_call") {
        collect_openai_stream_function_call(function_call, state);
    }
}

pub(super) fn ensure_openai_stream_choice<'a>(
    choices: &'a mut HashMap<String, OpenAiStreamChoiceState>,
    key: &str,
    raw_index: &Value,
) -> &'a mut OpenAiStreamChoiceState {
    let order = choices.len();
    let index =
        normalize_stream_index(Some(raw_index)).unwrap_or_else(|| Value::String(key.to_owned()));
    choices
        .entry(key.to_owned())
        .or_insert_with(|| OpenAiStreamChoiceState {
            index,
            order,
            ..Default::default()
        })
}

pub(super) fn collect_openai_stream_function_call(
    value: &Value,
    state: &mut OpenAiStreamChoiceState,
) {
    let Some(record) = value.as_object() else {
        return;
    };

    if let Some(name) = field_string(record, "name") {
        state.function_name = Some(name);
    }
    match coalesce(record, &["arguments", "parameters", "input"]) {
        Some(Value::String(arguments)) => {
            state.function_arguments_parts.push(arguments.clone());
        }
        Some(arguments) => state.function_arguments_value = Some(arguments.clone()),
        None => {}
    }
}

pub(super) fn collect_openai_stream_tool_calls(value: &Value, state: &mut OpenAiStreamChoiceState) {
    let Value::Array(items) = value else {
        return;
    };

    for (fallback_index, item) in items.iter().enumerate() {
        let Some(item) = item.as_object() else {
            continue;
        };

        let raw_index = normalize_stream_index(item.get("index"));
        let index_key = raw_index
            .as_ref()
            .map(|index| format!("index:{}", value_key(index)));
        let id = field_string(item, "id")
            .or_else(|| field_string(item, "call_id"))
            .or_else(|| field_string(item, "tool_call_id"));
        let mapped_key = index_key
            .as_ref()
            .and_then(|key| state.tool_call_index_keys.get(key).cloned());
        let mut key = if let Some(id) = &id {
            id.clone()
        } else if let Some(mapped_key) = mapped_key {
            mapped_key
        } else if let Some(index_key) = &index_key {
            index_key.clone()
        } else {
            format!("position:{fallback_index}")
        };

        if let (Some(id), Some(index_key)) = (&id, &index_key) {
            key = remap_openai_stream_tool_call(state, index_key, id);
        } else if let Some(index_key) = &index_key
            && !state.tool_call_index_keys.contains_key(index_key)
        {
            state
                .tool_call_index_keys
                .insert(index_key.clone(), key.clone());
        }

        let function_record = item.get("function").and_then(Value::as_object);
        let tool = ensure_openai_stream_tool_call(state, &key);
        if let Some(id) = id {
            tool.id = Some(id);
        }
        if let Some(raw_index) = raw_index {
            tool.index = Some(raw_index);
        }
        if let Some(r#type) = field_string(item, "type") {
            tool.r#type = Some(r#type);
        }
        let function_name = function_record
            .and_then(|record| field_string(record, "name"))
            .or_else(|| field_string(item, "name"));
        if let Some(function_name) = function_name {
            tool.function_name = Some(function_name);
        }
        if let Some(function_record) = function_record {
            match coalesce(function_record, &["arguments", "parameters", "input"]) {
                Some(Value::String(arguments)) => {
                    tool.function_arguments_parts.push(arguments.clone());
                }
                Some(arguments) => tool.function_arguments_value = Some(arguments.clone()),
                None => {}
            }
        }
    }
}

pub(super) fn remap_openai_stream_tool_call(
    state: &mut OpenAiStreamChoiceState,
    index_key: &str,
    id: &str,
) -> String {
    let current_key = state
        .tool_call_index_keys
        .get(index_key)
        .cloned()
        .unwrap_or_else(|| index_key.to_owned());
    state
        .tool_call_index_keys
        .insert(index_key.to_owned(), id.to_owned());
    if current_key == id || !state.tool_calls.contains_key(&current_key) {
        return id.to_owned();
    }

    if let Some(tool) = state.tool_calls.remove(&current_key) {
        state.tool_calls.insert(id.to_owned(), tool);
        if let Some(order_index) = state
            .tool_call_order
            .iter()
            .position(|key| key == &current_key)
        {
            state.tool_call_order[order_index] = id.to_owned();
        }
    }
    id.to_owned()
}

pub(super) fn ensure_openai_stream_tool_call<'a>(
    state: &'a mut OpenAiStreamChoiceState,
    key: &str,
) -> &'a mut OpenAiStreamToolCallState {
    let order = state.tool_call_order.len();
    if !state.tool_calls.contains_key(key) {
        state.tool_call_order.push(key.to_owned());
    }
    state
        .tool_calls
        .entry(key.to_owned())
        .or_insert_with(|| OpenAiStreamToolCallState {
            order,
            ..Default::default()
        })
}

pub(super) fn format_openai_stream_choice(state: &OpenAiStreamChoiceState) -> Record {
    let mut choice = Record::new();
    choice.insert("index".to_owned(), state.index.clone());
    choice.insert(
        "delta".to_owned(),
        Value::Object(format_openai_stream_choice_delta(state)),
    );
    if let Some(logprobs) = &state.logprobs {
        choice.insert("logprobs".to_owned(), logprobs.clone());
    }
    if let Some(finish_reason) = &state.finish_reason {
        choice.insert("finish_reason".to_owned(), finish_reason.clone());
    }
    choice
}

pub(super) fn format_openai_stream_choice_delta(state: &OpenAiStreamChoiceState) -> Record {
    let mut delta = Record::new();
    if let Some(role) = &state.role {
        delta.insert("role".to_owned(), Value::String(role.clone()));
    }
    for (key, parts) in &state.delta_text_parts {
        delta.insert(key.clone(), Value::String(parts.concat()));
    }
    for (key, value) in &state.delta_values {
        if !delta.contains_key(key) {
            delta.insert(key.clone(), value.clone());
        }
    }

    let tool_calls = format_openai_stream_tool_calls(state);
    if !tool_calls.is_empty() {
        delta.insert("tool_calls".to_owned(), Value::Array(tool_calls));
    }
    if let Some(function_call) = format_openai_stream_function_call(state) {
        delta.insert("function_call".to_owned(), Value::Object(function_call));
    }
    delta
}

pub(super) fn format_openai_stream_tool_calls(state: &OpenAiStreamChoiceState) -> Vec<Value> {
    let mut tools: Vec<&OpenAiStreamToolCallState> = state
        .tool_call_order
        .iter()
        .filter_map(|key| state.tool_calls.get(key))
        .collect();
    tools.sort_by_key(|tool| tool.order);
    tools
        .into_iter()
        .map(|tool| {
            let mut value = Record::new();
            if let Some(index) = &tool.index {
                value.insert("index".to_owned(), index.clone());
            }
            if let Some(id) = &tool.id {
                value.insert("id".to_owned(), Value::String(id.clone()));
            }
            if let Some(r#type) = &tool.r#type {
                value.insert("type".to_owned(), Value::String(r#type.clone()));
            }
            let mut function_record = Record::new();
            if let Some(name) = &tool.function_name {
                function_record.insert("name".to_owned(), Value::String(name.clone()));
            }
            if !tool.function_arguments_parts.is_empty() {
                function_record.insert(
                    "arguments".to_owned(),
                    Value::String(tool.function_arguments_parts.concat()),
                );
            } else if let Some(arguments) = &tool.function_arguments_value {
                function_record.insert("arguments".to_owned(), arguments.clone());
            }
            if !function_record.is_empty() {
                value.insert("function".to_owned(), Value::Object(function_record));
            }
            Value::Object(value)
        })
        .collect()
}

pub(super) fn format_openai_stream_function_call(
    state: &OpenAiStreamChoiceState,
) -> Option<Record> {
    let mut function_call = Record::new();
    if let Some(name) = &state.function_name {
        function_call.insert("name".to_owned(), Value::String(name.clone()));
    }
    if !state.function_arguments_parts.is_empty() {
        function_call.insert(
            "arguments".to_owned(),
            Value::String(state.function_arguments_parts.concat()),
        );
    } else if let Some(arguments) = &state.function_arguments_value {
        function_call.insert("arguments".to_owned(), arguments.clone());
    }
    if function_call.is_empty() {
        None
    } else {
        Some(function_call)
    }
}

pub(super) fn normalize_openai_stream_object(value: Option<&str>) -> Option<String> {
    let value = value?;
    if value.is_empty() {
        return None;
    }
    Some(match value.strip_suffix(".chunk") {
        Some(stripped) => stripped.to_owned(),
        None => value.to_owned(),
    })
}
