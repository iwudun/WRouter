//! 命名代理预设的纯逻辑（移植 `pages/home/shared/proxy-presets.ts`）。
//!
//! 设置页 CRUD 校验、供应商侧摘要与引用计数。口径与后端
//! `wr-infra/src/proxy.rs` 对齐（scheme 白名单、host/port 解析、loopback 判定、
//! 自指拒绝）；形态归一在 [`crate::config`]。

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::common::{base36, random_base36};
use crate::config::normalize_provider_proxy;
use crate::dto::config::{AppConfig, ProviderProxyOverride, ProxyPreset, ProxyUpstreamConfig};
use crate::dto::providers::GatewayProviderConfig;

/// 预设 server 可带的 scheme（放开 socks5/socks5h）。
pub const PROXY_PRESET_SCHEMES: [&str; 4] = ["http", "https", "socks5", "socks5h"];

/// 内置代理检测目标（镜像后端 `PRESET_TEST_TARGETS`）。
pub const PROXY_TEST_TARGETS: [&str; 7] = [
    "https://www.gstatic.com/generate_204",
    "https://api.openai.com",
    "https://api.anthropic.com",
    "https://api.deepseek.com",
    "https://open.bigmodel.cn",
    "https://dashscope.aliyuncs.com",
    "https://api.moonshot.cn",
];

/// 常见默认端口（仅作输入框虚字提示，新预设不预填端口）。
pub const DEFAULT_PROXY_PRESET_PORT: i64 = 7890;

/// 预设地址解析结果（`{ host, port }`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxyTarget {
    pub host: String,
    pub port: i64,
}

/// 供应商代理档位选择（`proxySelectionFromOverride` 的结果）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxySelection {
    pub mode: &'static str,
    pub preset_id: String,
}

pub fn create_proxy_preset_id() -> String {
    let now = chrono::Utc::now().timestamp_millis().max(0) as u64;
    format!("preset-{}-{}", base36(now), random_base36(6))
}

pub fn create_proxy_preset() -> ProxyPreset {
    ProxyPreset {
        id: create_proxy_preset_id(),
        name: String::new(),
        password: String::new(),
        port: 0,
        server: String::new(),
        username: String::new(),
        extra: Map::new(),
    }
}

pub fn find_proxy_preset<'a>(
    presets: &'a [ProxyPreset],
    id: Option<&str>,
) -> Option<&'a ProxyPreset> {
    let id = id.filter(|id| !id.is_empty())?;
    presets.iter().find(|preset| preset.id == id)
}

/// 拆 server：返回 `(authority, scheme)`（scheme 缺省 http、小写）。
fn split_proxy_server(server: &str) -> (String, String) {
    let (scheme, rest) = match server.find("://") {
        Some(index) => (server[..index].trim().to_lowercase(), &server[index + 3..]),
        None => ("http".to_owned(), server),
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("").to_owned();
    (authority, scheme)
}

fn parse_port_number(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    let value = if trimmed.is_empty() {
        0.0
    } else {
        trimmed.parse::<f64>().ok()?
    };
    if !value.is_finite() || value.fract() != 0.0 {
        return None;
    }
    let port = value as i64;
    is_valid_port(port).then_some(port)
}

fn is_valid_port(port: i64) -> bool {
    (1..=65535).contains(&port)
}

/// 与后端 `ProxyPreset::to_proxy_url` + `preset_host_port` 同口径：解析出生效的
/// host/port（server 自带端口时以它为准，否则用 port 字段）。
pub fn parse_proxy_preset_target(preset: &ProxyPreset) -> Option<ProxyTarget> {
    let server = preset.server.trim();
    if server.is_empty() {
        return None;
    }
    let (authority, scheme) = split_proxy_server(server);
    if !PROXY_PRESET_SCHEMES.contains(&scheme.as_str()) || authority.is_empty() {
        return None;
    }
    let host_port = match authority.rfind('@') {
        Some(index) => &authority[index + 1..],
        None => authority.as_str(),
    };
    if host_port.is_empty() {
        return None;
    }
    // IPv6 字面量 `[::1]:1080`。
    if host_port.starts_with('[') {
        let close = host_port.find(']')?;
        let host = host_port[..=close].to_owned();
        let rest = &host_port[close + 1..];
        let port = if let Some(port_text) = rest.strip_prefix(':') {
            parse_port_number(port_text)?
        } else {
            preset.port
        };
        return is_valid_port(port).then_some(ProxyTarget { host, port });
    }
    if let Some(colon) = host_port.rfind(':')
        && colon > 0
        && let Some(explicit) = parse_port_number(&host_port[colon + 1..])
    {
        return Some(ProxyTarget {
            host: host_port[..colon].to_owned(),
            port: explicit,
        });
    }
    is_valid_port(preset.port).then(|| ProxyTarget {
        host: host_port.to_owned(),
        port: preset.port,
    })
}

/// loopback 判定（镜像 `wr_infra::proxy::is_loopback_host`）。
pub fn is_loopback_proxy_host(host: &str) -> bool {
    let value = host.trim().to_lowercase();
    if matches!(value.as_str(), "localhost" | "::1" | "[::1]" | "0.0.0.0") {
        return true;
    }
    let without_open = value.strip_prefix('[').unwrap_or(&value);
    let stripped = without_open.strip_suffix(']').unwrap_or(without_open);
    let parts: Vec<&str> = stripped.split('.').collect();
    if parts.len() != 4 || parts[0] != "127" {
        return false;
    }
    parts.iter().all(|part| {
        !part.is_empty()
            && part.len() <= 3
            && part.bytes().all(|byte| byte.is_ascii_digit())
            && part.parse::<u32>().is_ok_and(|value| value <= 255)
    })
}

/// 列表摘要用的地址（不带 scheme 与凭据；解析失败时原样回显 server）。
pub fn proxy_preset_address(preset: &ProxyPreset) -> String {
    match parse_proxy_preset_target(preset) {
        Some(target) => format!("{}:{}", target.host, target.port),
        None => preset.server.trim().to_owned(),
    }
}

/// 保存期校验的前端镜像（后端 `validate_proxy_presets` 是最终闸门）；
/// 返回可直接交给 `t()` 的文案键，合法时 `None`。
pub fn proxy_preset_issue(
    preset: &ProxyPreset,
    presets: &[ProxyPreset],
    gateway_port: i64,
) -> Option<&'static str> {
    let name = preset.name.trim();
    if name.is_empty() {
        return Some("Preset name is required.");
    }
    let duplicated = presets.iter().any(|other| {
        other.id != preset.id && other.name.trim().to_lowercase() == name.to_lowercase()
    });
    if duplicated {
        return Some("Preset name already exists.");
    }
    let server = preset.server.trim();
    if server.is_empty() {
        return Some("Proxy server is required.");
    }
    let (_, scheme) = split_proxy_server(server);
    if !PROXY_PRESET_SCHEMES.contains(&scheme.as_str()) {
        return Some("Only http, https, socks5 and socks5h are supported.");
    }
    let Some(target) = parse_proxy_preset_target(preset) else {
        return Some("Port must be between 1 and 65535.");
    };
    if target.port == gateway_port && is_loopback_proxy_host(&target.host) {
        return Some(
            "This proxy points at WRouter's own gateway port and would loop requests back.",
        );
    }
    None
}

/// 各预设被多少供应商引用（全局默认策略的引用不计入）。
pub fn proxy_preset_reference_counts(
    providers: &[GatewayProviderConfig],
) -> BTreeMap<String, usize> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for provider in providers {
        let preset_id = provider
            .proxy
            .as_ref()
            .and_then(Value::as_object)
            .filter(|proxy| proxy.get("mode").and_then(Value::as_str) == Some("preset"))
            .and_then(|proxy| proxy.get("presetId"))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if !preset_id.is_empty() {
            *counts.entry(preset_id.to_owned()).or_insert(0) += 1;
        }
    }
    counts
}

/// 供应商的生效覆盖（预设已删 → `None` = 跟随全局默认）。
pub fn provider_proxy_override(
    provider: Option<&GatewayProviderConfig>,
    presets: &[ProxyPreset],
) -> Option<ProviderProxyOverride> {
    let proxy = provider.and_then(|provider| provider.proxy.as_ref());
    normalize_provider_proxy(proxy, presets)
}

/// 供应商表单「网络代理」的模式档位（缺省/非法一律 inherit）。
pub fn provider_proxy_mode(proxy: Option<&ProviderProxyOverride>) -> &'static str {
    match proxy.map(|proxy| proxy.mode.as_str()) {
        Some("direct") => "direct",
        Some("preset") => "preset",
        _ => "inherit",
    }
}

/// 覆盖字段 → 表单选择（编辑已存供应商时的初值）。
pub fn proxy_selection_from_override(proxy: Option<&ProviderProxyOverride>) -> ProxySelection {
    ProxySelection {
        mode: provider_proxy_mode(proxy),
        preset_id: match proxy {
            Some(proxy) if proxy.mode == "preset" => proxy.preset_id.clone().unwrap_or_default(),
            _ => String::new(),
        },
    }
}

/// 表单选择 → 落库的覆盖字段；`inherit`、或选了「自定义代理」但还没选到具体
/// 预设时返回 `None`（不写 `proxy` 键）。
pub fn proxy_override_from_selection(mode: &str, preset_id: &str) -> Option<ProviderProxyOverride> {
    if mode == "direct" {
        return Some(ProviderProxyOverride {
            mode: "direct".to_owned(),
            preset_id: None,
            extra: Map::new(),
        });
    }
    let trimmed = preset_id.trim();
    if mode == "preset" && !trimmed.is_empty() {
        Some(ProviderProxyOverride {
            mode: "preset".to_owned(),
            preset_id: Some(trimmed.to_owned()),
            extra: Map::new(),
        })
    } else {
        None
    }
}

/// 全局默认策略的展示文案。
pub fn global_proxy_summary(
    upstream: &ProxyUpstreamConfig,
    presets: &[ProxyPreset],
    translate: &dyn Fn(&str) -> String,
) -> String {
    if upstream.mode == "none" {
        return translate("Do not use proxy");
    }
    match find_proxy_preset(presets, Some(upstream.preset_id.as_str())) {
        Some(preset) => preset.name.clone(),
        None => translate("No proxy preset selected"),
    }
}

/// 供应商条目代理图标的解析形态：显式覆盖用其自身；「跟随全局默认」解析
/// 全局策略（预设缺失按直连）。
pub fn resolved_proxy_icon_mode(
    override_: Option<&ProviderProxyOverride>,
    upstream: &ProxyUpstreamConfig,
    presets: &[ProxyPreset],
) -> &'static str {
    if let Some(proxy) = override_ {
        if proxy.mode == "direct" {
            return "direct";
        }
        if proxy.mode == "preset" {
            return "preset";
        }
    }
    if upstream.mode == "preset"
        && find_proxy_preset(presets, Some(upstream.preset_id.as_str())).is_some()
    {
        "preset"
    } else {
        "direct"
    }
}

/// 供应商代理来源的展示文案（列表/详情摘要）。
pub fn provider_proxy_summary(
    proxy: Option<&ProviderProxyOverride>,
    presets: &[ProxyPreset],
    translate: &dyn Fn(&str) -> String,
) -> String {
    if let Some(proxy) = proxy {
        if proxy.mode == "direct" {
            return translate("Direct connection");
        }
        if proxy.mode == "preset"
            && let Some(preset) = find_proxy_preset(presets, proxy.preset_id.as_deref())
        {
            return preset.name.clone();
        }
    }
    translate("Follow global default")
}

/// 探针/测速载荷里的代理覆盖；inherit → `None`（后端回落全局默认）。
pub fn probe_proxy_payload(proxy: Option<&ProviderProxyOverride>) -> Option<ProviderProxyOverride> {
    let proxy = proxy?;
    if proxy.mode == "direct" {
        return Some(ProviderProxyOverride {
            mode: "direct".to_owned(),
            preset_id: None,
            extra: Map::new(),
        });
    }
    if proxy.mode == "preset"
        && let Some(preset_id) = proxy.preset_id.as_deref().filter(|id| !id.is_empty())
    {
        return Some(ProviderProxyOverride {
            mode: "preset".to_owned(),
            preset_id: Some(preset_id.to_owned()),
            extra: Map::new(),
        });
    }
    None
}

/// 全局默认代理 URL（`proxy.upstream`: `mode = "preset"` 时按 `presetId` 取预设）；
/// 其余模式、预设缺失或结构非法一律 `None`（直连）。口径镜像后端
/// `wr_infra::proxy::resolve_proxy_decision` 的全局分支与 `ProxyPreset::to_proxy_url`。
pub fn global_upstream_proxy_url(config: &AppConfig) -> Option<String> {
    let upstream = config.proxy.upstream.as_ref()?;
    if upstream.mode.trim() != "preset" {
        return None;
    }
    let presets = config.proxy.presets.as_deref().unwrap_or(&[]);
    let preset = find_proxy_preset(presets, Some(upstream.preset_id.trim()))?;
    proxy_preset_url(preset)
}

/// 预设 → 代理 URL：`server` 可自带 scheme（白名单校验）与端口；未带端口时用
/// `port` 补全，凭据只在 `server` 未自带 userinfo 时注入。
fn proxy_preset_url(preset: &ProxyPreset) -> Option<String> {
    let server = preset.server.trim();
    if server.is_empty() {
        return None;
    }
    let (scheme, rest) = match server.split_once("://") {
        Some((scheme, rest)) => (scheme.trim().to_ascii_lowercase(), rest),
        None => ("http".to_owned(), server),
    };
    if !PROXY_PRESET_SCHEMES.contains(&scheme.as_str()) {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let (userinfo, host_port) = match authority.rsplit_once('@') {
        Some((user, host)) => (Some(user), host),
        None => (None, authority),
    };
    if host_port.is_empty() {
        return None;
    }
    let authority = match userinfo {
        Some(_) => authority.to_owned(),
        None if !preset.username.is_empty() && !preset.password.is_empty() => {
            format!("{}:{}@{host_port}", preset.username, preset.password)
        }
        None => host_port.to_owned(),
    };
    let host_literal = authority
        .rsplit_once('@')
        .map(|(_, host)| host)
        .unwrap_or(authority.as_str());
    let has_port = host_literal
        .rsplit_once(':')
        .map(|(_, port)| port.parse::<u16>().is_ok())
        .unwrap_or(false);
    let authority = if has_port {
        authority
    } else {
        if !(1..=65535).contains(&preset.port) {
            return None;
        }
        format!("{authority}:{}", preset.port)
    };
    Some(format!("{scheme}://{authority}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn identity(value: &str) -> String {
        value.to_owned()
    }

    fn preset() -> ProxyPreset {
        ProxyPreset {
            id: "clash".to_owned(),
            name: "Clash 本地".to_owned(),
            password: String::new(),
            port: 7890,
            server: "127.0.0.1".to_owned(),
            username: String::new(),
            extra: Map::new(),
        }
    }

    fn upstream(mode: &str, preset_id: &str) -> ProxyUpstreamConfig {
        ProxyUpstreamConfig {
            mode: mode.to_owned(),
            preset_id: preset_id.to_owned(),
            extra: Map::new(),
        }
    }

    fn provider(patch: Value) -> GatewayProviderConfig {
        let mut base = json!({"id": "p1", "models": [], "name": "P1"});
        if let (Some(target), Some(patch_map)) = (base.as_object_mut(), patch.as_object()) {
            for (key, value) in patch_map {
                target.insert(key.clone(), value.clone());
            }
        }
        serde_json::from_value(base).expect("测试供应商配置可反序列化")
    }

    fn override_with(mode: &str, preset_id: Option<&str>) -> ProviderProxyOverride {
        ProviderProxyOverride {
            mode: mode.to_owned(),
            preset_id: preset_id.map(str::to_owned),
            extra: Map::new(),
        }
    }

    #[test]
    fn parse_proxy_preset_target_matches_backend() {
        assert_eq!(
            parse_proxy_preset_target(&preset()),
            Some(ProxyTarget {
                host: "127.0.0.1".to_owned(),
                port: 7890
            })
        );
        let mut with_server = preset();
        with_server.server = "socks5://127.0.0.1:1080".to_owned();
        with_server.port = 0;
        assert_eq!(
            parse_proxy_preset_target(&with_server),
            Some(ProxyTarget {
                host: "127.0.0.1".to_owned(),
                port: 1080
            })
        );
        let mut named = preset();
        named.server = "gw.corp".to_owned();
        named.port = 8080;
        assert_eq!(
            parse_proxy_preset_target(&named),
            Some(ProxyTarget {
                host: "gw.corp".to_owned(),
                port: 8080
            })
        );

        let mut with_auth = preset();
        with_auth.password = "p".to_owned();
        with_auth.username = "u".to_owned();
        with_auth.server = "http://u:p@proxy.lan/extra".to_owned();
        assert_eq!(
            parse_proxy_preset_target(&with_auth),
            Some(ProxyTarget {
                host: "proxy.lan".to_owned(),
                port: 7890
            })
        );
        let mut ipv6 = preset();
        ipv6.server = "[::1]".to_owned();
        ipv6.port = 1080;
        assert_eq!(
            parse_proxy_preset_target(&ipv6),
            Some(ProxyTarget {
                host: "[::1]".to_owned(),
                port: 1080
            })
        );
        let mut ipv6_scheme = preset();
        ipv6_scheme.server = "socks5h://[::1]:1080".to_owned();
        assert_eq!(
            parse_proxy_preset_target(&ipv6_scheme),
            Some(ProxyTarget {
                host: "[::1]".to_owned(),
                port: 1080
            })
        );

        let mut blank = preset();
        blank.server = "   ".to_owned();
        assert_eq!(parse_proxy_preset_target(&blank), None);
        let mut ftp = preset();
        ftp.server = "ftp://proxy.lan".to_owned();
        assert_eq!(parse_proxy_preset_target(&ftp), None);
        let mut zero_port = preset();
        zero_port.port = 0;
        assert_eq!(parse_proxy_preset_target(&zero_port), None);
        let mut big_port = preset();
        big_port.port = 70000;
        assert_eq!(parse_proxy_preset_target(&big_port), None);

        assert_eq!(proxy_preset_address(&preset()), "127.0.0.1:7890");
        let mut with_auth = preset();
        with_auth.password = "secret".to_owned();
        with_auth.username = "u".to_owned();
        with_auth.server = "http://proxy.lan".to_owned();
        assert_eq!(proxy_preset_address(&with_auth), "proxy.lan:7890");
    }

    #[test]
    fn loopback_proxy_host_family() {
        for host in [
            "localhost",
            "127.0.0.1",
            "127.0.0.7",
            "::1",
            "[::1]",
            "0.0.0.0",
            "LOCALHOST",
        ] {
            assert!(is_loopback_proxy_host(host), "{host}");
        }
        for host in [
            "gw.corp",
            "128.0.0.1",
            "127.999.1.1",
            "127.0.0",
            "[fe80::1]",
        ] {
            assert!(!is_loopback_proxy_host(host), "{host}");
        }
    }

    #[test]
    fn proxy_preset_issue_validates_fields() {
        let presets = vec![preset()];
        let mut blank_name = preset();
        blank_name.id = "other".to_owned();
        blank_name.name = "  ".to_owned();
        assert_eq!(
            proxy_preset_issue(&blank_name, &presets, 3460),
            Some("Preset name is required.")
        );
        let mut duplicate = preset();
        duplicate.id = "other".to_owned();
        duplicate.name = "clash 本地".to_owned();
        assert_eq!(
            proxy_preset_issue(&duplicate, &presets, 3460),
            Some("Preset name already exists.")
        );
        // 自身（同 id）不算重名。
        assert_eq!(proxy_preset_issue(&preset(), &presets, 3460), None);

        let mut named = preset();
        named.id = "x".to_owned();
        named.name = "X".to_owned();
        let mut no_server = named.clone();
        no_server.server = String::new();
        assert_eq!(
            proxy_preset_issue(&no_server, &presets, 3460),
            Some("Proxy server is required.")
        );
        let mut ftp = named.clone();
        ftp.server = "ftp://a.lan".to_owned();
        assert_eq!(
            proxy_preset_issue(&ftp, &presets, 3460),
            Some("Only http, https, socks5 and socks5h are supported.")
        );
        let mut zero_port = named.clone();
        zero_port.port = 0;
        assert_eq!(
            proxy_preset_issue(&zero_port, &presets, 3460),
            Some("Port must be between 1 and 65535.")
        );
        let mut socks = named.clone();
        socks.server = "socks5h://a.lan".to_owned();
        assert_eq!(proxy_preset_issue(&socks, &presets, 3460), None);

        let mut self_loop = named.clone();
        self_loop.port = 3460;
        assert_eq!(
            proxy_preset_issue(&self_loop, &presets, 3460),
            Some("This proxy points at WRouter's own gateway port and would loop requests back.")
        );
        let mut http_loop = named.clone();
        http_loop.server = "http://127.0.0.1:3460".to_owned();
        assert!(
            proxy_preset_issue(&http_loop, &presets, 3460)
                .unwrap_or("")
                .contains("loop requests back")
        );
        assert_eq!(proxy_preset_issue(&named, &presets, 3460), None);
        let mut remote_same_port = named.clone();
        remote_same_port.port = 3460;
        remote_same_port.server = "gw.corp".to_owned();
        assert_eq!(proxy_preset_issue(&remote_same_port, &presets, 3460), None);
    }

    #[test]
    fn reference_counts_and_summaries() {
        let mut corp = preset();
        corp.id = "corp".to_owned();
        corp.name = "公司网关".to_owned();
        corp.port = 8080;
        corp.server = "gw.corp".to_owned();
        let presets = vec![preset(), corp];

        let counts = proxy_preset_reference_counts(&[
            provider(json!({"id": "a", "proxy": {"mode": "preset", "presetId": "clash"}})),
            provider(json!({"id": "b", "proxy": {"mode": "preset", "presetId": "clash"}})),
            provider(json!({"id": "c", "proxy": {"mode": "preset", "presetId": "corp"}})),
            provider(json!({"id": "d", "proxy": {"mode": "direct"}})),
            provider(json!({"id": "e"})),
        ]);
        assert_eq!(counts.get("clash"), Some(&2));
        assert_eq!(counts.get("corp"), Some(&1));
        assert_eq!(counts.len(), 2);

        assert_eq!(
            global_proxy_summary(&upstream("none", ""), &presets, &identity),
            "Do not use proxy"
        );
        assert_eq!(
            global_proxy_summary(&upstream("preset", "corp"), &presets, &identity),
            "公司网关"
        );
        assert_eq!(
            global_proxy_summary(&upstream("preset", ""), &presets, &identity),
            "No proxy preset selected"
        );

        let direct = override_with("direct", None);
        let corp_override = override_with("preset", Some("corp"));
        let gone = override_with("preset", Some("gone"));
        assert_eq!(
            provider_proxy_summary(Some(&direct), &presets, &identity),
            "Direct connection"
        );
        assert_eq!(
            provider_proxy_summary(Some(&corp_override), &presets, &identity),
            "公司网关"
        );
        assert_eq!(
            provider_proxy_summary(None, &presets, &identity),
            "Follow global default"
        );
        assert_eq!(
            provider_proxy_summary(Some(&gone), &presets, &identity),
            "Follow global default"
        );

        let hit = provider_proxy_override(
            Some(&provider(
                json!({"proxy": {"mode": "preset", "presetId": "clash"}}),
            )),
            &presets,
        )
        .expect("命中预设");
        assert_eq!(hit.mode, "preset");
        assert_eq!(hit.preset_id.as_deref(), Some("clash"));
        assert_eq!(
            provider_proxy_override(
                Some(&provider(
                    json!({"proxy": {"mode": "preset", "presetId": "gone"}})
                )),
                &presets
            ),
            None
        );
        assert_eq!(
            provider_proxy_override(Some(&provider(json!({}))), &presets),
            None
        );
    }

    #[test]
    fn selection_override_and_icon_mode() {
        let clash = preset();
        let none_upstream = upstream("none", "");
        let preset_upstream = upstream("preset", "clash");
        let gone_upstream = upstream("preset", "gone");
        let direct = override_with("direct", None);
        let clash_override = override_with("preset", Some("clash"));
        let presets = vec![clash];
        assert_eq!(
            resolved_proxy_icon_mode(Some(&direct), &none_upstream, &presets),
            "direct"
        );
        assert_eq!(
            resolved_proxy_icon_mode(Some(&clash_override), &none_upstream, &presets),
            "preset"
        );
        assert_eq!(
            resolved_proxy_icon_mode(None, &none_upstream, &presets),
            "direct"
        );
        assert_eq!(
            resolved_proxy_icon_mode(None, &preset_upstream, &presets),
            "preset"
        );
        assert_eq!(
            resolved_proxy_icon_mode(None, &gone_upstream, &presets),
            "direct"
        );

        assert_eq!(proxy_override_from_selection("inherit", ""), None);
        let direct_selected = proxy_override_from_selection("direct", "").expect("直连覆盖");
        assert_eq!(direct_selected.mode, "direct");
        assert_eq!(direct_selected.preset_id, None);
        assert_eq!(proxy_override_from_selection("preset", ""), None);
        let preset_selected = proxy_override_from_selection("preset", " clash ").expect("预设覆盖");
        assert_eq!(preset_selected.mode, "preset");
        assert_eq!(preset_selected.preset_id.as_deref(), Some("clash"));

        assert_eq!(
            proxy_selection_from_override(None),
            ProxySelection {
                mode: "inherit",
                preset_id: String::new()
            }
        );
        assert_eq!(
            proxy_selection_from_override(Some(&direct)),
            ProxySelection {
                mode: "direct",
                preset_id: String::new()
            }
        );
        assert_eq!(
            proxy_selection_from_override(Some(&clash_override)),
            ProxySelection {
                mode: "preset",
                preset_id: "clash".to_owned()
            }
        );

        assert_eq!(probe_proxy_payload(None), None);
        assert_eq!(
            probe_proxy_payload(Some(&override_with("inherit", None))),
            None
        );
        let payload = probe_proxy_payload(Some(&direct)).expect("直连载荷");
        assert_eq!(payload.mode, "direct");
        assert_eq!(payload.preset_id, None);
        assert_eq!(
            probe_proxy_payload(Some(&override_with("preset", None))),
            None
        );
        let payload = probe_proxy_payload(Some(&clash_override)).expect("预设载荷");
        assert_eq!(payload.mode, "preset");
        assert_eq!(payload.preset_id.as_deref(), Some("clash"));
    }

    #[test]
    fn preset_factory_creates_unique_ids_and_empty_fields() {
        let created = create_proxy_preset();
        assert!(created.id.starts_with("preset-"));
        assert_eq!(created.name, "");
        assert_eq!(created.server, "");
        assert_eq!(created.port, 0);
        assert_ne!(create_proxy_preset_id(), created.id);
        assert_eq!(
            find_proxy_preset(std::slice::from_ref(&created), Some(&created.id)),
            Some(&created)
        );
        assert_eq!(
            find_proxy_preset(std::slice::from_ref(&created), Some("missing")),
            None
        );
        assert_eq!(
            find_proxy_preset(std::slice::from_ref(&created), None),
            None
        );
        assert_eq!(DEFAULT_PROXY_PRESET_PORT, 7890);
        assert_eq!(PROXY_PRESET_SCHEMES, ["http", "https", "socks5", "socks5h"]);
        assert_eq!(
            PROXY_TEST_TARGETS[0],
            "https://www.gstatic.com/generate_204"
        );
        assert_eq!(PROXY_TEST_TARGETS.len(), 7);
    }

    fn config_with_proxy(upstream: Value, presets: Value) -> AppConfig {
        serde_json::from_value(json!({
            "proxy": { "upstream": upstream, "presets": presets },
        }))
        .unwrap()
    }

    #[test]
    fn global_upstream_proxy_url_resolves_preset_only() {
        let presets =
            json!([{"id": "clash", "name": "Clash", "server": "127.0.0.1", "port": 7890}]);
        let config = config_with_proxy(
            json!({"mode": "preset", "presetId": "clash"}),
            presets.clone(),
        );
        assert_eq!(
            global_upstream_proxy_url(&config).as_deref(),
            Some("http://127.0.0.1:7890")
        );
        let config = config_with_proxy(json!({"mode": "none", "presetId": ""}), presets.clone());
        assert_eq!(global_upstream_proxy_url(&config), None);
        let config = config_with_proxy(json!({"mode": "preset", "presetId": "missing"}), presets);
        assert_eq!(global_upstream_proxy_url(&config), None);
        assert_eq!(global_upstream_proxy_url(&AppConfig::default()), None);
    }

    #[test]
    fn global_upstream_proxy_url_matches_backend_preset_url_rules() {
        let config = config_with_proxy(
            json!({"mode": "preset", "presetId": "p"}),
            json!([{"id": "p", "server": "socks5://127.0.0.1", "port": 1080}]),
        );
        assert_eq!(
            global_upstream_proxy_url(&config).as_deref(),
            Some("socks5://127.0.0.1:1080")
        );

        // server 自带端口与凭据优先；未自带时补注入 username:password。
        let config = config_with_proxy(
            json!({"mode": "preset", "presetId": "p"}),
            json!([{"id": "p", "server": "u:pw@proxy.lan:8888", "port": 7890}]),
        );
        assert_eq!(
            global_upstream_proxy_url(&config).as_deref(),
            Some("http://u:pw@proxy.lan:8888")
        );
        let config = config_with_proxy(
            json!({"mode": "preset", "presetId": "p"}),
            json!([{"id": "p", "server": "proxy.lan", "port": 7890, "username": "u", "password": "pw"}]),
        );
        assert_eq!(
            global_upstream_proxy_url(&config).as_deref(),
            Some("http://u:pw@proxy.lan:7890")
        );

        // scheme 白名单与端口合法性。
        let config = config_with_proxy(
            json!({"mode": "preset", "presetId": "p"}),
            json!([{"id": "p", "server": "ftp://proxy.lan", "port": 21}]),
        );
        assert_eq!(global_upstream_proxy_url(&config), None);
        let config = config_with_proxy(
            json!({"mode": "preset", "presetId": "p"}),
            json!([{"id": "p", "server": "proxy.lan", "port": 0}]),
        );
        assert_eq!(global_upstream_proxy_url(&config), None);
    }
}
