use super::*;
use serde_json::json;

fn config_with(providers: Value) -> AppConfig {
    serde_json::from_value(json!({ "Providers": providers })).expect("测试配置可反序列化")
}

fn provider(config: &AppConfig) -> &GatewayProviderConfig {
    &config.providers[0]
}

fn base_fields(name: &str) -> ModelFields {
    ModelFields {
        name: name.to_owned(),
        context_window: Some(1_000_000.0),
        max_output_tokens: Some(128_000.0),
        input_types: vec!["text".to_owned()],
        output_types: vec!["text".to_owned()],
        capabilities: vec![],
        api_format: None,
        decision_api_format: None,
        touch_chat_binding: false,
        touch_decision_binding: false,
        price: None,
    }
}

#[test]
fn parse_price_field_shapes() {
    assert_eq!(parse_price_field(""), PriceField::Empty);
    assert_eq!(parse_price_field("  "), PriceField::Empty);
    assert_eq!(parse_price_field("9"), PriceField::Valid(9.0));
    assert_eq!(parse_price_field(" 1.25 "), PriceField::Valid(1.25));
    assert_eq!(parse_price_field("0"), PriceField::Valid(0.0));
    assert_eq!(parse_price_field("1000000"), PriceField::Valid(1_000_000.0));
    assert_eq!(parse_price_field("1000000.1"), PriceField::Invalid);
    assert_eq!(parse_price_field("-1"), PriceField::Invalid);
    assert_eq!(parse_price_field("abc"), PriceField::Invalid);
    assert_eq!(parse_price_field("NaN"), PriceField::Invalid);
}

#[test]
fn convert_price_text_rounds_and_preserves_invalid() {
    assert_eq!(convert_price_text("9", "CNY", "USD", 7.2), "1.25");
    assert_eq!(convert_price_text("1.25", "USD", "CNY", 7.2), "9");
    assert_eq!(convert_price_text("", "CNY", "USD", 7.2), "");
    assert_eq!(convert_price_text("9", "CNY", "CNY", 7.2), "9");
    assert_eq!(convert_price_text("abc", "CNY", "USD", 7.2), "abc");
    assert_eq!(convert_price_text("7.2", "CNY", "USD", 0.0), "1");
    assert_eq!(convert_price_text("9", "CNY", "USD", f64::NAN), "1.25");
}

#[test]
fn add_model_writes_defaults_and_bindings() {
    let mut config = config_with(json!([{
        "id": "p1",
        "name": "P",
        "type": "openai_chat_completions",
        "models": [],
        "endpoints": {
            "openai_responses": {"api_base_url": "https://host/responses", "models": ["m0"], "urlMode": "base"},
            "openai_decisions": {"api_base_url": "https://host/decisions", "urlMode": "base"}
        }
    }]));
    let mut fields = base_fields("m1");
    fields.touch_chat_binding = true;
    fields.api_format = Some(Wire::OpenAiResponses);
    fields.touch_decision_binding = true;
    fields.decision_api_format = Some(Wire::OpenAiDecisions);
    fields.input_types = vec!["image".to_owned()];
    fields.output_types = vec!["text".to_owned(), "image".to_owned()];
    fields.capabilities = vec!["toolCall".to_owned()];
    fields.price = Some(json!({"currency": "CNY", "inputPerMillion": 9, "outputPerMillion": 72}));
    assert!(add_model(&mut config, "p1", &fields));
    let p = provider(&config);
    assert_eq!(p.models.as_deref(), Some(["m1".to_owned()].as_slice()));
    assert_eq!(p.model_wires, Some(json!({"m1": "openai_responses"})));
    assert_eq!(
        p.decision_model_wires,
        Some(json!({"m1": "openai_decisions"}))
    );
    // 带白名单的端点自动补入模型。
    let responses_models = p
        .endpoints
        .as_ref()
        .and_then(|value| value.get("openai_responses"))
        .and_then(|value| value.get("models"))
        .cloned();
    assert_eq!(responses_models, Some(json!(["m0", "m1"])));
    assert_eq!(p.model_context_window, Some(json!({"m1": 1_000_000})));
    assert_eq!(p.model_max_output_tokens, Some(json!({"m1": 128_000})));
    assert_eq!(p.model_input_types, Some(json!({"m1": ["text", "image"]})));
    assert_eq!(
        p.model_metadata,
        Some(json!({"m1": {"outputTypes": ["text", "image"], "capabilities": ["toolCall"]}}))
    );
    assert_eq!(
        p.model_prices,
        Some(json!({"m1": {"currency": "CNY", "inputPerMillion": 9, "outputPerMillion": 72}}))
    );
    // 重名拒绝。
    assert!(!add_model(&mut config, "p1", &fields));
    // 未知供应商拒绝。
    assert!(!add_model(&mut config, "missing", &fields));
}

#[test]
fn add_models_batch_keeps_unmatched_metadata_unknown() {
    let mut config = config_with(json!([{"id": "p1", "models": []}]));
    let names = vec![
        " m1 ".to_owned(),
        "m2".to_owned(),
        "m1".to_owned(),
        "".to_owned(),
    ];
    assert!(add_models(&mut config, "p1", &names));
    let p = provider(&config);
    assert_eq!(p.models, Some(vec!["m1".to_owned(), "m2".to_owned()]));
    // L8：批量入库不写虚构的上下文 / 输出上限 / 元数据。
    assert_eq!(p.model_context_window, None);
    assert_eq!(p.model_max_output_tokens, None);
    assert_eq!(p.model_metadata, None);
    assert_eq!(p.model_input_types, None);
    // 全部已存在 → 无操作。
    assert!(!add_models(&mut config, "p1", &["m1".to_owned()]));
    assert!(!add_models(&mut config, "p1", &["  ".to_owned()]));
}

#[test]
fn add_models_batch_fills_catalog_sparse_and_preserves_existing() {
    let mut config = config_with(json!([{
        "id": "p1",
        "models": ["gpt-5.4", "m0"],
        "modelContextWindow": {"gpt-5.4": 50000},
        "modelInputTypes": {"m0": ["text", "image"]}
    }]));
    let names = vec![
        " gpt-5.4-mini ".to_owned(),
        "openai/gpt-6.3-astra-2026-12-11".to_owned(),
        "GLM-4.6".to_owned(),
        "my-custom-model".to_owned(),
        "gpt-5.4-mini".to_owned(),
        "gpt-5.4".to_owned(),
    ];
    assert!(add_models(&mut config, "p1", &names));
    let p = provider(&config);
    assert_eq!(
        p.models,
        Some(vec![
            "gpt-5.4".to_owned(),
            "m0".to_owned(),
            "gpt-5.4-mini".to_owned(),
            "openai/gpt-6.3-astra-2026-12-11".to_owned(),
            "GLM-4.6".to_owned(),
            "my-custom-model".to_owned(),
        ])
    );
    // 已存在的 gpt-5.4 不覆盖也不补默认；新模型命中写目录上下文，未命中不写。
    assert_eq!(
        p.model_context_window,
        Some(json!({
            "gpt-5.4": 50000,
            "gpt-5.4-mini": 400000,
            "openai/gpt-6.3-astra-2026-12-11": 1050000,
            "GLM-4.6": 200000
        }))
    );
    assert_eq!(
        p.model_max_output_tokens,
        Some(json!({
            "gpt-5.4-mini": 128000,
            "openai/gpt-6.3-astra-2026-12-11": 128000,
            "GLM-4.6": 131072
        }))
    );
    // 仅 text 输入摘键；保存的模型名不改写（带前缀输入仍用原输入作键）。
    assert_eq!(
        p.model_input_types,
        Some(json!({
            "m0": ["text", "image"],
            "gpt-5.4-mini": ["text", "image"],
            "openai/gpt-6.3-astra-2026-12-11": ["text", "image"]
        }))
    );
    // 输出仅 text 摘键；未命中模型无 metadata 键；不写价格与协议绑定。
    assert_eq!(
        p.model_metadata,
        Some(json!({
            "gpt-5.4-mini": {"capabilities": ["toolCall", "reasoning", "structuredOutput", "streaming"]},
            "openai/gpt-6.3-astra-2026-12-11": {"capabilities": ["toolCall", "reasoning", "structuredOutput", "streaming"]},
            "GLM-4.6": {"capabilities": ["toolCall", "reasoning", "streaming"]}
        }))
    );
    assert_eq!(p.model_prices, None);
    assert_eq!(p.model_wires, None);

    // 再次提交同一批已全部存在 → 无操作且配置不变。
    let snapshot = serde_json::to_value(&config).unwrap();
    assert!(!add_models(&mut config, "p1", &names));
    assert_eq!(serde_json::to_value(&config).unwrap(), snapshot);
}

#[test]
fn update_model_renames_and_migrates_records() {
    let mut config = config_with(json!([{
        "id": "p1",
        "models": ["m1", "m2"],
        "modelDescriptions": {"m1": "old"},
        "modelDisplayNames": {"m1": "Old"},
        "modelContextWindow": {"m1": 200000},
        "modelInputTypes": {"m1": ["text", "image"]},
        "modelMaxOutputTokens": {"m1": 8192},
        "modelMetadata": {"m1": {"outputTypes": ["image"], "capabilities": ["reasoning", "toolCall"]}},
        "modelPrices": {"m1": {"currency": "CNY", "inputPerMillion": 1, "outputPerMillion": 2}},
        "modelWires": {"m1": "openai_responses"},
        "decisionModelWires": {"m1": "openai_decisions"},
        "endpoints": {
            "openai_responses": {"api_base_url": "https://host/responses", "urlMode": "base"},
            "openai_decisions": {"api_base_url": "https://host/decisions", "urlMode": "base", "models": ["m1", "m2"]}
        }
    }]));
    let fields = ModelFields {
        name: "m3".to_owned(),
        context_window: None,
        max_output_tokens: None,
        input_types: vec!["text".to_owned()],
        output_types: vec!["text".to_owned()],
        capabilities: vec![],
        api_format: None,
        decision_api_format: None,
        touch_chat_binding: true,
        touch_decision_binding: true,
        price: None,
    };
    assert!(update_model(&mut config, "p1", "m1", &fields));
    let p = provider(&config);
    assert_eq!(p.models, Some(vec!["m3".to_owned(), "m2".to_owned()]));
    assert_eq!(p.model_descriptions, Some(json!({"m3": "old"})));
    assert_eq!(p.model_display_names, Some(json!({"m3": "Old"})));
    // 未提供的上下文 / 输出上限保持原值（旧语义：undefined 不更新）。
    assert_eq!(p.model_context_window, Some(json!({"m3": 200000})));
    assert_eq!(p.model_max_output_tokens, Some(json!({"m3": 8192})));
    // 输入类型回到默认 → 摘键；元数据回到默认 → 摘键；价格被清除。
    assert_eq!(p.model_input_types, None);
    assert_eq!(p.model_metadata, None);
    assert_eq!(p.model_prices, None);
    // 协议绑定被清除（Auto）。
    assert_eq!(p.model_wires, None);
    assert_eq!(p.decision_model_wires, None);
    // 端点白名单迁移。
    let decision_models = p
        .endpoints
        .as_ref()
        .and_then(|value| value.get("openai_decisions"))
        .and_then(|value| value.get("models"))
        .cloned();
    assert_eq!(decision_models, Some(json!(["m3", "m2"])));
}

#[test]
fn update_model_rebinds_and_appends_to_whitelist() {
    let mut config = config_with(json!([{
        "id": "p1",
        "type": "openai_chat_completions",
        "models": ["m1"],
        "endpoints": {
            "openai_responses": {"api_base_url": "https://host/responses", "models": ["m0"], "urlMode": "base"},
            "systemone": {"api_base_url": "https://host/systemone", "models": ["m0"], "urlMode": "base"}
        }
    }]));
    let fields = ModelFields {
        name: "m1".to_owned(),
        context_window: Some(300000.0),
        max_output_tokens: Some(0.0),
        input_types: vec!["text".to_owned(), "image".to_owned()],
        output_types: vec!["text".to_owned()],
        capabilities: vec!["toolCall".to_owned()],
        api_format: Some(Wire::OpenAiResponses),
        decision_api_format: Some(Wire::SystemOne),
        touch_chat_binding: true,
        touch_decision_binding: true,
        price: Some(json!({"inputPerMillion": 1, "outputPerMillion": 2})),
    };
    assert!(update_model(&mut config, "p1", "m1", &fields));
    let p = provider(&config);
    assert_eq!(p.model_wires, Some(json!({"m1": "openai_responses"})));
    assert_eq!(p.decision_model_wires, Some(json!({"m1": "systemone"})));
    let responses = p
        .endpoints
        .as_ref()
        .unwrap()
        .get("openai_responses")
        .unwrap();
    assert_eq!(responses.get("models"), Some(&json!(["m0", "m1"])));
    let systemone = p.endpoints.as_ref().unwrap().get("systemone").unwrap();
    assert_eq!(systemone.get("models"), Some(&json!(["m0", "m1"])));
    assert_eq!(p.model_context_window, Some(json!({"m1": 300000})));
    // 输出上限 0 → 无有效值，映射摘键。
    assert_eq!(p.model_max_output_tokens, None);
    assert_eq!(
        p.model_metadata,
        Some(json!({"m1": {"capabilities": ["toolCall"]}}))
    );
    assert_eq!(
        p.model_prices,
        Some(json!({"m1": {"inputPerMillion": 1, "outputPerMillion": 2}}))
    );
    assert_eq!(p.model_input_types, Some(json!({"m1": ["text", "image"]})));
}

#[test]
fn update_model_rejects_unknown_model_and_duplicate_rename() {
    let mut config = config_with(json!([{"id": "p1", "models": ["m1", "m2"]}]));
    let mut fields = base_fields("m2");
    fields.context_window = None;
    fields.max_output_tokens = None;
    assert!(!update_model(&mut config, "p1", "m1", &fields));
    assert!(!update_model(&mut config, "p1", "m3", &fields));
    let mut ok = base_fields("m1");
    ok.context_window = None;
    ok.max_output_tokens = None;
    assert!(update_model(&mut config, "p1", "m1", &ok));
}

#[test]
fn remove_model_prunes_records_and_decision_endpoint() {
    let mut config = config_with(json!([{
        "id": "p1",
        "models": ["m1", "m2"],
        "modelContextWindow": {"m1": 1000, "m2": 2000},
        "modelDescriptions": {"m1": "a", "m2": "b"},
        "modelDisplayNames": {"m1": "A", "m2": "B"},
        "modelInputTypes": {"m1": ["text", "image"], "m2": ["text", "video"]},
        "modelMaxOutputTokens": {"m1": 100, "m2": 200},
        "modelMetadata": {"m1": {"capabilities": ["toolCall"]}, "m2": {"capabilities": ["reasoning"]}},
        "modelPrices": {"m1": {"inputPerMillion": 1, "outputPerMillion": 2}, "m2": {"inputPerMillion": 1, "outputPerMillion": 2}},
        "modelWires": {"m1": "openai_responses", "m2": "openai_responses"},
        "decisionModelWires": {"m1": "systemone"},
        "endpoints": {
            "openai_responses": {"api_base_url": "https://host/responses", "models": ["m1", "m2"], "urlMode": "base"},
            "systemone": {"api_base_url": "https://host/systemone", "models": ["m1"], "urlMode": "base"}
        }
    }]));
    assert!(remove_model(&mut config, "p1", "m1"));
    let p = provider(&config);
    assert_eq!(p.models, Some(vec!["m2".to_owned()]));
    assert_eq!(p.model_context_window, Some(json!({"m2": 2000})));
    assert_eq!(p.model_descriptions, Some(json!({"m2": "b"})));
    assert_eq!(p.model_display_names, Some(json!({"m2": "B"})));
    assert_eq!(p.model_input_types, Some(json!({"m2": ["text", "video"]})));
    assert_eq!(p.model_max_output_tokens, Some(json!({"m2": 200})));
    assert_eq!(
        p.model_metadata,
        Some(json!({"m2": {"capabilities": ["reasoning"]}}))
    );
    assert!(p.model_prices.as_ref().unwrap().get("m1").is_none());
    assert_eq!(p.model_wires, Some(json!({"m2": "openai_responses"})));
    assert_eq!(p.decision_model_wires, None);
    let endpoints = p.endpoints.as_ref().unwrap().as_object().unwrap();
    // 聊天端点保留并清掉模型引用。
    assert_eq!(
        endpoints.get("openai_responses").unwrap().get("models"),
        Some(&json!(["m2"]))
    );
    // 决策端点最后一个模型被删 → 整个端点移除。
    assert!(!endpoints.contains_key("systemone"));
    // 再删 m2：聊天端点白名单为空 → 摘掉 models 键。
    assert!(remove_model(&mut config, "p1", "m2"));
    let p = provider(&config);
    assert_eq!(p.models, Some(vec![]));
    let endpoints = p.endpoints.as_ref().unwrap().as_object().unwrap();
    assert!(
        endpoints
            .get("openai_responses")
            .unwrap()
            .get("models")
            .is_none()
    );
    assert!(!remove_model(&mut config, "p1", "m2"));
}

#[test]
fn check_records_merge_multi_protocol_results() {
    let report: GatewayProviderConnectivityCheckReport = serde_json::from_value(json!({
        "failed": [],
        "passed": [],
        "results": [
            {
                "message": "Model not available",
                "model": "model-a",
                "protocols": [{"endpoint": "", "message": "Model not available", "protocol": "openai_chat_completions", "supported": false}],
                "supported": false
            },
            {
                "message": "HTTP 200",
                "model": "model-a",
                "protocols": [{"endpoint": "", "message": "HTTP 200", "protocol": "anthropic_messages", "supported": true}],
                "supported": true
            },
            {
                "message": "HTTP 404",
                "model": "model-b",
                "protocols": [{"endpoint": "", "message": "HTTP 404", "protocol": "openai_chat_completions", "supported": false}],
                "supported": false
            }
        ]
    }))
    .unwrap();
    let records = model_check_records_from_report(&report, 1234.0);
    let by_model = |name: &str| {
        records
            .iter()
            .find(|(model, _)| model == name)
            .map(|(_, record)| record.clone())
            .unwrap()
    };
    let a = by_model("model-a");
    assert!(a.supported);
    assert_eq!(a.checked_at_ms, 1234.0);
    assert_eq!(a.message.as_deref(), Some("HTTP 200"));
    let b = by_model("model-b");
    assert!(!b.supported);
    assert_eq!(b.message.as_deref(), Some("HTTP 404"));
}

#[test]
fn connectivity_payload_carries_proxy_and_fingerprint() {
    let provider = provider_from(json!({
        "id": "p1",
        "type": "openai_chat_completions",
        "api_base_url": "https://api.example.com/v1",
        "models": ["m1"],
        "proxy": {"mode": "preset", "presetId": "clash"},
        "clientFingerprint": {"mode": "preset", "presetId": "zcode"}
    }));
    let payload = build_connectivity_payload(&provider, &["m1".to_owned()]).unwrap();
    assert_eq!(payload.get("apiKey").and_then(Value::as_str), Some(""));
    assert_eq!(payload.get("forceRefresh"), Some(&json!(true)));
    assert_eq!(payload.get("models"), Some(&json!(["m1"])));
    assert_eq!(
        payload.get("proxy"),
        Some(&json!({"mode": "preset", "presetId": "clash"}))
    );
    assert_eq!(
        payload.get("clientFingerprint"),
        Some(&json!({"mode": "preset", "presetId": "zcode"}))
    );
    assert_eq!(
        payload.get("protocols"),
        Some(&json!(["openai_chat_completions"]))
    );
    let candidates = payload.get("candidates").and_then(Value::as_array).unwrap();
    assert_eq!(candidates.len(), 1);
    assert_eq!(
        candidates[0].get("protocols"),
        Some(&json!(["openai_chat_completions"]))
    );
    // 候选带 urlMode（Full 模式）。
    let full = provider_from(json!({
        "type": "openai_responses",
        "api_base_url": "https://api.example.com/v1/responses",
        "urlMode": "full",
        "models": []
    }));
    let payload = build_connectivity_payload(&full, &["m1".to_owned()]).unwrap();
    let candidates = payload.get("candidates").and_then(Value::as_array).unwrap();
    assert_eq!(candidates[0].get("urlMode"), Some(&json!("full")));
    // 无模型 → 不生成载荷。
    assert!(build_connectivity_payload(&provider, &[]).is_none());
    // Follow global / off 时不带 proxy / clientFingerprint 字段。
    let plain = provider_from(json!({
        "type": "openai_chat_completions",
        "api_base_url": "https://api.example.com/v1",
        "models": []
    }));
    let payload = build_connectivity_payload(&plain, &["m1".to_owned()]).unwrap();
    assert!(payload.get("proxy").is_none());
    assert!(payload.get("clientFingerprint").is_none());
    // 地址不合法（空）→ 候选被过滤，不发请求。
    let empty = provider_from(json!({
        "type": "openai_chat_completions",
        "api_base_url": "",
        "models": []
    }));
    assert!(build_connectivity_payload(&empty, &["m1".to_owned()]).is_none());
}

fn provider_from(value: Value) -> GatewayProviderConfig {
    serde_json::from_value(value).expect("测试供应商可反序列化")
}

#[test]
fn initial_readers_cover_bindings_and_modalities() {
    let provider = provider_from(json!({
        "type": "openai_chat_completions",
        "api_base_url": "https://api.example.com/v1",
        "models": ["m1"],
        "modelWires": {"m1": "openai_responses"},
        "decisionModelWires": {"m1": "systemone"},
        "modelInputTypes": {"m1": ["text", "image"]},
        "modelMetadata": {"m1": {"outputTypes": ["image"], "capabilities": ["toolCall"]}},
        "modelPrices": {"m1": {"inputPerMillion": 1, "outputPerMillion": 2}},
        "endpoints": {
            "openai_decisions": {"api_base_url": "https://host/decisions", "models": ["m1"], "urlMode": "base"}
        }
    }));
    assert_eq!(
        model_initial_bindings(&provider, "m1"),
        (Some(Wire::OpenAiResponses), Some(Wire::SystemOne))
    );
    assert_eq!(
        model_initial_input_types(&provider, "m1"),
        vec!["text", "image"]
    );
    assert_eq!(model_initial_output_types(&provider, "m1"), vec!["image"]);
    assert_eq!(
        model_initial_capabilities(&provider, "m1"),
        vec!["toolCall"]
    );
    assert!(model_initial_price(&provider, "m1").is_some());
    assert!(!decision_serves_all_models(&provider));
    let (input, output) = model_modalities(&provider, "m1");
    assert_eq!(input, vec!["text", "image"]);
    assert_eq!(output, vec!["image"]);
    assert_eq!(
        model_chat_wire(&provider, "m1"),
        Some(Wire::OpenAiResponses)
    );
    assert_eq!(
        model_decision_flags(&provider, "m1"),
        (Some(Wire::SystemOne), true)
    );
    let (chat, decision) = binding_wire_options(&provider);
    assert!(chat.contains(&Wire::OpenAiChatCompletions));
    assert_eq!(decision, vec![Wire::OpenAiDecisions]);
}

#[test]
fn model_name_taken_respects_ignore() {
    let models = vec!["m1".to_owned(), "m2".to_owned()];
    assert!(model_name_taken(&models, "m1", None));
    assert!(!model_name_taken(&models, "m1", Some("m1")));
    assert!(model_name_taken(&models, "m1", Some("m2")));
    assert!(!model_name_taken(&models, "  ", None));
    assert!(!model_name_taken(&models, "m3", None));
}
