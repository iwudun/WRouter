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
        provider_credential_accounts(Some(&provider_from(json!({"accounts": "nope"})))).is_empty()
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
        normalize_model_capabilities(Some(&json!(["toolCall", "bogus", "toolCall", "reasoning"]))),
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
        Some(json!({"reasoning": "high", "outputTypes": ["image"], "capabilities": ["toolCall"]}))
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
    let preset = client_fingerprint_override_from_selection("preset", " zcode ").expect("预设覆盖");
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
