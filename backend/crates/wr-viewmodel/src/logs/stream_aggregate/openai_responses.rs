use super::*;

// ---------------------------------------------------------------------------
// OpenAI Responses 流
// ---------------------------------------------------------------------------

#[derive(Default)]
pub(super) struct OpenAiResponseContentPartState {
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
pub(super) struct OpenAiResponseItemState {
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

pub(super) fn aggregate_openai_responses_stream_payloads(payloads: &[Value]) -> Option<Record> {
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

pub(super) fn ensure_openai_response_item<'a>(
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

pub(super) fn ensure_openai_response_content_part<'a>(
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

pub(super) fn collect_openai_response_output_item(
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

pub(super) fn collect_openai_response_content_part(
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

pub(super) fn format_openai_response_output_item(item: &OpenAiResponseItemState) -> Record {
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

pub(super) fn format_openai_response_content_part(part: &OpenAiResponseContentPartState) -> Record {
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

pub(super) fn collect_openai_response_output_text(value: Option<&Value>) -> Option<String> {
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
