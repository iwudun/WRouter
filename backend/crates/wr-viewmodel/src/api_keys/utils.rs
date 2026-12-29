use super::*;

// ---------------------------------------------------------------------------
// JS 语义辅助
// ---------------------------------------------------------------------------

/// JS `String(value)` 的 JSON 值语义近似。
pub(super) fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => match number.as_i64() {
            Some(value) => value.to_string(),
            None => match number.as_u64() {
                Some(value) => value.to_string(),
                None => format!("{}", number.as_f64().unwrap_or(0.0)),
            },
        },
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Null => String::new(),
                other => js_string(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

pub(super) fn format_number_string(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{value:.0}")
    } else {
        format!("{value}")
    }
}

/// JS `new Date(value)` 的常见形态解析（返回毫秒时间戳）。
pub(super) fn parse_js_date_ms(value: &str) -> Option<i64> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(parsed) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(parsed.timestamp_millis());
    }
    for format in [
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M:%S",
    ] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(trimmed, format)
            && let Some(local) = Local.from_local_datetime(&naive).earliest()
        {
            return Some(local.timestamp_millis());
        }
    }
    // JS 纯日期串按 UTC 零点解析。
    if let Ok(date) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        && let Some(naive) = date.and_hms_opt(0, 0, 0)
    {
        return Some(Utc.from_utc_datetime(&naive).timestamp_millis());
    }
    None
}

/// 毫秒时间戳 → `toISOString` 形态（UTC、毫秒 3 位）。
pub(super) fn iso_from_ms(ms: i64) -> Option<String> {
    DateTime::<Utc>::from_timestamp_millis(ms)
        .map(|date| date.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
}

pub(super) fn now_iso_ms() -> String {
    iso_from_ms(Utc::now().timestamp_millis()).unwrap_or_default()
}

/// JS `toDatetimeLocalValue`：本地时间 `YYYY-MM-DDTHH:MM`。
pub(super) fn to_datetime_local_value(date: DateTime<Local>) -> String {
    date.naive_local().format("%Y-%m-%dT%H:%M").to_string()
}

pub(super) fn add_days(date: DateTime<Local>, days: i64) -> DateTime<Local> {
    date + chrono::Duration::days(days)
}

pub(super) fn datetime_local_value_from_iso(value: Option<&str>, now: DateTime<Local>) -> String {
    let Some(value) = value.filter(|text| !text.is_empty()) else {
        return to_datetime_local_value(add_days(now, 30));
    };
    match parse_js_date_ms(value).and_then(|ms| Local.timestamp_millis_opt(ms).single()) {
        Some(date) => to_datetime_local_value(date),
        None => to_datetime_local_value(add_days(now, 30)),
    }
}

// ---------------------------------------------------------------------------
// 掩码与随机生成
// ---------------------------------------------------------------------------

/// 解析密钥 IP 白名单输入（逗号/分号/空白分隔的 IP 或 CIDR）。
/// 非法项返回 `None`；空输入返回 `Some(vec![])`；重复项去重保序。
pub fn parse_allowed_ips(text: &str) -> Option<Vec<String>> {
    let mut result: Vec<String> = Vec::new();
    for token in text.split(|ch: char| ch == ',' || ch == ';' || ch.is_whitespace()) {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            continue;
        }
        crate::IpCidr::parse(trimmed)?;
        let value = trimmed.to_owned();
        if !result.contains(&value) {
            result.push(value);
        }
    }
    Some(result)
}

/// IP 白名单列表 → 输入框展示文本。
pub fn format_allowed_ips(ips: &[String]) -> String {
    ips.join(", ")
}

/// 密钥掩码（`maskApiKey`）：≤12 字符全掩；否则保留头 6 尾 4。
pub fn mask_api_key(value: &str) -> String {
    let trimmed = value.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 12 {
        return "****".to_owned();
    }
    let head: String = chars[..6].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}******{tail}")
}

pub(super) fn base64_url_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0] as u32;
        let second = chunk.get(1).copied().unwrap_or(0) as u32;
        let third = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (first << 16) | (second << 8) | third;
        out.push(ALPHABET[((triple >> 18) & 0x3f) as usize] as char);
        out.push(ALPHABET[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[((triple >> 6) & 0x3f) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(triple & 0x3f) as usize] as char);
        }
    }
    out
}

/// 随机 base64url 串（无填充）；随机源为 `uuid::Uuid::new_v4`（L11）。
pub(super) fn random_base64_url(byte_length: usize) -> String {
    let mut bytes = Vec::with_capacity(byte_length.max(16));
    while bytes.len() < byte_length {
        bytes.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    }
    bytes.truncate(byte_length);
    base64_url_encode(&bytes)
}

/// 生成路由密钥值（`sk-` + 24 字节 base64url）。
pub fn generate_api_key_value() -> String {
    format!("sk-{}", random_base64_url(24))
}

/// 生成路由密钥 id（`key_` + 9 字节 base64url）。
pub fn generate_api_key_id() -> String {
    format!("key_{}", random_base64_url(9))
}

/// 正整数（`positiveInteger`）：`Number(value)` 有限且 > 0 时截断为整数。
pub fn positive_integer(value: &Value) -> Option<i64> {
    let number = js_number(value);
    if number.is_finite() && number > 0.0 {
        Some(number.trunc() as i64)
    } else {
        None
    }
}

/// 正数（可带小数，`positiveNumber`）。
pub fn positive_number(value: &Value) -> Option<f64> {
    let number = js_number(value);
    if number.is_finite() && number > 0.0 {
        Some(number)
    } else {
        None
    }
}
