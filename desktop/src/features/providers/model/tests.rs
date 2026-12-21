use super::*;
use serde_json::json;

fn config_with(providers: Value) -> AppConfig {
    serde_json::from_value(json!({ "Providers": providers })).expect("测试配置可反序列化")
}

fn provider(config: &AppConfig, key: &str) -> GatewayProviderConfig {
    find_provider(config, key).cloned().expect("供应商存在")
}

#[test]
fn add_provider_defaults_and_numbering() {
    let mut config = AppConfig::default();
    let first = add_provider(&mut config, "New provider");
    assert_eq!(first, "provider");
    let p = provider(&config, &first);
    assert_eq!(p.name.as_deref(), Some("New provider 1"));
    assert_eq!(p.provider_type.as_deref(), Some("openai_chat_completions"));
    assert_eq!(p.protocol.as_deref(), Some("openai"));
    assert_eq!(p.enabled, Some(true));
    assert_eq!(p.models, Some(Vec::new()));
    assert_eq!(p.api_base_url, None);
    assert_eq!(config.preferred_provider, "New provider 1");

    // 连续添加编号递增、id 不重复；删除中间条目不回收空号。
    let second = add_provider(&mut config, "New provider");
    assert_eq!(second, "provider-2");
    let third = add_provider(&mut config, "New provider");
    assert_eq!(third, "provider-3");
    remove_provider(&mut config, &second);
    let fourth = add_provider(&mut config, "New provider");
    // 名称编号取现存最大 +1（不回收中间空号）；空出的 id 后缀可复用。
    assert_eq!(fourth, "provider-2");
    assert_eq!(
        provider(&config, &fourth).name.as_deref(),
        Some("New provider 4")
    );
    // 中文默认名直接拼编号。
    let zh = add_provider(&mut config, "新增供应商");
    assert_eq!(provider(&config, &zh).name.as_deref(), Some("新增供应商1"));
    // preferredProvider 已有值时不覆盖。
    assert_eq!(config.preferred_provider, "New provider 1");
}

#[test]
fn reorder_and_enable_follow_identity() {
    let mut config = config_with(json!([
        {"id": "p1", "name": "A"},
        {"id": "p2", "name": "B"},
        {"id": "p3", "name": "C"}
    ]));
    let order = vec!["p3".to_owned(), "p1".to_owned(), "p2".to_owned()];
    assert!(reorder_providers(&mut config, &order));
    assert_eq!(provider_keys(&config), order);
    assert!(!reorder_providers(&mut config, &order));
    assert!(set_provider_enabled(&mut config, "p2", false));
    assert_eq!(provider(&config, "p2").enabled, Some(false));
    assert!(!set_provider_enabled(&mut config, "missing", false));
}

#[test]
fn name_validation_rejects_empty_duplicate_and_reserved() {
    let config = config_with(json!([
        {"id": "p1", "name": "Alpha"},
        {"id": "p2", "name": "Beta"}
    ]));
    assert_eq!(
        validate_provider_name(&config.providers, "p1", "  "),
        Err(TextKey::EnterAName)
    );
    assert_eq!(
        validate_provider_name(&config.providers, "p1", " beta "),
        Err(TextKey::ProviderNameAlreadyExists)
    );
    assert_eq!(
        validate_provider_name(&config.providers, "p1", "Alpha"),
        Ok("Alpha".to_owned())
    );
    assert_eq!(
        validate_provider_name(&config.providers, "p1", "WRouter"),
        Err(TextKey::ThisProviderNameIsReserved)
    );
}

#[test]
fn base_url_full_mode_and_normalization() {
    let mut config = config_with(json!([
        {"id": "p1", "name": "A", "type": "openai_chat_completions", "api_base_url": "https://host/v1/chat/completions", "urlMode": "full"},
        {"id": "p2", "name": "B", "type": "openai_chat_completions", "api_base_url": "https://api.test/v1"}
    ]));
    // full 模式原样保留
    assert_eq!(
        set_provider_base_url(&mut config, "p1", " https://host/v1/chat/completions?x=1 "),
        Ok(true)
    );
    let p1 = provider(&config, "p1");
    assert_eq!(
        p1.api_base_url.as_deref(),
        Some("https://host/v1/chat/completions?x=1")
    );
    assert_eq!(p1.url_mode.as_deref(), Some("full"));
    // base 模式：不带匹配端点路径时归一化为根地址；已带匹配端点路径则原样保留
    assert_eq!(
        set_provider_base_url(&mut config, "p2", "https://api.test/v1/responses"),
        Ok(true)
    );
    assert_eq!(
        provider(&config, "p2").api_base_url.as_deref(),
        Some("https://api.test/v1")
    );
    assert_eq!(
        set_provider_base_url(&mut config, "p2", "https://api.test/v1/chat/completions"),
        Ok(true)
    );
    assert_eq!(
        provider(&config, "p2").api_base_url.as_deref(),
        Some("https://api.test/v1/chat/completions")
    );
    // 切换 Full
    assert_eq!(
        set_provider_url_mode(&mut config, "p2", ProviderUrlMode::Full),
        Ok(true)
    );
    assert_eq!(provider(&config, "p2").url_mode.as_deref(), Some("full"));
    assert_eq!(
        set_provider_url_mode(&mut config, "p2", ProviderUrlMode::Base),
        Ok(true)
    );
    assert_eq!(provider(&config, "p2").url_mode, None);
}

#[test]
fn interactions_mode_switch_and_errors() {
    let mut config = config_with(json!([
        {"id": "p1", "name": "G", "type": "gemini_interactions", "api_base_url": "https://host/v1beta"},
        {"id": "p2", "name": "Legacy", "type": "gemini", "api_base_url": "https://host"},
        {"id": "p3", "name": "Interactions", "type": "gemini_interactions", "api_base_url": "https://host/v1/interactions?x=1", "urlMode": "full"}
    ]));
    assert_eq!(
        set_provider_url_mode(&mut config, "p1", ProviderUrlMode::Full),
        Ok(true)
    );
    assert_eq!(
        provider(&config, "p1").api_base_url.as_deref(),
        Some("https://host/v1beta/interactions")
    );
    // legacy 类型只读，不写入
    assert_eq!(
        set_provider_base_url(&mut config, "p2", "https://other"),
        Ok(false)
    );
    assert_eq!(
        provider(&config, "p2").api_base_url.as_deref(),
        Some("https://host")
    );
    // Full 非法路径被拒且不写入
    assert_eq!(
        set_provider_base_url(&mut config, "p3", "https://host/v1/other?x=1"),
        Err(TextKey::GeminiInteractionsFullURLMustEndWithInteractions)
    );
    assert_eq!(
        set_provider_base_url(&mut config, "p3", "https://host/v1/interactions#frag"),
        Err(TextKey::GeminiInteractionsFullURLCannotIncludeAFragment)
    );
    assert_eq!(
        provider(&config, "p3").api_base_url.as_deref(),
        Some("https://host/v1/interactions?x=1")
    );
}

#[test]
fn gemini_generate_content_rejects_full_mode() {
    let mut config = config_with(json!([
        {"id": "p1", "name": "G", "type": "gemini_generate_content", "api_base_url": "https://host/v1beta", "urlMode": "full"}
    ]));
    assert_eq!(
        set_provider_url_mode(&mut config, "p1", ProviderUrlMode::Full),
        Err(TextKey::GeminiGenerateContentEndpointsOnlySupportBaseURLMode)
    );
    assert_eq!(
        effective_url_mode(&provider(&config, "p1"), Wire::GeminiGenerateContent, true),
        ProviderUrlMode::Base
    );
}

#[test]
fn attached_endpoints_drop_empty_slots_and_prune_bindings() {
    let mut config = config_with(json!([
        {
            "id": "p1",
            "name": "A",
            "type": "openai_chat_completions",
            "api_base_url": "https://host/v1",
            "models": ["m1", "m2"],
            "modelWires": {"m1": "gemini_generate_content", "m2": "openai_responses"}
        }
    ]));
    let mut endpoints = Map::new();
    endpoints.insert(
        "gemini_generate_content".to_owned(),
        json!({"api_base_url": "https://g.test/v1beta/models/x:generateContent", "urlMode": "full"}),
    );
    endpoints.insert(
        "openai_responses".to_owned(),
        json!({"api_base_url": "", "urlMode": "base"}),
    );
    assert_eq!(
        set_provider_endpoints(&mut config, "p1", &endpoints),
        Ok(true)
    );
    let p = provider(&config, "p1");
    let map = endpoint_map(&p);
    assert_eq!(map.len(), 1);
    let gemini = map.get("gemini_generate_content").unwrap();
    assert_eq!(gemini["api_base_url"], json!("https://g.test/v1beta"));
    assert_eq!(gemini["urlMode"], json!("base"));
    // 空槽位被清理，指向它的绑定同步移除；合法绑定保留
    assert_eq!(
        p.model_wires,
        Some(json!({"m1": "gemini_generate_content"}))
    );
    // 空映射摘键
    let empty = Map::new();
    assert_eq!(set_provider_endpoints(&mut config, "p1", &empty), Ok(true));
    let p = provider(&config, "p1");
    assert_eq!(p.endpoints, None);
    assert_eq!(p.model_wires, None);
}

#[test]
fn default_endpoint_promotion_downgrades_old_main() {
    let mut config = config_with(json!([
        {
            "id": "p1",
            "name": "A",
            "type": "openai_chat_completions",
            "api_base_url": "https://old.test/v1/chat/completions",
            "urlMode": "full",
            "models": ["m1"],
            "modelWires": {"m1": "gemini_generate_content"},
            "endpoints": {
                "gemini_generate_content": {"api_base_url": "https://g.test/v1beta", "urlMode": "base"}
            }
        },
        {"id": "p2", "name": "Legacy", "type": "gemini", "api_base_url": "https://legacy"},
        {"id": "p3", "name": "Blank", "type": "openai_chat_completions", "api_base_url": "", "endpoints": {"openai_responses": {"api_base_url": "https://r.test/v1", "urlMode": "base"}}}
    ]));
    assert_eq!(
        set_provider_default_endpoint(&mut config, "p1", Wire::GeminiGenerateContent),
        Ok(true)
    );
    let p = provider(&config, "p1");
    assert_eq!(p.provider_type.as_deref(), Some("gemini_generate_content"));
    assert_eq!(p.protocol.as_deref(), Some("gemini"));
    assert_eq!(p.api_base_url.as_deref(), Some("https://g.test/v1beta"));
    assert_eq!(p.url_mode, None);
    let map = endpoint_map(&p);
    assert_eq!(
        map.get("openai_chat_completions"),
        Some(&json!({"api_base_url": "https://old.test/v1/chat/completions", "urlMode": "full"}))
    );
    assert!(!map.contains_key("gemini_generate_content"));
    // 新默认端点与降级的旧主端点都仍是已配置聊天端点：绑定合法，保留
    assert_eq!(
        p.model_wires,
        Some(json!({"m1": "gemini_generate_content"}))
    );
    // 未配置端点 / legacy 类型 / 同 wire 不生效
    assert_eq!(
        set_provider_default_endpoint(&mut config, "p2", Wire::OpenAiResponses),
        Ok(false)
    );
    assert_eq!(
        set_provider_default_endpoint(&mut config, "p3", Wire::AnthropicMessages),
        Ok(false)
    );
    // 旧主空白时提升不生成空旧主端点
    assert_eq!(
        set_provider_default_endpoint(&mut config, "p3", Wire::OpenAiResponses),
        Ok(true)
    );
    let p3 = provider(&config, "p3");
    assert_eq!(p3.provider_type.as_deref(), Some("openai_responses"));
    assert_eq!(endpoint_map(&p3).len(), 0);
    assert_eq!(p3.endpoints, None);
}

#[test]
fn interactions_promotion_keeps_full_query_and_gemini_family() {
    let mut config = config_with(json!([
        {
            "id": "p1",
            "name": "A",
            "type": "openai_chat_completions",
            "api_base_url": "https://old.test/v1",
            "endpoints": {
                "gemini_interactions": {"api_base_url": "https://host/v1/interactions?alt=sse", "urlMode": "full"}
            }
        }
    ]));
    assert_eq!(
        set_provider_default_endpoint(&mut config, "p1", Wire::GeminiInteractions),
        Ok(true)
    );
    let p = provider(&config, "p1");
    assert_eq!(p.provider_type.as_deref(), Some("gemini_interactions"));
    assert_eq!(p.protocol.as_deref(), Some("gemini"));
    assert_eq!(
        p.api_base_url.as_deref(),
        Some("https://host/v1/interactions?alt=sse")
    );
    assert_eq!(p.url_mode.as_deref(), Some("full"));
}

#[test]
fn endpoint_model_scope_validates_and_prunes_atomically() {
    let mut config = config_with(json!([
        {
            "id": "p1",
            "name": "A",
            "type": "openai_chat_completions",
            "api_base_url": "https://host/v1",
            "models": ["m1", "m2"],
            "modelWires": {"m1": "gemini_generate_content", "m2": "gemini_generate_content"},
            "decisionModelWires": {"m1": "openai_decisions"},
            "endpoints": {
                "gemini_generate_content": {"api_base_url": "https://g.test/v1beta", "models": ["m1", "m2"], "urlMode": "base"},
                "openai_decisions": {"api_base_url": "https://d.test/decisions", "models": ["m1"], "urlMode": "base"}
            }
        }
    ]));
    // 决策端点拒绝空数组与非子集
    assert_eq!(
        set_provider_endpoint_models(&mut config, "p1", Wire::OpenAiDecisions, Some(Vec::new())),
        Err(TextKey::SelectAtLeastOneModelForADecisionEndpoint)
    );
    assert_eq!(
        set_provider_endpoint_models(
            &mut config,
            "p1",
            Wire::OpenAiDecisions,
            Some(vec!["zzz".to_owned()])
        ),
        Err(TextKey::EndpointModelsMustBeASubsetOfProviderModels)
    );
    // 聊天端点收窄白名单并原子清理冲突绑定
    assert_eq!(
        set_provider_endpoint_models(
            &mut config,
            "p1",
            Wire::GeminiGenerateContent,
            Some(vec!["m2".to_owned()])
        ),
        Ok(true)
    );
    let p = provider(&config, "p1");
    assert_eq!(
        endpoint_models(&p, Wire::GeminiGenerateContent),
        Some(vec!["m2".to_owned()])
    );
    assert_eq!(
        p.model_wires,
        Some(json!({"m2": "gemini_generate_content"}))
    );
    // 聊天端点清空范围 → 删除 models 键，合法绑定保留
    assert_eq!(
        set_provider_endpoint_models(&mut config, "p1", Wire::GeminiGenerateContent, None),
        Ok(true)
    );
    let p = provider(&config, "p1");
    assert_eq!(endpoint_models(&p, Wire::GeminiGenerateContent), None);
    assert_eq!(
        p.model_wires,
        Some(json!({"m2": "gemini_generate_content"}))
    );
}

#[test]
fn endpoint_update_and_remove_clean_bindings() {
    let mut config = config_with(json!([
        {
            "id": "p1",
            "name": "A",
            "type": "openai_chat_completions",
            "api_base_url": "https://host/v1",
            "models": ["m1"],
            "decisionModelWires": {"m1": "openai_decisions"},
            "modelWires": {"m1": "openai_responses"},
            "endpoints": {
                "openai_responses": {"api_base_url": "https://r.test/v1", "urlMode": "base"},
                "gemini_interactions": {"api_base_url": "https://host/v1beta", "urlMode": "base"},
                "openai_decisions": {"api_base_url": "https://d.test/decisions", "models": ["m1"], "urlMode": "base"}
            }
        }
    ]));
    // Interactions Base 切 Full 自动补 /interactions
    assert_eq!(
        set_endpoint_url_mode(
            &mut config,
            "p1",
            Wire::GeminiInteractions,
            ProviderUrlMode::Full
        ),
        Ok(true)
    );
    let map = endpoint_map(&provider(&config, "p1"));
    assert_eq!(
        map.get("gemini_interactions"),
        Some(&json!({"api_base_url": "https://host/v1beta/interactions", "urlMode": "full"}))
    );
    // Full 路径非法时拒绝且不改配置
    assert_eq!(
        set_endpoint_api_base_url(
            &mut config,
            "p1",
            Wire::GeminiInteractions,
            "https://host/v1/other"
        ),
        Err(TextKey::GeminiInteractionsFullURLMustEndWithInteractions)
    );
    // 删除聊天端点只清理对应聊天绑定
    assert!(remove_provider_endpoint(
        &mut config,
        "p1",
        Wire::OpenAiResponses
    ));
    let p = provider(&config, "p1");
    assert_eq!(p.model_wires, None);
    assert_eq!(
        p.decision_model_wires,
        Some(json!({"m1": "openai_decisions"}))
    );
    // 删除决策端点清理决策绑定
    assert!(remove_provider_endpoint(
        &mut config,
        "p1",
        Wire::OpenAiDecisions
    ));
    let p = provider(&config, "p1");
    assert_eq!(p.decision_model_wires, None);
}
