use super::*;

pub(super) fn field_string(record: &Record, key: &str) -> Option<String> {
    record.get(key).and_then(string_value)
}

pub(super) fn as_record(value: Option<&Value>) -> Option<&Record> {
    value.and_then(Value::as_object)
}

/// JS `a ?? b ?? c`（跳过键缺失与 `null`）。
pub(super) fn coalesce<'a>(record: &'a Record, keys: &[&str]) -> Option<&'a Value> {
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
pub(super) fn spread_into(target: &mut Record, source: &Record) {
    for (key, value) in source {
        target.insert(key.clone(), value.clone());
    }
}

pub(super) fn value_key(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => js_number_string(number),
        other => other.to_string(),
    }
}

/// `normalizeStreamIndex`：有限数字原样；非空字符串去空白；其余 `None`。
pub(super) fn normalize_stream_index(value: Option<&Value>) -> Option<Value> {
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

pub(super) fn stream_index_key(value: Option<&Value>) -> Option<String> {
    normalize_stream_index(value).map(|index| value_key(&index))
}

pub(super) fn push_text_part(parts: &mut Vec<(String, Vec<String>)>, key: &str, value: String) {
    if let Some((_, list)) = parts.iter_mut().find(|(existing, _)| existing == key) {
        list.push(value);
    } else {
        parts.push((key.to_owned(), vec![value]));
    }
}

pub(super) fn set_delta_value(values: &mut Vec<(String, Value)>, key: &str, value: Value) {
    if let Some((_, existing)) = values.iter_mut().find(|(existing, _)| existing == key) {
        *existing = value;
    } else {
        values.push((key.to_owned(), value));
    }
}

pub(super) fn is_js_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64().is_some_and(|value| value != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

pub(super) fn parse_json_like_text(value: &str) -> Value {
    let trimmed = value.trim();
    if trimmed.is_empty() || (!trimmed.starts_with('{') && !trimmed.starts_with('[')) {
        return Value::String(value.to_owned());
    }
    parse_log_json(trimmed).unwrap_or_else(|| Value::String(value.to_owned()))
}
