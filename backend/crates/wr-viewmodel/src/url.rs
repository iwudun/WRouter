//! 供应商 Base URL / 端点 URL 归一（移植 `lib/url.ts`）。
//!
//! 决策（20261014_01）：`base` 模式按所选 API 格式自动拼接端点路径；
//! `full` 模式原样调用。本模块的输出与后端 `protocol::endpoint` 同口径。

use regex::Regex;
use url::Url;

use crate::dto::providers::{GatewayChatProtocol, ProviderEndpointProtocol, ProviderUrlMode};

/// 各聊天 wire 的完整端点路径后缀（`PROVIDER_PROTOCOL_ENDPOINT_SUFFIXES`）。
pub fn protocol_endpoint_suffixes(protocol: ProviderEndpointProtocol) -> &'static [&'static str] {
    match protocol {
        ProviderEndpointProtocol::AnthropicMessages => &["/v1/messages", "/messages"],
        ProviderEndpointProtocol::GeminiGenerateContent => &[],
        ProviderEndpointProtocol::GeminiInteractions => {
            &["/v1/interactions", "/v1beta/interactions", "/interactions"]
        }
        ProviderEndpointProtocol::OpenAiChatCompletions => {
            &["/v1/chat/completions", "/chat/completions"]
        }
        ProviderEndpointProtocol::OpenAiResponses => &["/v1/responses", "/responses"],
        ProviderEndpointProtocol::OpenAiDecisions | ProviderEndpointProtocol::SystemOne => &[],
    }
}

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("内置正则必须可编译")
}

/// 去 query/fragment（`value.replace(/[?#].*$/, "")`）。
fn strip_query_fragment(value: &str) -> String {
    match value.find(['?', '#']) {
        Some(index) => value[..index].to_owned(),
        None => value.to_owned(),
    }
}

/// 去尾部斜杠（`value.replace(/\/+$/, "")`）。
fn strip_trailing_slashes(value: &str) -> String {
    value.trim_end_matches('/').to_owned()
}

/// 该 base URL 是否已经带着所选协议的完整端点路径（大小写不敏感，容忍尾斜杠）。
pub fn provider_base_url_ends_with_protocol_endpoint(
    base_url: &str,
    protocol: impl Into<GatewayChatProtocol>,
) -> bool {
    let protocol = protocol.into();
    let value = strip_trailing_slashes(&strip_query_fragment(base_url.trim())).to_lowercase();
    protocol_endpoint_suffixes(protocol)
        .iter()
        .any(|suffix| value.ends_with(&suffix.to_lowercase()))
}

fn compact_provider_url(url: &Url) -> String {
    let value = url.to_string();
    value.strip_suffix('/').unwrap_or(&value).to_owned()
}

/// `providerUrlWithDefaultScheme`：无 scheme 时按主机形态补 http/https。
pub fn provider_url_with_default_scheme(value: &str) -> String {
    if regex(r"(?i)^[a-z][a-z0-9+.-]*://").is_match(value) {
        return value.to_owned();
    }
    if regex(r"(?i)^(localhost|127\.|0\.0\.0\.0|\[::1\])").is_match(value) {
        return format!("http://{value}");
    }
    format!("https://{value}")
}

fn strip_provider_endpoint_path(pathname: &str) -> String {
    let trimmed = pathname.trim_end_matches('/');
    let pathname_without_slash = if trimmed.is_empty() { "/" } else { trimmed };
    let rules: [(&str, &str); 15] = [
        (r"(?i)/v1/chat/completions$", "/v1"),
        (r"(?i)/chat/completions$", ""),
        (r"(?i)/v1/responses$", "/v1"),
        (r"(?i)/responses$", ""),
        (r"(?i)/v1/messages$", "/v1"),
        (r"(?i)/messages$", ""),
        (
            r"(?i)/v1beta/models/[^/]+:(generateContent|streamGenerateContent)$",
            "/v1beta",
        ),
        (
            r"(?i)/v1/models/[^/]+:(generateContent|streamGenerateContent)$",
            "/v1",
        ),
        (
            r"(?i)/v1beta/interactions(?:/[^/]+(?:/cancel)?)?$",
            "/v1beta",
        ),
        (r"(?i)/v1/interactions(?:/[^/]+(?:/cancel)?)?$", "/v1"),
        (r"(?i)/interactions(?:/[^/]+(?:/cancel)?)?$", ""),
        (r"(?i)/v1beta/models$", "/v1beta"),
        (r"(?i)/v1/models$", "/v1"),
        (r"(?i)/models$", ""),
        // 占位项，保证数组长度固定便于逐条构造。
        (r"$^", ""),
    ];
    for (pattern, replacement) in rules {
        let re = regex(pattern);
        if re.is_match(pathname_without_slash) {
            let next = re.replace(pathname_without_slash, replacement);
            return if next.is_empty() {
                "/".to_owned()
            } else {
                next.into_owned()
            };
        }
    }
    pathname_without_slash.to_owned()
}

fn strip_provider_api_version(value: &str) -> String {
    let Ok(mut url) = Url::parse(value) else {
        return value.to_owned();
    };
    let re = regex(r"(?i)/(v1|v1beta)$");
    let replaced = re.replace(url.path(), "").into_owned();
    let path = if replaced.is_empty() {
        "/".to_owned()
    } else {
        replaced
    };
    url.set_path(&path);
    compact_provider_url(&url)
}

fn strip_nested_provider_api_version(pathname: &str) -> String {
    let re = regex(r"(?i)(/v[0-9][a-z0-9-]*)/v1$");
    let replaced = re.replace(pathname, "${1}").into_owned();
    if replaced.is_empty() {
        "/".to_owned()
    } else {
        replaced
    }
}

fn unique_provider_urls(values: Vec<String>) -> Vec<String> {
    let mut result = Vec::new();
    for value in values {
        if !result.contains(&value) {
            result.push(value);
        }
    }
    result
}

fn should_probe_openai_v1_fallback(value: &str) -> bool {
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    let pathname = url.path().trim_end_matches('/');
    !regex(r"(?i)/v[0-9][a-z0-9-]*$").is_match(pathname)
}

fn should_probe_anthropic_prefix_fallback(value: &str) -> bool {
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    !url.path()
        .split('/')
        .map(|segment| segment.trim().to_lowercase())
        .filter(|segment| !segment.is_empty())
        .any(|segment| segment == "anthropic")
}

fn ensure_provider_api_version(value: &str, version: &str) -> String {
    let Ok(mut url) = Url::parse(value) else {
        return value.to_owned();
    };
    let pathname = url.path().trim_end_matches('/').to_owned();
    let has_version = regex(&format!(r"(?i)/{version}$")).is_match(&pathname);
    if has_version {
        return compact_provider_url(&url);
    }
    let next = format!("{pathname}/{version}");
    let collapsed = regex(r"/{2,}").replace_all(&next, "/").into_owned();
    url.set_path(&collapsed);
    compact_provider_url(&url)
}

fn append_provider_path_segment(value: &str, segment: &str) -> String {
    let Ok(mut url) = Url::parse(value) else {
        return value.to_owned();
    };
    let pathname = url.path().trim_end_matches('/').to_owned();
    let next = format!("{pathname}/{segment}");
    let collapsed = regex(r"/{2,}").replace_all(&next, "/").into_owned();
    url.set_path(&collapsed);
    compact_provider_url(&url)
}

struct ParsedProviderBaseUrl {
    anthropic_base_url: String,
    anthropic_base_url_candidates: Vec<String>,
    gemini_base_url: String,
    normalized_input_base_url: String,
    openai_base_url: String,
    openai_base_url_candidates: Vec<String>,
    root_base_url: String,
}

fn parse_provider_base_url(value: &str) -> Option<ParsedProviderBaseUrl> {
    let raw = value.trim();
    if raw.is_empty() {
        return None;
    }
    let mut url = Url::parse(&provider_url_with_default_scheme(raw)).ok()?;
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.set_fragment(None);
    url.set_query(None);
    let stripped = strip_provider_endpoint_path(url.path());
    let stripped = strip_nested_provider_api_version(&stripped);
    url.set_path(&stripped);

    let normalized_input_base_url = compact_provider_url(&url);
    let root_base_url = strip_provider_api_version(&normalized_input_base_url);
    let anthropic_base_url = root_base_url.clone();
    let anthropic_base_url_candidates =
        if should_probe_anthropic_prefix_fallback(&anthropic_base_url) {
            unique_provider_urls(vec![
                anthropic_base_url.clone(),
                append_provider_path_segment(&anthropic_base_url, "anthropic"),
            ])
        } else {
            vec![anthropic_base_url.clone()]
        };
    let openai_base_url = normalized_input_base_url.clone();
    let openai_base_url_candidates = if should_probe_openai_v1_fallback(&openai_base_url) {
        unique_provider_urls(vec![
            openai_base_url.clone(),
            ensure_provider_api_version(&root_base_url, "v1"),
        ])
    } else {
        vec![openai_base_url.clone()]
    };

    Some(ParsedProviderBaseUrl {
        anthropic_base_url,
        anthropic_base_url_candidates,
        gemini_base_url: normalized_input_base_url.clone(),
        normalized_input_base_url,
        openai_base_url,
        openai_base_url_candidates,
        root_base_url,
    })
}

fn provider_base_url_for_protocol(
    parsed: &ParsedProviderBaseUrl,
    protocol: ProviderEndpointProtocol,
) -> String {
    match protocol {
        ProviderEndpointProtocol::OpenAiResponses
        | ProviderEndpointProtocol::OpenAiChatCompletions => parsed.openai_base_url.clone(),
        ProviderEndpointProtocol::AnthropicMessages => parsed.anthropic_base_url.clone(),
        ProviderEndpointProtocol::GeminiGenerateContent
        | ProviderEndpointProtocol::GeminiInteractions => parsed.gemini_base_url.clone(),
        ProviderEndpointProtocol::OpenAiDecisions | ProviderEndpointProtocol::SystemOne => {
            parsed.normalized_input_base_url.clone()
        }
    }
}

/// 供应商 Base URL 归一（`normalizeProviderBaseUrl`）。
pub fn normalize_provider_base_url(
    value: &str,
    protocol: Option<ProviderEndpointProtocol>,
) -> String {
    let raw = value.trim();
    if raw.is_empty() {
        return String::new();
    }
    // 已带所选协议的完整端点路径：原样保留（仅去 query/fragment 与尾斜杠）。
    if let Some(protocol) = protocol
        && protocol != ProviderEndpointProtocol::GeminiInteractions
        && provider_base_url_ends_with_protocol_endpoint(raw, protocol)
    {
        return strip_trailing_slashes(&strip_query_fragment(raw));
    }
    match parse_provider_base_url(raw) {
        Some(parsed) => match protocol {
            Some(protocol) => provider_base_url_for_protocol(&parsed, protocol),
            None => parsed.normalized_input_base_url,
        },
        None => normalize_provider_base_url_text(raw, protocol),
    }
}

/// 探针候选（`parseProviderBaseUrl` 的公开投影）：各协议族的 base URL 与
/// 候选列表（Anthropic 前缀 / OpenAI v1 回退候选）。供后续探针阶段复用。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderBaseUrlVariants {
    pub raw: String,
    pub root_base_url: String,
    pub normalized_input_base_url: String,
    pub anthropic_base_url: String,
    pub anthropic_base_url_candidates: Vec<String>,
    pub openai_base_url: String,
    pub openai_base_url_candidates: Vec<String>,
    pub gemini_base_url: String,
}

/// 解析 Base URL 的各协议变体与候选（`parse_provider_base_url` 公开化）。
pub fn provider_base_url_variants(value: &str) -> Option<ProviderBaseUrlVariants> {
    let parsed = parse_provider_base_url(value)?;
    Some(ProviderBaseUrlVariants {
        raw: value.trim().to_owned(),
        root_base_url: parsed.root_base_url,
        normalized_input_base_url: parsed.normalized_input_base_url,
        anthropic_base_url: parsed.anthropic_base_url,
        anthropic_base_url_candidates: parsed.anthropic_base_url_candidates,
        openai_base_url: parsed.openai_base_url,
        openai_base_url_candidates: parsed.openai_base_url_candidates,
        gemini_base_url: parsed.gemini_base_url,
    })
}

fn normalize_provider_base_url_text(
    value: &str,
    protocol: Option<ProviderEndpointProtocol>,
) -> String {
    let normalized = strip_trailing_slashes(&strip_query_fragment(value.trim()));
    if let Some(protocol) = protocol
        && protocol != ProviderEndpointProtocol::GeminiInteractions
        && provider_base_url_ends_with_protocol_endpoint(&normalized, protocol)
    {
        return normalized;
    }
    let Some(protocol) = protocol else {
        return normalized;
    };
    let strip =
        |text: &str, pattern: &str| -> String { regex(pattern).replace(text, "").into_owned() };
    match protocol {
        ProviderEndpointProtocol::OpenAiChatCompletions => {
            let text = strip(&normalized, r"(?i)/chat/completions$");
            strip(&text, r"(?i)/responses$")
        }
        ProviderEndpointProtocol::OpenAiResponses => {
            let text = strip(&normalized, r"(?i)/responses$");
            strip(&text, r"(?i)/chat/completions$")
        }
        ProviderEndpointProtocol::AnthropicMessages => {
            let text = strip(&normalized, r"(?i)/v1/messages$");
            let text = strip(&text, r"(?i)/messages$");
            strip(&text, r"(?i)/v1$")
        }
        ProviderEndpointProtocol::GeminiGenerateContent => {
            let text = regex(r"(?i)/v1beta/models/[^/]+:(generateContent|streamGenerateContent)$")
                .replace(&normalized, "/v1beta")
                .into_owned();
            let text = regex(r"(?i)/v1/models/[^/]+:(generateContent|streamGenerateContent)$")
                .replace(&text, "/v1")
                .into_owned();
            let text = regex(r"(?i)/v1beta/models$")
                .replace(&text, "/v1beta")
                .into_owned();
            regex(r"(?i)/v1/models$").replace(&text, "/v1").into_owned()
        }
        ProviderEndpointProtocol::GeminiInteractions => {
            let text = regex(r"(?i)/v1beta/interactions$")
                .replace(&normalized, "/v1beta")
                .into_owned();
            let text = regex(r"(?i)/v1/interactions$")
                .replace(&text, "/v1")
                .into_owned();
            regex(r"(?i)/interactions$").replace(&text, "").into_owned()
        }
        ProviderEndpointProtocol::OpenAiDecisions | ProviderEndpointProtocol::SystemOne => {
            normalized
        }
    }
}

/// 端点 Base URL 归一（`normalizeProviderEndpointBaseUrl`）。
pub fn normalize_provider_endpoint_base_url(
    value: &str,
    wire: ProviderEndpointProtocol,
    url_mode: ProviderUrlMode,
) -> String {
    let trimmed = value.trim();
    if wire.is_decision() {
        return if url_mode == ProviderUrlMode::Full {
            trimmed.to_owned()
        } else {
            trimmed.trim_end_matches('/').to_owned()
        };
    }
    if wire == ProviderEndpointProtocol::GeminiGenerateContent || url_mode != ProviderUrlMode::Full
    {
        return normalize_provider_base_url(trimmed, Some(wire));
    }
    trimmed.to_owned()
}

/// Base/Full 切换时迁移地址（`providerEndpointUrlForMode`）。
pub fn provider_endpoint_url_for_mode(
    value: &str,
    wire: ProviderEndpointProtocol,
    url_mode: ProviderUrlMode,
) -> String {
    let trimmed = value.trim();
    if wire != ProviderEndpointProtocol::GeminiInteractions || trimmed.is_empty() {
        return trimmed.to_owned();
    }
    if url_mode == ProviderUrlMode::Base {
        return normalize_provider_endpoint_base_url(trimmed, wire, ProviderUrlMode::Base);
    }
    let Ok(mut url) = Url::parse(&provider_url_with_default_scheme(trimmed)) else {
        return trimmed.to_owned();
    };
    let path = url.path().trim_end_matches('/').to_owned();
    if !path.ends_with("/interactions") {
        url.set_path(&format!("{path}/interactions"));
    }
    url.to_string()
}

/// 端点 URL 校验（`providerEndpointUrlError`）：返回可直接交给 i18n 的
/// 英文键；空地址允许清空不拦截。后端保存门禁是最终权威（L9）。
pub fn provider_endpoint_url_error(
    value: &str,
    wire: ProviderEndpointProtocol,
    url_mode: ProviderUrlMode,
) -> Option<String> {
    let trimmed = value.trim();
    if wire != ProviderEndpointProtocol::GeminiInteractions
        || url_mode != ProviderUrlMode::Full
        || trimmed.is_empty()
    {
        return None;
    }
    if trimmed.contains('#') {
        return Some("Gemini Interactions Full URL cannot include a fragment.".to_owned());
    }
    let Ok(url) = Url::parse(&provider_url_with_default_scheme(trimmed)) else {
        return Some("Enter a valid URL.".to_owned());
    };
    if !url.path().ends_with("/interactions") {
        return Some("Gemini Interactions Full URL must end with /interactions.".to_owned());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use ProviderEndpointProtocol as Wire;

    #[test]
    fn gemini_base_url_normalization_keeps_version_segment() {
        let cases = [
            ("https://host", "https://host"),
            ("https://host/v1", "https://host/v1"),
            ("https://host/v1beta", "https://host/v1beta"),
            ("https://host/gateway/v1beta", "https://host/gateway/v1beta"),
            (
                "https://host/v1beta/models/gemini-2.5-pro:generateContent",
                "https://host/v1beta",
            ),
            (
                "https://host/v1/models/gemini-2.5-pro:streamGenerateContent",
                "https://host/v1",
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(
                normalize_provider_base_url(input, Some(Wire::GeminiGenerateContent)),
                expected,
                "input: {input}"
            );
        }
        // 附加端点即使传入 full 也强制 Base 并保留 v1beta。
        assert_eq!(
            normalize_provider_endpoint_base_url(
                "https://host/gateway/v1beta/models/gemini-2.5-pro:generateContent",
                Wire::GeminiGenerateContent,
                ProviderUrlMode::Full
            ),
            "https://host/gateway/v1beta"
        );
    }

    #[test]
    fn gemini_interactions_url_normalization() {
        let cases = [
            ("https://host", "https://host"),
            ("https://host/v1", "https://host/v1"),
            ("https://host/v1beta", "https://host/v1beta"),
            ("https://host/gateway/v1beta", "https://host/gateway/v1beta"),
            (
                "https://host/gateway/v1/interactions",
                "https://host/gateway/v1",
            ),
            (
                "https://host/v1beta/interactions?x=1",
                "https://host/v1beta",
            ),
            ("https://host/custom/interactions", "https://host/custom"),
        ];
        for (input, expected) in cases {
            assert_eq!(
                normalize_provider_base_url(input, Some(Wire::GeminiInteractions)),
                expected,
                "input: {input}"
            );
            assert_eq!(
                normalize_provider_endpoint_base_url(
                    input,
                    Wire::GeminiInteractions,
                    ProviderUrlMode::Base
                ),
                expected,
                "input(endpoint base): {input}"
            );
        }
        assert!(provider_base_url_ends_with_protocol_endpoint(
            "https://host/v1/interactions",
            Wire::GeminiInteractions
        ));
        assert!(provider_base_url_ends_with_protocol_endpoint(
            "https://host/v1beta/interactions",
            Wire::GeminiInteractions
        ));
        assert!(provider_base_url_ends_with_protocol_endpoint(
            "https://host/custom/interactions",
            Wire::GeminiInteractions
        ));
    }

    #[test]
    fn gemini_interactions_full_url_and_mode_switch() {
        let value = " https://host/gateway/v1/interactions?alt=sse&x=1 ";
        assert_eq!(
            normalize_provider_endpoint_base_url(
                value,
                Wire::GeminiInteractions,
                ProviderUrlMode::Full
            ),
            value.trim()
        );
        assert_eq!(
            provider_endpoint_url_error(value, Wire::GeminiInteractions, ProviderUrlMode::Full),
            None
        );
        assert_eq!(
            provider_endpoint_url_for_mode(
                "https://host/v1beta",
                Wire::GeminiInteractions,
                ProviderUrlMode::Full
            ),
            "https://host/v1beta/interactions"
        );
        assert_eq!(
            provider_endpoint_url_for_mode(
                "https://host/v1beta/interactions?tenant=a",
                Wire::GeminiInteractions,
                ProviderUrlMode::Base
            ),
            "https://host/v1beta"
        );
        assert_eq!(
            provider_endpoint_url_error(
                "https://host/v1/other",
                Wire::GeminiInteractions,
                ProviderUrlMode::Full
            ),
            Some("Gemini Interactions Full URL must end with /interactions.".to_owned())
        );
        assert_eq!(
            provider_endpoint_url_error(
                "https://host/v1/interactions#part",
                Wire::GeminiInteractions,
                ProviderUrlMode::Full
            ),
            Some("Gemini Interactions Full URL cannot include a fragment.".to_owned())
        );
        assert_eq!(
            provider_endpoint_url_error(
                "http://[bad",
                Wire::GeminiInteractions,
                ProviderUrlMode::Full
            ),
            Some("Enter a valid URL.".to_owned())
        );
    }

    #[test]
    fn decision_endpoint_url_normalization() {
        assert_eq!(
            normalize_provider_endpoint_base_url(
                " https://host/gateway/v1beta/ ",
                Wire::OpenAiDecisions,
                ProviderUrlMode::Base
            ),
            "https://host/gateway/v1beta"
        );
        assert_eq!(
            normalize_provider_endpoint_base_url(
                "https://host/systemone/",
                Wire::SystemOne,
                ProviderUrlMode::Base
            ),
            "https://host/systemone"
        );
        assert_eq!(
            normalize_provider_endpoint_base_url(
                " https://host/custom/decisions/?x=1 ",
                Wire::OpenAiDecisions,
                ProviderUrlMode::Full
            ),
            "https://host/custom/decisions/?x=1"
        );
    }

    #[test]
    fn openai_and_anthropic_base_urls() {
        assert_eq!(
            normalize_provider_base_url(
                "https://api.deepseek.com/chat/completions",
                Some(Wire::OpenAiChatCompletions)
            ),
            "https://api.deepseek.com/chat/completions"
        );
        assert_eq!(
            normalize_provider_base_url(
                "https://api.example.com/v1/chat/completions",
                Some(Wire::OpenAiChatCompletions)
            ),
            "https://api.example.com/v1/chat/completions"
        );
        assert_eq!(
            normalize_provider_base_url("api.openai.com/v1", Some(Wire::OpenAiChatCompletions)),
            "https://api.openai.com/v1"
        );
        assert_eq!(
            normalize_provider_base_url(
                "https://api.anthropic.com/v1/messages",
                Some(Wire::AnthropicMessages)
            ),
            "https://api.anthropic.com/v1/messages"
        );
        assert_eq!(
            normalize_provider_base_url(
                "https://api.anthropic.com/v1/messages?beta=true",
                Some(Wire::AnthropicMessages)
            ),
            "https://api.anthropic.com/v1/messages"
        );
        assert_eq!(
            normalize_provider_base_url("https://api.anthropic.com", Some(Wire::AnthropicMessages)),
            "https://api.anthropic.com"
        );
        assert_eq!(
            normalize_provider_endpoint_base_url(
                "https://host/v1/chat/completions",
                Wire::OpenAiChatCompletions,
                ProviderUrlMode::Full
            ),
            "https://host/v1/chat/completions"
        );
        assert_eq!(
            provider_url_with_default_scheme("localhost:3460"),
            "http://localhost:3460"
        );
        assert_eq!(
            provider_url_with_default_scheme("example.com/v1"),
            "https://example.com/v1"
        );
        assert_eq!(
            provider_url_with_default_scheme("http://x.test"),
            "http://x.test"
        );
    }
}
