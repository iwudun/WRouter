//! 配置归一（移植 `pages/home/shared/config.ts` + `frontend/src/config.ts` 的
//! 默认配置工厂）。
//!
//! 与后端 `AppConfig::from_json` 同口径的宽容归一：坏值回落默认、不阻塞
//! 加载。归一结果保持 `AppConfig` DTO 形状，供界面草稿与保存链路使用。

use serde_json::{Map, Value};

use crate::api_keys::normalize_api_keys;
use crate::common::normalize_theme_preference;
use crate::dto::config::{
    AppConfig, CostConfig, GatewayRuntimeConfig, ObservabilityConfig, ProviderProxyOverride,
    ProxyPreset, ProxyRouteTarget, ProxyRuntimeConfig, ProxyUpstreamConfig, SavingsConfig,
};
use crate::dto::providers::GatewayProviderConfig;
use crate::model_groups::normalize_model_groups;
use crate::router_fallback::normalize_router_config;

/// 默认代理路由目标（`DEFAULT_PROXY_TARGETS`）。
pub fn default_proxy_targets() -> Vec<ProxyRouteTarget> {
    let target = |host: &str, paths: &[&str]| ProxyRouteTarget {
        host: host.to_owned(),
        paths: Some(paths.iter().map(|path| (*path).to_owned()).collect()),
        extra: Map::new(),
    };
    vec![
        target(
            "api.anthropic.com",
            &["/v1/messages", "/v1/messages/count_tokens"],
        ),
        target(
            "api.openai.com",
            &["/v1/chat/completions", "/v1/responses", "/v1/models"],
        ),
        target(
            "generativelanguage.googleapis.com",
            &["/v1beta/models", "/v1/models"],
        ),
        target(
            "openrouter.ai",
            &[
                "/api/v1/chat/completions",
                "/api/v1/responses",
                "/api/v1/models",
            ],
        ),
        target(
            "api.deepseek.com",
            &[
                "/chat/completions",
                "/v1/chat/completions",
                "/models",
                "/v1/models",
            ],
        ),
        target("api.mistral.ai", &["/v1/chat/completions", "/v1/models"]),
    ]
}

/// 默认配置（`createDefaultAppConfig`）；`generated_config_file` 由调用方给出。
pub fn default_app_config(generated_config_file: &str) -> AppConfig {
    AppConfig {
        version: 2,
        preferred_provider: String::new(),
        providers: Vec::new(),
        api_keys: Vec::new(),
        api_key: None,
        policies: Value::Object(Map::new()),
        reliability: Value::Object(Map::new()),
        savings: SavingsConfig {
            prefix_pin: Default::default(),
            sticky: crate::dto::config::SavingsStickyConfig {
                enabled: false,
                ttl_secs: 900,
                cache_cold_secs: 300,
                extra: Map::new(),
            },
            extra: Map::new(),
        },
        model_groups: Vec::new(),
        cost: CostConfig::default(),
        theme: "system".to_owned(),
        launch_at_login: false,
        host: None,
        port: None,
        router_endpoint: None,
        gateway: GatewayRuntimeConfig {
            enabled: Some(true),
            generated_config_file: Some(generated_config_file.to_owned()),
            host: Some("127.0.0.1".to_owned()),
            port: Some(3460),
            extra: Map::new(),
        },
        proxy: ProxyRuntimeConfig {
            browser_mode: Some(true),
            host: Some("127.0.0.1".to_owned()),
            mode: Some("gateway".to_owned()),
            port: Some(7890),
            presets: Some(Vec::new()),
            targets: Some(default_proxy_targets()),
            test_targets: None,
            upstream: Some(ProxyUpstreamConfig::default()),
            extra: Map::new(),
        },
        observability: ObservabilityConfig {
            call_logs: Some(true),
            capture_bodies: Some(false),
            body_retention_days: Some(7),
            extra: Map::new(),
        },
        security: None,
        router: crate::dto::config::RouterConfig {
            fallback: crate::dto::config::RouterFallbackConfig {
                mode: Some("off".to_owned()),
                models: Some(Vec::new()),
                retry_count: Some(1),
                extra: Map::new(),
            },
            extra: Map::new(),
        },
        extra: Map::new(),
    }
}

/// 配置归一（`normalizeConfig`）。
pub fn normalize_config(config: AppConfig) -> AppConfig {
    let router_value = serde_json::to_value(&config.router).ok();
    let router = normalize_router_config(router_value.as_ref());

    let api_keys_value = serde_json::to_value(&config.api_keys).unwrap_or(Value::Array(Vec::new()));
    let api_keys = normalize_api_keys(&api_keys_value, config.api_key.as_deref());
    let legacy_key = Some(
        api_keys
            .first()
            .and_then(|key| key.key.clone())
            .unwrap_or_default(),
    );

    let providers = if config.providers.is_empty() {
        match config.extra.get("providers") {
            Some(Value::Array(items)) => items
                .iter()
                .filter_map(|item| {
                    serde_json::from_value::<GatewayProviderConfig>(item.clone()).ok()
                })
                .collect(),
            _ => Vec::new(),
        }
    } else {
        config.providers
    };

    let model_groups_value =
        serde_json::to_value(&config.model_groups).unwrap_or(Value::Array(Vec::new()));
    let model_groups = normalize_model_groups(Some(&model_groups_value));

    let gateway = normalize_gateway_config(config.gateway);
    let theme = normalize_theme_preference(Some(&Value::String(config.theme))).to_owned();

    AppConfig {
        version: config.version.max(2),
        preferred_provider: config.preferred_provider,
        providers,
        api_keys,
        api_key: legacy_key,
        policies: config.policies,
        reliability: config.reliability,
        savings: normalize_savings_config(config.savings),
        model_groups,
        cost: normalize_cost_config(config.cost),
        theme,
        launch_at_login: config.launch_at_login,
        host: config.host,
        port: config.port,
        router_endpoint: config.router_endpoint,
        gateway,
        proxy: normalize_proxy_config(config.proxy),
        observability: normalize_observability_config(config.observability),
        security: config.security,
        router,
        extra: config.extra,
    }
}

fn normalize_gateway_config(config: GatewayRuntimeConfig) -> GatewayRuntimeConfig {
    GatewayRuntimeConfig {
        enabled: Some(config.enabled.unwrap_or(true)),
        generated_config_file: Some(config.generated_config_file.unwrap_or_default()),
        host: Some(config.host.unwrap_or_else(|| "127.0.0.1".to_owned())),
        port: Some(config.port.unwrap_or(3460)),
        extra: config.extra,
    }
}

/// 全局费用配置归一：非有限/非正汇率回退 7.2；币种 DTO 已保证 CNY/USD。
pub fn normalize_cost_config(config: CostConfig) -> CostConfig {
    let rate = config.usd_cny_rate;
    CostConfig {
        display_currency: config.display_currency,
        usd_cny_rate: if rate.is_finite() && rate > 0.0 {
            rate
        } else {
            7.2
        },
        extra: config.extra,
    }
}

/// 缓存亲和全局配置归一（`savings`）：负值夹到 0。
pub fn normalize_savings_config(config: SavingsConfig) -> SavingsConfig {
    SavingsConfig {
        prefix_pin: crate::dto::config::SavingsPrefixPinConfig {
            enabled: config.prefix_pin.enabled,
            extra: config.prefix_pin.extra,
        },
        sticky: crate::dto::config::SavingsStickyConfig {
            enabled: config.sticky.enabled,
            ttl_secs: config.sticky.ttl_secs.max(0),
            cache_cold_secs: config.sticky.cache_cold_secs.max(0),
            extra: config.sticky.extra,
        },
        extra: config.extra,
    }
}

pub fn normalize_observability_config(config: ObservabilityConfig) -> ObservabilityConfig {
    ObservabilityConfig {
        call_logs: Some(config.call_logs.unwrap_or(true)),
        capture_bodies: Some(config.capture_bodies.unwrap_or(false)),
        body_retention_days: Some(config.body_retention_days.unwrap_or(7).max(0)),
        extra: config.extra,
    }
}

/// 代理配置归一（`normalizeProxyConfig`）。
pub fn normalize_proxy_config(config: ProxyRuntimeConfig) -> ProxyRuntimeConfig {
    let presets_value = config
        .presets
        .as_ref()
        .and_then(|presets| serde_json::to_value(presets).ok());
    let presets = normalize_proxy_presets(presets_value.as_ref());
    let upstream_value = config
        .upstream
        .as_ref()
        .and_then(|upstream| serde_json::to_value(upstream).ok());
    let upstream = normalize_proxy_upstream_config(upstream_value.as_ref(), &presets);
    ProxyRuntimeConfig {
        browser_mode: config.browser_mode,
        host: config.host,
        mode: config.mode,
        port: config.port,
        presets: Some(presets),
        targets: Some(config.targets.unwrap_or_else(default_proxy_targets)),
        test_targets: Some(normalize_proxy_test_targets(
            config
                .test_targets
                .as_ref()
                .and_then(|targets| serde_json::to_value(targets).ok())
                .as_ref(),
        )),
        upstream: Some(upstream),
        extra: config.extra,
    }
}

fn js_finite_number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                Some(0.0)
            } else {
                trimmed
                    .parse::<f64>()
                    .ok()
                    .filter(|value| value.is_finite())
            }
        }
        Value::Bool(true) => Some(1.0),
        Value::Bool(false) | Value::Null => Some(0.0),
        _ => None,
    }
}

/// 命名代理预设归一（`normalizeProxyPresets`，与后端 `parse_proxy_presets`
/// 同口径）：id 非空、重复首个胜出、非法项丢弃、name 缺省回退 id、端口只
/// 取整不钳制（范围校验由 `proxy_presets::proxy_preset_issue` 与后端负责）。
pub fn normalize_proxy_presets(presets: Option<&Value>) -> Vec<ProxyPreset> {
    let Some(Value::Array(items)) = presets else {
        return Vec::new();
    };
    let mut seen = std::collections::HashSet::new();
    let mut normalized = Vec::new();
    for item in items {
        let Some(object) = item.as_object() else {
            continue;
        };
        let id = object
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if id.is_empty() || !seen.insert(id.to_owned()) {
            continue;
        }
        let name = object
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let port = object
            .get("port")
            .and_then(js_finite_number)
            .map(|value| value.trunc() as i64)
            .unwrap_or(0);
        normalized.push(ProxyPreset {
            id: id.to_owned(),
            name: if name.is_empty() {
                id.to_owned()
            } else {
                name.to_owned()
            },
            password: object
                .get("password")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            port,
            server: object
                .get("server")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("")
                .to_owned(),
            username: object
                .get("username")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("")
                .to_owned(),
            extra: Map::new(),
        });
    }
    normalized
}

/// 全局默认策略归一（`normalizeProxyUpstreamConfig`）：`presetId` 指向不存在
/// 的预设时清空；`system` / `custom` 等退役模式回落 `none`。
pub fn normalize_proxy_upstream_config(
    config: Option<&Value>,
    presets: &[ProxyPreset],
) -> ProxyUpstreamConfig {
    let record = config.and_then(Value::as_object);
    let mode = match record
        .and_then(|record| record.get("mode"))
        .and_then(Value::as_str)
    {
        Some("none") => "none",
        Some("preset") => "preset",
        _ => "none",
    };
    let preset_id = record
        .and_then(|record| record.get("presetId"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_owned();
    let preset_id = if mode == "preset" && !presets.iter().any(|preset| preset.id == preset_id) {
        String::new()
    } else {
        preset_id
    };
    ProxyUpstreamConfig {
        mode: mode.to_owned(),
        preset_id,
        extra: Map::new(),
    }
}

/// 自定义代理检测目标归一：http/https、去重保序、最多 12 条。
pub fn normalize_proxy_test_targets(value: Option<&Value>) -> Vec<String> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let Some(item) = item.as_str() else {
            continue;
        };
        let url = item.trim();
        let lower = url.to_ascii_lowercase();
        if !(lower.starts_with("http://") || lower.starts_with("https://"))
            || !seen.insert(url.to_owned())
        {
            continue;
        }
        out.push(url.to_owned());
        if out.len() >= 12 {
            break;
        }
    }
    out
}

/// 供应商级代理覆盖归一（`normalizeProviderProxy`）：`direct` 保留，
/// `preset` 必须命中现有预设，其余（含 `inherit` / 预设已删）→ `None`。
pub fn normalize_provider_proxy(
    proxy: Option<&Value>,
    presets: &[ProxyPreset],
) -> Option<ProviderProxyOverride> {
    let record = proxy.and_then(Value::as_object)?;
    match record.get("mode").and_then(Value::as_str) {
        Some("direct") => Some(ProviderProxyOverride {
            mode: "direct".to_owned(),
            preset_id: None,
            extra: Map::new(),
        }),
        Some("preset") => {
            let preset_id = record
                .get("presetId")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("")
                .to_owned();
            if presets.iter().any(|preset| preset.id == preset_id) {
                Some(ProviderProxyOverride {
                    mode: "preset".to_owned(),
                    preset_id: Some(preset_id),
                    extra: Map::new(),
                })
            } else {
                None
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn proxy_presets_normalize_like_backend() {
        let normalized = normalize_proxy_presets(Some(&json!([
            {"id": " p1 ", "name": "  First  ", "password": "pw", "port": 7890, "server": " a.lan ", "username": " u "},
            {"id": "p1", "name": "Dup", "port": 1080, "server": "b.lan"},
            {"id": "", "name": "No id", "port": 1, "server": "c.lan"},
            {"name": "Missing id", "port": 2, "server": "d.lan"},
            "junk"
        ])));
        assert_eq!(normalized.len(), 1);
        let preset = &normalized[0];
        assert_eq!(preset.id, "p1");
        assert_eq!(preset.name, "First");
        assert_eq!(preset.password, "pw");
        assert_eq!(preset.port, 7890);
        assert_eq!(preset.server, "a.lan");
        assert_eq!(preset.username, "u");
        assert!(normalize_proxy_presets(None).is_empty());
        assert!(normalize_proxy_presets(Some(&json!("nope"))).is_empty());
        assert_eq!(
            normalize_proxy_presets(Some(&json!([{"id": "p", "port": 7890.9}])))[0].port,
            7890
        );
        assert_eq!(
            normalize_proxy_presets(Some(&json!([{"id": "p", "port": 99999}])))[0].port,
            99999
        );
        assert_eq!(
            normalize_proxy_presets(Some(&json!([{"id": "p", "name": "   "}])))[0].name,
            "p"
        );
    }

    #[test]
    fn proxy_test_targets_filter_dedupe_and_cap() {
        let targets = normalize_proxy_test_targets(Some(&json!([
            "https://a.com",
            " http://b.com ",
            "ftp://c.com",
            "https://a.com",
            "nope"
        ])));
        assert_eq!(
            targets,
            vec!["https://a.com".to_owned(), "http://b.com".to_owned()]
        );
        assert!(normalize_proxy_test_targets(None).is_empty());
        assert!(normalize_proxy_test_targets(Some(&json!("https://a.com"))).is_empty());
        let twelve: Vec<String> = (0..15)
            .map(|index| format!("https://t{index}.com"))
            .collect();
        assert_eq!(normalize_proxy_test_targets(Some(&json!(twelve))).len(), 12);
    }

    #[test]
    fn proxy_upstream_mode_whitelist_and_dangling_reference() {
        let presets = normalize_proxy_presets(Some(
            &json!([{"id": "clash", "name": "Clash", "port": 7890}]),
        ));
        assert_eq!(
            normalize_proxy_upstream_config(
                Some(&json!({"mode": "none", "presetId": ""})),
                &presets
            )
            .mode,
            "none"
        );
        assert_eq!(
            normalize_proxy_upstream_config(
                Some(&json!({"mode": "system", "presetId": ""})),
                &presets
            )
            .mode,
            "none"
        );
        assert_eq!(
            normalize_proxy_upstream_config(
                Some(&json!({"mode": "custom", "presetId": ""})),
                &presets
            )
            .mode,
            "none"
        );
        let gone = normalize_proxy_upstream_config(
            Some(&json!({"mode": "preset", "presetId": "gone"})),
            &presets,
        );
        assert_eq!(gone.mode, "preset");
        assert_eq!(gone.preset_id, "");
        let hit = normalize_proxy_upstream_config(
            Some(&json!({"mode": "preset", "presetId": "clash"})),
            &presets,
        );
        assert_eq!(hit.preset_id, "clash");
    }

    #[test]
    fn provider_proxy_normalization_matches_backend() {
        let presets = normalize_proxy_presets(Some(
            &json!([{"id": "clash", "name": "Clash", "port": 7890}]),
        ));
        assert_eq!(
            normalize_provider_proxy(Some(&json!({"mode": "direct"})), &presets)
                .unwrap()
                .mode,
            "direct"
        );
        let hit = normalize_provider_proxy(
            Some(&json!({"mode": "preset", "presetId": "clash"})),
            &presets,
        )
        .unwrap();
        assert_eq!(hit.mode, "preset");
        assert_eq!(hit.preset_id.as_deref(), Some("clash"));
        assert!(normalize_provider_proxy(Some(&json!({"mode": "inherit"})), &presets).is_none());
        assert!(normalize_provider_proxy(None, &presets).is_none());
        assert!(normalize_provider_proxy(Some(&json!({"mode": "preset"})), &presets).is_none());
        assert!(
            normalize_provider_proxy(Some(&json!({"mode": "preset", "presetId": "  "})), &presets)
                .is_none()
        );
        assert!(
            normalize_provider_proxy(
                Some(&json!({"mode": "preset", "presetId": "gone"})),
                &presets
            )
            .is_none()
        );
        assert!(
            normalize_provider_proxy(Some(&json!({"mode": "round-robin"})), &presets).is_none()
        );
    }

    #[test]
    fn normalize_config_fills_defaults() {
        let mut config = default_app_config("generated.json");
        config.theme = "bogus".to_owned();
        config.cost.usd_cny_rate = f64::NAN;
        config.observability.body_retention_days = Some(-3);
        config.savings.sticky.ttl_secs = -5;
        let normalized = normalize_config(config);
        assert_eq!(normalized.theme, "system");
        assert_eq!(normalized.cost.usd_cny_rate, 7.2);
        assert_eq!(normalized.observability.body_retention_days, Some(0));
        assert_eq!(normalized.savings.sticky.ttl_secs, 0);
        assert_eq!(normalized.router.fallback.mode.as_deref(), Some("off"));
        assert_eq!(normalized.api_key.as_deref(), Some(""));
        assert_eq!(normalized.gateway.host.as_deref(), Some("127.0.0.1"));
        assert_eq!(normalized.proxy.targets.as_ref().unwrap().len(), 6);
    }
}
