use super::*;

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

/// `probeProviderCandidates` 的纯载荷构造器（RPC 入参）。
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
