//! 配置契约 DTO（`getConfig` / `saveConfig` / `saveApiKeys` 的配置形状）。
//!
//! 按后端 `AppConfig::to_dict(true)` 实际产出的形状建模；每个结构用
//! `#[serde(flatten)]` 保留未建模字段，`saveConfig` 整份替换时不会丢字段。
//! `gateway` / `proxy` / `observability` 是后端原样透传的配置块，字段一律
//! 可选（旧配置可能缺键）；缺失保持缺失（`skip_serializing_if`），不凭空
//! 生键。

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::dto::providers::GatewayProviderConfig;
use crate::format::DisplayCurrency;

/// `Router.fallback.retryCount` 上限（`ROUTER_FALLBACK_MAX_RETRY_COUNT`）。
pub const ROUTER_FALLBACK_MAX_RETRY_COUNT: i64 = 9999;

fn default_usd_cny_rate() -> f64 {
    7.2
}

fn default_theme() -> String {
    "system".to_owned()
}

/// 全局费用配置（`cost`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CostConfig {
    #[serde(default)]
    pub display_currency: DisplayCurrency,
    #[serde(default = "default_usd_cny_rate")]
    pub usd_cny_rate: f64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for CostConfig {
    fn default() -> Self {
        Self {
            display_currency: DisplayCurrency::Cny,
            usd_cny_rate: default_usd_cny_rate(),
            extra: Map::new(),
        }
    }
}

/// 会话粘性配置。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavingsStickyConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub ttl_secs: i64,
    #[serde(default)]
    pub cache_cold_secs: i64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SavingsPrefixPinConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 缓存亲和全局配置（历史键名 `savings`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavingsConfig {
    #[serde(default)]
    pub prefix_pin: SavingsPrefixPinConfig,
    #[serde(default)]
    pub sticky: SavingsStickyConfig,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 全局失败回退配置（`Router.fallback`）。
///
/// 字段全可选：后端 `to_dict` 原样写出存储的 fallback map（旧配置可能为空
/// 对象 `{}`），缺键保持缺键；默认值填充由 [`crate::router_fallback::normalize_router_fallback_config`]
/// 负责。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouterFallbackConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_count: Option<i64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `Router` 块（20261101_02 T3 起仅存全局失败回退）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RouterConfig {
    #[serde(default)]
    pub fallback: RouterFallbackConfig,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 网关运行配置块（`gateway`，后端原样透传的 map）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayRuntimeConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generated_config_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<i64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 代理路由目标。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyRouteTarget {
    #[serde(default)]
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paths: Option<Vec<String>>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 命名代理预设。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyPreset {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub port: i64,
    #[serde(default)]
    pub server: String,
    #[serde(default)]
    pub username: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 出站代理默认策略。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyUpstreamConfig {
    /// 白名单 `none` / `preset`；旧值（`system` / `custom`）在展示归一里视为
    /// 未知模式回落 `none`，这里保留原文以便无损往返。
    #[serde(default = "default_proxy_upstream_mode")]
    pub mode: String,
    #[serde(default)]
    pub preset_id: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn default_proxy_upstream_mode() -> String {
    "none".to_owned()
}

/// 代理配置块（`proxy`，后端原样透传的 map）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyRuntimeConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_mode: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presets: Option<Vec<ProxyPreset>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub targets: Option<Vec<ProxyRouteTarget>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test_targets: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream: Option<ProxyUpstreamConfig>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 可观测性配置块（`observability`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObservabilityConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_logs: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capture_bodies: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_retention_days: Option<i64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 路由密钥额度配置（`ApiKeyLimitConfig`）。
///
/// 2026-12-05 起只保留 Token 额度 / 金额额度 / 统计窗口；已下线的速率
/// 限制键（rpm/rph/rpd/tpm/tph/tpd、maxRequests、windowMs）落在 `extra`，
/// 原样往返、下一次保存自然清掉。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiKeyLimitConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_cost: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_cost_currency: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota_lifetime: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota_window_ms: Option<i64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 路由密钥（`APIKEYS` 数组元素；后端以原始字典数组存放）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiKeyConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<String>>,
    /// 允许的请求来源（`local` / `external`；缺失 = 全部来源，20261226_01）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_source: Option<String>,
    /// 允许的调用方 IP / CIDR 列表（`allowedIps`；缺失或空 = 不限制，20261228）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_ips: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<ApiKeyLimitConfig>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 聚合模型目标。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelGroupTarget {
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub provider_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 聚合模型定义（`modelGroups` 数组元素）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelGroupConfig {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy: Option<String>,
    #[serde(default)]
    pub targets: Vec<ModelGroupTarget>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 供应商级代理覆盖（`ProviderProxyOverride`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderProxyOverride {
    /// `direct` | `preset`（`inherit` 归一为不写键）。
    #[serde(default)]
    pub mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_id: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 全局访问控制配置（`security` 块）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecurityConfig {
    /// 全局 IP / CIDR 黑名单（`blockedIps`）。
    #[serde(default)]
    pub blocked_ips: Vec<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 全局配置（`getConfig` / `saveConfig` 回包）。
///
/// 顶层的 `version` / `preferredProvider` / `Providers` / `APIKEYS` /
/// `policies` / `reliability` / `savings` / `modelGroups` / `cost` / `theme` /
/// `launchAtLogin` / `gateway` / `proxy` / `observability` / `Router` 由后端
/// `to_dict` 恒写出；`HOST` / `PORT` / `routerEndpoint` 条件写出（原配置确实
/// 出现过网关地址字段），`APIKEY` 是旧版遗留键。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    #[serde(default)]
    pub version: i64,
    #[serde(default)]
    pub preferred_provider: String,
    #[serde(rename = "Providers", default)]
    pub providers: Vec<GatewayProviderConfig>,
    #[serde(rename = "APIKEYS", default)]
    pub api_keys: Vec<ApiKeyConfig>,
    /// 旧版单密钥遗留键（后端不再写出，读侧兼容）。
    #[serde(rename = "APIKEY", default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(default)]
    pub policies: Value,
    #[serde(default)]
    pub reliability: Value,
    #[serde(default)]
    pub savings: SavingsConfig,
    #[serde(rename = "modelGroups", default)]
    pub model_groups: Vec<ModelGroupConfig>,
    #[serde(default)]
    pub cost: CostConfig,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default)]
    pub launch_at_login: bool,
    #[serde(rename = "HOST", default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(rename = "PORT", default, skip_serializing_if = "Option::is_none")]
    pub port: Option<i64>,
    #[serde(
        rename = "routerEndpoint",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub router_endpoint: Option<String>,
    #[serde(default)]
    pub gateway: GatewayRuntimeConfig,
    #[serde(default)]
    pub proxy: ProxyRuntimeConfig,
    #[serde(default)]
    pub observability: ObservabilityConfig,
    /// 全局访问控制（`security.blockedIps` 黑名单）；旧配置缺失为 `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security: Option<SecurityConfig>,
    #[serde(rename = "Router", default)]
    pub router: RouterConfig,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `exportData` 信封（`{schema, schemaVersion, config}`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportEnvelope {
    #[serde(default)]
    pub schema: String,
    #[serde(default)]
    pub schema_version: i64,
    #[serde(default)]
    pub config: Value,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 全字段样本：配置顶层与每个被建模的嵌套对象的所有字段都在，另加
    /// 未建模字段验证 `flatten` 保留。
    pub(crate) fn full_config_sample() -> Value {
        json!({
            "version": 2,
            "preferredProvider": "p1",
            "Providers": [{
                "id": "p1",
                "name": "P1",
                "api_base_url": "https://api.example.com/v1",
                "api_key": "sk-test",
                "models": ["m1", "m2"],
                "enabled": true,
                "protocol": "openai",
                "type": "openai_chat_completions",
                "provider": "openai",
                "urlMode": "base",
                "credentialStrategy": "first",
                "pinnedAccountId": "cred-1",
                "icon": "openai",
                "endpoints": {
                    "gemini_generate_content": {"api_base_url": "https://g.example/v1beta", "urlMode": "base"}
                },
                "accounts": [{"id": "cred-1", "api_key": "sk-1", "enabled": true, "priority": 0, "weight": 1}],
                "proxy": {"mode": "preset", "presetId": "clash"},
                "clientFingerprint": {"mode": "preset", "presetId": "zcode"},
                "headers": {"x-custom": "1"},
                "capabilities": [{"baseUrl": "https://api.example.com/v1", "endpoint": "/chat/completions", "source": "detected", "type": "openai_chat_completions"}],
                "modelPrices": {"m1": {"currency": "USD", "inputPerMillion": 1.0, "outputPerMillion": 2.0}},
                "modelMetadata": {"m1": {"capabilities": ["toolCall"], "outputTypes": ["text"]}},
                "modelContextWindow": {"m1": 128000},
                "modelDescriptions": {"m1": "model one"},
                "modelDisplayNames": {"m1": "Model One"},
                "modelInputTypes": {"m1": ["text", "image"]},
                "modelMaxOutputTokens": {"m1": 8192},
                "modelWires": {"m1": "openai_responses"},
                "decisionModelWires": {"m1": "openai_decisions"},
                "billing": {"input_per_million": 1.0, "output_per_million": 2.0},
                "unknownProviderField": true
            }],
            "APIKEYS": [{
                "id": "key-1",
                "key": "sk-route-1",
                "name": "Routing Key 1",
                "createdAt": "2026-01-01T00:00:00.000Z",
                "expiresAt": "2027-01-01T00:00:00.000Z",
                "enabled": true,
                "models": ["m1"],
                "limits": {
                    "maxTokens": 100000,
                    "maxCost": 12.5,
                    "maxCostCurrency": "CNY",
                    "quotaLifetime": true,
                    "quotaWindowMs": 86400000,
                    "legacyRetiredField": 1
                },
                "unknownKeyField": "keep"
            }],
            "policies": {"rules": []},
            "reliability": {"retryBudget": 3},
            "savings": {
                "prefixPin": {"enabled": true, "note": "keep"},
                "sticky": {"enabled": true, "ttlSecs": 900, "cacheColdSecs": 300},
                "savingsExtra": 1
            },
            "modelGroups": [{
                "id": "mg-1",
                "name": "smart-router",
                "enabled": true,
                "strategy": "first",
                "targets": [{
                    "model": "m1",
                    "providerId": "p1",
                    "weight": 1.5,
                    "priority": 0,
                    "enabled": true,
                    "targetExtra": "keep"
                }],
                "groupExtra": "keep"
            }],
            "cost": {"displayCurrency": "USD", "usdCnyRate": 7.35, "costExtra": false},
            "theme": "dark",
            "launchAtLogin": true,
            "HOST": "0.0.0.0",
            "PORT": 3460,
            "routerEndpoint": "http://127.0.0.1:3460",
            "gateway": {
                "enabled": true,
                "generatedConfigFile": "/data/gateway.json",
                "host": "0.0.0.0",
                "port": 3460,
                "gatewayExtra": "keep"
            },
            "proxy": {
                "browserMode": true,
                "host": "127.0.0.1",
                "mode": "gateway",
                "port": 7890,
                "presets": [{
                    "id": "clash",
                    "name": "Clash",
                    "password": "pw",
                    "port": 7890,
                    "server": "127.0.0.1",
                    "username": "u",
                    "presetExtra": 1
                }],
                "targets": [{
                    "host": "api.anthropic.com",
                    "paths": ["/v1/messages"],
                    "targetExtra": 1
                }],
                "testTargets": ["https://www.gstatic.com/generate_204"],
                "upstream": {"mode": "preset", "presetId": "clash", "upstreamExtra": 1},
                "proxyExtra": 1
            },
            "observability": {
                "callLogs": true,
                "captureBodies": true,
                "bodyRetentionDays": 7,
                "observabilityExtra": 1
            },
            "Router": {
                "fallback": {"mode": "model-chain", "models": ["p1/m2"], "retryCount": 2, "fallbackExtra": 1},
                "routerExtra": 1
            },
            "security": {"blockedIps": ["10.0.0.0/8"], "securityExtra": true},
            "unknownTopLevel": {"keep": true}
        })
    }

    #[test]
    fn full_config_sample_roundtrips_losslessly() {
        let sample = full_config_sample();
        let parsed: AppConfig = serde_json::from_value(sample.clone()).expect("全字段样本可解析");
        let stripped = serde_json::to_value(&parsed).unwrap();
        assert!(
            crate::equality::deep_equal(&stripped, &sample),
            "反序列化 → 序列化必须逐字段等价（含未建模字段）\n剥出: {stripped}\n样本: {sample}"
        );
    }

    #[test]
    fn typed_fields_are_reachable_and_correct() {
        let parsed: AppConfig = serde_json::from_value(full_config_sample()).unwrap();
        assert_eq!(parsed.version, 2);
        assert_eq!(parsed.preferred_provider, "p1");
        assert_eq!(parsed.providers.len(), 1);
        assert_eq!(parsed.providers[0].id.as_deref(), Some("p1"));
        assert_eq!(parsed.providers[0].name_str(), "P1");
        assert_eq!(
            parsed.providers[0].models_slice(),
            ["m1".to_owned(), "m2".to_owned()]
        );
        assert_eq!(parsed.api_keys.len(), 1);
        assert_eq!(parsed.api_keys[0].id.as_deref(), Some("key-1"));
        assert_eq!(parsed.api_keys[0].key.as_deref(), Some("sk-route-1"));
        assert_eq!(
            parsed.api_keys[0].limits.as_ref().unwrap().max_tokens,
            Some(100000)
        );
        assert_eq!(
            parsed.api_keys[0].limits.as_ref().unwrap().max_cost,
            Some(12.5)
        );
        assert!(parsed.launch_at_login);
        assert_eq!(parsed.theme, "dark");
        assert_eq!(parsed.cost.display_currency, DisplayCurrency::Usd);
        assert_eq!(parsed.cost.usd_cny_rate, 7.35);
        assert_eq!(parsed.savings.sticky.ttl_secs, 900);
        assert!(parsed.savings.prefix_pin.enabled);
        assert_eq!(parsed.model_groups.len(), 1);
        assert_eq!(parsed.model_groups[0].name, "smart-router");
        assert_eq!(parsed.model_groups[0].targets[0].provider_id, "p1");
        assert_eq!(parsed.host.as_deref(), Some("0.0.0.0"));
        assert_eq!(parsed.port, Some(3460));
        assert_eq!(parsed.router.fallback.mode.as_deref(), Some("model-chain"));
        assert_eq!(parsed.router.fallback.retry_count, Some(2));
        assert_eq!(
            parsed.router.fallback.models,
            Some(vec!["p1/m2".to_owned()])
        );
        assert_eq!(parsed.gateway.port, Some(3460));
        assert_eq!(parsed.proxy.presets.as_ref().unwrap()[0].id, "clash");
        assert_eq!(parsed.proxy.upstream.as_ref().unwrap().preset_id, "clash");
        assert_eq!(parsed.observability.capture_bodies, Some(true));
        let security = parsed.security.as_ref().expect("security 块应解析");
        assert_eq!(security.blocked_ips, vec!["10.0.0.0/8".to_owned()]);
    }

    #[test]
    fn absent_optional_fields_are_not_invented() {
        // 最小真实回包（旧配置无 HOST/PORT/routerEndpoint、proxy 空对象）。
        let sample = json!({
            "version": 2,
            "preferredProvider": "",
            "Providers": [],
            "APIKEYS": [],
            "policies": {},
            "reliability": {},
            "savings": {"prefixPin": {"enabled": false}, "sticky": {"enabled": false, "ttlSecs": 900, "cacheColdSecs": 300}},
            "modelGroups": [],
            "cost": {"displayCurrency": "CNY", "usdCnyRate": 7.2},
            "theme": "system",
            "launchAtLogin": false,
            "gateway": {"enabled": true, "host": "127.0.0.1", "port": 3460},
            "proxy": {},
            "observability": {},
            "Router": {"fallback": {"mode": "off", "models": [], "retryCount": 1}}
        });
        let parsed: AppConfig = serde_json::from_value(sample.clone()).unwrap();
        assert_eq!(parsed.host, None);
        assert_eq!(parsed.port, None);
        assert_eq!(parsed.router_endpoint, None);
        assert_eq!(parsed.proxy.presets, None);
        assert_eq!(parsed.proxy.upstream, None);
        assert_eq!(parsed.observability.call_logs, None);
        assert_eq!(serde_json::to_value(&parsed).unwrap(), sample);
    }

    #[test]
    fn type_mismatch_or_missing_required_field_fails() {
        // 类型变化：version 从数字变字符串 → 反序列化失败。
        let mut bad = full_config_sample();
        bad["version"] = json!("2");
        assert!(serde_json::from_value::<AppConfig>(bad).is_err());
        // 顶层必需块缺失（Providers 类型错误）→ 失败。
        let mut bad = full_config_sample();
        bad["Providers"] = json!("not-an-array");
        assert!(serde_json::from_value::<AppConfig>(bad).is_err());
    }
}
