//! 后端错误消息的中文翻译（移植 `contracts/i18n.ts`，20261219_02 §6.1：
//! 只保留后端 Rust 实际会返回的消息）。
//!
//! Python 时代的浏览器 / Bot Gateway / 插件类消息已随旧后端删除，不再
//! 保留；当前收录范围 = `wr-domain` / `wr-infra` / `wr-server` 面向用户
//! 抛出的英文错误消息（其余后端消息本身已是中文，原样透传）。

use std::sync::OnceLock;

use regex::Regex;

use crate::Lang;

/// 精确匹配表（英文原句 → 中文）。
const ZH_EXACT: &[(&str, &str)] = &[
    ("Unknown error", "未知错误"),
    (
        "Unsupported decision endpoint wire.",
        "不支持的决策端点线格式。",
    ),
    ("baseUrl is required", "Base URL 不能为空。"),
    (
        "baseUrl is empty after normalization",
        "归一化后 Base URL 为空。",
    ),
    (
        "full URL mode can only detect gemini_interactions; use base URL mode for multiple protocols",
        "完整 URL 模式仅能检测 gemini_interactions；多协议请使用 Base URL 模式。",
    ),
    (
        "getRequestLogDetail requires request_id",
        "getRequestLogDetail 需要 request_id。",
    ),
    (
        "getRequestLogTrace requires request_id",
        "getRequestLogTrace 需要 request_id。",
    ),
    ("service is stopping", "服务正在停止。"),
    (
        "gateway server stopped before address apply completed",
        "网关服务在地址切换完成前已停止。",
    ),
    (
        "Provider base_url must start with http:// or https://",
        "供应商 Base URL 必须以 http:// 或 https:// 开头。",
    ),
    (
        "Provider id must be a non-empty path-safe value",
        "供应商 id 不能为空，且只能包含路径安全字符。",
    ),
    (
        "Provider main endpoint api_base_url is not configured",
        "供应商主端点 api_base_url 未配置。",
    ),
    (
        "ProviderAccount.id is required",
        "供应商凭据账号 id 不能为空。",
    ),
    (
        "ProviderAccount.from_dict expects a dict",
        "供应商凭据账号必须是对象。",
    ),
    (
        "provider endpoints must be an object",
        "供应商 endpoints 必须是对象。",
    ),
    (
        "provider modelWires must be an object",
        "供应商 modelWires 必须是对象。",
    ),
    (
        "provider modelWires has an empty model",
        "供应商 modelWires 包含空的模型名。",
    ),
    (
        "provider decisionModelWires must be an object",
        "供应商 decisionModelWires 必须是对象。",
    ),
    (
        "provider decisionModelWires has an empty model",
        "供应商 decisionModelWires 包含空的模型名。",
    ),
    (
        "provider models must be an array",
        "供应商 models 必须是数组。",
    ),
    (
        "provider headers must be an object",
        "供应商 headers 必须是对象。",
    ),
    (
        "provider type must be a string",
        "供应商 type 必须是字符串。",
    ),
    (
        "provider type gemini_interactions requires protocol gemini",
        "供应商类型 gemini_interactions 需要 protocol 为 gemini。",
    ),
    (
        "provider billing must be an object",
        "供应商 billing 必须是对象。",
    ),
    (
        "gemini_interactions full URL must not contain a fragment",
        "Gemini Interactions 完整 URL 不能包含 fragment。",
    ),
    (
        "gemini_interactions full URL must not contain whitespace",
        "Gemini Interactions 完整 URL 不能包含空白字符。",
    ),
    (
        "gemini_interactions full URL must start with http:// or https://",
        "Gemini Interactions 完整 URL 必须以 http:// 或 https:// 开头。",
    ),
    (
        "gemini_interactions full URL must include a host",
        "Gemini Interactions 完整 URL 必须包含主机名。",
    ),
    (
        "gemini_interactions full URL path must end with /interactions",
        "Gemini Interactions 完整 URL 路径必须以 /interactions 结尾。",
    ),
];

/// 模式匹配表：(正则, 中文模板；`{0}`/`{1}` 替换为捕获组)。
fn zh_patterns() -> &'static Vec<(Regex, &'static str)> {
    static PATTERNS: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        let compile = |pattern: &str| Regex::new(pattern).expect("内置正则必须可编译");
        vec![
            (
                compile(r"^Unsupported provider protocol: (.+)$"),
                "不支持的供应商协议：{0}",
            ),
            (
                compile(r"^Unsupported provider endpoint: (.+)$"),
                "不支持的供应商端点：{0}",
            ),
            (
                compile(r"^Unsupported provider type: (.+)$"),
                "不支持的供应商类型：{0}",
            ),
            (compile(r"^Provider not found: (.+)$"), "未找到供应商：{0}"),
            (
                compile(r"^provider endpoint ([^ ]+) must be an object$"),
                "供应商端点 {0} 必须是对象。",
            ),
            (
                compile(r"^provider endpoint ([^ ]+) requires explicit urlMode$"),
                "供应商端点 {0} 需要显式 urlMode。",
            ),
            (
                compile(r"^provider endpoint ([^ ]+) models must not be empty$"),
                "供应商端点 {0} 的 models 不能为空。",
            ),
            (
                compile(r"^provider endpoint ([^ ]+) models must be an array$"),
                "供应商端点 {0} 的 models 必须是数组。",
            ),
        ]
    })
}

/// `resolveErrorI18nLanguage`：显式偏好优先，否则按系统语言列表里是否
/// 含 `zh*` 决定。
pub fn resolve_error_i18n_language(preference: Option<&str>, languages: &[String]) -> Lang {
    match preference {
        Some("en") => Lang::En,
        Some("zh") => Lang::Zh,
        _ => {
            if languages
                .iter()
                .any(|language| language.to_lowercase().starts_with("zh"))
            {
                Lang::Zh
            } else {
                Lang::En
            }
        }
    }
}

/// 去掉「Error invoking remote method 'x': Error: 」类包装。
fn unwrap_invocation_envelope(trimmed: &str) -> Option<&str> {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    let re = PATTERN.get_or_init(|| {
        Regex::new(r"^Error invoking remote method '[^']+': (?:Error: )?([\s\S]+)$")
            .expect("内置正则必须可编译")
    });
    re.captures(trimmed)
        .and_then(|caps| caps.get(1))
        .map(|matched| matched.as_str())
}

/// 去掉 `Checked:` 之后的内容（只翻译主消息）。
fn strip_checked_suffix(trimmed: &str) -> Option<&str> {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    let re = PATTERN.get_or_init(|| {
        Regex::new(r"^([\s\S]*?)\s+Checked:\s+[\s\S]+$").expect("内置正则必须可编译")
    });
    re.captures(trimmed)
        .and_then(|caps| caps.get(1))
        .map(|matched| matched.as_str())
}

/// `translateErrorMessage`：把后端错误消息按界面语言翻译（中文界面才查表）。
pub fn translate_error_message(language: Lang, message: &str) -> String {
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return message.to_owned();
    }
    if let Some(rest) = unwrap_invocation_envelope(trimmed) {
        return translate_error_message(language, rest);
    }
    if let Some(rest) = strip_checked_suffix(trimmed) {
        return translate_error_message(language, rest);
    }
    if language != Lang::Zh {
        return trimmed.to_owned();
    }
    if let Some((_, chinese)) = ZH_EXACT.iter().find(|(english, _)| *english == trimmed) {
        return (*chinese).to_owned();
    }
    for (pattern, template) in zh_patterns() {
        if let Some(captures) = pattern.captures(trimmed) {
            let mut output = (*template).to_owned();
            for index in 1..captures.len() {
                if let Some(value) = captures.get(index) {
                    output = output.replace(&format!("{{{}}}", index - 1), value.as_str());
                }
            }
            return output;
        }
    }
    message.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_language_from_explicit_preference_or_system_list() {
        assert_eq!(resolve_error_i18n_language(Some("zh"), &[]), Lang::Zh);
        assert_eq!(
            resolve_error_i18n_language(Some("en"), &["zh-CN".to_owned()]),
            Lang::En
        );
        assert_eq!(
            resolve_error_i18n_language(None, &["zh-CN".to_owned()]),
            Lang::Zh
        );
        assert_eq!(
            resolve_error_i18n_language(None, &["en-US".to_owned()]),
            Lang::En
        );
        assert_eq!(resolve_error_i18n_language(Some("system"), &[]), Lang::En);
    }

    #[test]
    fn translates_rust_backend_messages() {
        assert_eq!(
            translate_error_message(Lang::Zh, "Unsupported provider protocol: foo"),
            "不支持的供应商协议：foo"
        );
        assert_eq!(
            translate_error_message(Lang::Zh, "Provider not found: ghost"),
            "未找到供应商：ghost"
        );
        assert_eq!(
            translate_error_message(Lang::Zh, "baseUrl is required"),
            "Base URL 不能为空。"
        );
        assert_eq!(
            translate_error_message(
                Lang::Zh,
                "provider endpoint openai_responses requires explicit urlMode"
            ),
            "供应商端点 openai_responses 需要显式 urlMode。"
        );
        // 中文消息原样（trim 前返回原文）。
        assert_eq!(translate_error_message(Lang::Zh, "端口非法"), "端口非法");
        // 英文界面原样 trimmed。
        assert_eq!(
            translate_error_message(Lang::En, "  Unsupported provider protocol: foo \n"),
            "Unsupported provider protocol: foo"
        );
        // 空串原样。
        assert_eq!(translate_error_message(Lang::Zh, "  "), "  ");
    }

    #[test]
    fn unwraps_invocation_and_checked_envelopes() {
        assert_eq!(
            translate_error_message(
                Lang::Zh,
                "Error invoking remote method 'rpc': Error: service is stopping"
            ),
            "服务正在停止。"
        );
        assert_eq!(
            translate_error_message(
                Lang::Zh,
                "Error invoking remote method 'rpc': Service paused."
            ),
            "Service paused."
        );
        assert_eq!(
            translate_error_message(Lang::Zh, "baseUrl is required Checked: ignored"),
            "Base URL 不能为空。"
        );
    }
}
