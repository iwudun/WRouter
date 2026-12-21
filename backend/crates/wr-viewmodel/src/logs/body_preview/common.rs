use super::*;

pub(super) fn number_value(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64().filter(|value| value.is_finite()),
        _ => None,
    }
}

/// `contentText`：字符串原样；数组逐项（字符串 / part.text / part.thinking /
/// 其余 compact JSON）换行拼接；其它非 null 值 pretty JSON。
pub fn content_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .map(|part| match part {
                Value::String(text) => text.clone(),
                Value::Object(record) => {
                    if let Some(Value::String(text)) = record.get("text") {
                        return text.clone();
                    }
                    if let Some(Value::String(thinking)) = record.get("thinking") {
                        return thinking.clone();
                    }
                    serde_json::to_string_pretty(part).unwrap_or_default()
                }
                other => serde_json::to_string(other).unwrap_or_default(),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Null => String::new(),
        other => serde_json::to_string_pretty(other).unwrap_or_default(),
    }
}

pub(super) fn content_text_with_default(
    record: Option<&Map<String, Value>>,
    keys: &[&str],
    default: Value,
) -> String {
    match coalesce_value(record, keys) {
        Some(value) => content_text(value),
        None => content_text(&default),
    }
}

pub(super) fn coalesce_value<'a>(
    record: Option<&'a Map<String, Value>>,
    keys: &[&str],
) -> Option<&'a Value> {
    let record = record?;
    for key in keys {
        if let Some(value) = record.get(*key)
            && !value.is_null()
        {
            return Some(value);
        }
    }
    None
}

/// 本文件 `stringField`：只要是字符串就返回（含空串），不做 trim。
pub(super) fn string_field(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_owned)
}
