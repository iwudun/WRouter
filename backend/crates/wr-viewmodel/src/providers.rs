//! 供营商域纯逻辑（移植 `pages/home/shared/providers.ts`）。
//!
//! 含路由/展示选项、草稿播种、模型元数据/价格归一、凭据池辅助、可用密钥
//! 清理、命名与协议文案，以及列表/详情模型行的 memo 比较函数。
//! 异步 RPC 调用不在此层：`fetchProviderModelsForProvider` /
//! `probeProviderCandidates` 改为纯载荷构造器
//! [`provider_models_fetch_payload`] / [`probe_candidates_payload`]。

use std::collections::{HashMap, HashSet};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::common::normalize_provider_model_selector;
use crate::dto::config::{AppConfig, ModelGroupConfig, ProviderProxyOverride};
use crate::dto::providers::{
    ClientFingerprintPresetInfo, GatewayProviderConfig, GatewayProviderProbeCandidate,
    GatewayProviderProbeResult, ProviderCredentialConfig, ProviderEndpointProtocol,
    ProviderUrlMode,
};
use crate::format::{DisplayCurrency, NumberUnitLocale, format_compact_number};
use crate::model_groups::{RESERVED_PROVIDER_SLUG, is_model_group_enabled};
use crate::options::{SelectOption, provider_protocol_options};
use crate::provider_endpoints::{
    find_provider_endpoint_descriptor, is_gateway_chat_protocol, provider_endpoint_descriptor,
};
use crate::proxy_presets::proxy_selection_from_override;
use crate::url::provider_url_with_default_scheme;

/// 客户端指纹覆盖（落库字段，形态与 `provider.clientFingerprint` 一致）。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientFingerprintOverride {
    #[serde(default)]
    pub mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_id: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 客户端指纹表单选择（`clientFingerprintSelectionFromOverride` 的结果）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientFingerprintSelection {
    pub client_fingerprint_mode: String,
    pub client_fingerprint_preset_id: String,
}

/// 供应商草稿（`AddProviderDraft`）。
#[derive(Clone, Debug, PartialEq)]
pub struct AddProviderDraft {
    pub api_key: String,
    /// `off` | `passthrough` | `preset`（存原始选择，落库时收敛）。
    pub client_fingerprint_mode: String,
    pub client_fingerprint_preset_id: String,
    pub accounts: Vec<ProviderCredentialConfig>,
    pub base_url: String,
    pub credential_strategy: String,
    pub enabled: bool,
    pub icon: String,
    pub model_context_window: Option<Value>,
    pub model_descriptions: Option<Value>,
    pub model_display_names: Option<Value>,
    pub model_input_types: Option<Value>,
    pub model_max_output_tokens: Option<Value>,
    pub model_metadata: Option<Value>,
    pub model_prices: Option<Value>,
    pub model_search: String,
    pub models_text: String,
    pub name: String,
    pub pinned_account_id: Option<String>,
    pub protocol: ProviderEndpointProtocol,
    /// `inherit` | `direct` | `preset`（存原始选择）。
    pub proxy_mode: &'static str,
    pub proxy_preset_id: String,
    pub selected_models: Vec<String>,
    pub url_mode: ProviderUrlMode,
}

/// 供应商密钥模式（UI 两模式：固定密钥 / 负载均衡）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderKeyMode {
    Fixed,
    Balanced,
}

impl ProviderKeyMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fixed => "fixed",
            Self::Balanced => "balanced",
        }
    }
}

/// 供应商列表行 memo 比较入参（`ProviderListRowProps` 的数据字段面）。
#[derive(Clone, Debug)]
pub struct ProviderListRow {
    pub dragging: bool,
    pub index: usize,
    pub model_count: usize,
    pub provider: GatewayProviderConfig,
    pub proxy_label: String,
    pub proxy_override: Option<String>,
    pub reorder_value: String,
    pub selected: bool,
    pub show_drag_handle: bool,
}

/// 供应商详情面板模型行 memo 比较入参（`ProviderModelRowProps` 的数据字段面）。
#[derive(Clone, Debug)]
pub struct ProviderModelRow {
    pub check_mode: bool,
    pub checked: bool,
    pub check_record: Option<Value>,
    pub index: usize,
    pub model: String,
    pub provider: GatewayProviderConfig,
}

const BASE36_ALPHABET: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";

fn base36(mut value: u64) -> String {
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

fn random_base36(length: usize) -> String {
    let bytes = uuid::Uuid::new_v4().into_bytes();
    (0..length)
        .map(|index| BASE36_ALPHABET[(bytes[index % bytes.len()] as usize) % 36] as char)
        .collect()
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// JS `Number(value)` 的字符串语义近似。
fn js_number_str(text: &str) -> f64 {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        0.0
    } else {
        trimmed.parse::<f64>().unwrap_or(f64::NAN)
    }
}

// ---------------------------------------------------------------------------
// 路由 / 展示
// ---------------------------------------------------------------------------

pub fn create_route_model_options(
    providers: &[GatewayProviderConfig],
    model_groups: &[ModelGroupConfig],
) -> Vec<SelectOption> {
    let mut options: Vec<SelectOption> = Vec::new();
    for provider in providers {
        let Some(name) = provider.name.as_deref().filter(|name| !name.is_empty()) else {
            continue;
        };
        let Some(models) = provider.models.as_ref() else {
            continue;
        };
        for model in models {
            if model.is_empty() {
                continue;
            }
            options.push(SelectOption {
                label: format!("{name}/{}", provider_model_display_name(provider, model)),
                value: format!("{name}/{model}"),
            });
        }
    }
    // 聚合模型以 `wrouter/<聚合名>` 前缀入列（仅启用的组）。
    for group in model_groups
        .iter()
        .filter(|group| is_model_group_enabled(group))
    {
        let value = format!("{RESERVED_PROVIDER_SLUG}/{}", group.name);
        options.push(SelectOption {
            label: value.clone(),
            value,
        });
    }
    options
}

pub fn route_target_options(model_options: &[SelectOption], value: &str) -> Vec<SelectOption> {
    let normalized = normalize_provider_model_selector(Some(value));
    let mut options = Vec::with_capacity(model_options.len() + 1);
    options.push(SelectOption {
        label: "Unset".to_owned(),
        value: String::new(),
    });
    options.extend(model_options.iter().cloned());
    if !normalized.is_empty() && !options.iter().any(|option| option.value == normalized) {
        options.insert(
            0,
            SelectOption {
                label: normalized.clone(),
                value: normalized,
            },
        );
    }
    options
}

/// Base URL 模式的输入框提示文案键。
pub fn provider_base_url_hint_key() -> &'static str {
    "· Root URL (recommended): e.g. https://api.example.com/v1\n  The endpoint is appended automatically based on the selected API format\n· A full endpoint matching the selected format is called as-is\n· Endpoint on a custom path: switch to Full URL mode"
}

/// 完整 URL 模式的输入框提示文案键（20261014_01 §3.2）。
pub fn provider_full_url_hint_key() -> &'static str {
    "This address is called exactly as entered: no path is appended, stripped or rewritten.\nThe request body still follows the selected API format."
}

pub fn provider_display_icon(provider: &GatewayProviderConfig) -> String {
    provider.icon.as_deref().unwrap_or("").trim().to_owned()
}

fn proxy_override_from_value(value: Option<&Value>) -> Option<ProviderProxyOverride> {
    let map = value?.as_object()?;
    let mode = map.get("mode").and_then(Value::as_str).unwrap_or("");
    let preset_id = map
        .get("presetId")
        .and_then(Value::as_str)
        .map(|id| id.trim().to_owned());
    Some(ProviderProxyOverride {
        mode: mode.to_owned(),
        preset_id,
        extra: Map::new(),
    })
}

/// 编辑路径草稿播种（`createProviderDraftFromProvider`）：代理、凭据池、客户端
/// 指纹、模型元数据/价格与 URL 模式必须全部播种，否则提交固定键集合会抹掉。
pub fn create_provider_draft_from_provider(provider: &GatewayProviderConfig) -> AddProviderDraft {
    let base_url = provider_base_url(provider);
    let protocol = to_provider_protocol(provider.type_str())
        .or_else(|| to_provider_protocol(provider.provider.as_deref()))
        .unwrap_or(ProviderEndpointProtocol::OpenAiChatCompletions);
    let proxy_override = proxy_override_from_value(provider.proxy.as_ref());
    let proxy_selection = proxy_selection_from_override(proxy_override.as_ref());
    let mut seeded_accounts = provider_credential_accounts(Some(provider));
    let legacy_key = provider_api_key(Some(provider));
    let legacy_key = legacy_key.trim();
    if seeded_accounts.is_empty() && !legacy_key.is_empty() {
        let mut account = create_provider_account(std::iter::empty::<&str>());
        account.api_key = Some(legacy_key.to_owned());
        account.enabled = Some(true);
        seeded_accounts.push(account);
    }
    let fingerprint =
        client_fingerprint_selection_from_override(provider.client_fingerprint.as_ref());
    let models = provider.models_slice();
    AddProviderDraft {
        accounts: seeded_accounts,
        api_key: String::new(),
        base_url,
        credential_strategy: provider
            .credential_strategy
            .clone()
            .unwrap_or_else(|| "first".to_owned()),
        enabled: provider_is_enabled(provider),
        icon: provider.icon.clone().unwrap_or_default(),
        model_context_window: model_context_window_for_models(
            provider.model_context_window.as_ref(),
            models,
        ),
        model_descriptions: model_descriptions_for_models(
            provider.model_descriptions.as_ref(),
            models,
        ),
        model_display_names: model_display_names_for_models(
            provider.model_display_names.as_ref(),
            models,
        ),
        model_input_types: model_input_types_for_models(
            provider.model_input_types.as_ref(),
            models,
        ),
        model_max_output_tokens: model_max_output_tokens_for_models(
            provider.model_max_output_tokens.as_ref(),
            models,
        ),
        model_metadata: model_metadata_for_models(provider.model_metadata.as_ref(), models),
        model_prices: model_prices_for_models(provider.model_prices.as_ref(), models),
        model_search: String::new(),
        models_text: models.join("\n"),
        name: provider.name.clone().unwrap_or_default(),
        pinned_account_id: provider.pinned_account_id.clone(),
        protocol,
        proxy_mode: proxy_selection.mode,
        proxy_preset_id: proxy_selection.preset_id,
        selected_models: Vec::new(),
        client_fingerprint_mode: fingerprint.client_fingerprint_mode,
        client_fingerprint_preset_id: fingerprint.client_fingerprint_preset_id,
        url_mode: ProviderUrlMode::parse(provider.url_mode.as_deref()),
    }
}

// ---------------------------------------------------------------------------
// 客户端指纹
// ---------------------------------------------------------------------------

/// 前端 API 格式 → 后端线格式口径（预设 `compatibleProtocols` 的取值域）。
pub fn provider_wire_protocol(protocol: ProviderEndpointProtocol) -> &'static str {
    match protocol {
        ProviderEndpointProtocol::AnthropicMessages => "anthropic",
        ProviderEndpointProtocol::GeminiGenerateContent
        | ProviderEndpointProtocol::GeminiInteractions => "gemini",
        ProviderEndpointProtocol::OpenAiResponses => "openai_responses",
        _ => "openai",
    }
}

/// 表单选择 → 落库的覆盖字段；`off` 或未选到具体预设时返回 `None`。
pub fn client_fingerprint_override_from_selection(
    mode: &str,
    preset_id: &str,
) -> Option<ClientFingerprintOverride> {
    if mode == "passthrough" {
        return Some(ClientFingerprintOverride {
            mode: "passthrough".to_owned(),
            preset_id: None,
            extra: Map::new(),
        });
    }
    let trimmed = preset_id.trim();
    if mode == "preset" && !trimmed.is_empty() {
        Some(ClientFingerprintOverride {
            mode: "preset".to_owned(),
            preset_id: Some(trimmed.to_owned()),
            extra: Map::new(),
        })
    } else {
        None
    }
}

/// 覆盖字段 → 表单选择（读取原始 `clientFingerprint` 值）。
pub fn client_fingerprint_selection_from_override(
    override_value: Option<&Value>,
) -> ClientFingerprintSelection {
    let map = override_value.and_then(Value::as_object);
    let mode = match map.and_then(|map| map.get("mode")).and_then(Value::as_str) {
        Some("passthrough") => "passthrough",
        Some("preset") => "preset",
        _ => "off",
    };
    let preset_id = if mode == "preset" {
        map.and_then(|map| map.get("presetId"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    } else {
        String::new()
    };
    ClientFingerprintSelection {
        client_fingerprint_mode: mode.to_owned(),
        client_fingerprint_preset_id: preset_id,
    }
}

/// 预设与当前 API 格式的兼容判定（权威在后端保存门禁）。
pub fn client_fingerprint_preset_compatible(
    preset: &ClientFingerprintPresetInfo,
    protocol: ProviderEndpointProtocol,
) -> bool {
    preset
        .compatible_protocols
        .contains(&provider_wire_protocol(protocol))
}

pub fn to_provider_protocol(value: Option<&str>) -> Option<ProviderEndpointProtocol> {
    is_gateway_chat_protocol(value)
}

// ---------------------------------------------------------------------------
// 探测载荷
// ---------------------------------------------------------------------------

fn has_url_scheme(value: &str) -> bool {
    let Some(index) = value.find("://") else {
        return false;
    };
    let scheme = &value[..index];
    let mut chars = scheme.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_alphabetic()
        && chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '.' | '-'))
}

pub fn should_auto_probe_provider_base_url(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return false;
    }
    let has_scheme = has_url_scheme(trimmed);
    let candidate = if has_scheme {
        trimmed.to_owned()
    } else {
        provider_url_with_default_scheme(trimmed)
    };
    let Ok(url) = url::Url::parse(&candidate) else {
        return false;
    };
    let hostname = url.host_str().unwrap_or("");
    has_scheme || hostname == "localhost" || hostname.contains('.') || hostname.contains(':')
}

pub fn provider_probe_candidates(draft: &AddProviderDraft) -> Vec<GatewayProviderProbeCandidate> {
    let protocols = provider_protocol_options()
        .into_iter()
        .map(|option| option.value)
        .collect();
    vec![GatewayProviderProbeCandidate {
        base_url: draft.base_url.trim().to_owned(),
        declared_protocols: None,
        label: None,
        protocols,
        source: "custom".to_owned(),
        url_mode: (draft.url_mode == ProviderUrlMode::Full).then(|| "full".to_owned()),
        extra: Map::new(),
    }]
}

pub fn is_provider_probe_candidate_ready(candidate: &GatewayProviderProbeCandidate) -> bool {
    should_auto_probe_provider_base_url(&candidate.base_url)
}

/// `probeProviderCandidates` 的纯载荷构造器（`window.wr.probeProviderCandidates` 入参）。
pub fn probe_candidates_payload(
    candidates: &[GatewayProviderProbeCandidate],
    api_key: &str,
    models: &[String],
    mode: Option<&str>,
    proxy: Option<&ProviderProxyOverride>,
    protocols: Option<&[ProviderEndpointProtocol]>,
) -> Value {
    let mode = mode.unwrap_or("protocols");
    let mut payload = Map::new();
    if mode == "connectivity" || mode == "models" {
        payload.insert("apiKey".to_owned(), Value::String(api_key.to_owned()));
    }
    payload.insert(
        "candidates".to_owned(),
        serde_json::to_value(candidates).unwrap_or_else(|_| Value::Array(Vec::new())),
    );
    payload.insert("mode".to_owned(), Value::String(mode.to_owned()));
    payload.insert(
        "models".to_owned(),
        if mode == "connectivity" {
            json!(models)
        } else {
            json!([])
        },
    );
    if let Some(proxy) = proxy {
        payload.insert(
            "proxy".to_owned(),
            serde_json::to_value(proxy).unwrap_or(Value::Null),
        );
    }
    if let Some(protocols) = protocols {
        payload.insert(
            "protocols".to_owned(),
            Value::Array(
                protocols
                    .iter()
                    .map(|protocol| Value::String(protocol.as_str().to_owned()))
                    .collect(),
            ),
        );
    }
    Value::Object(payload)
}

/// 原始 `provider.proxy` 值 → 探针代理覆盖（等价 `probeProxyPayload`）。
fn raw_probe_proxy_payload(value: Option<&Value>) -> Option<Value> {
    let map = value?.as_object()?;
    match map.get("mode").and_then(Value::as_str) {
        Some("direct") => Some(json!({"mode": "direct"})),
        Some("preset") => {
            let preset_id = map
                .get("presetId")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())?;
            Some(json!({"mode": "preset", "presetId": preset_id}))
        }
        _ => None,
    }
}

/// `fetchProviderModelsForProvider` 的纯载荷构造器。
///
/// 仅当端点描述支持 Full URL 且供应商 `urlMode === "full"` 时透传 `urlMode`：
/// Gemini generate 不支持 full → 不写；Gemini interactions 保留 full。
pub fn provider_models_fetch_payload(provider: &GatewayProviderConfig) -> Value {
    let protocol = to_provider_protocol(provider.type_str())
        .or_else(|| to_provider_protocol(provider.provider.as_deref()))
        .unwrap_or(ProviderEndpointProtocol::OpenAiChatCompletions);
    let descriptor = provider_endpoint_descriptor(protocol);
    let url_mode = if descriptor.supports_full_url && provider.url_mode.as_deref() == Some("full") {
        Some("full")
    } else {
        None
    };
    let mut payload = Map::new();
    payload.insert(
        "apiKey".to_owned(),
        Value::String(provider_probe_api_key(Some(provider))),
    );
    payload.insert(
        "baseUrl".to_owned(),
        Value::String(
            provider
                .api_base_url
                .as_deref()
                .unwrap_or("")
                .trim()
                .to_owned(),
        ),
    );
    if let Some(client_fingerprint) = provider.client_fingerprint.as_ref() {
        payload.insert("clientFingerprint".to_owned(), client_fingerprint.clone());
    }
    if let Some(headers) = provider.headers.as_ref() {
        payload.insert("headers".to_owned(), headers.clone());
    }
    payload.insert(
        "protocol".to_owned(),
        Value::String(protocol.as_str().to_owned()),
    );
    if let Some(proxy) = raw_probe_proxy_payload(provider.proxy.as_ref()) {
        payload.insert("proxy".to_owned(), proxy);
    }
    if let Some(url_mode) = url_mode {
        payload.insert("urlMode".to_owned(), Value::String(url_mode.to_owned()));
    }
    Value::Object(payload)
}

pub fn provider_probe_has_supported_protocol(
    probe: Option<&GatewayProviderProbeResult>,
    protocol: Option<ProviderEndpointProtocol>,
) -> bool {
    let Some(probe) = probe else {
        return false;
    };
    probe.protocols.iter().any(|item| {
        item.supported && protocol.is_none_or(|protocol| item.protocol == protocol.as_str())
    })
}

// ---------------------------------------------------------------------------
// 模型元数据映射归一
// ---------------------------------------------------------------------------

pub fn merge_model_display_names(groups: &[Option<&Value>]) -> Option<Value> {
    let mut merged = Map::new();
    for group in groups {
        let Some(entries) = group.and_then(|value| value.as_object()) else {
            continue;
        };
        for (raw_model, raw_display_name) in entries {
            let model = raw_model.trim();
            let display_name = raw_display_name.as_str().map(str::trim).unwrap_or("");
            if model.is_empty() || display_name.is_empty() || model == display_name {
                continue;
            }
            merged.insert(model.to_owned(), Value::String(display_name.to_owned()));
        }
    }
    (!merged.is_empty()).then_some(Value::Object(merged))
}

pub fn merge_model_metadata(groups: &[Option<&Value>]) -> Option<Value> {
    let mut merged = Map::new();
    for group in groups {
        let Some(entries) = group.and_then(|value| value.as_object()) else {
            continue;
        };
        for (raw_model, metadata) in entries {
            let model = raw_model.trim();
            if model.is_empty() || !metadata.is_object() {
                continue;
            }
            merged.insert(model.to_owned(), metadata.clone());
        }
    }
    (!merged.is_empty()).then_some(Value::Object(merged))
}

fn model_id_set(models: &[String]) -> HashSet<&str> {
    models.iter().map(String::as_str).collect()
}

pub fn model_metadata_for_models(value: Option<&Value>, models: &[String]) -> Option<Value> {
    let model_ids = model_id_set(models);
    let entries = value.and_then(Value::as_object)?;
    let mut out = Map::new();
    for (raw_model, metadata) in entries {
        let model = raw_model.trim();
        if model.is_empty() || !model_ids.contains(model) || !metadata.is_object() {
            continue;
        }
        out.insert(model.to_owned(), metadata.clone());
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

pub fn model_display_names_for_models(value: Option<&Value>, models: &[String]) -> Option<Value> {
    let model_ids = model_id_set(models);
    let entries = value.and_then(Value::as_object)?;
    let mut out = Map::new();
    for (raw_model, raw_display_name) in entries {
        let model = raw_model.trim();
        let display_name = raw_display_name.as_str().map(str::trim).unwrap_or("");
        if model.is_empty()
            || display_name.is_empty()
            || model == display_name
            || !model_ids.contains(model)
        {
            continue;
        }
        out.insert(model.to_owned(), Value::String(display_name.to_owned()));
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

pub fn model_descriptions_for_models(value: Option<&Value>, models: &[String]) -> Option<Value> {
    let model_ids = model_id_set(models);
    let entries = value.and_then(Value::as_object)?;
    let mut out = Map::new();
    for (raw_model, raw_description) in entries {
        let model = raw_model.trim();
        let description = raw_description.as_str().map(str::trim).unwrap_or("");
        if model.is_empty() || description.is_empty() || !model_ids.contains(model) {
            continue;
        }
        out.insert(model.to_owned(), Value::String(description.to_owned()));
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

pub fn model_context_window_for_models(value: Option<&Value>, models: &[String]) -> Option<Value> {
    let model_ids = model_id_set(models);
    let entries = value.and_then(Value::as_object)?;
    let mut out = Map::new();
    for (raw_model, raw_window) in entries {
        let model = raw_model.trim();
        let valid = raw_window
            .as_f64()
            .is_some_and(|window| window.is_finite() && window > 0.0);
        if model.is_empty() || !valid || !model_ids.contains(model) {
            continue;
        }
        out.insert(model.to_owned(), raw_window.clone());
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

/// 模型输入类型默认值（仅文本）。
pub const DEFAULT_MODEL_INPUT_TYPES: [&str; 1] = ["text"];

const MODEL_INPUT_TYPE_VALUES: [&str; 3] = ["text", "image", "video"];

fn default_model_input_types() -> Vec<String> {
    DEFAULT_MODEL_INPUT_TYPES
        .iter()
        .map(|value| (*value).to_owned())
        .collect()
}

/// 输入类型归一：「文本」恒选（去重保序补回 text），与默认完全一致时 `None`。
pub fn normalize_model_input_types(value: Option<&Value>) -> Option<Vec<String>> {
    let mut types = vec!["text".to_owned()];
    if let Some(items) = value.and_then(Value::as_array) {
        for item in items {
            if let Some(text) = item.as_str()
                && MODEL_INPUT_TYPE_VALUES.contains(&text)
                && !types.iter().any(|existing| existing == text)
            {
                types.push(text.to_owned());
            }
        }
    }
    let same_as_default = types.len() == DEFAULT_MODEL_INPUT_TYPES.len()
        && types
            .iter()
            .zip(DEFAULT_MODEL_INPUT_TYPES.iter())
            .all(|(left, right)| left.as_str() == *right);
    if same_as_default { None } else { Some(types) }
}

pub fn model_input_types_for_models(value: Option<&Value>, models: &[String]) -> Option<Value> {
    let model_ids = model_id_set(models);
    let entries = value.and_then(Value::as_object)?;
    let mut out = Map::new();
    for (raw_model, raw_types) in entries {
        let model = raw_model.trim();
        if model.is_empty() || !model_ids.contains(model) || !raw_types.is_array() {
            continue;
        }
        if let Some(types) = normalize_model_input_types(Some(raw_types)) {
            out.insert(model.to_owned(), json!(types));
        }
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

/// 读模型的输入类型（缺省 = 仅文本）。
pub fn provider_model_input_types(provider: &GatewayProviderConfig, model: &str) -> Vec<String> {
    let raw = provider
        .model_input_types
        .as_ref()
        .and_then(|value| value.get(model))
        .filter(|value| value.as_array().is_some_and(|items| !items.is_empty()));
    let Some(raw_types) = raw else {
        return default_model_input_types();
    };
    normalize_model_input_types(Some(raw_types)).unwrap_or_else(default_model_input_types)
}

/// 模型输出类型默认值（仅文本）。
pub const DEFAULT_MODEL_OUTPUT_TYPES: [&str; 1] = ["text"];

const MODEL_OUTPUT_TYPE_VALUES: [&str; 5] = ["text", "image", "video", "audio", "vector"];
const MODEL_CAPABILITY_VALUES: [&str; 4] =
    ["toolCall", "reasoning", "structuredOutput", "streaming"];

/// 输出类型归一：等于默认值或为空 → `None`。
pub fn normalize_model_output_types(value: Option<&Value>) -> Option<Vec<String>> {
    let mut types: Vec<String> = Vec::new();
    if let Some(items) = value.and_then(Value::as_array) {
        for item in items {
            if let Some(text) = item.as_str()
                && MODEL_OUTPUT_TYPE_VALUES.contains(&text)
                && !types.iter().any(|existing| existing == text)
            {
                types.push(text.to_owned());
            }
        }
    }
    let same_as_default = types.len() == DEFAULT_MODEL_OUTPUT_TYPES.len()
        && types
            .iter()
            .zip(DEFAULT_MODEL_OUTPUT_TYPES.iter())
            .all(|(left, right)| left.as_str() == *right);
    if same_as_default || types.is_empty() {
        None
    } else {
        Some(types)
    }
}

pub fn normalize_model_capabilities(value: Option<&Value>) -> Option<Vec<String>> {
    let mut capabilities: Vec<String> = Vec::new();
    if let Some(items) = value.and_then(Value::as_array) {
        for item in items {
            if let Some(text) = item.as_str()
                && MODEL_CAPABILITY_VALUES.contains(&text)
                && !capabilities.iter().any(|existing| existing == text)
            {
                capabilities.push(text.to_owned());
            }
        }
    }
    (!capabilities.is_empty()).then_some(capabilities)
}

pub fn provider_model_output_types(metadata: Option<&Value>) -> Vec<String> {
    let raw = metadata
        .and_then(Value::as_object)
        .and_then(|map| map.get("outputTypes"));
    normalize_model_output_types(raw).unwrap_or_else(|| {
        DEFAULT_MODEL_OUTPUT_TYPES
            .iter()
            .map(|value| (*value).to_owned())
            .collect()
    })
}

pub fn provider_model_capabilities(metadata: Option<&Value>) -> Vec<String> {
    let raw = metadata
        .and_then(Value::as_object)
        .and_then(|map| map.get("capabilities"));
    normalize_model_capabilities(raw).unwrap_or_default()
}

/// 只 patch 输出类型/能力，保留已有其余元数据。
pub fn apply_provider_model_metadata_patch(
    metadata: Option<&Value>,
    patch: &Value,
) -> Option<Value> {
    let mut next: Map<String, Value> = metadata
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if let Some(patch_map) = patch.as_object() {
        if let Some(raw_output_types) = patch_map.get("outputTypes") {
            match normalize_model_output_types(Some(raw_output_types)) {
                Some(types) => {
                    next.insert("outputTypes".to_owned(), json!(types));
                }
                None => {
                    next.remove("outputTypes");
                }
            }
        }
        if let Some(raw_capabilities) = patch_map.get("capabilities") {
            match normalize_model_capabilities(Some(raw_capabilities)) {
                Some(capabilities) => {
                    next.insert("capabilities".to_owned(), json!(capabilities));
                }
                None => {
                    next.remove("capabilities");
                }
            }
        }
    }
    (!next.is_empty()).then_some(Value::Object(next))
}

pub fn model_max_output_tokens_for_models(
    value: Option<&Value>,
    models: &[String],
) -> Option<Value> {
    let model_ids = model_id_set(models);
    let entries = value.and_then(Value::as_object)?;
    let mut out = Map::new();
    for (raw_model, raw_tokens) in entries {
        let model = raw_model.trim();
        let valid = raw_tokens
            .as_f64()
            .is_some_and(|tokens| tokens.is_finite() && tokens > 0.0);
        if model.is_empty() || !valid || !model_ids.contains(model) {
            continue;
        }
        out.insert(model.to_owned(), raw_tokens.clone());
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

// ---------------------------------------------------------------------------
// 每模型价格目录（20261126_01 §5.1/§7.1）
// ---------------------------------------------------------------------------

/// 单价上限（与后端 `wr-domain::pricing::validate_model_prices` 的上限一致；
/// L9：保存期最终权威是后端，本函数只是界面即时提示）。
const MAX_PRICE_PER_MILLION: f64 = 1_000_000.0;

fn is_valid_price_number(value: &Value) -> bool {
    value
        .as_f64()
        .is_some_and(|number| number.is_finite() && (0.0..=MAX_PRICE_PER_MILLION).contains(&number))
}

/// 条目是否值得落库：input/output 必填且非负有限；分档按后端同规则校验。
pub fn is_valid_model_price_entry(value: &Value) -> bool {
    let Some(price) = value.as_object() else {
        return false;
    };
    if !price
        .get("inputPerMillion")
        .is_some_and(is_valid_price_number)
        || !price
            .get("outputPerMillion")
            .is_some_and(is_valid_price_number)
    {
        return false;
    }
    if let Some(currency) = price.get("currency")
        && !matches!(currency.as_str(), Some("CNY") | Some("USD"))
    {
        return false;
    }
    for field in ["cacheReadPerMillion", "cacheWritePerMillion"] {
        if let Some(raw) = price.get(field)
            && !is_valid_price_number(raw)
        {
            return false;
        }
    }
    if let Some(tiers) = price.get("tiers") {
        let Some(items) = tiers.as_array() else {
            return false;
        };
        let mut previous = 0.0_f64;
        for tier in items {
            let Some(tier_map) = tier.as_object() else {
                return false;
            };
            let Some(above) = tier_map
                .get("aboveTokens")
                .and_then(Value::as_f64)
                .filter(|above| above.is_finite())
            else {
                return false;
            };
            if above <= 0.0 || above <= previous {
                return false;
            }
            previous = above;
            // 档位没有任何单价覆盖 = 坏档（与后端 validate_model_prices 同规则）。
            let mut covered = false;
            for field in [
                "inputPerMillion",
                "outputPerMillion",
                "cacheReadPerMillion",
                "cacheWritePerMillion",
            ] {
                if let Some(raw) = tier_map.get(field) {
                    if !is_valid_price_number(raw) {
                        return false;
                    }
                    covered = true;
                }
            }
            if !covered {
                return false;
            }
        }
    }
    true
}

/// 过滤出仍在 `models` 里的有效价格条目；空则 `None`。
pub fn model_prices_for_models(value: Option<&Value>, models: &[String]) -> Option<Value> {
    let model_ids = model_id_set(models);
    let entries = value.and_then(Value::as_object)?;
    let mut out = Map::new();
    for (raw_model, price) in entries {
        let model = raw_model.trim();
        if model.is_empty() || !model_ids.contains(model) || !is_valid_model_price_entry(price) {
            continue;
        }
        out.insert(model.to_owned(), price.clone());
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

/// 录入币种换算（切币种即换数值）：CNY↔USD 按当前汇率，保留 6 位小数。
pub fn convert_price_value(
    value: f64,
    from: DisplayCurrency,
    to: DisplayCurrency,
    rate: f64,
) -> f64 {
    if !value.is_finite() || from == to {
        return value;
    }
    let safe_rate = if rate.is_finite() && rate > 0.0 {
        rate
    } else {
        7.2
    };
    let converted = if from == DisplayCurrency::Cny {
        value / safe_rate
    } else {
        value * safe_rate
    };
    (converted * 1_000_000.0).round() / 1_000_000.0
}

/// 读某模型的价格条目（缺省 = `None`，界面显示「未定价」）。
pub fn provider_model_price<'a>(
    provider: &'a GatewayProviderConfig,
    model: &str,
) -> Option<&'a Value> {
    let price = provider.model_prices.as_ref()?.get(model)?;
    is_valid_model_price_entry(price).then_some(price)
}

/// 上下文窗口紧凑标签（按单位 locale 格式化）。
pub fn format_context_window(tokens: f64, locale: NumberUnitLocale) -> String {
    if !tokens.is_finite() || tokens <= 0.0 {
        return String::new();
    }
    format_compact_number(tokens, locale)
}

pub fn provider_model_display_name(provider: &GatewayProviderConfig, model: &str) -> String {
    let display_name = provider
        .model_display_names
        .as_ref()
        .and_then(|value| value.get(model))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if display_name.is_empty() {
        model.to_owned()
    } else {
        display_name.to_owned()
    }
}

pub fn provider_model_display_title(provider: &GatewayProviderConfig, model: &str) -> String {
    provider_model_display_name(provider, model)
}

pub fn merge_provider_model_lists(groups: &[&[String]]) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut models = Vec::new();
    for group in groups {
        for model in *group {
            let trimmed = model.trim();
            if trimmed.is_empty() || !seen.insert(trimmed.to_owned()) {
                continue;
            }
            models.push(trimmed.to_owned());
        }
    }
    models
}

pub fn number_value(value: &str) -> i64 {
    let parsed = js_number_str(value);
    if parsed.is_finite() {
        parsed.trunc() as i64
    } else {
        0
    }
}

pub fn split_lines(value: &str) -> Vec<String> {
    value
        .split('\n')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

pub fn provider_base_url(provider: &GatewayProviderConfig) -> String {
    provider.api_base_url.clone().unwrap_or_default()
}

/// 读供应商级单密钥：只认最新配置键 `api_key`。
pub fn provider_api_key(provider: Option<&GatewayProviderConfig>) -> String {
    provider
        .and_then(|provider| provider.api_key.as_ref())
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

// ---------------------------------------------------------------------------
// 凭据池账号辅助（K6/K7）
// ---------------------------------------------------------------------------

/// 读供应商凭据池账号：只认最新配置键 `accounts`。
pub fn provider_credential_accounts(
    provider: Option<&GatewayProviderConfig>,
) -> Vec<ProviderCredentialConfig> {
    let Some(Value::Array(items)) = provider.and_then(|provider| provider.accounts.as_ref()) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            item.as_object()?;
            serde_json::from_value::<ProviderCredentialConfig>(item.clone()).ok()
        })
        .collect()
}

/// 后端 `ProviderAccount.id` 缺失时的兜底 slug 镜像；前端始终自行生成 id。
pub fn create_provider_account_id<I, S>(used_ids: I) -> String
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let used: HashSet<String> = used_ids
        .into_iter()
        .map(|id| id.as_ref().to_owned())
        .collect();
    loop {
        let candidate = format!(
            "cred-{}-{}",
            base36(now_ms().max(0) as u64),
            random_base36(6)
        );
        if !used.contains(&candidate) {
            return candidate;
        }
    }
}

/// 探测/检测用有效密钥：凭据池非空时池优先（固定模式 pinned → priority 降序；
/// 负载均衡取最高优先级层首把），池内无明文时回落供应商级 `api_key`。
pub fn provider_probe_api_key(provider: Option<&GatewayProviderConfig>) -> String {
    let Some(provider) = provider else {
        return String::new();
    };
    let key_of = |account: &ProviderCredentialConfig| {
        account.api_key.as_deref().unwrap_or("").trim().to_owned()
    };
    let accounts: Vec<ProviderCredentialConfig> = provider_credential_accounts(Some(provider))
        .into_iter()
        .filter(|account| account.enabled != Some(false))
        .collect();
    if !accounts.is_empty() {
        if provider_key_mode(provider.credential_strategy.as_deref()) == ProviderKeyMode::Fixed {
            let pinned_id = provider.pinned_account_id.as_deref().unwrap_or("").trim();
            if !pinned_id.is_empty()
                && let Some(pinned) = accounts
                    .iter()
                    .find(|account| account.id.as_deref() == Some(pinned_id))
            {
                let key = key_of(pinned);
                if !key.is_empty() {
                    return key;
                }
            }
        }
        let mut sorted: Vec<&ProviderCredentialConfig> = accounts.iter().collect();
        sorted.sort_by_key(|account| std::cmp::Reverse(account.priority.unwrap_or(0)));
        for account in sorted {
            let key = key_of(account);
            if !key.is_empty() {
                return key;
            }
        }
    }
    provider_api_key(Some(provider))
}

/// 新账号行默认值：enabled=true、priority=0、weight=1。
pub fn create_provider_account<I, S>(used_ids: I) -> ProviderCredentialConfig
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    ProviderCredentialConfig {
        id: Some(create_provider_account_id(used_ids)),
        enabled: Some(true),
        priority: Some(0),
        weight: Some(1.0),
        ..Default::default()
    }
}

/// 配置策略 → UI 两模式映射：固定密钥 = first（缺省）/ pinned；负载均衡 =
/// balanced 与旧 weighted / sticky。
pub fn provider_key_mode(strategy: Option<&str>) -> ProviderKeyMode {
    match strategy {
        Some("weighted") | Some("sticky") | Some("balanced") => ProviderKeyMode::Balanced,
        _ => ProviderKeyMode::Fixed,
    }
}

/// 固定密钥模式的单启用约束：只保留 `keep_id` 启用，其余一律停用。
pub fn enforce_single_enabled_key(
    accounts: &[ProviderCredentialConfig],
    keep_id: &str,
) -> Vec<ProviderCredentialConfig> {
    accounts
        .iter()
        .map(|account| {
            let mut next = account.clone();
            next.enabled = Some(account.id.as_deref() == Some(keep_id));
            next
        })
        .collect()
}

/// 新密钥的默认名称：`{base} N`，N 从 `密钥数 + 1` 起找第一个未占用的号。
pub fn next_provider_account_label(accounts: &[ProviderCredentialConfig], base: &str) -> String {
    let used: HashSet<String> = accounts
        .iter()
        .filter_map(|account| {
            let label = account.label.as_deref().unwrap_or("").trim();
            (!label.is_empty()).then(|| label.to_owned())
        })
        .collect();
    let mut n = accounts.len() + 1;
    while used.contains(&format!("{base} {n}")) {
        n += 1;
    }
    format!("{base} {n}")
}

/// 当前启用密钥的 id 集合。
pub fn enabled_account_ids(accounts: &[ProviderCredentialConfig]) -> Vec<String> {
    accounts
        .iter()
        .filter(|account| account.enabled != Some(false))
        .filter_map(|account| account.id.clone())
        .filter(|id| !id.is_empty())
        .collect()
}

/// 把记忆的启用 id 集合恢复到密钥数组（id 不在集合中的一律停用）。
pub fn apply_enabled_ids(
    accounts: &[ProviderCredentialConfig],
    ids: &[String],
) -> Vec<ProviderCredentialConfig> {
    let keep: HashSet<&str> = ids.iter().map(String::as_str).collect();
    accounts
        .iter()
        .map(|account| {
            let mut next = account.clone();
            let id = account.id.as_deref().unwrap_or("");
            next.enabled = Some(keep.contains(id));
            next
        })
        .collect()
}

/// 为无名称的存量密钥补默认名「{base} N」；N 以该行位置（1 起）为起点顺延。
pub fn fill_default_account_labels(
    accounts: &[ProviderCredentialConfig],
    base: &str,
) -> (Vec<ProviderCredentialConfig>, bool) {
    let mut used: HashSet<String> = accounts
        .iter()
        .filter_map(|account| {
            let label = account.label.as_deref().unwrap_or("").trim();
            (!label.is_empty()).then(|| label.to_owned())
        })
        .collect();
    let mut changed = false;
    let next: Vec<ProviderCredentialConfig> = accounts
        .iter()
        .enumerate()
        .map(|(index, account)| {
            if !account.label.as_deref().unwrap_or("").trim().is_empty() {
                return account.clone();
            }
            let mut n = index + 1;
            while used.contains(&format!("{base} {n}")) {
                n += 1;
            }
            let label = format!("{base} {n}");
            used.insert(label.clone());
            changed = true;
            let mut next = account.clone();
            next.label = Some(label);
            next
        })
        .collect();
    if changed {
        (next, true)
    } else {
        (accounts.to_vec(), false)
    }
}

/// 冷却剩余时长展示（mm:ss / h:mm:ss）。
pub fn format_cooldown_remaining(ms: f64) -> String {
    if !ms.is_finite() || ms <= 0.0 {
        return "0:00".to_owned();
    }
    let total_seconds = (ms / 1000.0).ceil() as i64;
    let hours = total_seconds / 3600;
    let minutes = (total_seconds % 3600) / 60;
    let seconds = total_seconds % 60;
    let mm = if hours > 0 {
        format!("{minutes:02}")
    } else {
        format!("{minutes}")
    };
    let ss = format!("{seconds:02}");
    if hours > 0 {
        format!("{hours}:{mm}:{ss}")
    } else {
        format!("{mm}:{ss}")
    }
}

// ---------------------------------------------------------------------------
// 可用密钥清理 / 列表与命名
// ---------------------------------------------------------------------------

fn provider_identity_key(provider: &GatewayProviderConfig) -> Option<&str> {
    provider
        .id
        .as_deref()
        .filter(|id| !id.is_empty())
        .or_else(|| provider.name.as_deref().filter(|name| !name.is_empty()))
}

/// 保存前把用户清空的密钥转成显式 `null` 清除标记；其余原样透传。
pub fn mark_cleared_provider_api_keys(config: &AppConfig, saved: &AppConfig) -> AppConfig {
    let mut saved_key_by_id: HashMap<String, String> = HashMap::new();
    for provider in &saved.providers {
        if let Some(key) = provider_identity_key(provider) {
            saved_key_by_id.insert(key.to_owned(), provider_api_key(Some(provider)));
        }
    }
    let mut changed = false;
    let providers: Vec<GatewayProviderConfig> = config
        .providers
        .iter()
        .map(|provider| {
            let saved_key = provider_identity_key(provider)
                .and_then(|key| saved_key_by_id.get(key))
                .map(String::as_str)
                .unwrap_or("");
            // 仅当已保存配置持有非空密钥且草稿清空时转换；其余原样透传。
            if saved_key.is_empty()
                || !provider_api_key(Some(provider)).is_empty()
                || provider.api_key == Some(Value::Null)
            {
                return provider.clone();
            }
            changed = true;
            let mut next = provider.clone();
            next.api_key = Some(Value::Null);
            next
        })
        .collect();
    let mut next = config.clone();
    if changed {
        next.providers = providers;
    }
    next
}

pub fn provider_is_enabled(provider: &GatewayProviderConfig) -> bool {
    provider.enabled != Some(false)
}

pub fn provider_capabilities_summary(
    provider: &GatewayProviderConfig,
    translate: &dyn Fn(&str) -> String,
) -> String {
    let capabilities: &[Value] = provider
        .capabilities
        .as_ref()
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    if capabilities.is_empty() {
        let protocol = to_provider_protocol(provider.type_str())
            .or_else(|| to_provider_protocol(provider.provider.as_deref()))
            .unwrap_or(ProviderEndpointProtocol::OpenAiChatCompletions);
        return translated_provider_protocol_label(protocol.as_str(), translate);
    }
    capabilities
        .iter()
        .map(|capability| {
            let protocol = capability.get("type").and_then(Value::as_str).unwrap_or("");
            translated_provider_protocol_label(protocol, translate)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn provider_list_item_key(provider: &GatewayProviderConfig, index: usize) -> String {
    if let Some(id) = provider.id.as_deref().filter(|id| !id.is_empty()) {
        return id.to_owned();
    }
    let name = provider
        .name
        .as_deref()
        .filter(|name| !name.is_empty())
        .unwrap_or("provider");
    format!("{index}:{name}")
}

fn base36_u32(mut value: u32) -> String {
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

/// 供应商名 → 稳定 ASCII slug（作为供应商 id）；纯非 ASCII 名称按 Unicode 码点
/// 转 36 进制生成稳定唯一 id（`provider-<encoded>`）。
pub fn provider_name_slug(value: &str) -> String {
    let trimmed = value.trim();
    let lowered = trimmed.to_lowercase();
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in lowered.chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '_' | '.' | '-') {
            slug.push(ch);
            last_dash = ch == '-';
        } else if !last_dash {
            slug.push('-');
            last_dash = true;
        }
    }
    let slug = slug.trim_matches('-').to_owned();
    if !slug.is_empty() {
        return slug;
    }
    let encoded: String = trimmed.chars().map(|ch| base36_u32(ch as u32)).collect();
    if encoded.is_empty() {
        "provider".to_owned()
    } else {
        format!("provider-{encoded}")
    }
}

/// 供应商名预留检查：`wrouter` 是聚合模型专属命名空间。
pub fn is_reserved_provider_name(name: &str) -> bool {
    name.trim().to_lowercase() == RESERVED_PROVIDER_SLUG
        || provider_name_slug(name) == RESERVED_PROVIDER_SLUG
}

/// 取一个未被其他供应商占用的 id（后缀 -2, -3 …）。
pub fn unique_provider_id<I, S>(base_id: &str, used_ids: I) -> String
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let used: HashSet<String> = used_ids
        .into_iter()
        .map(|id| id.as_ref().to_owned())
        .collect();
    let mut candidate = base_id.to_owned();
    let mut suffix = 2;
    while used.contains(&candidate) {
        candidate = format!("{base_id}-{suffix}");
        suffix += 1;
    }
    candidate
}

pub fn provider_matches_query(provider: &GatewayProviderConfig, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let identity = |value: &str| value.to_owned();
    let mut values: Vec<String> = Vec::new();
    if let Some(name) = provider.name.as_deref().filter(|name| !name.is_empty()) {
        values.push(name.to_owned());
    }
    let base_url = provider_base_url(provider);
    if !base_url.is_empty() {
        values.push(base_url);
    }
    let summary = provider_capabilities_summary(provider, &identity);
    if !summary.is_empty() {
        values.push(summary);
    }
    if let Some(capabilities) = provider.capabilities.as_ref().and_then(Value::as_array) {
        for capability in capabilities {
            if let Some(url) = capability
                .get("baseUrl")
                .and_then(Value::as_str)
                .filter(|url| !url.is_empty())
            {
                values.push(url.to_owned());
            }
        }
    }
    for model in provider.models_slice() {
        if !model.is_empty() {
            values.push(model.clone());
        }
    }
    for model in provider.models_slice() {
        let display_name = provider_model_display_name(provider, model);
        if !display_name.is_empty() {
            values.push(display_name);
        }
    }
    if let Some(descriptions) = provider
        .model_descriptions
        .as_ref()
        .and_then(Value::as_object)
    {
        for description in descriptions.values() {
            if let Some(text) = description.as_str().filter(|text| !text.is_empty()) {
                values.push(text.to_owned());
            }
        }
    }
    values
        .iter()
        .any(|value| value.to_lowercase().contains(query))
}

pub fn view_uses_internal_scroll(view: &str) -> bool {
    matches!(
        view,
        "api-keys" | "call-log-detail" | "providers" | "settings" | "quickstart"
    )
}

pub fn unique_provider_name(
    providers: &[GatewayProviderConfig],
    base_name: Option<&str>,
) -> String {
    let trimmed_base_name = base_name.unwrap_or("provider").trim();
    if !trimmed_base_name.is_empty() && trimmed_base_name != "provider" {
        let mut candidate = trimmed_base_name.to_owned();
        let mut index = 2;
        while providers.iter().any(|provider| {
            provider_name_equals(provider.name.as_deref().unwrap_or(""), &candidate)
        }) {
            candidate = format!("{trimmed_base_name} {index}");
            index += 1;
        }
        return candidate;
    }
    let mut index = providers.len() + 1;
    while providers.iter().any(|provider| {
        provider_name_equals(
            provider.name.as_deref().unwrap_or(""),
            &format!("provider-{index}"),
        )
    }) {
        index += 1;
    }
    format!("provider-{index}")
}

pub fn is_provider_name_duplicate(
    providers: &[GatewayProviderConfig],
    name: &str,
    ignore_index: Option<usize>,
) -> bool {
    providers.iter().enumerate().any(|(index, provider)| {
        Some(index) != ignore_index
            && provider_name_equals(provider.name.as_deref().unwrap_or(""), name)
    })
}

pub fn provider_name_equals(left: &str, right: &str) -> bool {
    left.trim().to_lowercase() == right.trim().to_lowercase()
}

pub fn provider_protocol_label(protocol: &str) -> String {
    if let Some(descriptor) = find_provider_endpoint_descriptor(protocol) {
        return descriptor.label.to_owned();
    }
    provider_protocol_options()
        .into_iter()
        .find(|option| option.value == protocol)
        .map(|option| option.label)
        .unwrap_or_else(|| protocol.to_owned())
}

/// 紧凑场景使用的协议短名；路径后缀由 [`provider_protocol_path_suffix`] 单独提供。
pub fn provider_protocol_short_label(protocol: &str) -> String {
    if let Some(descriptor) = find_provider_endpoint_descriptor(protocol) {
        return descriptor.label.to_owned();
    }
    protocol.to_owned()
}

pub fn provider_protocol_path_suffix(protocol: &str) -> Option<&'static str> {
    find_provider_endpoint_descriptor(protocol).map(|descriptor| descriptor.path_hint)
}

pub fn translated_provider_protocol_label(
    protocol: &str,
    translate: &dyn Fn(&str) -> String,
) -> String {
    translate(&provider_protocol_label(protocol))
}

fn is_probe_authorization_missing_message(message: &str) -> bool {
    let normalized = message
        .trim()
        .trim_end_matches(|ch: char| ch == '。' || ch == '.' || ch.is_whitespace())
        .to_lowercase();
    let Ok(regex) = Regex::new(r"(?i)^http\s+401\s*:\s*(.*)$") else {
        return false;
    };
    let detail = regex
        .captures(&normalized)
        .and_then(|captures| captures.get(1))
        .map(|matched| matched.as_str().to_owned())
        .unwrap_or_else(|| normalized.clone());
    detail.contains("header中未收到authorization参数") && detail.contains("无法进行身份验证")
}

pub fn translate_probe_protocol_message(
    message: Option<&str>,
    translate: &dyn Fn(&str) -> String,
) -> String {
    let trimmed = message.unwrap_or("").trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if is_probe_authorization_missing_message(trimmed) {
        return String::new();
    }
    let Ok(http_regex) = Regex::new(r"(?i)^HTTP\s+(\d{3})(?::\s*(.*))?$") else {
        return translate(trimmed);
    };
    let Some(captures) = http_regex.captures(trimmed) else {
        return translate(trimmed);
    };
    let status = captures
        .get(1)
        .map(|matched| matched.as_str())
        .unwrap_or("");
    let detail = captures
        .get(2)
        .map(|matched| matched.as_str().trim())
        .unwrap_or("");
    if detail.is_empty() {
        format!("HTTP {status}")
    } else {
        format!("HTTP {status}: {}", translate(detail))
    }
}

/// 探测警告文案的翻译：后端警告是「模型名回显不一致」带占位值的句子。
pub fn translate_probe_warning(
    warning: Option<&str>,
    translate: &dyn Fn(&str) -> String,
) -> String {
    let trimmed = warning.unwrap_or("").trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Ok(regex) =
        Regex::new(r"^Upstream echoed model '([^']*)' instead of requested '([^']*)'\.$")
        && let Some(captures) = regex.captures(trimmed)
    {
        let echoed = captures
            .get(1)
            .map(|matched| matched.as_str())
            .unwrap_or("");
        let requested = captures
            .get(2)
            .map(|matched| matched.as_str())
            .unwrap_or("");
        return format!(
            "{} {} {} {}",
            translate("Upstream echoed model"),
            echoed,
            translate("instead of requested"),
            requested
        );
    }
    translate(trimmed)
}

// ---------------------------------------------------------------------------
// 行级 memo 比较（providerRows.test.ts）
// ---------------------------------------------------------------------------

/// 供应商侧栏行 memo 比较：展示面（名称/图标/启停）、排序身份、代理摘要、
/// 模型数、索引与拖拽/选中态都在比较面。
pub fn provider_list_row_equal(a: &ProviderListRow, b: &ProviderListRow) -> bool {
    if a.selected != b.selected || a.index != b.index || a.dragging != b.dragging {
        return false;
    }
    if a.show_drag_handle != b.show_drag_handle {
        return false;
    }
    if a.reorder_value != b.reorder_value {
        return false;
    }
    if a.proxy_label != b.proxy_label || a.proxy_override != b.proxy_override {
        return false;
    }
    if a.model_count != b.model_count {
        return false;
    }
    if a.provider == b.provider {
        return true;
    }
    a.provider.name == b.provider.name
        && provider_display_icon(&a.provider) == provider_display_icon(&b.provider)
        && provider_is_enabled(&a.provider) == provider_is_enabled(&b.provider)
}

/// 详情面板模型行 memo 比较：模型名、provider 展示字段集合、检测态都在比较面。
pub fn provider_model_row_equal(a: &ProviderModelRow, b: &ProviderModelRow) -> bool {
    a.model == b.model
        && a.provider.name == b.provider.name
        && a.provider.model_input_types == b.provider.model_input_types
        && a.provider.model_metadata == b.provider.model_metadata
        && a.provider.model_context_window == b.provider.model_context_window
        && a.provider.model_max_output_tokens == b.provider.model_max_output_tokens
        && a.provider.model_prices == b.provider.model_prices
        && a.provider.models == b.provider.models
        && a.provider.model_wires == b.provider.model_wires
        && a.provider.decision_model_wires == b.provider.decision_model_wires
        && a.provider.endpoints == b.provider.endpoints
        && a.provider.provider_type == b.provider.provider_type
        && a.check_mode == b.check_mode
        && a.checked == b.checked
        && a.check_record == b.check_record
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::providers::BUILTIN_CLIENT_FINGERPRINT_PRESETS;
    use crate::provider_endpoints::{
        DecisionScope, configured_provider_chat_wires, provider_decision_scope,
    };

    fn provider_from(value: Value) -> GatewayProviderConfig {
        serde_json::from_value(value).expect("测试供应商配置可反序列化")
    }

    fn identity(value: &str) -> String {
        value.to_owned()
    }

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn model_input_types_ignore_retired_pdf_and_keep_valid_types() {
        assert_eq!(
            normalize_model_input_types(Some(&json!(["text", "pdf", "image", "video"]))),
            Some(strings(&["text", "image", "video"]))
        );
        assert_eq!(normalize_model_input_types(Some(&json!(["pdf"]))), None);
        assert_eq!(normalize_model_input_types(None), None);
    }

    #[test]
    fn wire_protocol_and_endpoint_grouping() {
        assert_eq!(
            provider_wire_protocol(ProviderEndpointProtocol::GeminiGenerateContent),
            "gemini"
        );
        assert_eq!(
            provider_wire_protocol(ProviderEndpointProtocol::GeminiInteractions),
            "gemini"
        );
        let descriptor = provider_endpoint_descriptor(ProviderEndpointProtocol::GeminiInteractions);
        assert_eq!(descriptor.auth_family, "gemini");
        assert!(descriptor.can_be_default);
        assert_eq!(descriptor.label, "Gemini Interactions");
        assert_eq!(descriptor.path_hint, "/interactions");
        assert_eq!(descriptor.probe_strategy, "gemini_interactions");
        assert!(descriptor.supports_full_url);

        let provider = provider_from(json!({
            "api_base_url": "https://host",
            "endpoints": {
                "gemini_generate_content": {"api_base_url": "https://gemini.test/v1beta", "urlMode": "base"},
                "gemini_interactions": {"api_base_url": "https://gemini.test/v1/interactions?alt=sse", "urlMode": "full"},
                "openai_decisions": {"api_base_url": "https://host/decisions", "urlMode": "base", "models": ["m1"]},
                "systemone": {"api_base_url": "https://host/systemone", "urlMode": "full"}
            },
            "models": ["m1"],
            "name": "P",
            "type": "openai_chat_completions"
        }));
        assert_eq!(
            configured_provider_chat_wires(&provider),
            vec![
                ProviderEndpointProtocol::OpenAiChatCompletions,
                ProviderEndpointProtocol::GeminiGenerateContent,
                ProviderEndpointProtocol::GeminiInteractions
            ]
        );
        assert_eq!(
            provider_decision_scope(&provider, "m1"),
            DecisionScope {
                explicit: true,
                all: true
            }
        );
    }

    #[test]
    fn models_fetch_payload_carries_headers_and_fingerprint() {
        let provider = provider_from(json!({
            "api_base_url": "https://gemini.test/v1beta",
            "clientFingerprint": {"mode": "preset", "presetId": "zcode"},
            "headers": {"x-goog-api-key": "custom"},
            "models": [],
            "name": "G",
            "type": "gemini_generate_content",
            "urlMode": "full"
        }));
        let payload = provider_models_fetch_payload(&provider);
        assert_eq!(
            payload.get("clientFingerprint"),
            Some(&json!({"mode": "preset", "presetId": "zcode"}))
        );
        assert_eq!(
            payload.get("headers"),
            Some(&json!({"x-goog-api-key": "custom"}))
        );
        assert_eq!(
            payload.get("protocol").and_then(Value::as_str),
            Some("gemini_generate_content")
        );
        assert_eq!(
            payload.get("baseUrl").and_then(Value::as_str),
            Some("https://gemini.test/v1beta")
        );
        // Gemini generate 不支持 Full URL → 不写 urlMode。
        assert_eq!(payload.get("urlMode"), None);
    }

    #[test]
    fn models_fetch_payload_keeps_interactions_full_url() {
        let provider = provider_from(json!({
            "api_base_url": "https://host/v1/interactions?alt=sse",
            "models": [],
            "name": "I",
            "type": "gemini_interactions",
            "urlMode": "full"
        }));
        let payload = provider_models_fetch_payload(&provider);
        assert_eq!(
            payload.get("protocol").and_then(Value::as_str),
            Some("gemini_interactions")
        );
        assert_eq!(payload.get("urlMode").and_then(Value::as_str), Some("full"));
    }

    #[test]
    fn provider_name_slug_is_ascii_or_encoded_from_code_points() {
        assert_eq!(provider_name_slug("DeepSeek"), "deepseek");
        assert_eq!(provider_name_slug("My Provider"), "my-provider");
        assert_eq!(provider_name_slug("opencode_go"), "opencode_go");
        assert_eq!(provider_name_slug("千问"), "provider-gg3tm6");
        assert_eq!(provider_name_slug("火山方舟"), "provider-m7fi9dk3dppb");
        assert_ne!(provider_name_slug("千问"), provider_name_slug("火山方舟"));
        // 同一名称确定性（前后空白去除后同结果）。
        assert_eq!(provider_name_slug("千问"), provider_name_slug(" 千问 "));
    }

    #[test]
    fn unique_provider_id_suffixes_when_taken() {
        assert_eq!(
            unique_provider_id("deepseek", ["provider", "minimax"]),
            "deepseek"
        );
        assert_eq!(unique_provider_id("provider", ["provider"]), "provider-2");
        assert_eq!(
            unique_provider_id("provider", ["provider", "provider-2"]),
            "provider-3"
        );
        let first = provider_name_slug("千问");
        let second_base = provider_name_slug("火山方舟");
        let second = unique_provider_id(&second_base, [first.clone()]);
        assert_eq!(second, "provider-m7fi9dk3dppb");
        assert_ne!(first, second);
    }

    #[test]
    fn mark_cleared_provider_api_keys_converts_only_user_cleared_keys() {
        let saved: AppConfig = serde_json::from_value(json!({
            "Providers": [
                {"id": "a", "name": "A", "models": [], "api_key": "sk-keep"},
                {"id": "b", "name": "B", "models": [], "api_key": "sk-updated"},
                {"id": "c", "name": "C", "models": [], "api_key": ""}
            ]
        }))
        .unwrap();
        let draft: AppConfig = serde_json::from_value(json!({
            "Providers": [
                {"id": "a", "name": "A", "models": [], "api_key": ""},
                {"id": "b", "name": "B", "models": [], "api_key": "sk-new"},
                {"id": "c", "name": "C", "models": [], "api_key": ""}
            ]
        }))
        .unwrap();
        let result = mark_cleared_provider_api_keys(&draft, &saved);
        assert_eq!(result.providers[0].api_key, Some(Value::Null));
        assert_eq!(result.providers[1].api_key, Some(json!("sk-new")));
        // saved 本来就是空 —— 不是清除，保持空串（没有要删的密钥）。
        assert_eq!(result.providers[2].api_key, Some(json!("")));
        // 输入配置不被原地修改。
        assert_eq!(draft.providers[0].api_key, Some(json!("")));

        let unchanged: AppConfig = serde_json::from_value(json!({
            "Providers": [{"id": "b", "name": "B", "models": [], "api_key": "sk-updated"}]
        }))
        .unwrap();
        let result = mark_cleared_provider_api_keys(&unchanged, &saved);
        assert_eq!(result, unchanged);
    }

    #[test]
    fn provider_credential_accounts_reads_canonical_key_only() {
        let provider = provider_from(json!({"accounts": [{"id": "a", "enabled": true}]}));
        let accounts = provider_credential_accounts(Some(&provider));
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].id.as_deref(), Some("a"));
        assert_eq!(accounts[0].enabled, Some(true));
        let retired = provider_from(json!({"credentials": [{"id": "legacy"}]}));
        assert!(provider_credential_accounts(Some(&retired)).is_empty());
        assert!(provider_credential_accounts(None).is_empty());
        assert!(provider_credential_accounts(Some(&provider_from(json!({})))).is_empty());
        assert!(
            provider_credential_accounts(Some(&provider_from(json!({"accounts": "nope"}))))
                .is_empty()
        );
    }

    #[test]
    fn provider_account_factory_generates_unique_ids_and_defaults() {
        let used: Vec<String> = (0..50).map(|index| format!("cred-{index}")).collect();
        let id = create_provider_account_id(&used);
        assert!(!id.is_empty());
        assert!(!used.contains(&id));
        let account = create_provider_account(std::iter::empty::<&str>());
        assert_eq!(account.enabled, Some(true));
        assert_eq!(account.priority, Some(0));
        assert_eq!(account.weight, Some(1.0));
        assert!(account.id.as_deref().unwrap_or("").starts_with("cred-"));
    }

    #[test]
    fn cooldown_remaining_formats_tiers_and_clamps_invalid() {
        assert_eq!(format_cooldown_remaining(59_000.0), "0:59");
        assert_eq!(format_cooldown_remaining(60_000.0), "1:00");
        assert_eq!(format_cooldown_remaining(65_000.0), "1:05");
        assert_eq!(format_cooldown_remaining(3_600_000.0), "1:00:00");
        assert_eq!(format_cooldown_remaining(0.0), "0:00");
        assert_eq!(format_cooldown_remaining(-1.0), "0:00");
        assert_eq!(format_cooldown_remaining(f64::NAN), "0:00");
    }

    #[test]
    fn draft_seeds_url_mode_protocol_accounts_and_metadata() {
        let draft = create_provider_draft_from_provider(&provider_from(json!({
            "models": [],
            "name": "P",
            "urlMode": "full"
        })));
        assert_eq!(draft.url_mode, ProviderUrlMode::Full);
        assert_eq!(draft.name, "P");
        assert_eq!(
            draft.protocol,
            ProviderEndpointProtocol::OpenAiChatCompletions
        );
        assert_eq!(draft.credential_strategy, "first");
        assert!(draft.accounts.is_empty());
        assert!(draft.enabled);
        assert_eq!(draft.proxy_mode, "inherit");
        assert_eq!(draft.client_fingerprint_mode, "off");

        let draft = create_provider_draft_from_provider(&provider_from(json!({
            "models": [],
            "name": "P"
        })));
        assert_eq!(draft.url_mode, ProviderUrlMode::Base);
        assert_eq!(provider_probe_candidates(&draft)[0].url_mode, None);
        let mut full_draft = draft.clone();
        full_draft.url_mode = ProviderUrlMode::Full;
        assert_eq!(
            provider_probe_candidates(&full_draft)[0]
                .url_mode
                .as_deref(),
            Some("full")
        );

        let draft = create_provider_draft_from_provider(&provider_from(json!({
            "name": "P",
            "models": ["m1", "m2"],
            "type": "anthropic_messages",
            "accounts": [{"id": "a1", "api_key": "sk-a", "enabled": true}],
            "proxy": {"mode": "direct"},
            "clientFingerprint": {"mode": "passthrough"},
            "modelDisplayNames": {"m1": "Model One"},
            "modelPrices": {"m1": {"inputPerMillion": 1, "outputPerMillion": 2}},
            "pinnedAccountId": "a1"
        })));
        assert_eq!(draft.protocol, ProviderEndpointProtocol::AnthropicMessages);
        assert_eq!(draft.accounts.len(), 1);
        assert_eq!(draft.accounts[0].id.as_deref(), Some("a1"));
        assert_eq!(draft.proxy_mode, "direct");
        assert_eq!(draft.client_fingerprint_mode, "passthrough");
        assert_eq!(draft.models_text, "m1\nm2");
        assert_eq!(draft.pinned_account_id.as_deref(), Some("a1"));
        assert_eq!(draft.model_display_names, Some(json!({"m1": "Model One"})));
        assert_eq!(
            draft.model_prices,
            Some(json!({"m1": {"inputPerMillion": 1, "outputPerMillion": 2}}))
        );

        let legacy = create_provider_draft_from_provider(&provider_from(json!({
            "name": "L",
            "models": [],
            "api_key": " sk-legacy "
        })));
        assert_eq!(legacy.accounts.len(), 1);
        assert_eq!(legacy.accounts[0].api_key.as_deref(), Some("sk-legacy"));
        assert_eq!(legacy.accounts[0].enabled, Some(true));
        assert!(
            legacy.accounts[0]
                .id
                .as_deref()
                .unwrap_or("")
                .starts_with("cred-")
        );
    }

    #[test]
    fn provider_key_mode_maps_two_ui_modes() {
        assert_eq!(provider_key_mode(None), ProviderKeyMode::Fixed);
        assert_eq!(provider_key_mode(Some("first")), ProviderKeyMode::Fixed);
        assert_eq!(provider_key_mode(Some("pinned")), ProviderKeyMode::Fixed);
        assert_eq!(
            provider_key_mode(Some("weighted")),
            ProviderKeyMode::Balanced
        );
        assert_eq!(provider_key_mode(Some("sticky")), ProviderKeyMode::Balanced);
        assert_eq!(
            provider_key_mode(Some("balanced")),
            ProviderKeyMode::Balanced
        );
        assert_eq!(ProviderKeyMode::Fixed.as_str(), "fixed");
        assert_eq!(ProviderKeyMode::Balanced.as_str(), "balanced");
    }

    fn accounts_from(value: Value) -> Vec<ProviderCredentialConfig> {
        serde_json::from_value(value).expect("测试账号数组可反序列化")
    }

    #[test]
    fn single_enabled_key_and_enabled_ids_roundtrip() {
        let rows = accounts_from(json!([
            {"enabled": true, "id": "a1"},
            {"enabled": true, "id": "a2"},
            {"enabled": false, "id": "a3"}
        ]));
        let next = enforce_single_enabled_key(&rows, "a3");
        let flags: Vec<Option<bool>> = next.iter().map(|account| account.enabled).collect();
        assert_eq!(flags, vec![Some(false), Some(false), Some(true)]);
        assert_eq!(rows[0].enabled, Some(true));

        assert_eq!(enabled_account_ids(&rows), strings(&["a1", "a2"]));
        let restored = apply_enabled_ids(&rows, &strings(&["a2", "a3"]));
        let flags: Vec<Option<bool>> = restored.iter().map(|account| account.enabled).collect();
        assert_eq!(flags, vec![Some(false), Some(true), Some(true)]);
    }

    #[test]
    fn next_account_label_skips_occupied_numbers_without_reusing_gaps() {
        assert_eq!(next_provider_account_label(&[], "密钥"), "密钥 1");
        let rows = accounts_from(json!([{"id": "a", "label": "密钥 1"}]));
        assert_eq!(next_provider_account_label(&rows, "密钥"), "密钥 2");
        let rows = accounts_from(json!([
            {"id": "a", "label": "密钥 1"},
            {"id": "b", "label": "密钥 2"},
            {"id": "c", "label": "密钥 4"}
        ]));
        assert_eq!(next_provider_account_label(&rows, "密钥"), "密钥 5");
        let gap = accounts_from(json!([
            {"id": "a", "label": "密钥 1"},
            {"id": "b", "label": "密钥 3"}
        ]));
        assert_eq!(next_provider_account_label(&gap, "密钥"), "密钥 4");
    }

    #[test]
    fn fill_default_account_labels_backfills_by_position() {
        let rows = accounts_from(json!([
            {"enabled": true, "id": "a1"},
            {"enabled": true, "id": "a2", "label": "主 key"},
            {"enabled": true, "id": "a3"}
        ]));
        let (accounts, changed) = fill_default_account_labels(&rows, "密钥");
        assert!(changed);
        assert_eq!(accounts[0].label.as_deref(), Some("密钥 1"));
        assert_eq!(accounts[1].label.as_deref(), Some("主 key"));
        assert_eq!(accounts[2].label.as_deref(), Some("密钥 3"));

        let rows = accounts_from(json!([
            {"enabled": true, "id": "a1", "label": "密钥 1"},
            {"enabled": true, "id": "a2"}
        ]));
        let (accounts, changed) = fill_default_account_labels(&rows, "密钥");
        assert!(changed);
        assert_eq!(accounts[1].label.as_deref(), Some("密钥 2"));

        let rows = accounts_from(json!([{"enabled": true, "id": "a1", "label": "x"}]));
        let (accounts, changed) = fill_default_account_labels(&rows, "密钥");
        assert!(!changed);
        assert_eq!(accounts, rows);
    }

    #[test]
    fn reserved_provider_name_blocks_wrouter_namespace() {
        assert!(is_reserved_provider_name("wrouter"));
        assert!(is_reserved_provider_name("WRouter"));
        assert!(is_reserved_provider_name("  WROUTER  "));
        assert!(is_reserved_provider_name("wrouter-"));
        assert!(!is_reserved_provider_name("WRouter Pro"));
        assert!(!is_reserved_provider_name("wrouter-like"));
        assert!(!is_reserved_provider_name("my-wrouter"));
        assert!(!is_reserved_provider_name("千问"));
    }

    #[test]
    fn route_model_options_append_enabled_wrouter_groups() {
        let provider = provider_from(json!({
            "id": "openai",
            "name": "OpenAI",
            "models": ["gpt-4o"]
        }));
        let groups: Vec<ModelGroupConfig> = vec![
            serde_json::from_value(json!({
                "id": "g1", "name": "smart-router", "enabled": true, "strategy": "first", "targets": []
            }))
            .unwrap(),
            serde_json::from_value(json!({
                "id": "g2", "name": "off-group", "enabled": false, "strategy": "first", "targets": []
            }))
            .unwrap(),
        ];
        let options = create_route_model_options(std::slice::from_ref(&provider), &groups);
        let values: Vec<&str> = options.iter().map(|option| option.value.as_str()).collect();
        assert_eq!(values, vec!["OpenAI/gpt-4o", "wrouter/smart-router"]);
        let options = create_route_model_options(&[provider], &[]);
        let values: Vec<&str> = options.iter().map(|option| option.value.as_str()).collect();
        assert_eq!(values, vec!["OpenAI/gpt-4o"]);

        let routed = route_target_options(&options, " openai , gpt-4o-mini ");
        assert_eq!(routed[0].label, "openai/gpt-4o-mini");
        assert_eq!(routed[0].value, "openai/gpt-4o-mini");
        assert_eq!(routed[1].value, "");
        let existing = route_target_options(&options, "OpenAI/gpt-4o");
        assert_eq!(existing[0].value, "");
        assert_eq!(existing.len(), 2);
    }

    #[test]
    fn provider_probe_api_key_prefers_pool_and_respects_strategy() {
        let probe = |value: Value| provider_probe_api_key(Some(&provider_from(value)));
        // 池非空时供应商级影子键不再劫持。
        assert_eq!(
            probe(json!({
                "accounts": [{"id": "a", "enabled": true, "api_key": "sk-account"}],
                "api_key": "sk-legacy-shadow",
                "credentialStrategy": "first",
                "pinnedAccountId": "a"
            })),
            "sk-account"
        );
        // 固定模式 pinned 指向的启用账号优先。
        assert_eq!(
            probe(json!({
                "accounts": [
                    {"id": "a", "enabled": true, "api_key": "sk-first"},
                    {"id": "b", "enabled": true, "api_key": "sk-pinned"}
                ],
                "credentialStrategy": "first",
                "pinnedAccountId": "b"
            })),
            "sk-pinned"
        );
        // pinned 指向停用账号时不硬选，落 priority 降序。
        assert_eq!(
            probe(json!({
                "accounts": [
                    {"id": "a", "enabled": false, "api_key": "sk-off"},
                    {"id": "b", "enabled": true, "api_key": "sk-live"}
                ],
                "credentialStrategy": "first",
                "pinnedAccountId": "a"
            })),
            "sk-live"
        );
        // priority 降序决定取钥顺序。
        assert_eq!(
            probe(json!({
                "accounts": [
                    {"id": "a", "priority": 2, "api_key": "sk-high"},
                    {"id": "b", "priority": 1, "api_key": "sk-low"}
                ],
                "credentialStrategy": "first"
            })),
            "sk-high"
        );
        // 负载均衡模式忽略 pinned，取最高优先级层代表密钥。
        assert_eq!(
            probe(json!({
                "accounts": [
                    {"id": "a", "enabled": true, "api_key": "sk-tier1"},
                    {"id": "b", "enabled": true, "api_key": "sk-tier2"}
                ],
                "credentialStrategy": "balanced",
                "pinnedAccountId": "b"
            })),
            "sk-tier1"
        );
        // 停用账号与空明文账号跳过。
        assert_eq!(
            probe(json!({
                "accounts": [
                    {"id": "a", "enabled": false, "api_key": "sk-off"},
                    {"id": "b", "enabled": true, "api_key": "   "},
                    {"id": "c", "enabled": true, "api_key": "sk-live"}
                ],
                "credentialStrategy": "first"
            })),
            "sk-live"
        );
        // 无池/池无明文时回落供应商级密钥。
        assert_eq!(probe(json!({"api_key": "sk-own"})), "sk-own");
        assert_eq!(
            probe(json!({
                "accounts": [{"id": "a", "enabled": true, "api_key": ""}],
                "api_key": "sk-own"
            })),
            "sk-own"
        );
        // 无任何可用密钥时回空串。
        assert_eq!(
            probe(json!({"accounts": [{"id": "a", "enabled": false, "api_key": "sk-off"}]})),
            ""
        );
        assert_eq!(probe(json!({})), "");
        assert_eq!(provider_probe_api_key(None), "");
    }

    fn price() -> Value {
        json!({"currency": "CNY", "inputPerMillion": 9, "outputPerMillion": 72})
    }

    #[test]
    fn model_prices_for_models_filters_unknown_and_invalid() {
        let price = price();
        let prices = json!({
            "m-a": price.clone(),
            "m-gone": price.clone(),
            "bad": {"inputPerMillion": -1, "outputPerMillion": 2}
        });
        let filtered =
            model_prices_for_models(Some(&prices), &strings(&["m-a", "m-b"])).expect("应保留 m-a");
        assert!(crate::equality::deep_equal(
            &filtered,
            &json!({"m-a": price.clone()})
        ));
        assert_eq!(model_prices_for_models(None, &strings(&["m-a"])), None);
        assert_eq!(
            model_prices_for_models(Some(&json!({"m-gone": price})), &strings(&["m-a"])),
            None
        );
    }

    #[test]
    fn price_entry_validation_checks_ranges_currency_and_tiers() {
        let price = price();
        assert!(is_valid_model_price_entry(&price));
        assert!(!is_valid_model_price_entry(&json!({
            "currency": "CNY", "inputPerMillion": -1, "outputPerMillion": 72
        })));
        assert!(!is_valid_model_price_entry(&json!({"inputPerMillion": 1})));
        assert!(!is_valid_model_price_entry(&json!({
            "currency": "EUR", "inputPerMillion": 9, "outputPerMillion": 72
        })));
        assert!(is_valid_model_price_entry(&json!({
            "currency": "CNY",
            "inputPerMillion": 9,
            "outputPerMillion": 72,
            "tiers": [{"aboveTokens": 272000, "inputPerMillion": 18, "outputPerMillion": 108}]
        })));
        assert!(!is_valid_model_price_entry(&json!({
            "currency": "CNY",
            "inputPerMillion": 9,
            "outputPerMillion": 72,
            "tiers": [
                {"aboveTokens": 1000, "inputPerMillion": 2, "outputPerMillion": 3},
                {"aboveTokens": 1000, "inputPerMillion": 4, "outputPerMillion": 5}
            ]
        })));
        assert!(!is_valid_model_price_entry(&json!({
            "currency": "CNY",
            "inputPerMillion": 9,
            "outputPerMillion": 72,
            "tiers": [
                {"aboveTokens": 2000, "inputPerMillion": 2, "outputPerMillion": 3},
                {"aboveTokens": 1000, "inputPerMillion": 4, "outputPerMillion": 5}
            ]
        })));
        assert!(!is_valid_model_price_entry(&json!({
            "currency": "CNY",
            "inputPerMillion": 9,
            "outputPerMillion": 72,
            "tiers": [{"aboveTokens": 1000}]
        })));
    }

    #[test]
    fn provider_model_price_reads_only_valid_entries() {
        let price = price();
        let provider = provider_from(json!({
            "modelPrices": {"m-a": price.clone(), "bad": {"inputPerMillion": "x"}}
        }));
        let found = provider_model_price(&provider, "m-a").expect("应读到 m-a");
        assert!(crate::equality::deep_equal(found, &price));
        assert_eq!(provider_model_price(&provider, "bad"), None);
        assert_eq!(provider_model_price(&provider, "missing"), None);
    }

    #[test]
    fn convert_price_value_rounds_to_six_decimals() {
        assert_eq!(
            convert_price_value(9.0, DisplayCurrency::Cny, DisplayCurrency::Usd, 7.2),
            1.25
        );
        assert_eq!(
            convert_price_value(1.25, DisplayCurrency::Usd, DisplayCurrency::Cny, 7.2),
            9.0
        );
        // 非法汇率回退 7.2。
        assert_eq!(
            convert_price_value(7.2, DisplayCurrency::Cny, DisplayCurrency::Usd, f64::NAN),
            1.0
        );
        assert_eq!(
            convert_price_value(5.0, DisplayCurrency::Cny, DisplayCurrency::Cny, 7.2),
            5.0
        );
    }

    #[test]
    fn metadata_and_model_list_helpers() {
        assert_eq!(
            merge_model_display_names(&[
                Some(&json!({" m1 ": "  Model One ", "m2": "m2", "": "x"})),
                Some(&json!({"m1": "Override"})),
                None,
            ]),
            Some(json!({"m1": "Override"}))
        );
        assert_eq!(merge_model_display_names(&[None]), None);
        let metadata = json!({"m1": {"capabilities": ["toolCall"]}});
        assert_eq!(
            merge_model_metadata(&[Some(&json!({" m1 ": metadata.clone(), "bad": "x"})), None]),
            Some(json!({"m1": metadata.clone()}))
        );
        assert_eq!(
            model_metadata_for_models(
                Some(&json!({" m1 ": metadata.clone(), "m2": metadata.clone(), "bad": 1})),
                &strings(&["m1"])
            ),
            Some(json!({"m1": metadata.clone()}))
        );
        assert_eq!(
            model_display_names_for_models(
                Some(&json!({"m1": " Model One ", "m2": "m2", "m3": "  "})),
                &strings(&["m1", "m2", "m3"])
            ),
            Some(json!({"m1": "Model One"}))
        );
        assert_eq!(
            model_descriptions_for_models(
                Some(&json!({"m1": " desc ", "m2": "", "m3": "gone"})),
                &strings(&["m1", "m2"])
            ),
            Some(json!({"m1": "desc"}))
        );
        assert_eq!(
            model_context_window_for_models(
                Some(&json!({"m1": 128000, "m2": 0, "m3": -1, "gone": 5})),
                &strings(&["m1", "m2", "m3"])
            ),
            Some(json!({"m1": 128000}))
        );
        assert_eq!(
            model_max_output_tokens_for_models(
                Some(&json!({"m1": 8192, "m2": -1})),
                &strings(&["m1", "m2"])
            ),
            Some(json!({"m1": 8192}))
        );
        assert_eq!(
            model_input_types_for_models(
                Some(&json!({"m1": ["image", "pdf"], "m2": ["text"], "bad": "x"})),
                &strings(&["m1", "m2"])
            ),
            Some(json!({"m1": ["text", "image"]}))
        );
    }

    #[test]
    fn input_output_types_and_capabilities_helpers() {
        let provider = provider_from(json!({
            "modelInputTypes": {"m1": ["image"], "m2": ["text"]},
            "modelMetadata": {"m1": {"outputTypes": ["image"], "capabilities": ["toolCall"], "reasoning": "high"}}
        }));
        assert_eq!(
            provider_model_input_types(&provider, "m1"),
            strings(&["text", "image"])
        );
        assert_eq!(
            provider_model_input_types(&provider, "m2"),
            strings(&["text"])
        );
        assert_eq!(
            provider_model_input_types(&provider, "missing"),
            strings(&["text"])
        );
        assert_eq!(normalize_model_output_types(Some(&json!(["text"]))), None);
        assert_eq!(
            normalize_model_output_types(Some(&json!(["image", "image"]))),
            Some(strings(&["image"]))
        );
        assert_eq!(normalize_model_output_types(Some(&json!(["pdf"]))), None);
        assert_eq!(normalize_model_output_types(None), None);
        assert_eq!(
            normalize_model_capabilities(Some(&json!([
                "toolCall",
                "bogus",
                "toolCall",
                "reasoning"
            ]))),
            Some(strings(&["toolCall", "reasoning"]))
        );
        assert_eq!(normalize_model_capabilities(None), None);
        assert_eq!(
            provider_model_output_types(Some(&json!({"outputTypes": ["image"]}))),
            strings(&["image"])
        );
        assert_eq!(provider_model_output_types(None), strings(&["text"]));
        assert_eq!(
            provider_model_capabilities(Some(&json!({"capabilities": ["streaming"]}))),
            strings(&["streaming"])
        );
        assert!(provider_model_capabilities(None).is_empty());

        let patched = apply_provider_model_metadata_patch(
            Some(&json!({"reasoning": "high", "outputTypes": ["text"]})),
            &json!({"outputTypes": ["image"], "capabilities": ["toolCall"]}),
        );
        assert_eq!(
            patched,
            Some(
                json!({"reasoning": "high", "outputTypes": ["image"], "capabilities": ["toolCall"]})
            )
        );
        let cleared = apply_provider_model_metadata_patch(
            Some(&json!({"outputTypes": ["image"], "capabilities": ["toolCall"]})),
            &json!({"outputTypes": ["text"], "capabilities": []}),
        );
        assert_eq!(cleared, None);
    }

    #[test]
    fn line_helpers_and_lookup_helpers() {
        assert_eq!(
            merge_provider_model_lists(&[&strings(&[" a ", "b"]), &strings(&["b", "c", ""])]),
            strings(&["a", "b", "c"])
        );
        assert_eq!(number_value("42.9"), 42);
        assert_eq!(number_value("abc"), 0);
        assert_eq!(number_value(""), 0);
        assert_eq!(
            split_lines(" m1 \n\nm2\n  m3"),
            strings(&["m1", "m2", "m3"])
        );
        assert_eq!(
            format_context_window(128_000.0, NumberUnitLocale::EnUs),
            "128K"
        );
        assert_eq!(format_context_window(0.0, NumberUnitLocale::EnUs), "");
        assert_eq!(
            format_context_window(128_000.0, NumberUnitLocale::ZhCn),
            "12.8万"
        );

        let provider = provider_from(json!({
            "icon": "  https://icon.test/x.png ",
            "modelDisplayNames": {"m1": " Model One "}
        }));
        assert_eq!(provider_display_icon(&provider), "https://icon.test/x.png");
        assert_eq!(provider_model_display_name(&provider, "m1"), "Model One");
        assert_eq!(provider_model_display_title(&provider, "m1"), "Model One");
        assert_eq!(provider_model_display_name(&provider, "m2"), "m2");
        assert_eq!(provider_base_url(&provider), "");
        assert_eq!(provider_api_key(Some(&provider)), "");
        let with_key = provider_from(json!({"api_key": "sk-1"}));
        assert_eq!(provider_api_key(Some(&with_key)), "sk-1");
        assert_eq!(provider_api_key(None), "");
    }

    #[test]
    fn provider_queries_names_and_scroll() {
        let provider = provider_from(json!({
            "id": "p1",
            "name": "DeepSeek",
            "api_base_url": "https://api.deepseek.com",
            "models": ["deepseek-chat"],
            "modelDisplayNames": {"deepseek-chat": "DeepSeek Chat"},
            "modelDescriptions": {"deepseek-chat": "推理模型"},
            "capabilities": [{"baseUrl": "https://extra.test", "type": "openai_chat_completions"}]
        }));
        assert!(provider_matches_query(&provider, ""));
        assert!(provider_matches_query(&provider, "deepseek"));
        assert!(provider_matches_query(&provider, "extra.test"));
        assert!(provider_matches_query(&provider, "推理模型"));
        assert!(!provider_matches_query(&provider, "missing"));

        assert_eq!(provider_list_item_key(&provider, 0), "p1");
        let unnamed = provider_from(json!({"name": "P"}));
        assert_eq!(provider_list_item_key(&unnamed, 3), "3:P");
        let blank = provider_from(json!({}));
        assert_eq!(provider_list_item_key(&blank, 1), "1:provider");

        assert!(provider_name_equals(" A ", "a"));
        assert!(view_uses_internal_scroll("providers"));
        assert!(view_uses_internal_scroll("quickstart"));
        assert!(!view_uses_internal_scroll("usage-stats"));

        let providers = vec![
            provider_from(json!({"name": "provider-2"})),
            provider_from(json!({"name": "Demo"})),
        ];
        assert_eq!(unique_provider_name(&providers, None), "provider-3");
        assert_eq!(
            unique_provider_name(&providers[1..], Some("Demo")),
            "Demo 2"
        );
        assert_eq!(
            unique_provider_name(&providers[1..], Some("Fresh")),
            "Fresh"
        );
        assert!(is_provider_name_duplicate(&providers, " demo ", None));
        assert!(!is_provider_name_duplicate(&providers, "demo", Some(1)));
        assert!(!is_provider_name_duplicate(&providers, "other", None));
        assert!(provider_is_enabled(&provider_from(json!({}))));
        assert!(!provider_is_enabled(&provider_from(
            json!({"enabled": false})
        )));
    }

    #[test]
    fn protocol_labels_and_probe_message_translation() {
        assert_eq!(
            provider_protocol_label("openai_chat_completions"),
            "OpenAI Chat"
        );
        assert_eq!(provider_protocol_label("mystery"), "mystery");
        assert_eq!(
            provider_protocol_short_label("gemini_interactions"),
            "Gemini Interactions"
        );
        assert_eq!(provider_protocol_short_label("mystery"), "mystery");
        assert_eq!(
            provider_protocol_path_suffix("gemini_interactions"),
            Some("/interactions")
        );
        assert_eq!(provider_protocol_path_suffix("mystery"), None);
        assert_eq!(
            translated_provider_protocol_label("openai_chat_completions", &identity),
            "OpenAI Chat"
        );

        let summary = provider_capabilities_summary(
            &provider_from(json!({
                "type": "openai_chat_completions",
                "capabilities": [
                    {"type": "openai_chat_completions"},
                    {"type": "gemini_interactions"}
                ]
            })),
            &identity,
        );
        assert_eq!(summary, "OpenAI Chat, Gemini Interactions");
        assert_eq!(
            provider_capabilities_summary(
                &provider_from(json!({"type": "anthropic_messages"})),
                &identity
            ),
            "Anthropic"
        );

        assert_eq!(translate_probe_protocol_message(None, &identity), "");
        assert_eq!(translate_probe_protocol_message(Some("  "), &identity), "");
        assert_eq!(
            translate_probe_protocol_message(Some("HTTP 401: 缺少鉴权"), &identity),
            "HTTP 401: 缺少鉴权"
        );
        assert_eq!(
            translate_probe_protocol_message(Some("HTTP 500"), &identity),
            "HTTP 500"
        );
        assert_eq!(
            translate_probe_protocol_message(Some("timeout"), &identity),
            "timeout"
        );
        assert_eq!(
            translate_probe_protocol_message(
                Some("HTTP 401: Header中未收到Authorization参数，无法进行身份验证。"),
                &identity
            ),
            ""
        );
        assert_eq!(translate_probe_warning(None, &identity), "");
        assert_eq!(
            translate_probe_warning(
                Some("Upstream echoed model 'gpt-4o' instead of requested 'gpt-4'."),
                &identity
            ),
            "Upstream echoed model gpt-4o instead of requested gpt-4"
        );
        assert_eq!(
            translate_probe_warning(Some("other warning"), &identity),
            "other warning"
        );
    }

    #[test]
    fn probe_helpers_and_fingerprint_selection() {
        let provider = provider_from(json!({
            "clientFingerprint": {"mode": "preset", "presetId": "zcode"}
        }));
        let selection =
            client_fingerprint_selection_from_override(provider.client_fingerprint.as_ref());
        assert_eq!(selection.client_fingerprint_mode, "preset");
        assert_eq!(selection.client_fingerprint_preset_id, "zcode");
        let selection =
            client_fingerprint_selection_from_override(Some(&json!({"mode": "passthrough"})));
        assert_eq!(selection.client_fingerprint_mode, "passthrough");
        assert_eq!(selection.client_fingerprint_preset_id, "");
        let selection = client_fingerprint_selection_from_override(None);
        assert_eq!(selection.client_fingerprint_mode, "off");
        assert_eq!(selection.client_fingerprint_preset_id, "");

        let passthrough =
            client_fingerprint_override_from_selection("passthrough", "ignored").expect("直通覆盖");
        assert_eq!(passthrough.mode, "passthrough");
        assert_eq!(passthrough.preset_id, None);
        assert_eq!(
            client_fingerprint_override_from_selection("off", "zcode"),
            None
        );
        assert_eq!(
            client_fingerprint_override_from_selection("preset", "  "),
            None
        );
        let preset =
            client_fingerprint_override_from_selection("preset", " zcode ").expect("预设覆盖");
        assert_eq!(preset.mode, "preset");
        assert_eq!(preset.preset_id.as_deref(), Some("zcode"));

        let zcode = BUILTIN_CLIENT_FINGERPRINT_PRESETS
            .iter()
            .find(|preset| preset.id == "zcode")
            .expect("内置 zcode 预设");
        assert!(client_fingerprint_preset_compatible(
            zcode,
            ProviderEndpointProtocol::OpenAiChatCompletions
        ));
        assert!(!client_fingerprint_preset_compatible(
            zcode,
            ProviderEndpointProtocol::GeminiGenerateContent
        ));
        assert_eq!(
            to_provider_protocol(Some("anthropic_messages")),
            Some(ProviderEndpointProtocol::AnthropicMessages)
        );
        assert_eq!(to_provider_protocol(Some("openai_decisions")), None);
        assert_eq!(to_provider_protocol(None), None);

        assert!(should_auto_probe_provider_base_url(
            "https://api.example.com/v1"
        ));
        assert!(should_auto_probe_provider_base_url("localhost:8080"));
        assert!(should_auto_probe_provider_base_url("127.0.0.1"));
        assert!(should_auto_probe_provider_base_url("example.com"));
        assert!(!should_auto_probe_provider_base_url(""));
        assert!(!should_auto_probe_provider_base_url("has space"));
        assert!(!should_auto_probe_provider_base_url("的的的的"));
        assert!(!should_auto_probe_provider_base_url("http://"));

        let draft = create_provider_draft_from_provider(&provider_from(json!({
            "name": "P",
            "models": [],
            "base_url": "",
            "api_base_url": "https://api.example.com/v1"
        })));
        let candidates = provider_probe_candidates(&draft);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].source, "custom");
        assert_eq!(candidates[0].base_url, "https://api.example.com/v1");
        assert_eq!(
            candidates[0].protocols,
            vec![
                "openai_chat_completions",
                "openai_responses",
                "anthropic_messages",
                "gemini_generate_content",
                "gemini_interactions"
            ]
        );
        assert!(is_provider_probe_candidate_ready(&candidates[0]));

        let probe: GatewayProviderProbeResult = serde_json::from_value(json!({
            "protocols": [
                {"supported": true, "protocol": "openai_chat_completions"},
                {"supported": false, "protocol": "anthropic_messages"}
            ]
        }))
        .unwrap();
        assert!(provider_probe_has_supported_protocol(Some(&probe), None));
        assert!(provider_probe_has_supported_protocol(
            Some(&probe),
            Some(ProviderEndpointProtocol::OpenAiChatCompletions)
        ));
        assert!(!provider_probe_has_supported_protocol(
            Some(&probe),
            Some(ProviderEndpointProtocol::AnthropicMessages)
        ));
        assert!(!provider_probe_has_supported_protocol(None, None));

        let payload = probe_candidates_payload(
            &candidates,
            "sk-key",
            &strings(&["m1"]),
            Some("connectivity"),
            Some(&ProviderProxyOverride {
                mode: "direct".to_owned(),
                preset_id: None,
                extra: Map::new(),
            }),
            Some(&[ProviderEndpointProtocol::OpenAiChatCompletions]),
        );
        assert_eq!(
            payload.get("apiKey").and_then(Value::as_str),
            Some("sk-key")
        );
        assert_eq!(
            payload.get("mode").and_then(Value::as_str),
            Some("connectivity")
        );
        assert_eq!(payload.get("models"), Some(&json!(["m1"])));
        assert_eq!(payload.get("proxy"), Some(&json!({"mode": "direct"})));
        assert_eq!(
            payload.get("protocols"),
            Some(&json!(["openai_chat_completions"]))
        );
        let passive =
            probe_candidates_payload(&candidates, "sk-key", &strings(&["m1"]), None, None, None);
        assert_eq!(
            passive.get("mode").and_then(Value::as_str),
            Some("protocols")
        );
        assert_eq!(passive.get("apiKey"), None);
        assert_eq!(passive.get("models"), Some(&json!([])));
        assert_eq!(passive.get("proxy"), None);
    }

    fn deepseek_provider(patch: Value) -> GatewayProviderConfig {
        let mut base = json!({
            "name": "DeepSeek",
            "api_base_url": "https://api.deepseek.com",
            "api_key": "sk-test",
            "models": ["deepseek-chat"],
            "enabled": true
        });
        if let (Some(target), Some(patch_map)) = (base.as_object_mut(), patch.as_object()) {
            for (key, value) in patch_map {
                target.insert(key.clone(), value.clone());
            }
        }
        provider_from(base)
    }

    fn list_row(provider: GatewayProviderConfig) -> ProviderListRow {
        let reorder_value = provider
            .id
            .clone()
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| provider.name.clone().unwrap_or_default());
        ProviderListRow {
            dragging: false,
            index: 0,
            model_count: 1,
            provider,
            proxy_label: "跟随全局默认".to_owned(),
            proxy_override: None,
            reorder_value,
            selected: false,
            show_drag_handle: true,
        }
    }

    #[test]
    fn provider_list_row_equal_compares_display_surface() {
        let row = list_row(deepseek_provider(json!({})));
        assert!(provider_list_row_equal(&row, &row.clone()));
        let refetched = ProviderListRow {
            provider: deepseek_provider(json!({})),
            ..row.clone()
        };
        assert!(provider_list_row_equal(&row, &refetched));

        let other = ProviderListRow {
            reorder_value: "other-provider".to_owned(),
            ..row.clone()
        };
        assert!(!provider_list_row_equal(&row, &other));
        let renamed = ProviderListRow {
            provider: deepseek_provider(json!({"name": "改名"})),
            ..row.clone()
        };
        assert!(!provider_list_row_equal(&row, &renamed));
        let disabled = ProviderListRow {
            provider: deepseek_provider(json!({"enabled": false})),
            ..row.clone()
        };
        assert!(!provider_list_row_equal(&row, &disabled));
        assert!(!provider_is_enabled(&deepseek_provider(
            json!({"enabled": false})
        )));
        let selected = ProviderListRow {
            selected: true,
            ..row.clone()
        };
        assert!(!provider_list_row_equal(&row, &selected));
        let moved = ProviderListRow {
            index: 2,
            ..row.clone()
        };
        assert!(!provider_list_row_equal(&row, &moved));
        let dragging = ProviderListRow {
            dragging: true,
            ..row.clone()
        };
        assert!(!provider_list_row_equal(&row, &dragging));

        let proxy_label = ProviderListRow {
            proxy_label: "Clash 本地".to_owned(),
            ..row.clone()
        };
        assert!(!provider_list_row_equal(&row, &proxy_label));
        let proxy_direct = ProviderListRow {
            proxy_override: Some("direct".to_owned()),
            ..row.clone()
        };
        assert!(!provider_list_row_equal(&row, &proxy_direct));
        let proxy_both = ProviderListRow {
            proxy_override: Some("preset".to_owned()),
            proxy_label: "Clash 本地".to_owned(),
            ..row.clone()
        };
        assert!(!provider_list_row_equal(
            &ProviderListRow {
                proxy_override: Some("preset".to_owned()),
                ..row.clone()
            },
            &proxy_both
        ));
        let model_count = ProviderListRow {
            model_count: 2,
            ..row.clone()
        };
        assert!(!provider_list_row_equal(&row, &model_count));
    }

    fn model_row(provider: GatewayProviderConfig) -> ProviderModelRow {
        ProviderModelRow {
            check_mode: false,
            checked: false,
            check_record: None,
            index: 0,
            model: "deepseek-chat".to_owned(),
            provider,
        }
    }

    #[test]
    fn provider_model_row_equal_compares_model_and_provider_fields() {
        let row = model_row(deepseek_provider(json!({})));
        assert!(provider_model_row_equal(&row, &row.clone()));
        let renamed = model_row(deepseek_provider(json!({"name": "改名"})));
        assert!(!provider_model_row_equal(&row, &renamed));
        let models_changed = model_row(deepseek_provider(json!({"models": ["other"]})));
        assert!(!provider_model_row_equal(&row, &models_changed));
        let input_changed = model_row(deepseek_provider(json!({
            "modelInputTypes": {"deepseek-chat": ["image"]}
        })));
        assert!(!provider_model_row_equal(&row, &input_changed));
        let other_model = ProviderModelRow {
            model: "other-model".to_owned(),
            ..row.clone()
        };
        assert!(!provider_model_row_equal(&row, &other_model));

        // 上下文窗口 / 输入类型内容变化时重渲染（值语义；同内容的新对象命中 memo）。
        let row = model_row(deepseek_provider(json!({
            "modelContextWindow": {"deepseek-chat": 1000000},
            "modelInputTypes": {"deepseek-chat": ["image"]}
        })));
        let same = model_row(deepseek_provider(json!({
            "modelContextWindow": {"deepseek-chat": 1000000},
            "modelInputTypes": {"deepseek-chat": ["image"]}
        })));
        assert!(provider_model_row_equal(&row, &same));
        let window_changed = model_row(deepseek_provider(json!({
            "modelContextWindow": {"deepseek-chat": 2000000},
            "modelInputTypes": {"deepseek-chat": ["image"]}
        })));
        assert!(!provider_model_row_equal(&row, &window_changed));
        let types_changed = model_row(deepseek_provider(json!({
            "modelContextWindow": {"deepseek-chat": 1000000},
            "modelInputTypes": {"deepseek-chat": ["text"]}
        })));
        assert!(!provider_model_row_equal(&row, &types_changed));

        let check_mode = ProviderModelRow {
            check_mode: true,
            ..row.clone()
        };
        assert!(!provider_model_row_equal(&row, &check_mode));
        let checked = ProviderModelRow {
            checked: true,
            ..row.clone()
        };
        assert!(!provider_model_row_equal(&row, &checked));
        let check_record = ProviderModelRow {
            check_record: Some(json!({"checkedAt": "2026-12-01T08:00:00.000Z", "supported": true})),
            ..row.clone()
        };
        assert!(!provider_model_row_equal(&row, &check_record));
    }
}
