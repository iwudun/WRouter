//! 日志页共享的请求头辅助（移植 `pages/home/shared/network.ts` 的可移植部分）。
//!
//! 耗时与字节格式化已收敛进 [`crate::format`]（L12），不再在此重复实现。

use serde_json::Value;

/// 把请求头对象展开为 `(展示名, 展示值)` 列表（保序）；数组值以 `", "` 连接。
pub fn network_header_rows(headers: &serde_json::Map<String, Value>) -> Vec<(String, String)> {
    headers
        .iter()
        .map(|(key, value)| {
            let text = match value {
                Value::Array(items) => items
                    .iter()
                    .map(|item| {
                        item.as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| item.to_string())
                    })
                    .collect::<Vec<_>>()
                    .join(", "),
                Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            (format_header_name(key), text)
        })
        .collect()
}

/// `content-type` → `Content-Type`（按 `-` 分段的逐段首字母大写）。
pub fn format_header_name(value: &str) -> String {
    value
        .split('-')
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join("-")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn header_name_title_cases_segments() {
        assert_eq!(format_header_name("content-type"), "Content-Type");
        assert_eq!(format_header_name("x-goog-api-key"), "X-Goog-Api-Key");
        assert_eq!(format_header_name("--a"), "--A");
    }

    #[test]
    fn header_rows_keep_order_and_join_arrays() {
        let mut headers = serde_json::Map::new();
        headers.insert("x-test".to_owned(), json!(["a", "b"]));
        headers.insert("content-type".to_owned(), json!("application/json"));
        let rows = network_header_rows(&headers);
        assert_eq!(
            rows,
            vec![
                ("X-Test".to_owned(), "a, b".to_owned()),
                ("Content-Type".to_owned(), "application/json".to_owned()),
            ]
        );
    }
}
