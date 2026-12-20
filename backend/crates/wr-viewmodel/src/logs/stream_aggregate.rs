//! 流式 SSE 载荷聚合（移植 `pages/home/shared/logs/stream-aggregate.ts`）。
//!
//! 忠实移植四协议聚合（OpenAI chat / OpenAI Responses / Anthropic / Gemini）、
//! 工具调用重映射、usage 合并与未知载荷回落。JS 对象键的插入顺序对输出
//! JSON 键序有影响，这里统一按 TS 赋值顺序插入 `serde_json::Map`（保留插入序）。

use std::collections::HashMap;

use serde_json::{Map, Value};

use crate::common::string_value;

use super::format::js_number_string;
use super::partial_json::parse_log_json;

type Record = Map<String, Value>;

const OPENAI_DELTA_TEXT_FIELDS: [&str; 8] = [
    "content",
    "output_text",
    "reasoning",
    "reasoning_content",
    "reasoning_text",
    "refusal",
    "text",
    "thinking",
];

/// `aggregateLogStreamPayloads`：聚合 SSE 载荷，并保留原始 `streamed_data`。
pub fn aggregate_log_stream_payloads(payloads: &[Value]) -> Record {
    let normalized_payloads = flatten_stream_payloads(payloads);
    let mut result = aggregate_known_stream_payloads(&normalized_payloads).unwrap_or_default();
    result.insert("streamed_data".to_owned(), Value::Array(payloads.to_vec()));
    result
}

/// `aggregateParsedStreamJson`：对已解析的 JSON 做一次流聚合（幂等安全：
/// 已聚合/非流式对象不再二次聚合）。
pub fn aggregate_parsed_stream_json(value: &Value) -> Value {
    if let Value::Array(items) = value {
        if let Some(aggregated) = aggregate_known_stream_payloads(&flatten_stream_payloads(items)) {
            let mut result = aggregated;
            result.insert("streamed_data".to_owned(), value.clone());
            return Value::Object(result);
        }
        return value.clone();
    }

    let Some(record) = value.as_object() else {
        return value.clone();
    };
    let Some(streamed_data) = record
        .get("streamed_data")
        .filter(|item| item.is_array())
        .cloned()
    else {
        return value.clone();
    };
    let streamed_items = streamed_data.as_array().map(Vec::as_slice).unwrap_or(&[]);
    let Some(aggregated) =
        aggregate_known_stream_payloads(&flatten_stream_payloads(streamed_items))
    else {
        return value.clone();
    };

    let mut result = aggregated;
    for (key, item) in record {
        if key == "streamed_data" {
            continue;
        }
        result.insert(key.clone(), item.clone());
    }
    result.insert("streamed_data".to_owned(), streamed_data);
    Value::Object(result)
}

fn flatten_stream_payloads(payloads: &[Value]) -> Vec<Value> {
    let mut flattened = Vec::new();
    for payload in payloads {
        if let Value::Array(items) = payload {
            flattened.extend(flatten_stream_payloads(items));
        } else {
            flattened.push(payload.clone());
        }
    }
    flattened
}

fn aggregate_known_stream_payloads(payloads: &[Value]) -> Option<Record> {
    aggregate_openai_stream_payloads(payloads)
        .or_else(|| aggregate_openai_responses_stream_payloads(payloads))
        .or_else(|| aggregate_anthropic_stream_payloads(payloads))
        .or_else(|| aggregate_gemini_stream_payloads(payloads))
}

fn field_string(record: &Record, key: &str) -> Option<String> {
    record.get(key).and_then(string_value)
}

fn as_record(value: Option<&Value>) -> Option<&Record> {
    value.and_then(Value::as_object)
}

/// JS `a ?? b ?? c`（跳过键缺失与 `null`）。
fn coalesce<'a>(record: &'a Record, keys: &[&str]) -> Option<&'a Value> {
    for key in keys {
        if let Some(value) = record.get(*key)
            && !value.is_null()
        {
            return Some(value);
        }
    }
    None
}

/// JS `{ ...target, ...source }`（覆盖值保留原键位，新键追加）。
fn spread_into(target: &mut Record, source: &Record) {
    for (key, value) in source {
        target.insert(key.clone(), value.clone());
    }
}

fn value_key(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => js_number_string(number),
        other => other.to_string(),
    }
}

/// `normalizeStreamIndex`：有限数字原样；非空字符串去空白；其余 `None`。
fn normalize_stream_index(value: Option<&Value>) -> Option<Value> {
    match value? {
        Value::Number(number) => number
            .as_f64()
            .filter(|value| value.is_finite())
            .map(|_| Value::Number(number.clone())),
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(Value::String(trimmed.to_owned()))
            }
        }
        _ => None,
    }
}

fn stream_index_key(value: Option<&Value>) -> Option<String> {
    normalize_stream_index(value).map(|index| value_key(&index))
}

fn push_text_part(parts: &mut Vec<(String, Vec<String>)>, key: &str, value: String) {
    if let Some((_, list)) = parts.iter_mut().find(|(existing, _)| existing == key) {
        list.push(value);
    } else {
        parts.push((key.to_owned(), vec![value]));
    }
}

fn set_delta_value(values: &mut Vec<(String, Value)>, key: &str, value: Value) {
    if let Some((_, existing)) = values.iter_mut().find(|(existing, _)| existing == key) {
        *existing = value;
    } else {
        values.push((key.to_owned(), value));
    }
}

// ---------------------------------------------------------------------------
// OpenAI chat completions 流
// ---------------------------------------------------------------------------

#[derive(Default)]
struct OpenAiStreamToolCallState {
    function_arguments_parts: Vec<String>,
    function_arguments_value: Option<Value>,
    function_name: Option<String>,
    id: Option<String>,
    index: Option<Value>,
    order: usize,
    r#type: Option<String>,
}

#[derive(Default)]
struct OpenAiStreamChoiceState {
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

fn aggregate_openai_stream_payloads(payloads: &[Value]) -> Option<Record> {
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

fn collect_openai_stream_choice(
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

fn collect_openai_delta(delta: &Record, state: &mut OpenAiStreamChoiceState) {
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

fn ensure_openai_stream_choice<'a>(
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

fn collect_openai_stream_function_call(value: &Value, state: &mut OpenAiStreamChoiceState) {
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

fn collect_openai_stream_tool_calls(value: &Value, state: &mut OpenAiStreamChoiceState) {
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

fn remap_openai_stream_tool_call(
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

fn ensure_openai_stream_tool_call<'a>(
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

fn format_openai_stream_choice(state: &OpenAiStreamChoiceState) -> Record {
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

fn format_openai_stream_choice_delta(state: &OpenAiStreamChoiceState) -> Record {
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

fn format_openai_stream_tool_calls(state: &OpenAiStreamChoiceState) -> Vec<Value> {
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

fn format_openai_stream_function_call(state: &OpenAiStreamChoiceState) -> Option<Record> {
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

fn normalize_openai_stream_object(value: Option<&str>) -> Option<String> {
    let value = value?;
    if value.is_empty() {
        return None;
    }
    Some(match value.strip_suffix(".chunk") {
        Some(stripped) => stripped.to_owned(),
        None => value.to_owned(),
    })
}

// ---------------------------------------------------------------------------
// OpenAI Responses 流
// ---------------------------------------------------------------------------

#[derive(Default)]
struct OpenAiResponseContentPartState {
    annotations: Option<Value>,
    extras: Record,
    order: usize,
    refusal_parts: Vec<String>,
    refusal_value: Option<String>,
    text_parts: Vec<String>,
    text_value: Option<String>,
    r#type: Option<String>,
}

#[derive(Default)]
struct OpenAiResponseItemState {
    arguments_parts: Vec<String>,
    arguments_value: Option<Value>,
    call_id: Option<String>,
    content: HashMap<String, OpenAiResponseContentPartState>,
    extras: Record,
    id: Option<String>,
    name: Option<String>,
    order: usize,
    output_index: Value,
    role: Option<String>,
    status: Option<String>,
    r#type: Option<String>,
}

fn aggregate_openai_responses_stream_payloads(payloads: &[Value]) -> Option<Record> {
    let mut output: HashMap<String, OpenAiResponseItemState> = HashMap::new();
    let mut response = Record::new();
    let mut saw_responses_event = false;

    for payload in payloads {
        let Some(record) = payload.as_object() else {
            continue;
        };

        let event_type = field_string(record, "type");
        let nested_response = record.get("response").and_then(Value::as_object);
        if event_type
            .as_deref()
            .is_some_and(|value| value.starts_with("response."))
            || nested_response.is_some()
        {
            saw_responses_event = true;
        }

        if let Some(nested_response) = nested_response {
            spread_into(&mut response, nested_response);
        }

        let Some(event_type) = event_type.as_deref() else {
            continue;
        };
        match event_type {
            "response.output_item.added" | "response.output_item.done" => {
                if let Some(item) = record.get("item") {
                    collect_openai_response_output_item(
                        item,
                        &mut output,
                        record.get("output_index"),
                    );
                }
                continue;
            }
            "response.content_part.added" | "response.content_part.done" => {
                if let Some(part) = record.get("part") {
                    collect_openai_response_content_part(
                        part,
                        &mut output,
                        record.get("output_index"),
                        record.get("content_index"),
                    );
                }
                continue;
            }
            "response.output_text.delta" | "response.refusal.delta" => {
                let part = ensure_openai_response_content_part(
                    &mut output,
                    record.get("output_index"),
                    record.get("content_index"),
                );
                if let Some(Value::String(delta)) = record.get("delta") {
                    if event_type == "response.refusal.delta" {
                        part.r#type = Some("refusal".to_owned());
                        part.refusal_parts.push(delta.clone());
                    } else {
                        if part.r#type.is_none() {
                            part.r#type = Some("output_text".to_owned());
                        }
                        part.text_parts.push(delta.clone());
                    }
                }
                continue;
            }
            "response.output_text.done" | "response.refusal.done" => {
                let part = ensure_openai_response_content_part(
                    &mut output,
                    record.get("output_index"),
                    record.get("content_index"),
                );
                if event_type == "response.refusal.done" {
                    part.r#type = Some("refusal".to_owned());
                    if let Some(Value::String(refusal)) = record.get("refusal") {
                        part.refusal_value = Some(refusal.clone());
                    }
                } else {
                    if part.r#type.is_none() {
                        part.r#type = Some("output_text".to_owned());
                    }
                    if let Some(Value::String(text)) = record.get("text") {
                        part.text_value = Some(text.clone());
                    }
                }
                continue;
            }
            "response.reasoning_text.delta" | "response.reasoning_summary_text.delta" => {
                let part = ensure_openai_response_content_part(
                    &mut output,
                    record.get("output_index"),
                    record.get("content_index"),
                );
                if let Some(Value::String(delta)) = record.get("delta") {
                    part.r#type = Some(if event_type == "response.reasoning_summary_text.delta" {
                        "summary_text".to_owned()
                    } else {
                        "reasoning_text".to_owned()
                    });
                    part.text_parts.push(delta.clone());
                }
                continue;
            }
            "response.reasoning_text.done" | "response.reasoning_summary_text.done" => {
                let part = ensure_openai_response_content_part(
                    &mut output,
                    record.get("output_index"),
                    record.get("content_index"),
                );
                part.r#type = Some(if event_type == "response.reasoning_summary_text.done" {
                    "summary_text".to_owned()
                } else {
                    "reasoning_text".to_owned()
                });
                if let Some(Value::String(text)) = record.get("text") {
                    part.text_value = Some(text.clone());
                }
                continue;
            }
            "response.function_call_arguments.delta" | "response.function_call_arguments.done" => {
                let item = ensure_openai_response_item(&mut output, record.get("output_index"));
                if item.r#type.is_none() {
                    item.r#type = Some("function_call".to_owned());
                }
                if let Some(Value::String(delta)) = record.get("delta") {
                    item.arguments_parts.push(delta.clone());
                }
                if let Some(Value::String(arguments)) = record.get("arguments") {
                    item.arguments_value = Some(Value::String(arguments.clone()));
                }
            }
            _ => {}
        }
    }

    if !saw_responses_event {
        return None;
    }

    let mut aggregated = response;
    if !aggregated.get("object").is_some_and(is_js_truthy) {
        aggregated.insert("object".to_owned(), Value::String("response".to_owned()));
    }
    let mut items: Vec<&OpenAiResponseItemState> = output.values().collect();
    items.sort_by_key(|item| item.order);
    let output_value = Value::Array(
        items
            .iter()
            .map(|item| Value::Object(format_openai_response_output_item(item)))
            .collect(),
    );
    let has_output = matches!(&output_value, Value::Array(items) if !items.is_empty());
    if has_output {
        aggregated.insert("output".to_owned(), output_value.clone());
    }
    let output_text = if has_output {
        collect_openai_response_output_text(Some(&output_value))
    } else {
        collect_openai_response_output_text(aggregated.get("output"))
    };
    if let Some(output_text) = output_text
        && !output_text.is_empty()
    {
        aggregated.insert("output_text".to_owned(), Value::String(output_text));
    }
    Some(aggregated)
}

fn is_js_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64().is_some_and(|value| value != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn ensure_openai_response_item<'a>(
    output: &'a mut HashMap<String, OpenAiResponseItemState>,
    raw_output_index: Option<&Value>,
) -> &'a mut OpenAiResponseItemState {
    let output_index = normalize_stream_index(raw_output_index)
        .unwrap_or_else(|| Value::from(output.len() as u64));
    let key = value_key(&output_index);
    let order = output.len();
    output
        .entry(key)
        .or_insert_with(|| OpenAiResponseItemState {
            order,
            output_index,
            ..Default::default()
        })
}

fn ensure_openai_response_content_part<'a>(
    output: &'a mut HashMap<String, OpenAiResponseItemState>,
    raw_output_index: Option<&Value>,
    raw_content_index: Option<&Value>,
) -> &'a mut OpenAiResponseContentPartState {
    let item = ensure_openai_response_item(output, raw_output_index);
    let order = item.content.len();
    let content_index =
        normalize_stream_index(raw_content_index).unwrap_or_else(|| Value::from(order as u64));
    let key = value_key(&content_index);
    item.content
        .entry(key)
        .or_insert_with(|| OpenAiResponseContentPartState {
            order,
            ..Default::default()
        })
}

fn collect_openai_response_output_item(
    value: &Value,
    output: &mut HashMap<String, OpenAiResponseItemState>,
    raw_output_index: Option<&Value>,
) {
    let Some(record) = value.as_object() else {
        return;
    };

    let item_output_index = record
        .get("output_index")
        .filter(|value| !value.is_null())
        .or(raw_output_index);
    let output_index = {
        let item = ensure_openai_response_item(output, item_output_index);
        if let Some(id) = field_string(record, "id") {
            item.id = Some(id);
        }
        if let Some(call_id) = field_string(record, "call_id") {
            item.call_id = Some(call_id);
        }
        if let Some(name) = field_string(record, "name") {
            item.name = Some(name);
        }
        if let Some(role) = field_string(record, "role") {
            item.role = Some(role);
        }
        if let Some(status) = field_string(record, "status") {
            item.status = Some(status);
        }
        if let Some(r#type) = field_string(record, "type") {
            item.r#type = Some(r#type);
        }
        for (key, item_value) in record {
            if matches!(
                key.as_str(),
                "arguments"
                    | "call_id"
                    | "content"
                    | "id"
                    | "name"
                    | "output_index"
                    | "role"
                    | "status"
                    | "type"
            ) {
                continue;
            }
            if !item_value.is_null() {
                item.extras.insert(key.clone(), item_value.clone());
            }
        }
        if let Some(arguments) = record.get("arguments")
            && !arguments.is_null()
        {
            item.arguments_value = Some(arguments.clone());
        }
        item.output_index.clone()
    };

    if let Some(Value::Array(parts)) = record.get("content") {
        for (index, part) in parts.iter().enumerate() {
            collect_openai_response_content_part(
                part,
                output,
                Some(&output_index),
                Some(&Value::from(index as u64)),
            );
        }
    }
}

fn collect_openai_response_content_part(
    value: &Value,
    output: &mut HashMap<String, OpenAiResponseItemState>,
    raw_output_index: Option<&Value>,
    raw_content_index: Option<&Value>,
) {
    let Some(record) = value.as_object() else {
        return;
    };

    let content_index = record
        .get("content_index")
        .filter(|value| !value.is_null())
        .or(raw_content_index);
    let part = ensure_openai_response_content_part(output, raw_output_index, content_index);
    if let Some(r#type) = field_string(record, "type") {
        part.r#type = Some(r#type);
    }
    if let Some(Value::String(text)) = record.get("text") {
        part.text_value = Some(text.clone());
    }
    if let Some(Value::String(refusal)) = record.get("refusal") {
        part.refusal_value = Some(refusal.clone());
    }
    if let Some(annotations) = record.get("annotations")
        && !annotations.is_null()
    {
        part.annotations = Some(annotations.clone());
    }
    for (key, part_value) in record {
        if matches!(
            key.as_str(),
            "annotations" | "content_index" | "refusal" | "text" | "type"
        ) {
            continue;
        }
        if !part_value.is_null() {
            part.extras.insert(key.clone(), part_value.clone());
        }
    }
}

fn format_openai_response_output_item(item: &OpenAiResponseItemState) -> Record {
    let mut value = Record::new();
    spread_into(&mut value, &item.extras);
    if let Some(id) = &item.id {
        value.insert("id".to_owned(), Value::String(id.clone()));
    }
    if let Some(r#type) = &item.r#type {
        value.insert("type".to_owned(), Value::String(r#type.clone()));
    }
    if let Some(status) = &item.status {
        value.insert("status".to_owned(), Value::String(status.clone()));
    }
    if let Some(role) = &item.role {
        value.insert("role".to_owned(), Value::String(role.clone()));
    }
    if let Some(call_id) = &item.call_id {
        value.insert("call_id".to_owned(), Value::String(call_id.clone()));
    }
    if let Some(name) = &item.name {
        value.insert("name".to_owned(), Value::String(name.clone()));
    }

    let mut parts: Vec<&OpenAiResponseContentPartState> = item.content.values().collect();
    parts.sort_by_key(|part| part.order);
    if !parts.is_empty() {
        value.insert(
            "content".to_owned(),
            Value::Array(
                parts
                    .iter()
                    .map(|part| Value::Object(format_openai_response_content_part(part)))
                    .collect(),
            ),
        );
    }
    if !item.arguments_parts.is_empty() {
        value.insert(
            "arguments".to_owned(),
            Value::String(item.arguments_parts.concat()),
        );
    } else if let Some(arguments) = &item.arguments_value {
        value.insert("arguments".to_owned(), arguments.clone());
    }
    value
}

fn format_openai_response_content_part(part: &OpenAiResponseContentPartState) -> Record {
    let mut value = Record::new();
    spread_into(&mut value, &part.extras);
    if let Some(r#type) = &part.r#type {
        value.insert("type".to_owned(), Value::String(r#type.clone()));
    }
    let text = part.text_value.clone().or_else(|| {
        if part.text_parts.is_empty() {
            None
        } else {
            Some(part.text_parts.concat())
        }
    });
    if let Some(text) = text {
        value.insert("text".to_owned(), Value::String(text));
    }
    let refusal = part.refusal_value.clone().or_else(|| {
        if part.refusal_parts.is_empty() {
            None
        } else {
            Some(part.refusal_parts.concat())
        }
    });
    if let Some(refusal) = refusal {
        value.insert("refusal".to_owned(), Value::String(refusal));
    }
    if let Some(annotations) = &part.annotations {
        value.insert("annotations".to_owned(), annotations.clone());
    }
    value
}

fn collect_openai_response_output_text(value: Option<&Value>) -> Option<String> {
    let value = value?;
    let Value::Array(items) = value else {
        return None;
    };
    let mut text_parts: Vec<String> = Vec::new();
    for item in items {
        let Some(record) = item.as_object() else {
            continue;
        };
        let Some(Value::Array(content)) = record.get("content") else {
            continue;
        };
        for part in content {
            let Some(part) = part.as_object() else {
                continue;
            };
            if field_string(part, "type").as_deref() == Some("output_text")
                && let Some(Value::String(text)) = part.get("text")
            {
                text_parts.push(text.clone());
            }
        }
    }
    Some(text_parts.concat())
}

// ---------------------------------------------------------------------------
// Anthropic 流
// ---------------------------------------------------------------------------

#[derive(Default)]
struct AnthropicStreamBlockState {
    extras: Record,
    id: Option<String>,
    input_json_parts: Vec<String>,
    input_value: Option<Value>,
    name: Option<String>,
    order: usize,
    signature: Option<String>,
    text_parts: Vec<String>,
    thinking_parts: Vec<String>,
    r#type: Option<String>,
}

const ANTHROPIC_EVENT_TYPES: [&str; 7] = [
    "content_block_delta",
    "content_block_start",
    "content_block_stop",
    "message_delta",
    "message_start",
    "message_stop",
    "ping",
];

fn aggregate_anthropic_stream_payloads(payloads: &[Value]) -> Option<Record> {
    let mut content: HashMap<String, AnthropicStreamBlockState> = HashMap::new();
    let mut message = Record::new();
    let mut saw_anthropic_event = false;
    let mut usage: Option<Record> = None;

    for payload in payloads {
        let Some(record) = payload.as_object() else {
            continue;
        };

        let event_type = field_string(record, "type");
        if event_type
            .as_deref()
            .is_some_and(|value| ANTHROPIC_EVENT_TYPES.contains(&value))
        {
            saw_anthropic_event = true;
        }

        match event_type.as_deref() {
            Some("message_start") => {
                if let Some(message_record) = record.get("message").and_then(Value::as_object) {
                    spread_into(&mut message, message_record);
                    if let Some(usage_record) =
                        message_record.get("usage").and_then(Value::as_object)
                    {
                        let target = usage.get_or_insert_with(Record::new);
                        spread_into(target, usage_record);
                    }
                    if let Some(Value::Array(blocks)) = message_record.get("content") {
                        for (index, block) in blocks.iter().enumerate() {
                            collect_anthropic_content_block_start(
                                &mut content,
                                block,
                                Some(&Value::from(index as u64)),
                            );
                        }
                    }
                }
                continue;
            }
            Some("content_block_start") => {
                if let Some(block) = record.get("content_block") {
                    collect_anthropic_content_block_start(&mut content, block, record.get("index"));
                }
                continue;
            }
            Some("content_block_delta") => {
                if let Some(delta) = record.get("delta").and_then(Value::as_object) {
                    collect_anthropic_content_block_delta(&mut content, delta, record.get("index"));
                }
                continue;
            }
            Some("message_delta") => {
                if let Some(delta) = record.get("delta").and_then(Value::as_object) {
                    spread_into(&mut message, delta);
                }
                if let Some(usage_record) = record.get("usage").and_then(Value::as_object) {
                    let target = usage.get_or_insert_with(Record::new);
                    spread_into(target, usage_record);
                }
            }
            _ => {}
        }
    }

    if !saw_anthropic_event {
        return None;
    }

    let mut aggregated = Record::new();
    spread_into(&mut aggregated, &message);
    let message_type = aggregated
        .get("type")
        .and_then(string_value)
        .unwrap_or_else(|| "message".to_owned());
    aggregated.insert("type".to_owned(), Value::String(message_type));
    let role = aggregated
        .get("role")
        .and_then(string_value)
        .unwrap_or_else(|| "assistant".to_owned());
    aggregated.insert("role".to_owned(), Value::String(role));

    let mut blocks: Vec<&AnthropicStreamBlockState> = content.values().collect();
    blocks.sort_by_key(|block| block.order);
    let formatted_blocks: Vec<Value> = blocks
        .iter()
        .map(|block| Value::Object(format_anthropic_content_block(block)))
        .collect();
    if !formatted_blocks.is_empty() {
        aggregated.insert("content".to_owned(), Value::Array(formatted_blocks));
    }
    if let Some(usage) = usage {
        aggregated.insert("usage".to_owned(), Value::Object(usage));
    }
    Some(aggregated)
}

fn ensure_anthropic_content_block<'a>(
    content: &'a mut HashMap<String, AnthropicStreamBlockState>,
    raw_index: Option<&Value>,
) -> &'a mut AnthropicStreamBlockState {
    let index =
        normalize_stream_index(raw_index).unwrap_or_else(|| Value::from(content.len() as u64));
    let key = value_key(&index);
    let order = content.len();
    content
        .entry(key)
        .or_insert_with(|| AnthropicStreamBlockState {
            order,
            ..Default::default()
        })
}

fn collect_anthropic_content_block_start(
    content: &mut HashMap<String, AnthropicStreamBlockState>,
    value: &Value,
    raw_index: Option<&Value>,
) {
    let Some(record) = value.as_object() else {
        return;
    };

    let block = ensure_anthropic_content_block(content, raw_index);
    if let Some(id) = field_string(record, "id") {
        block.id = Some(id);
    }
    if let Some(name) = field_string(record, "name") {
        block.name = Some(name);
    }
    if let Some(r#type) = field_string(record, "type") {
        block.r#type = Some(r#type);
    }
    if let Some(Value::String(text)) = record.get("text") {
        block.text_parts.push(text.clone());
    }
    if let Some(Value::String(thinking)) = record.get("thinking") {
        block.thinking_parts.push(thinking.clone());
    }
    if let Some(input) = record.get("input")
        && !input.is_null()
    {
        block.input_value = Some(input.clone());
    }
    for (key, block_value) in record {
        if matches!(
            key.as_str(),
            "id" | "input" | "name" | "text" | "thinking" | "type"
        ) {
            continue;
        }
        if !block_value.is_null() {
            block.extras.insert(key.clone(), block_value.clone());
        }
    }
}

fn collect_anthropic_content_block_delta(
    content: &mut HashMap<String, AnthropicStreamBlockState>,
    delta: &Record,
    raw_index: Option<&Value>,
) {
    let block = ensure_anthropic_content_block(content, raw_index);
    let delta_type = field_string(delta, "type");
    if delta_type.as_deref() == Some("text_delta")
        && let Some(Value::String(text)) = delta.get("text")
    {
        if block.r#type.is_none() {
            block.r#type = Some("text".to_owned());
        }
        block.text_parts.push(text.clone());
        return;
    }
    if delta_type.as_deref() == Some("thinking_delta")
        && let Some(Value::String(thinking)) = delta.get("thinking")
    {
        if block.r#type.is_none() {
            block.r#type = Some("thinking".to_owned());
        }
        block.thinking_parts.push(thinking.clone());
        return;
    }
    if delta_type.as_deref() == Some("input_json_delta")
        && let Some(Value::String(partial_json)) = delta.get("partial_json")
    {
        block.input_json_parts.push(partial_json.clone());
        return;
    }
    if delta_type.as_deref() == Some("signature_delta")
        && let Some(Value::String(signature)) = delta.get("signature")
    {
        block.signature = Some(signature.clone());
        return;
    }
    for (key, value) in delta {
        if key != "type" && !value.is_null() {
            block.extras.insert(key.clone(), value.clone());
        }
    }
}

fn format_anthropic_content_block(block: &AnthropicStreamBlockState) -> Record {
    let mut value = Record::new();
    spread_into(&mut value, &block.extras);
    let block_type = block.r#type.clone().unwrap_or_else(|| {
        if !block.input_json_parts.is_empty() || block.input_value.is_some() {
            "tool_use".to_owned()
        } else {
            "text".to_owned()
        }
    });
    value.insert("type".to_owned(), Value::String(block_type));
    if let Some(id) = &block.id {
        value.insert("id".to_owned(), Value::String(id.clone()));
    }
    if let Some(name) = &block.name {
        value.insert("name".to_owned(), Value::String(name.clone()));
    }
    if !block.text_parts.is_empty() {
        value.insert("text".to_owned(), Value::String(block.text_parts.concat()));
    }
    if !block.thinking_parts.is_empty() {
        value.insert(
            "thinking".to_owned(),
            Value::String(block.thinking_parts.concat()),
        );
    }
    if let Some(signature) = &block.signature {
        value.insert("signature".to_owned(), Value::String(signature.clone()));
    }
    if !block.input_json_parts.is_empty() {
        value.insert(
            "input".to_owned(),
            parse_json_like_text(&block.input_json_parts.concat()),
        );
    } else if let Some(input_value) = &block.input_value {
        value.insert("input".to_owned(), input_value.clone());
    }
    value
}

fn parse_json_like_text(value: &str) -> Value {
    let trimmed = value.trim();
    if trimmed.is_empty() || (!trimmed.starts_with('{') && !trimmed.starts_with('[')) {
        return Value::String(value.to_owned());
    }
    parse_log_json(trimmed).unwrap_or_else(|| Value::String(value.to_owned()))
}

// ---------------------------------------------------------------------------
// Gemini 流
// ---------------------------------------------------------------------------

#[derive(Default)]
struct GeminiPartState {
    extras: Record,
    text_parts: Vec<String>,
    order: usize,
}

#[derive(Default)]
struct GeminiCandidateState {
    content_role: Option<String>,
    extras: Record,
    finish_reason: Option<String>,
    index: Value,
    order: usize,
    parts: HashMap<String, GeminiPartState>,
}

fn aggregate_gemini_stream_payloads(payloads: &[Value]) -> Option<Record> {
    let mut candidates: HashMap<String, GeminiCandidateState> = HashMap::new();
    let mut saw_gemini_payload = false;
    let mut model_version: Option<String> = None;
    let mut prompt_feedback: Option<Value> = None;
    let mut response_id: Option<String> = None;
    let mut usage_metadata: Option<Value> = None;

    for payload in payloads {
        let Some(record) = payload.as_object() else {
            continue;
        };

        if record.get("candidates").is_some_and(Value::is_array)
            || record.get("usageMetadata").is_some_and(Value::is_object)
        {
            saw_gemini_payload = true;
        }
        if let Some(value) = field_string(record, "modelVersion") {
            model_version = Some(value);
        }
        if let Some(value) = field_string(record, "responseId") {
            response_id = Some(value);
        }
        if let Some(feedback) = record.get("promptFeedback")
            && !feedback.is_null()
        {
            prompt_feedback = Some(feedback.clone());
        }
        if let Some(metadata) = record.get("usageMetadata").and_then(Value::as_object) {
            usage_metadata = Some(Value::Object(metadata.clone()));
        }
        if let Some(Value::Array(candidate_items)) = record.get("candidates") {
            for (index, candidate) in candidate_items.iter().enumerate() {
                collect_gemini_candidate(&mut candidates, candidate, index);
            }
        }
    }

    if !saw_gemini_payload {
        return None;
    }

    let mut aggregated = Record::new();
    let mut states: Vec<&GeminiCandidateState> = candidates.values().collect();
    states.sort_by_key(|candidate| candidate.order);
    aggregated.insert(
        "candidates".to_owned(),
        Value::Array(
            states
                .iter()
                .map(|candidate| Value::Object(format_gemini_candidate(candidate)))
                .collect(),
        ),
    );
    if let Some(usage_metadata) = usage_metadata {
        aggregated.insert("usageMetadata".to_owned(), usage_metadata);
    }
    if let Some(model_version) = model_version {
        aggregated.insert("modelVersion".to_owned(), Value::String(model_version));
    }
    if let Some(response_id) = response_id {
        aggregated.insert("responseId".to_owned(), Value::String(response_id));
    }
    if let Some(prompt_feedback) = prompt_feedback {
        aggregated.insert("promptFeedback".to_owned(), prompt_feedback);
    }
    Some(aggregated)
}

fn ensure_gemini_candidate<'a>(
    candidates: &'a mut HashMap<String, GeminiCandidateState>,
    raw_index: Option<&Value>,
) -> &'a mut GeminiCandidateState {
    let index =
        normalize_stream_index(raw_index).unwrap_or_else(|| Value::from(candidates.len() as u64));
    let key = value_key(&index);
    let order = candidates.len();
    candidates
        .entry(key)
        .or_insert_with(|| GeminiCandidateState {
            index,
            order,
            ..Default::default()
        })
}

fn ensure_gemini_part<'a>(
    candidate: &'a mut GeminiCandidateState,
    raw_index: Option<&Value>,
) -> &'a mut GeminiPartState {
    let index = normalize_stream_index(raw_index)
        .unwrap_or_else(|| Value::from(candidate.parts.len() as u64));
    let key = value_key(&index);
    let order = candidate.parts.len();
    candidate
        .parts
        .entry(key)
        .or_insert_with(|| GeminiPartState {
            order,
            ..Default::default()
        })
}

fn collect_gemini_candidate(
    candidates: &mut HashMap<String, GeminiCandidateState>,
    value: &Value,
    fallback_index: usize,
) {
    let Some(record) = value.as_object() else {
        return;
    };

    let index_value = record
        .get("index")
        .filter(|value| !value.is_null())
        .cloned()
        .unwrap_or_else(|| Value::from(fallback_index as u64));
    let candidate = ensure_gemini_candidate(candidates, Some(&index_value));
    if let Some(finish_reason) = field_string(record, "finishReason") {
        candidate.finish_reason = Some(finish_reason);
    }
    if let Some(content) = record.get("content").and_then(Value::as_object) {
        if let Some(role) = field_string(content, "role") {
            candidate.content_role = Some(role);
        }
        if let Some(Value::Array(parts)) = content.get("parts") {
            for (index, part) in parts.iter().enumerate() {
                collect_gemini_part(candidate, part, Some(&Value::from(index as u64)));
            }
        }
    }
    for (key, candidate_value) in record {
        if matches!(key.as_str(), "content" | "finishReason" | "index") {
            continue;
        }
        if !candidate_value.is_null() {
            candidate
                .extras
                .insert(key.clone(), candidate_value.clone());
        }
    }
}

fn collect_gemini_part(
    candidate: &mut GeminiCandidateState,
    value: &Value,
    raw_index: Option<&Value>,
) {
    let Some(record) = value.as_object() else {
        return;
    };

    let part = ensure_gemini_part(candidate, raw_index);
    if let Some(Value::String(text)) = record.get("text") {
        part.text_parts.push(text.clone());
    }
    for (key, part_value) in record {
        if key == "text" {
            continue;
        }
        if !part_value.is_null() {
            part.extras.insert(key.clone(), part_value.clone());
        }
    }
}

fn format_gemini_candidate(candidate: &GeminiCandidateState) -> Record {
    let mut value = Record::new();
    spread_into(&mut value, &candidate.extras);
    value.insert("index".to_owned(), candidate.index.clone());
    let mut parts: Vec<&GeminiPartState> = candidate.parts.values().collect();
    parts.sort_by_key(|part| part.order);
    let formatted_parts: Vec<Value> = parts
        .iter()
        .map(|part| Value::Object(format_gemini_part(part)))
        .collect();
    if !formatted_parts.is_empty() || candidate.content_role.is_some() {
        let mut content = Record::new();
        content.insert("parts".to_owned(), Value::Array(formatted_parts));
        if let Some(role) = &candidate.content_role {
            content.insert("role".to_owned(), Value::String(role.clone()));
        }
        value.insert("content".to_owned(), Value::Object(content));
    }
    if let Some(finish_reason) = &candidate.finish_reason
        && !finish_reason.is_empty()
    {
        value.insert(
            "finishReason".to_owned(),
            Value::String(finish_reason.clone()),
        );
    }
    value
}

fn format_gemini_part(part: &GeminiPartState) -> Record {
    let mut value = Record::new();
    spread_into(&mut value, &part.extras);
    if !part.text_parts.is_empty() {
        value.insert("text".to_owned(), Value::String(part.text_parts.concat()));
    }
    value
}
