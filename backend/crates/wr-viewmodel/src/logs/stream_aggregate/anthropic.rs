use super::*;

// ---------------------------------------------------------------------------
// Anthropic 流
// ---------------------------------------------------------------------------

#[derive(Default)]
pub(super) struct AnthropicStreamBlockState {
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

pub(super) fn aggregate_anthropic_stream_payloads(payloads: &[Value]) -> Option<Record> {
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

pub(super) fn ensure_anthropic_content_block<'a>(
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

pub(super) fn collect_anthropic_content_block_start(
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

pub(super) fn collect_anthropic_content_block_delta(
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

pub(super) fn format_anthropic_content_block(block: &AnthropicStreamBlockState) -> Record {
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
