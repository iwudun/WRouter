use super::*;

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
