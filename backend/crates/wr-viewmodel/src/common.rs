//! 通用纯函数（移植 `pages/home/shared/common.ts` 的可移植部分）。

use serde_json::Value;

/// 是否为普通对象记录（`isPlainRecord`）。
pub fn is_plain_record(value: &Value) -> bool {
    value.is_object()
}

/// 去空白的非空字符串（`stringValue`）。
pub fn string_value(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// 供应商/模型选择器归一：`provider,model` → `provider/model`。
pub fn normalize_provider_model_selector(value: Option<&str>) -> String {
    let trimmed = value.map(str::trim).unwrap_or("");
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some(comma) = trimmed.find(',')
        && comma > 0
        && comma < trimmed.len() - 1
    {
        let provider = trimmed[..comma].trim();
        let model = trimmed[comma + 1..].trim();
        if !provider.is_empty() && !model.is_empty() {
            return format!("{provider}/{model}");
        }
    }
    trimmed.to_owned()
}

/// 去空白、去重保序（`uniqueStrings`）。
pub fn unique_strings<I, S>(values: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut seen = std::collections::HashSet::new();
    let mut result = Vec::new();
    for value in values {
        let item = value.as_ref().trim();
        if item.is_empty() || !seen.insert(item.to_owned()) {
            continue;
        }
        result.push(item.to_owned());
    }
    result
}

/// 新增条目的默认命名（`nextNumberedName`，20261129_02）：`base` + 递增编号。
///
/// 在现有名字里匹配「base + 可选空格 + 纯数字」，取最大编号 +1 —— 删除中间
/// 条目后不回收空号。base 末尾是 CJK 时编号直接拼接（「新增供应商1」），
/// 否则空格分隔（「New provider 1」）。
pub fn next_numbered_name<I, S>(names: I, base: &str) -> String
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let trimmed_base = base.trim();
    if trimmed_base.is_empty() {
        return String::new();
    }
    let ends_with_cjk = trimmed_base
        .chars()
        .last()
        .is_some_and(|ch| ('\u{3400}'..='\u{9fff}').contains(&ch));
    let separator = if ends_with_cjk { "" } else { " " };
    let prefix = format!("{trimmed_base}{separator}");
    let prefix_key = prefix.to_lowercase();
    let mut max = 0usize;
    for raw in names {
        let name = raw.as_ref().trim().to_lowercase();
        let Some(suffix) = name.strip_prefix(&prefix_key) else {
            continue;
        };
        if !suffix.is_empty()
            && suffix.bytes().all(|byte| byte.is_ascii_digit())
            && let Ok(number) = suffix.parse::<usize>()
        {
            max = max.max(number);
        }
    }
    format!("{prefix}{}", max + 1)
}

pub fn is_mac_platform(platform: &str) -> bool {
    let normalized = platform.to_lowercase();
    normalized == "darwin" || normalized.contains("mac")
}

pub fn is_windows_platform(platform: &str) -> bool {
    platform.to_lowercase().contains("win")
}

/// 是否回环主机名（仅本机可访问）。
pub fn is_loopback_host(host: &str) -> bool {
    let trimmed = host.trim();
    let trimmed = trimmed.strip_prefix('[').unwrap_or(trimmed);
    let trimmed = trimmed.strip_suffix(']').unwrap_or(trimmed);
    let normalized = trimmed.to_lowercase();
    matches!(normalized.as_str(), "localhost" | "127.0.0.1" | "::1")
}

/// 展示用网关端点：通配绑定（`0.0.0.0` / `[::]`）回落到本机回环，
/// 避免把不可用的 `http://0.0.0.0:3460` 当成客户端地址展示。
pub fn normalize_display_endpoint(endpoint: &str) -> String {
    let Some((scheme, rest)) = endpoint.split_once("://") else {
        return endpoint.to_owned();
    };
    let scheme_lower = scheme.to_lowercase();
    if scheme_lower != "http" && scheme_lower != "https" {
        return endpoint.to_owned();
    }
    let after_ok =
        |suffix: &str| suffix.is_empty() || suffix.starts_with(':') || suffix.starts_with('/');
    if let Some(suffix) = rest.strip_prefix("0.0.0.0")
        && after_ok(suffix)
    {
        return format!("{scheme}://127.0.0.1{suffix}");
    }
    if let Some(suffix) = rest.strip_prefix("[::]")
        && after_ok(suffix)
    {
        return format!("{scheme}://127.0.0.1{suffix}");
    }
    endpoint.to_owned()
}

/// 主题偏好归一（`normalizeThemePreference`）：只接受 light / dark / system，
/// 其余（含缺失）回落 system。
pub fn normalize_theme_preference(value: Option<&Value>) -> &'static str {
    match value.and_then(Value::as_str) {
        Some("light") => "light",
        Some("dark") => "dark",
        _ => "system",
    }
}

pub fn format_system_option(label: &str, value: &str) -> String {
    format!("{label} ({value})")
}

/// 可编辑 JSON 文本（`formatEditableJson`，键序保持插入序）。
pub fn format_editable_json(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

/// `clampNumber`：把数值夹到 `[min, max]`。
pub fn clamp_number(value: f64, min: f64, max: f64) -> f64 {
    max.min(min.max(value))
}

pub(crate) const BASE36_ALPHABET: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// 非负整数按 base36（0-9a-z）编码。
pub(crate) fn base36(mut value: u64) -> String {
    if value == 0 {
        return "0".to_owned();
    }
    let mut digits = Vec::new();
    while value > 0 {
        digits.push(BASE36_ALPHABET[(value % 36) as usize] as char);
        value /= 36;
    }
    digits.iter().rev().collect()
}

/// 由 UUID 字节派生指定长度的 base36 随机串。
pub(crate) fn random_base36(length: usize) -> String {
    let bytes = uuid::Uuid::new_v4().into_bytes();
    (0..length)
        .map(|index| BASE36_ALPHABET[(bytes[index % bytes.len()] as usize) % 36] as char)
        .collect()
}

/// JS `Number(value)` 的 JSON 值语义近似。
pub(crate) fn js_number(value: &Value) -> f64 {
    match value {
        Value::Null => 0.0,
        Value::Bool(flag) => {
            if *flag {
                1.0
            } else {
                0.0
            }
        }
        Value::Number(number) => number.as_f64().unwrap_or(f64::NAN),
        Value::String(text) => js_number_str(text),
        Value::Array(items) => {
            if items.is_empty() {
                0.0
            } else if items.len() == 1 {
                js_number(&items[0])
            } else {
                f64::NAN
            }
        }
        Value::Object(_) => f64::NAN,
    }
}

/// JS `Number("...")` 的字符串解析近似（空白串按 0，非法按 NaN）。
pub(crate) fn js_number_str(text: &str) -> f64 {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        0.0
    } else {
        trimmed.parse::<f64>().unwrap_or(f64::NAN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn next_numbered_name_appends_or_spaces_by_cjk_tail() {
        assert_eq!(
            next_numbered_name(Vec::<String>::new(), "新增供应商"),
            "新增供应商1"
        );
        assert_eq!(
            next_numbered_name(["新增供应商1", "新增供应商2"], "新增供应商"),
            "新增供应商3"
        );
        assert_eq!(
            next_numbered_name(["新增供应商2"], "新增供应商"),
            "新增供应商3"
        );
        assert_eq!(
            next_numbered_name(Vec::<String>::new(), "New provider"),
            "New provider 1"
        );
        assert_eq!(
            next_numbered_name(["New provider 1", "New provider 2"], "New provider"),
            "New provider 3"
        );
        assert_eq!(
            next_numbered_name(["new provider 2"], "New provider"),
            "New provider 3"
        );
        assert_eq!(
            next_numbered_name(["新增供应商价格", "新增供应商"], "新增供应商"),
            "新增供应商1"
        );
        assert_eq!(next_numbered_name(["x"], "  "), "");
    }

    #[test]
    fn loopback_and_display_endpoint() {
        assert!(is_loopback_host("localhost"));
        assert!(is_loopback_host(" 127.0.0.1 "));
        assert!(is_loopback_host("[::1]"));
        assert!(!is_loopback_host("0.0.0.0"));
        assert!(!is_loopback_host("192.168.1.10"));
        assert_eq!(
            normalize_display_endpoint("http://0.0.0.0:3460"),
            "http://127.0.0.1:3460"
        );
        assert_eq!(
            normalize_display_endpoint("https://[::]:443/v1"),
            "https://127.0.0.1:443/v1"
        );
        assert_eq!(
            normalize_display_endpoint("http://0.0.0.0"),
            "http://127.0.0.1"
        );
        assert_eq!(
            normalize_display_endpoint("http://192.168.1.5:3460"),
            "http://192.168.1.5:3460"
        );
    }

    #[test]
    fn selector_and_string_helpers() {
        assert_eq!(normalize_provider_model_selector(Some(" p , m ")), "p/m");
        assert_eq!(normalize_provider_model_selector(Some(",m")), ",m");
        assert_eq!(normalize_provider_model_selector(Some("")), "");
        assert_eq!(string_value(&json!("  hi ")), Some("hi".to_owned()));
        assert_eq!(string_value(&json!("   ")), None);
        assert_eq!(unique_strings([" a ", "a", "", "b"]), vec!["a", "b"]);
    }

    #[test]
    fn theme_preference_defaults_to_system() {
        assert_eq!(normalize_theme_preference(Some(&json!("dark"))), "dark");
        assert_eq!(normalize_theme_preference(Some(&json!("light"))), "light");
        assert_eq!(normalize_theme_preference(Some(&json!("system"))), "system");
        assert_eq!(normalize_theme_preference(Some(&json!("nope"))), "system");
        assert_eq!(normalize_theme_preference(None), "system");
    }

    #[test]
    fn base36_and_random_ids() {
        assert_eq!(base36(0), "0");
        assert_eq!(base36(35), "z");
        assert_eq!(base36(36), "10");
        assert_eq!(base36(1295), "zz");
        assert_eq!(random_base36(0), "");
        let id = random_base36(12);
        assert_eq!(id.len(), 12);
        assert!(
            id.chars()
                .all(|ch| ch.is_ascii_digit() || ch.is_ascii_lowercase())
        );
        assert_ne!(random_base36(12), random_base36(12));
    }

    #[test]
    fn js_number_semantics() {
        assert_eq!(js_number_str(" 2.5 "), 2.5);
        assert_eq!(js_number_str(""), 0.0);
        assert!(js_number_str("abc").is_nan());
        assert_eq!(js_number(&json!(null)), 0.0);
        assert_eq!(js_number(&json!(true)), 1.0);
        assert_eq!(js_number(&json!([])), 0.0);
        assert_eq!(js_number(&json!(["2"])), 2.0);
        assert!(js_number(&json!([1, 2])).is_nan());
        assert!(js_number(&json!({"a": 1})).is_nan());
    }
}
