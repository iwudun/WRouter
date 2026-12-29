//! 设置域的纯配置变更与校验（可脱离界面单测）。
//!
//! 约定：所有配置变更走 `ConfigKernel::edit_action`（动作型）或 `edit_input`
//! （连续输入携带本地缓冲）；这里只提供经过 `wr_viewmodel::config::normalize_*`
//! 的纯 mutator，不触碰界面与网络。

use serde_json::{Map, Value, json};
use wr_viewmodel::config::{
    normalize_cost_config, normalize_observability_config, normalize_proxy_config,
    normalize_proxy_presets, normalize_proxy_upstream_config, normalize_savings_config,
};
use wr_viewmodel::dto::config::{
    AppConfig, CostConfig, ObservabilityConfig, ProxyPreset, ProxyRuntimeConfig,
    ProxyUpstreamConfig, SavingsConfig,
};
use wr_viewmodel::dto::providers::GatewayProviderConfig;
use wr_viewmodel::proxy_presets::{PROXY_TEST_TARGETS, proxy_preset_address, proxy_preset_issue};
use wr_viewmodel::router_fallback::normalize_router_fallback_config;

use crate::ui::i18n::TextKey;

/// 网关端口（用于代理预设自指校验）。
pub fn gateway_port(config: &AppConfig) -> i64 {
    crate::features::gateway::config_host_port(config).1
}

pub fn update_observability(config: &mut AppConfig, edit: impl FnOnce(&mut ObservabilityConfig)) {
    let mut next = config.observability.clone();
    edit(&mut next);
    config.observability = normalize_observability_config(next);
}

pub fn update_proxy(config: &mut AppConfig, edit: impl FnOnce(&mut ProxyRuntimeConfig)) {
    let mut next = config.proxy.clone();
    edit(&mut next);
    config.proxy = normalize_proxy_config(next);
}

pub fn update_savings(config: &mut AppConfig, edit: impl FnOnce(&mut SavingsConfig)) {
    let mut next = config.savings.clone();
    edit(&mut next);
    config.savings = normalize_savings_config(next);
}

pub fn update_cost(config: &mut AppConfig, edit: impl FnOnce(&mut CostConfig)) {
    let mut next = config.cost.clone();
    edit(&mut next);
    config.cost = normalize_cost_config(next);
}

/// 更新全局 IP 黑名单（`security.blockedIps`），保留 `security` 块里的未知字段。
pub fn set_security_blocked_ips(config: &mut AppConfig, blocked_ips: Vec<String>) {
    let mut next = config.security.clone().unwrap_or_default();
    next.blocked_ips = blocked_ips;
    config.security = Some(next);
}

pub fn update_proxy_presets(config: &mut AppConfig, presets: Vec<ProxyPreset>) {
    update_proxy(config, |proxy| {
        proxy.presets = Some(presets);
    });
}

/// 保存（新增或按 id 替换）一个已经归一的代理预设。
pub fn save_proxy_preset(config: &mut AppConfig, preset: ProxyPreset, is_new: bool) {
    update_proxy(config, |proxy| {
        let mut presets = proxy.presets.clone().unwrap_or_default();
        if is_new {
            presets.push(preset);
        } else if let Some(existing) = presets.iter_mut().find(|item| item.id == preset.id) {
            *existing = preset;
        } else {
            presets.push(preset);
        }
        proxy.presets = Some(presets);
    });
}

pub fn delete_proxy_preset(config: &mut AppConfig, preset_id: &str) {
    let mut presets = config.proxy.presets.clone().unwrap_or_default();
    presets.retain(|preset| preset.id != preset_id);
    update_proxy_presets(config, presets);
}

/// 把表单草稿按后端同口径归一（trims、空 name 回落 id、端口取整）。
pub fn normalize_proxy_draft(preset: &ProxyPreset) -> Option<ProxyPreset> {
    let value = serde_json::to_value(preset).ok()?;
    normalize_proxy_presets(Some(&Value::Array(vec![value])))
        .into_iter()
        .next()
}

/// 代理预设表单的就地校验（`None` 为合法）。
pub fn proxy_draft_issue(
    preset: &ProxyPreset,
    presets: &[ProxyPreset],
    gateway_port: i64,
) -> Option<&'static str> {
    proxy_preset_issue(preset, presets, gateway_port)
}

/// 校验文案键（`proxy_preset_issue` 的静态英文键 → 生成词表的 `TextKey`）。
pub fn proxy_issue_key(issue: &str) -> Option<TextKey> {
    match issue {
        "Preset name is required." => Some(TextKey::PresetNameIsRequired),
        "Preset name already exists." => Some(TextKey::PresetNameAlreadyExists),
        "Proxy server is required." => Some(TextKey::ProxyServerIsRequired),
        "Only http, https, socks5 and socks5h are supported." => {
            Some(TextKey::OnlyHttpHttpsSocks5AndSocks5hAreSupported)
        }
        "Port must be between 1 and 65535." => Some(TextKey::PortMustBeBetween1And65535),
        "This proxy points at WRouter's own gateway port and would loop requests back." => {
            Some(TextKey::ThisProxyPointsAtWRouterSOwnGatewayPortAndWouldLoopRequestsBack)
        }
        _ => None,
    }
}

/// 默认代理策略（none / preset）与预设引用归一结果。
pub fn proxy_upstream(config: &AppConfig) -> ProxyUpstreamConfig {
    let presets = config.proxy.presets.clone().unwrap_or_default();
    let value = config
        .proxy
        .upstream
        .as_ref()
        .and_then(|upstream| serde_json::to_value(upstream).ok());
    normalize_proxy_upstream_config(value.as_ref(), &presets)
}

pub fn set_proxy_upstream(config: &mut AppConfig, mode: &str, preset_id: &str) {
    update_proxy(config, |proxy| {
        proxy.upstream = Some(ProxyUpstreamConfig {
            mode: mode.to_owned(),
            preset_id: preset_id.to_owned(),
            extra: Map::new(),
        });
    });
}

/// 各预设被多少供应商引用（全局默认策略的引用不计入）。
pub fn proxy_reference_counts(
    providers: &[GatewayProviderConfig],
) -> std::collections::BTreeMap<String, usize> {
    wr_viewmodel::proxy_presets::proxy_preset_reference_counts(providers)
}

/// 预设列表摘要地址（`name (address)` 选项用）。
pub fn preset_address(preset: &ProxyPreset) -> String {
    proxy_preset_address(preset)
}

/// 自定义检测目标是否可用（内置 + 自定义去重合并）。
pub fn check_targets(config: &AppConfig) -> Vec<String> {
    let custom = config.proxy.test_targets.clone().unwrap_or_default();
    let mut out: Vec<String> = PROXY_TEST_TARGETS
        .iter()
        .map(|url| (*url).to_owned())
        .collect();
    for url in custom {
        if !out.contains(&url) {
            out.push(url);
        }
    }
    out
}

/// 校验并加入自定义检测目标；返回错误文案键或 `None`（成功）。
pub fn validate_proxy_test_target(
    candidate: &str,
    existing: &[String],
    custom_count: usize,
) -> Result<String, TextKey> {
    let url = candidate.trim();
    if url.is_empty() {
        return Err(TextKey::OnlyHttpAndHttpsURLsAreSupported);
    }
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(TextKey::OnlyHttpAndHttpsURLsAreSupported);
    }
    if existing.iter().any(|item| item == url) {
        return Err(TextKey::ThisAddressAlreadyExists);
    }
    if custom_count >= 12 {
        return Err(TextKey::AtMost12CustomCheckTargets);
    }
    Ok(url.to_owned())
}

pub fn add_proxy_test_target(config: &mut AppConfig, url: &str) {
    update_proxy(config, |proxy| {
        let mut targets = proxy.test_targets.clone().unwrap_or_default();
        targets.push(url.to_owned());
        proxy.test_targets = Some(targets);
    });
}

pub fn remove_proxy_test_target(config: &mut AppConfig, url: &str) {
    update_proxy(config, |proxy| {
        let mut targets = proxy.test_targets.clone().unwrap_or_default();
        targets.retain(|item| item != url);
        proxy.test_targets = Some(targets);
    });
}

/// 全局失败回退块的修改（先转 JSON 对象补键，再走统一归一）。
pub fn update_fallback(config: &mut AppConfig, edit: impl FnOnce(&mut Map<String, Value>)) {
    let mut value = serde_json::to_value(&config.router.fallback).unwrap_or(Value::Null);
    if let Some(map) = value.as_object_mut() {
        edit(map);
    }
    config.router.fallback = normalize_router_fallback_config(Some(&value));
}

pub fn set_fallback_mode(config: &mut AppConfig, mode: &str) {
    update_fallback(config, |map| {
        map.insert("mode".to_owned(), json!(mode));
    });
}

pub fn set_fallback_models_from_text(config: &mut AppConfig, text: &str) {
    let models: Vec<Value> = text
        .split('\n')
        .map(|line| json!(line.trim_end_matches('\r')))
        .collect();
    update_fallback(config, |map| {
        map.insert("models".to_owned(), Value::Array(models));
    });
}

pub fn set_fallback_retry_count(config: &mut AppConfig, count: i64) {
    update_fallback(config, |map| {
        map.insert("retryCount".to_owned(), json!(count));
    });
}

/// 整数校验：不小于 0 的整数（正文保留天数、粘性 TTL）。
pub fn parse_non_negative_int(text: &str) -> Result<i64, TextKey> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(TextKey::EnterWholeNumberZeroOrMore);
    }
    let value = trimmed
        .parse::<i64>()
        .map_err(|_| TextKey::EnterWholeNumberZeroOrMore)?;
    if value < 0 {
        return Err(TextKey::EnterWholeNumberZeroOrMore);
    }
    Ok(value)
}

/// 重试次数校验：0..=9999 的整数。
pub fn parse_retry_count(text: &str) -> Result<i64, TextKey> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(TextKey::EnterRetryCountRange);
    }
    let value = trimmed
        .parse::<i64>()
        .map_err(|_| TextKey::EnterRetryCountRange)?;
    if !(0..=9999).contains(&value) {
        return Err(TextKey::EnterRetryCountRange);
    }
    Ok(value)
}

/// 正数校验（美元兑人民币汇率：有限且大于 0）。
pub fn parse_positive_number(text: &str) -> Result<f64, TextKey> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(TextKey::EnterPositiveNumber);
    }
    let value = trimmed
        .parse::<f64>()
        .map_err(|_| TextKey::EnterPositiveNumber)?;
    if !value.is_finite() || value <= 0.0 {
        return Err(TextKey::EnterPositiveNumber);
    }
    Ok(value)
}

/// 浮点显示文本（汇率等，去掉多余的 0）。
pub fn format_number(value: f64) -> String {
    if value.is_finite() {
        value.to_string()
    } else {
        String::new()
    }
}

/// 从 `normalize_config` 之后拿到的当前草稿上读取 `proxy` 预设列表。
pub fn proxy_presets(config: &AppConfig) -> Vec<ProxyPreset> {
    config.proxy.presets.clone().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> AppConfig {
        wr_viewmodel::config::normalize_config(wr_viewmodel::config::default_app_config(""))
    }

    #[test]
    fn numeric_validation_rejects_empty_and_negative() {
        assert_eq!(parse_non_negative_int("0"), Ok(0));
        assert_eq!(parse_non_negative_int("14"), Ok(14));
        assert_eq!(
            parse_non_negative_int(""),
            Err(TextKey::EnterWholeNumberZeroOrMore),
            "清空不等于 0（U2）"
        );
        assert_eq!(
            parse_non_negative_int("-1"),
            Err(TextKey::EnterWholeNumberZeroOrMore)
        );
        assert_eq!(
            parse_non_negative_int("abc"),
            Err(TextKey::EnterWholeNumberZeroOrMore)
        );
        assert_eq!(parse_retry_count("9999"), Ok(9999));
        assert_eq!(
            parse_retry_count("10000"),
            Err(TextKey::EnterRetryCountRange)
        );
        assert_eq!(parse_positive_number("7.2"), Ok(7.2));
        assert_eq!(
            parse_positive_number("0"),
            Err(TextKey::EnterPositiveNumber)
        );
        assert_eq!(parse_positive_number(""), Err(TextKey::EnterPositiveNumber));
    }

    #[test]
    fn proxy_preset_edits_normalize_and_clear_dangling_upstream() {
        let mut config = base();
        set_proxy_upstream(&mut config, "preset", "clash");
        assert_eq!(proxy_upstream(&config).mode, "preset");
        assert_eq!(proxy_upstream(&config).preset_id, "");

        let preset = ProxyPreset {
            id: "clash".to_owned(),
            name: " Clash ".to_owned(),
            password: String::new(),
            port: 7890,
            server: " 127.0.0.1 ".to_owned(),
            username: String::new(),
            extra: Map::new(),
        };
        save_proxy_preset(&mut config, preset, true);
        assert_eq!(proxy_presets(&config).len(), 1);
        let names: Vec<_> = proxy_presets(&config)
            .iter()
            .map(|item| item.name.clone())
            .collect();
        assert_eq!(names, vec!["Clash".to_owned()]);

        set_proxy_upstream(&mut config, "preset", "clash");
        assert_eq!(proxy_upstream(&config).preset_id, "clash");
        delete_proxy_preset(&mut config, "clash");
        assert!(proxy_presets(&config).is_empty());
        assert_eq!(
            proxy_upstream(&config).preset_id,
            "",
            "预设删除后悬空引用被归一清空"
        );
    }

    #[test]
    fn proxy_draft_issue_maps_to_text_keys() {
        let draft = ProxyPreset {
            id: "x".to_owned(),
            name: String::new(),
            ..Default::default()
        };
        let issue = proxy_draft_issue(&draft, &[], 3460).unwrap();
        assert_eq!(proxy_issue_key(issue), Some(TextKey::PresetNameIsRequired));
        let mut ok = draft.clone();
        ok.name = "Clash".to_owned();
        ok.server = "127.0.0.1".to_owned();
        ok.port = 7890;
        assert_eq!(proxy_draft_issue(&ok, &[], 3460), None);
        let normalized = normalize_proxy_draft(&ok).unwrap();
        assert_eq!(normalized.name, "Clash");
        assert_eq!(normalized.port, 7890);
    }

    #[test]
    fn test_target_validation_and_dedup() {
        let existing = vec!["https://api.example.com".to_owned()];
        assert_eq!(
            validate_proxy_test_target("ftp://a", &existing, 0),
            Err(TextKey::OnlyHttpAndHttpsURLsAreSupported)
        );
        assert_eq!(
            validate_proxy_test_target(" https://api.example.com ", &existing, 0),
            Err(TextKey::ThisAddressAlreadyExists)
        );
        assert_eq!(
            validate_proxy_test_target("https://new.example.com", &existing, 12),
            Err(TextKey::AtMost12CustomCheckTargets)
        );
        let url = validate_proxy_test_target(" https://new.example.com ", &existing, 0).unwrap();
        assert_eq!(url, "https://new.example.com");
        let mut config = base();
        add_proxy_test_target(&mut config, &url);
        assert!(check_targets(&config).contains(&url));
        assert_eq!(check_targets(&config).len(), PROXY_TEST_TARGETS.len() + 1);
        remove_proxy_test_target(&mut config, &url);
        assert_eq!(check_targets(&config).len(), PROXY_TEST_TARGETS.len());
    }

    #[test]
    fn fallback_edits_normalize_mode_models_and_retry() {
        let mut config = base();
        set_fallback_mode(&mut config, "retry");
        set_fallback_retry_count(&mut config, 3);
        assert_eq!(config.router.fallback.mode.as_deref(), Some("retry"));
        assert_eq!(config.router.fallback.retry_count, Some(3));
        set_fallback_mode(&mut config, "model-chain");
        set_fallback_models_from_text(&mut config, " p1/m1 \n\np2/m2\r\np1/m1");
        assert_eq!(
            config.router.fallback.models,
            Some(vec!["p1/m1".to_owned(), "p2/m2".to_owned()])
        );
    }

    #[test]
    fn observability_and_cost_edits_go_through_normalizers() {
        let mut config = base();
        update_observability(&mut config, |obs| {
            obs.call_logs = Some(false);
        });
        assert_eq!(config.observability.call_logs, Some(false));
        assert_eq!(config.observability.body_retention_days, Some(7));
        update_cost(&mut config, |cost| cost.usd_cny_rate = -1.0);
        assert_eq!(config.cost.usd_cny_rate, 7.2, "非正汇率归一回落 7.2");
    }
}
