//! 供应商 / 端点 / 探测契约 DTO（按后端实际产出形状建模，camelCase；
//! 每个结构用 `#[serde(flatten)]` 保留未建模字段，保证无损往返）。
//!
//! 未建模为强类型的容器字段（`endpoints`、`accounts`、`modelPrices` 等）
//! 以 [`serde_json::Value`] 原样保留：后端读路径对坏条目宽容，强类型化会
//! 让一份手改配置在界面解析时整份失败。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// 端点协议（聊天 5 种 + 决策 2 种）。
///
/// 判别顺序与现版 `PROVIDER_ENDPOINT_DESCRIPTORS` 一致：聊天 wire 顺序为
/// chat_completions → responses → anthropic → gemini generate → gemini
/// interactions，决策 wire 顺序为 openai_decisions → systemone。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProviderEndpointProtocol {
    OpenAiChatCompletions,
    OpenAiResponses,
    AnthropicMessages,
    GeminiGenerateContent,
    GeminiInteractions,
    OpenAiDecisions,
    SystemOne,
}

/// 聊天 wire（类型别名：同一枚举，判定用 [`ProviderEndpointProtocol::is_chat`]）。
pub type GatewayChatProtocol = ProviderEndpointProtocol;
/// 决策 wire（类型别名）。
pub type GatewayDecisionProtocol = ProviderEndpointProtocol;

impl ProviderEndpointProtocol {
    /// 聊天 wire 的规范顺序（`chatWireOrder`）。
    pub const CHAT_WIRE_ORDER: [Self; 5] = [
        Self::OpenAiChatCompletions,
        Self::OpenAiResponses,
        Self::AnthropicMessages,
        Self::GeminiGenerateContent,
        Self::GeminiInteractions,
    ];
    /// 决策 wire 的规范顺序（`decisionWireOrder`）。
    pub const DECISION_WIRE_ORDER: [Self; 2] = [Self::OpenAiDecisions, Self::SystemOne];
    /// 全部 wire（描述表顺序）。
    pub const ALL: [Self; 7] = [
        Self::OpenAiChatCompletions,
        Self::OpenAiResponses,
        Self::AnthropicMessages,
        Self::GeminiGenerateContent,
        Self::GeminiInteractions,
        Self::OpenAiDecisions,
        Self::SystemOne,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenAiChatCompletions => "openai_chat_completions",
            Self::OpenAiResponses => "openai_responses",
            Self::AnthropicMessages => "anthropic_messages",
            Self::GeminiGenerateContent => "gemini_generate_content",
            Self::GeminiInteractions => "gemini_interactions",
            Self::OpenAiDecisions => "openai_decisions",
            Self::SystemOne => "systemone",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|wire| wire.as_str() == value)
    }

    pub fn is_chat(self) -> bool {
        Self::CHAT_WIRE_ORDER.contains(&self)
    }

    pub fn is_decision(self) -> bool {
        Self::DECISION_WIRE_ORDER.contains(&self)
    }
}

/// 供应商 Base URL 模式（`ProviderUrlMode`，缺省 `base`）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderUrlMode {
    #[default]
    Base,
    Full,
}

impl ProviderUrlMode {
    /// 宽容解析：非法值回落 `base`（对齐后端 `UrlMode::parse`）。
    pub fn parse(value: Option<&str>) -> Self {
        match value {
            Some("full") => Self::Full,
            _ => Self::Base,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::Full => "full",
        }
    }
}

/// 内置客户端指纹预设（与后端 `wr-domain/src/protocol/presets/*.json` 同源）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientFingerprintPresetInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub compatible_protocols: &'static [&'static str],
}

pub const BUILTIN_CLIENT_FINGERPRINT_PRESETS: &[ClientFingerprintPresetInfo] = &[
    ClientFingerprintPresetInfo {
        id: "zcode",
        label: "ZCode",
        compatible_protocols: &["anthropic", "openai", "openai_responses"],
    },
    ClientFingerprintPresetInfo {
        id: "claude-code",
        label: "Claude Code",
        compatible_protocols: &["anthropic"],
    },
    ClientFingerprintPresetInfo {
        id: "codex",
        label: "Codex CLI",
        compatible_protocols: &["openai_responses"],
    },
    ClientFingerprintPresetInfo {
        id: "opencode",
        label: "OpenCode",
        compatible_protocols: &["anthropic", "openai"],
    },
];

/// 供应商凭据池账号条目（`ProviderCredentialConfig`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProviderCredentialConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 供应商配置条目（`GatewayProviderConfig`；`Providers` 数组元素）。
///
/// `type` 字段在 Rust 侧命名为 `provider_type`（serde 重命名为 `type`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GatewayProviderConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_base_url: Option<String>,
    /// `null` 是「明确清除已存密钥」的标记，原样以 [`Value`] 保留（显式
    /// `null` → `Some(Value::Null)`，缺键 → `None`）。
    #[serde(
        default,
        deserialize_with = "crate::dto::deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub api_key: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub provider_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(rename = "urlMode", default, skip_serializing_if = "Option::is_none")]
    pub url_mode: Option<String>,
    #[serde(
        rename = "credentialStrategy",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub credential_strategy: Option<String>,
    #[serde(
        rename = "pinnedAccountId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub pinned_account_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoints: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accounts: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy: Option<Value>,
    #[serde(
        rename = "clientFingerprint",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub client_fingerprint: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<Value>,
    #[serde(
        rename = "modelPrices",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub model_prices: Option<Value>,
    #[serde(
        rename = "modelMetadata",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub model_metadata: Option<Value>,
    #[serde(
        rename = "modelContextWindow",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub model_context_window: Option<Value>,
    #[serde(
        rename = "modelDescriptions",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub model_descriptions: Option<Value>,
    #[serde(
        rename = "modelDisplayNames",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub model_display_names: Option<Value>,
    #[serde(
        rename = "modelInputTypes",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub model_input_types: Option<Value>,
    #[serde(
        rename = "modelMaxOutputTokens",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub model_max_output_tokens: Option<Value>,
    #[serde(
        rename = "modelWires",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub model_wires: Option<Value>,
    #[serde(
        rename = "decisionModelWires",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub decision_model_wires: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub billing: Option<Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl GatewayProviderConfig {
    /// 读取 200 行的有效 `type` 字符串（缺失回落 `None`）。
    pub fn type_str(&self) -> Option<&str> {
        self.provider_type.as_deref()
    }

    pub fn name_str(&self) -> &str {
        self.name.as_deref().unwrap_or("")
    }

    pub fn models_slice(&self) -> &[String] {
        self.models.as_deref().unwrap_or(&[])
    }
}

/// 供应商能力探测项（`GatewayProviderCapability`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayProviderCapability {
    #[serde(default)]
    pub base_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(rename = "type", default)]
    pub protocol_type: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `fetchProviderModels` 结果。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayProviderModelsFetchResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default)]
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy: Option<String>,
    /// 后端恒写出 `status`（无 HTTP 状态时为 `null`）。
    #[serde(default)]
    pub status: Option<i64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 探针单协议结果（`GatewayProviderProbeProtocolResult`）。
///
/// `proxy`/`status`/`usage`/`warning` 由后端恒写出（无值时显式 `null`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayProviderProbeProtocolResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<f64>,
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub protocol: String,
    #[serde(default)]
    pub proxy: Option<String>,
    #[serde(default)]
    pub status: Option<i64>,
    #[serde(default)]
    pub supported: bool,
    #[serde(default)]
    pub usage: Option<Value>,
    #[serde(default)]
    pub warning: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 探针结果（`GatewayProviderProbeResult`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayProviderProbeResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_provider: Option<String>,
    /// 后端恒写出 `detectedProtocol`（无值时显式 `null`）。
    #[serde(default)]
    pub detected_protocol: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_display_names: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_metadata: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_source: Option<String>,
    #[serde(default)]
    pub models: Vec<String>,
    /// 部分探针分支不产出该键，故可选且缺省不写出。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normalized_base_url: Option<String>,
    #[serde(default)]
    pub protocols: Vec<GatewayProviderProbeProtocolResult>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 探针候选（`GatewayProviderProbeCandidate`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayProviderProbeCandidate {
    #[serde(default)]
    pub base_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declared_protocols: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default)]
    pub protocols: Vec<String>,
    #[serde(default)]
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url_mode: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 探针候选结果（`GatewayProviderProbeCandidateResult`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayProviderProbeCandidateResult {
    #[serde(default)]
    pub candidate: GatewayProviderProbeCandidate,
    #[serde(default)]
    pub probe: GatewayProviderProbeResult,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 连通性检测单模型结果。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayProviderConnectivityCheckModelResult {
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub protocols: Vec<GatewayProviderProbeProtocolResult>,
    #[serde(default)]
    pub supported: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 连通性检测报告（`GatewayProviderConnectivityCheckReport`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayProviderConnectivityCheckReport {
    #[serde(default)]
    pub failed: Vec<GatewayProviderConnectivityCheckModelResult>,
    #[serde(default)]
    pub passed: Vec<GatewayProviderConnectivityCheckModelResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probe: Option<GatewayProviderProbeResult>,
    #[serde(default)]
    pub results: Vec<GatewayProviderConnectivityCheckModelResult>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 端点一键检测单条结果。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayProviderEndpointDetectionResult {
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub detected_at: Option<f64>,
    #[serde(default)]
    pub duration_ms: Option<f64>,
    /// 后端恒写出 `endpoint`/`message`/`model`/`status`/`usage`/`warning`
    /// （无值时显式 `null`），故 `None` ↔ `null`。
    #[serde(default)]
    pub endpoint: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub status: Option<i64>,
    #[serde(default)]
    pub usage: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url_mode: Option<String>,
    #[serde(default)]
    pub warning: Option<String>,
    #[serde(default)]
    pub wire: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 端点一键检测报告（`GatewayProviderEndpointDetectionReport`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayProviderEndpointDetectionReport {
    #[serde(default)]
    pub results: Vec<GatewayProviderEndpointDetectionResult>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 单地址测速结果（`GatewayEndpointSpeedTestResult`）。
///
/// 后端每行恒写出 `error` / `status`（无值时显式 `null`），故不加
/// `skip_serializing_if`（`None` ↔ `null`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayEndpointSpeedTestResult {
    #[serde(default)]
    pub error: Option<String>,
    /// `latency` 为 null 表示失败（见 `error`）。
    #[serde(default)]
    pub latency: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy: Option<String>,
    #[serde(default)]
    pub status: Option<i64>,
    #[serde(default)]
    pub url: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 代理预设测试单目标结果（后端恒写出 `error`/`latencyMs`/`status`，
/// 无值时显式 `null`，故 `None` ↔ `null`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyPresetTestTargetResult {
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub latency_ms: Option<f64>,
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub status: Option<i64>,
    #[serde(default)]
    pub url: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `testProxyPreset` 结果。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyPresetTestResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub proxy: String,
    #[serde(default)]
    pub targets: Vec<ProxyPresetTestTargetResult>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 凭据池单账号健康态（`ProviderCredentialAccountStat`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderCredentialAccountStat {
    #[serde(default)]
    pub account_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cooldown_reason: Option<String>,
    #[serde(default)]
    pub cooldown_remaining_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_status_code: Option<i64>,
    #[serde(default)]
    pub state: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 凭据池单供应商健康态。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderCredentialProviderStat {
    #[serde(default)]
    pub accounts: Vec<ProviderCredentialAccountStat>,
    #[serde(default)]
    pub provider_id: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `getProviderCredentialStats` 结果。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderCredentialStats {
    #[serde(default)]
    pub providers: Vec<ProviderCredentialProviderStat>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `clearCredentialCooldown` 结果。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClearCredentialCooldownResult {
    #[serde(default)]
    pub account_id: String,
    #[serde(default)]
    pub cleared: bool,
    #[serde(default)]
    pub provider_id: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 排序辅助：按 key 稳定排序的字典（需要按键遍历的场景）。
pub fn sorted_keys(map: &Map<String, Value>) -> Vec<String> {
    let mut keys: Vec<String> = map.keys().cloned().collect();
    keys.sort();
    keys
}

/// `BTreeMap` 别名（保留给需要确定性遍历的调用方）。
pub type OrderedMap = BTreeMap<String, Value>;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn protocol_roundtrip_and_order() {
        for wire in ProviderEndpointProtocol::ALL {
            assert_eq!(ProviderEndpointProtocol::parse(wire.as_str()), Some(wire));
        }
        assert!(ProviderEndpointProtocol::OpenAiChatCompletions.is_chat());
        assert!(ProviderEndpointProtocol::SystemOne.is_decision());
        assert_eq!(
            ProviderEndpointProtocol::CHAT_WIRE_ORDER.map(|w| w.as_str()),
            [
                "openai_chat_completions",
                "openai_responses",
                "anthropic_messages",
                "gemini_generate_content",
                "gemini_interactions"
            ]
        );
        assert_eq!(ProviderEndpointProtocol::parse("unknown"), None);
    }

    #[test]
    fn url_mode_parses_leniently() {
        assert_eq!(ProviderUrlMode::parse(Some("full")), ProviderUrlMode::Full);
        assert_eq!(ProviderUrlMode::parse(Some("base")), ProviderUrlMode::Base);
        assert_eq!(ProviderUrlMode::parse(Some("bogus")), ProviderUrlMode::Base);
        assert_eq!(ProviderUrlMode::parse(None), ProviderUrlMode::Base);
        assert_eq!(
            serde_json::to_value(ProviderUrlMode::Full).unwrap(),
            json!("full")
        );
    }

    #[test]
    fn provider_config_preserves_unknown_fields() {
        let sample = json!({
            "id": "p1",
            "name": "P1",
            "api_base_url": "https://api.test.com",
            "api_key": null,
            "models": ["m1"],
            "type": "openai_chat_completions",
            "urlMode": "full",
            "credentialStrategy": "balanced",
            "pinnedAccountId": "a1",
            "accounts": [{"id": "a1", "enabled": true, "api_key": "sk-1"}],
            "endpoints": {"gemini_generate_content": {"api_base_url": "https://g", "urlMode": "base"}},
            "modelPrices": {"m1": {"currency": "USD", "inputPerMillion": 1, "outputPerMillion": 2}},
            "customFutureField": {"keep": true}
        });
        let parsed: GatewayProviderConfig = serde_json::from_value(sample.clone()).unwrap();
        assert_eq!(parsed.type_str(), Some("openai_chat_completions"));
        assert_eq!(parsed.name_str(), "P1");
        assert_eq!(parsed.models_slice(), ["m1".to_owned()]);
        assert_eq!(parsed.url_mode.as_deref(), Some("full"));
        assert!(
            crate::equality::deep_equal(&serde_json::to_value(&parsed).unwrap(), &sample),
            "未建模字段（含 flatten 与 Value 容器）必须无损往返"
        );
    }

    #[test]
    fn credential_stats_deserialize_backend_shape() {
        let value = json!({
            "providers": [{
                "providerId": "p1",
                "accounts": [{
                    "accountId": "a1", "state": "cooling",
                    "cooldownRemainingMs": 12000, "cooldownReason": "HTTP 429",
                    "lastStatusCode": 429
                }]
            }]
        });
        let stats: ProviderCredentialStats = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(stats.providers.len(), 1);
        assert_eq!(stats.providers[0].accounts[0].account_id, "a1");
        assert_eq!(stats.providers[0].accounts[0].cooldown_remaining_ms, 12000);
        assert_eq!(serde_json::to_value(&stats).unwrap(), value);
    }
}
