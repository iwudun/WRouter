use super::*;

// ---------------------------------------------------------------------------
// Gemini 流
// ---------------------------------------------------------------------------

#[derive(Default)]
pub(super) struct GeminiPartState {
    extras: Record,
    text_parts: Vec<String>,
    order: usize,
}

#[derive(Default)]
pub(super) struct GeminiCandidateState {
    content_role: Option<String>,
    extras: Record,
    finish_reason: Option<String>,
    index: Value,
    order: usize,
    parts: HashMap<String, GeminiPartState>,
}

pub(super) fn aggregate_gemini_stream_payloads(payloads: &[Value]) -> Option<Record> {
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

pub(super) fn ensure_gemini_candidate<'a>(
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

pub(super) fn ensure_gemini_part<'a>(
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

pub(super) fn collect_gemini_candidate(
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

pub(super) fn collect_gemini_part(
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

pub(super) fn format_gemini_candidate(candidate: &GeminiCandidateState) -> Record {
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

pub(super) fn format_gemini_part(part: &GeminiPartState) -> Record {
    let mut value = Record::new();
    spread_into(&mut value, &part.extras);
    if !part.text_parts.is_empty() {
        value.insert("text".to_owned(), Value::String(part.text_parts.concat()));
    }
    value
}
