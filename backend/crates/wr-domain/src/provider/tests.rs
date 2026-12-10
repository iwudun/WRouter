use super::*;
use serde_json::json;

fn provider(value: Value) -> Result<Provider, String> {
    Provider::from_raw(value.as_object().unwrap())
}

#[test]
fn parses_defaults_like_python() {
    let provider = provider(json!({
        "id": "prov-x", "api_base_url": "http://127.0.0.1:3999/x", "protocol": "openai",
    }))
    .unwrap();
    assert_eq!(provider.timeout_seconds, 120.0);
    assert_eq!(provider.max_retries, 3);
    assert!(provider.enabled);
    assert_eq!(provider.name, "prov-x");
    assert_eq!(provider.api_key, "");
}

#[test]
fn retired_provider_aliases_are_ignored() {
    // 旧键不再读取:只有 base_url 时主端点保持未配置。
    let legacy = provider(json!({
        "id": "prov-x",
        "base_url": "https://legacy.example",
        "protocol": "openai",
    }))
    .unwrap();
    assert!(legacy.base_url.is_empty());
    // 最新键正常读取;旧别名即使并存也不参与。
    let parsed = provider(json!({
        "id": "prov-x",
        "base_url": "https://legacy.example",
        "api_base_url": "https://current.example/anthropic",
        "apikey": "sk-old-spelling",
        "api_key": "sk-new",
        "protocol": "anthropic",
    }))
    .unwrap();
    assert_eq!(parsed.base_url, "https://current.example/anthropic");
    assert_eq!(parsed.api_key, "sk-new");
}

#[test]
fn main_base_url_may_be_missing_or_blank_but_non_empty_must_be_http() {
    for raw in [
        json!({"id": "prov-x", "protocol": "openai"}),
        json!({"id": "prov-x", "api_base_url": " \t\n", "protocol": "openai"}),
    ] {
        let parsed = provider(raw).unwrap();
        assert!(parsed.base_url.is_empty());
        assert_eq!(
            parsed.select_endpoint("openai", "m"),
            Err(EndpointSelectionError::MainEndpointUnconfigured)
        );
    }
    for base_url in ["ftp://example.com", "example.com"] {
        let error = provider(json!({
            "id": "prov-x", "api_base_url": base_url, "protocol": "openai",
        }))
        .unwrap_err();
        assert!(error.contains("http:// or https://"), "{error}");
    }
}

#[test]
fn effective_wire_protocol_merges_family_and_style() {
    // openai 家族按 type 细分;type 缺失/其余家族回落协议家族本身。
    let wire = |protocol: &str, style: Option<&str>| {
        let mut raw = json!({
            "id": "prov-x", "api_base_url": "http://x/v1", "protocol": protocol,
        });
        if let Some(style) = style {
            raw["type"] = json!(style);
        }
        provider(raw).unwrap().effective_wire_protocol().to_owned()
    };
    assert_eq!(wire("openai", Some("openai_responses")), "openai_responses");
    assert_eq!(wire("openai", Some("openai_chat_completions")), "openai");
    assert_eq!(wire("openai", None), "openai");
    assert_eq!(wire("anthropic", Some("anthropic_messages")), "anthropic");
    assert_eq!(wire("gemini", None), "gemini");
    // type 大小写/空白宽容,与读取侧现算口径一致。
    assert_eq!(
        wire("openai", Some(" OpenAI_Responses ")),
        "openai_responses"
    );
}

#[test]
fn parses_and_selects_attached_endpoints() {
    let provider = provider(json!({
        "id": "prov-x",
        "api_base_url": "https://main.example/v1",
        "protocol": "openai",
        "type": "openai_chat_completions",
        "models": ["m1", "m2"],
        "endpoints": {
            "anthropic_messages": {
                "api_base_url": "https://anthropic.example",
                "urlMode": "full",
                "models": ["m1"]
            },
            "openai_responses": {
                "api_base_url": "https://responses.example/v1",
                "urlMode": "base"
            }
        }
    }))
    .unwrap();
    let anthropic = provider.select_endpoint("anthropic", "m1").unwrap();
    assert_eq!(anthropic.source, EndpointSource::Attached);
    assert_eq!(anthropic.key, "anthropic_messages");
    assert_eq!(anthropic.family, ProviderProtocol::Anthropic);
    assert_eq!(anthropic.base_url, "https://anthropic.example");
    let view = provider.with_endpoint(&anthropic);
    assert_eq!(view.base_url, "https://anthropic.example");
    assert_eq!(view.protocol, ProviderProtocol::Anthropic);
    assert_eq!(view.url_mode, UrlMode::Full);

    let responses = provider.select_endpoint("openai_responses", "m2").unwrap();
    assert_eq!(responses.source, EndpointSource::Attached);
    assert!(responses.native_responses);

    let fallback = provider.select_endpoint("anthropic", "m2").unwrap();
    assert_eq!(fallback.source, EndpointSource::Main);
    assert_eq!(fallback.family, ProviderProtocol::OpenAi);
}

#[test]
fn blank_main_base_url_allows_attached_chat_and_decision_endpoints() {
    let parsed = provider(json!({
        "id": "prov-x",
        "api_base_url": " \t ",
        "protocol": "openai",
        "models": ["chat-model", "decision-model"],
        "endpoints": {
            "anthropic_messages": {
                "api_base_url": "https://anthropic.example",
                "urlMode": "base",
                "models": ["chat-model"]
            },
            "openai_decisions": {
                "api_base_url": "https://decisions.example",
                "urlMode": "base",
                "models": ["decision-model"]
            }
        }
    }))
    .unwrap();
    let chat = parsed.select_endpoint("anthropic", "chat-model").unwrap();
    assert_eq!(chat.source, EndpointSource::Attached);
    assert_eq!(chat.key, endpoint_wire::ANTHROPIC_MESSAGES);
    let decision = parsed
        .select_decision_endpoint(endpoint_wire::OPENAI_DECISIONS, "decision-model")
        .unwrap();
    assert_eq!(decision.source, EndpointSource::Attached);
    assert_eq!(decision.key, endpoint_wire::OPENAI_DECISIONS);
}

#[test]
fn decision_endpoint_with_blank_address_is_unavailable() {
    let mut parsed = provider(json!({
        "id": "prov-x",
        "api_base_url": "https://main.example",
        "protocol": "openai",
        "models": ["m"],
        "endpoints": {
            "openai_decisions": {
                "api_base_url": "https://decisions.example",
                "urlMode": "base"
            }
        }
    }))
    .unwrap();
    parsed
        .endpoints
        .get_mut(endpoint_wire::OPENAI_DECISIONS)
        .unwrap()
        .base_url = " \t ".to_owned();
    assert!(
        parsed
            .select_decision_endpoint(endpoint_wire::OPENAI_DECISIONS, "m")
            .is_none()
    );
}

#[test]
fn rejects_invalid_endpoint_declarations() {
    let duplicate = provider(json!({
        "id": "prov-x", "api_base_url": "https://main.example/v1",
        "protocol": "openai", "type": "openai_chat_completions", "models": ["m"],
        "endpoints": {"openai_chat_completions": {
            "api_base_url": "https://other.example", "urlMode": "base"
        }}
    }))
    .unwrap_err();
    assert!(duplicate.contains("duplicates"), "{duplicate}");

    let missing_mode = provider(json!({
        "id": "prov-x", "api_base_url": "https://main.example/v1",
        "protocol": "openai", "models": ["m"],
        "endpoints": {"anthropic_messages": {"api_base_url": "https://a.example"}}
    }))
    .unwrap_err();
    assert!(missing_mode.contains("urlMode"), "{missing_mode}");

    let bad_model = provider(json!({
        "id": "prov-x", "api_base_url": "https://main.example/v1",
        "protocol": "openai", "models": ["m"],
        "endpoints": {"anthropic_messages": {
            "api_base_url": "https://a.example", "urlMode": "base", "models": ["other"]
        }}
    }))
    .unwrap_err();
    assert!(bad_model.contains("not in provider.models"), "{bad_model}");

    for base_url in ["", " \t "] {
        let blank = provider(json!({
            "id": "prov-x", "api_base_url": "", "protocol": "openai", "models": ["m"],
            "endpoints": {"anthropic_messages": {
                "api_base_url": base_url, "urlMode": "base"
            }}
        }))
        .unwrap_err();
        assert!(blank.contains("requires api_base_url"), "{blank}");
    }
}

#[test]
fn model_wires_override_client_protocol_and_validate_endpoints() {
    let parsed = provider(json!({
        "id": "prov-x",
        "api_base_url": "https://main.example/v1",
        "protocol": "openai",
        "type": "openai_chat_completions",
        "models": ["m-chat", "m-anthropic"],
        "endpoints": {
            "anthropic_messages": {
                "api_base_url": "https://anthropic.example",
                "urlMode": "base",
                "models": ["m-anthropic"]
            }
        },
        "modelWires": {"m-anthropic": "anthropic_messages"}
    }))
    .unwrap();
    let bound = parsed.select_endpoint("openai", "m-anthropic").unwrap();
    assert_eq!(bound.source, EndpointSource::Attached);
    assert_eq!(bound.key, "anthropic_messages");
    assert_eq!(bound.family, ProviderProtocol::Anthropic);

    let auto = parsed.select_endpoint("openai", "m-chat").unwrap();
    assert_eq!(auto.source, EndpointSource::Main);

    let missing = provider(json!({
        "id": "prov-x",
        "api_base_url": "https://main.example/v1",
        "protocol": "openai",
        "models": ["m"],
        "modelWires": {"m": "openai_responses"}
    }))
    .unwrap_err();
    assert!(missing.contains("unconfigured endpoint"), "{missing}");

    let wrong_models = provider(json!({
        "id": "prov-x",
        "api_base_url": "https://main.example/v1",
        "protocol": "openai",
        "models": ["m"],
        "endpoints": {
            "anthropic_messages": {
                "api_base_url": "https://anthropic.example",
                "urlMode": "base",
                "models": ["other"]
            }
        },
        "modelWires": {"m": "anthropic_messages"}
    }));
    // provider.models 不含 other，端点本身先被拒绝。
    assert!(wrong_models.is_err());
}

#[test]
fn gemini_endpoint_and_model_wire_roundtrip() {
    let parsed = provider(json!({
        "id": "prov-x",
        "api_base_url": "https://main.example/v1",
        "protocol": "openai",
        "type": "openai_chat_completions",
        "models": ["gemini-model", "other"],
        "endpoints": {
            "gemini_generate_content": {
                "api_base_url": "https://gemini.example/v1beta",
                "urlMode": "full",
                "models": ["gemini-model"]
            }
        },
        "modelWires": {"gemini-model": "gemini_generate_content"}
    }))
    .unwrap();
    let selected = parsed.select_endpoint("openai", "gemini-model").unwrap();
    assert_eq!(selected.source, EndpointSource::Attached);
    assert_eq!(selected.key, endpoint_wire::GEMINI_GENERATE_CONTENT);
    assert_eq!(selected.family, ProviderProtocol::Gemini);
    assert!(
        selected
            .identity()
            .starts_with("attached:gemini_generate_content:")
    );
    assert!(!selected.identity().contains("gemini.example"));
    assert_eq!(selected.url_mode, UrlMode::Full, "Gemini full 枚举仍合法");
    assert_eq!(
        parsed.to_dict(true)["endpoints"]["gemini_generate_content"]["api_base_url"],
        json!("https://gemini.example/v1beta")
    );
    assert_eq!(
        parsed.to_dict(true)["modelWires"]["gemini-model"],
        json!("gemini_generate_content")
    );
}

#[test]
fn endpoint_identity_changes_with_address_or_url_mode_but_not_query() {
    let parsed = provider(json!({
        "id": "prov-x",
        "api_base_url": "https://main.example/v1",
        "protocol": "openai",
        "models": ["m"],
        "endpoints": {
            "gemini_generate_content": {
                "api_base_url": "https://gemini.example/v1beta?key=secret#frag",
                "urlMode": "base"
            }
        }
    }))
    .unwrap();
    let mut selected = parsed
        .select_endpoint(client_protocol::GEMINI, "m")
        .unwrap();
    let original = selected.identity();
    assert!(!original.contains("secret"));
    selected.base_url = "https://gemini.example/v1beta?key=rotated".to_owned();
    assert_eq!(selected.identity(), original, "query 不参与端点身份");
    selected.base_url = "https://gemini.example/v1".to_owned();
    assert_ne!(selected.identity(), original, "地址变化必须换身份");
    selected.base_url = "https://gemini.example/v1beta".to_owned();
    selected.url_mode = UrlMode::Full;
    assert_ne!(selected.identity(), original, "urlMode 变化必须换身份");
}

#[test]
fn gemini_auto_selection_respects_whitelist_and_explicit_binding_never_falls_back() {
    let mut parsed = provider(json!({
        "id": "prov-x",
        "api_base_url": "https://main.example/v1",
        "protocol": "openai",
        "models": ["allowed", "blocked"],
        "endpoints": {
            "gemini_generate_content": {
                "api_base_url": "https://gemini.example/v1beta",
                "urlMode": "base",
                "models": ["allowed"]
            }
        }
    }))
    .unwrap();
    assert_eq!(
        parsed
            .select_endpoint(client_protocol::GEMINI, "allowed")
            .unwrap()
            .family,
        ProviderProtocol::Gemini
    );
    assert_eq!(
        parsed
            .select_endpoint(client_protocol::GEMINI_STREAM, "blocked")
            .unwrap()
            .source,
        EndpointSource::Main
    );

    parsed.model_wires.insert(
        "blocked".to_owned(),
        endpoint_wire::GEMINI_GENERATE_CONTENT.to_owned(),
    );
    assert_eq!(
        parsed.select_endpoint("openai", "blocked"),
        Err(EndpointSelectionError::BoundEndpointUnavailable {
            model: "blocked".to_owned(),
            wire: endpoint_wire::GEMINI_GENERATE_CONTENT.to_owned(),
        })
    );

    parsed.model_wires.clear();
    parsed.model_wires.insert(
        "allowed".to_owned(),
        endpoint_wire::OPENAI_RESPONSES.to_owned(),
    );
    assert!(matches!(
        parsed.select_endpoint("openai", "allowed"),
        Err(EndpointSelectionError::BoundEndpointUnavailable { .. })
    ));
}

#[test]
fn decision_model_wires_parse_validate_and_roundtrip() {
    let parsed = provider(json!({
        "id": "prov-x",
        "api_base_url": "https://main.example/v1",
        "protocol": "openai",
        "type": "openai_chat_completions",
        "models": ["m"],
        "endpoints": {
            "openai_decisions": {
                "api_base_url": "https://decisions.example",
                "urlMode": "base",
                "models": ["m"]
            },
            "systemone": {
                "api_base_url": "https://systemone.example",
                "urlMode": "base"
            }
        },
        "modelWires": {"m": "openai_chat_completions"},
        "decisionModelWires": {"m": "systemone"}
    }))
    .unwrap();
    assert_eq!(
        parsed.model_wires.get("m").map(String::as_str),
        Some(endpoint_wire::OPENAI_CHAT)
    );
    assert_eq!(
        parsed.decision_model_wires.get("m").map(String::as_str),
        Some(endpoint_wire::SYSTEMONE)
    );
    let dict = parsed.to_dict(false);
    assert_eq!(dict["modelWires"]["m"], json!("openai_chat_completions"));
    assert_eq!(dict["decisionModelWires"]["m"], json!("systemone"));

    let snake = provider(json!({
        "id": "prov-x",
        "api_base_url": "https://main.example/v1",
        "protocol": "openai",
        "models": ["m"],
        "endpoints": {
            "openai_decisions": {"api_base_url": "https://decisions.example", "urlMode": "base"}
        },
        "decision_model_wires": {"m": "openai_decisions"}
    }))
    .unwrap();
    assert_eq!(
        snake.decision_model_wires.get("m").map(String::as_str),
        Some(endpoint_wire::OPENAI_DECISIONS)
    );

    let cases = [
        json!({
            "id": "prov-x", "api_base_url": "https://main.example", "protocol": "openai",
            "models": ["m"], "decisionModelWires": {"m": "openai_decisions"}
        }),
        json!({
            "id": "prov-x", "api_base_url": "https://main.example", "protocol": "openai",
            "models": ["m"],
            "endpoints": {"openai_decisions": {"api_base_url": "https://d.example", "urlMode": "base"}},
            "decisionModelWires": {"other": "openai_decisions"}
        }),
        json!({
            "id": "prov-x", "api_base_url": "https://main.example", "protocol": "openai",
            "models": ["m"],
            "endpoints": {"openai_decisions": {"api_base_url": "https://d.example", "urlMode": "base"}},
            "decisionModelWires": {"m": "openai_chat_completions"}
        }),
        json!({
            "id": "prov-x", "api_base_url": "https://main.example", "protocol": "openai",
            "models": ["m"],
            "endpoints": {"openai_decisions": {"api_base_url": "https://d.example", "urlMode": "base", "models": ["other"]}},
            "decisionModelWires": {"m": "openai_decisions"}
        }),
    ];
    for (index, raw) in cases.into_iter().enumerate() {
        let error = provider(raw).unwrap_err();
        assert!(!error.is_empty(), "case {index} should fail");
    }
}

#[test]
fn decision_endpoint_family_is_always_openai() {
    for protocol in ["anthropic", "gemini"] {
        let parsed = provider(json!({
            "id": "prov-x",
            "api_base_url": "https://main.example/v1",
            "protocol": protocol,
            "models": ["decision-model"],
            "endpoints": {
                "openai_decisions": {
                    "api_base_url": "https://decisions.example/v1",
                    "urlMode": "base"
                },
                "systemone": {
                    "api_base_url": "https://systemone.example/v1",
                    "urlMode": "base"
                }
            }
        }))
        .unwrap();
        for wire in [endpoint_wire::OPENAI_DECISIONS, endpoint_wire::SYSTEMONE] {
            let selected = parsed
                .select_decision_endpoint(wire, "decision-model")
                .unwrap();
            assert_eq!(selected.family, ProviderProtocol::OpenAi);
        }
    }
}

#[test]
fn rejects_decision_model_wire_and_invalid_gemini_endpoint_fields() {
    let decision_wire = provider(json!({
        "id": "prov-x",
        "api_base_url": "https://main.example/v1",
        "protocol": "openai",
        "models": ["m"],
        "endpoints": {
            "openai_decisions": {"api_base_url": "https://d.example", "urlMode": "base"}
        },
        "modelWires": {"m": "openai_decisions"}
    }))
    .unwrap_err();
    assert!(
        decision_wire.contains("must be a chat wire"),
        "{decision_wire}"
    );

    let bad_mode = provider(json!({
        "id": "prov-x",
        "api_base_url": "https://main.example/v1",
        "protocol": "openai",
        "models": ["m"],
        "endpoints": {
            "gemini_generate_content": {"api_base_url": "https://g.example", "urlMode": "stream"}
        }
    }))
    .unwrap_err();
    assert!(bad_mode.contains("urlMode"), "{bad_mode}");

    let bad_models = provider(json!({
        "id": "prov-x",
        "api_base_url": "https://main.example/v1",
        "protocol": "openai",
        "models": ["m"],
        "endpoints": {
            "gemini_generate_content": {
                "api_base_url": "https://g.example", "urlMode": "base", "models": []
            }
        }
    }))
    .unwrap_err();
    assert!(bad_models.contains("must not be empty"), "{bad_models}");
}

#[test]
fn parses_camel_and_overrides() {
    let provider = provider(json!({
        "id": "prov-x", "name": "X", "api_base_url": "https://api.x.com/v1",
        "protocol": "anthropic", "enabled": false, "models": ["m1"],
        "timeoutSeconds": 30, "maxRetries": 0, "maxInFlight": 4,
        "headers": {"anthropic-version": "2023-06-01"}, "api_key": "sk-1",
    }))
    .unwrap();
    assert_eq!(provider.timeout_seconds, 30.0);
    assert_eq!(provider.max_retries, 0);
    assert_eq!(provider.max_in_flight, Some(4));
    assert!(!provider.enabled);
    assert_eq!(provider.models, vec!["m1"]);
    assert_eq!(provider.api_key, "sk-1");
}

#[test]
fn string_zero_max_retries_is_zero_like_python_int() {
    let provider = provider(json!({
        "id": "prov-x", "api_base_url": "http://x/v1", "max_retries": "0",
    }))
    .unwrap();
    assert_eq!(provider.max_retries, 0);
}

#[test]
fn non_stream_timeout_optional_and_positive_guarded() {
    // 缺省 None(upstream 侧落 600s 默认);camelCase 别名同效。
    let bare = provider(json!({"id": "prov-x", "api_base_url": "http://x/v1"})).unwrap();
    assert_eq!(bare.non_stream_timeout_seconds, None);
    let camel = provider(json!({
        "id": "prov-x", "api_base_url": "http://x/v1", "nonStreamTimeoutSeconds": 900,
    }))
    .unwrap();
    assert_eq!(camel.non_stream_timeout_seconds, Some(900.0));
    // 非正数宽容视为未设置(0 会让 timeout 立即触发,等价于必败)。
    let zero = provider(json!({
        "id": "prov-x", "api_base_url": "http://x/v1", "non_stream_timeout_seconds": 0,
    }))
    .unwrap();
    assert_eq!(zero.non_stream_timeout_seconds, None);
    // to_dict 仅显式设置时出站。
    assert!(
        bare.to_dict(true)
            .get("non_stream_timeout_seconds")
            .is_none()
    );
    assert_eq!(
        camel.to_dict(true)["non_stream_timeout_seconds"],
        json!(900.0)
    );
}

#[test]
fn rejects_unsupported_provider_protocol() {
    let err = provider(json!({
        "id": "prov-x", "api_base_url": "http://x/v1", "protocol": "openai_responses",
    }))
    .unwrap_err();
    assert!(err.contains("Unsupported provider protocol"));
}

#[test]
fn rejects_bad_id_and_base_url() {
    assert!(provider(json!({"id": "", "api_base_url": "http://x"})).is_err());
    assert!(provider(json!({"id": "a/b", "api_base_url": "http://x"})).is_err());
    assert!(provider(json!({"id": "ok", "api_base_url": "ftp://x"})).is_err());
}

#[test]
fn rejects_wrong_typed_models_like_python_type_error() {
    let err = provider(json!({
        "id": "prov-x", "api_base_url": "http://x/v1", "models": null,
    }))
    .unwrap_err();
    assert!(err.contains("models"));
}

// ---- 20260905_02 K1:凭据策略字段(宽容解析) --------------------------

#[test]
fn credential_strategy_defaults_to_first() {
    let provider = provider(json!({
        "id": "prov-x", "api_base_url": "http://x/v1",
    }))
    .unwrap();
    assert_eq!(
        provider.credential_strategy,
        ProviderCredentialStrategy::First
    );
    assert_eq!(provider.pinned_account_id, None);
}

#[test]
fn credential_strategy_parses_snake_and_camel() {
    for (raw_key, raw_value, expected) in [
        (
            "credential_strategy",
            "pinned",
            ProviderCredentialStrategy::Pinned,
        ),
        (
            "credentialStrategy",
            "weighted",
            ProviderCredentialStrategy::Weighted,
        ),
        (
            "credential_strategy",
            "sticky",
            ProviderCredentialStrategy::Sticky,
        ),
        (
            "credentialStrategy",
            "FIRST",
            ProviderCredentialStrategy::First,
        ),
    ] {
        let provider = provider(json!({
            "id": "prov-x", "api_base_url": "http://x/v1",
            raw_key: raw_value,
        }))
        .unwrap();
        assert_eq!(
            provider.credential_strategy, expected,
            "{raw_key}={raw_value}"
        );
    }
}

#[test]
fn credential_strategy_invalid_value_falls_back_to_first() {
    // 宽容解析:非法值不报 Err,回退默认(方案 §3.1)。
    let provider = provider(json!({
        "id": "prov-x", "api_base_url": "http://x/v1", "credentialStrategy": "round-robin",
    }))
    .unwrap();
    assert_eq!(
        provider.credential_strategy,
        ProviderCredentialStrategy::First
    );
}

// ---- 20261014_01:URL 模式字段(宽容解析 + full 原样保留) ----------

#[test]
fn url_mode_defaults_to_base() {
    // 存量配置无该字段:缺省必须落 Base,行为与升级前完全一致。
    let provider = provider(json!({
        "id": "prov-x", "api_base_url": "http://x/anthropic/",
    }))
    .unwrap();
    assert_eq!(provider.url_mode, UrlMode::Base);
    // base 模式维持尾斜杠剥除(endpoint 拼接依赖)。
    assert_eq!(provider.base_url, "http://x/anthropic");
}

#[test]
fn url_mode_parses_snake_and_camel() {
    for (raw_key, expected) in [("url_mode", UrlMode::Full), ("urlMode", UrlMode::Full)] {
        let provider = provider(json!({
            "id": "prov-x", "api_base_url": "http://x/v1", raw_key: "full",
        }))
        .unwrap();
        assert_eq!(provider.url_mode, expected, "{raw_key}");
    }
}

#[test]
fn url_mode_invalid_value_falls_back_to_base() {
    // 宽容解析:非法值不报 Err,回退默认(与 credential_strategy 口径一致)。
    let provider = provider(json!({
        "id": "prov-x", "api_base_url": "http://x/v1", "urlMode": "verbatim",
    }))
    .unwrap();
    assert_eq!(provider.url_mode, UrlMode::Base);
}

#[test]
fn url_mode_full_preserves_trailing_slash_and_query() {
    // full 模式原样保留:尾斜杠与 query 都是用户语义,任何一层不得改写。
    let provider = provider(json!({
        "id": "prov-x", "api_base_url": "https://gw.example.com/llm/claude/?edition=us",
        "urlMode": "full",
    }))
    .unwrap();
    assert_eq!(provider.url_mode, UrlMode::Full);
    assert_eq!(
        provider.base_url,
        "https://gw.example.com/llm/claude/?edition=us"
    );
}

#[test]
fn pinned_account_id_accepts_aliases_and_ignores_garbage() {
    let camel = provider(json!({
        "id": "prov-x", "api_base_url": "http://x/v1",
        "pinnedAccountId": "acct-1",
    }))
    .unwrap();
    assert_eq!(camel.pinned_account_id.as_deref(), Some("acct-1"));
    let snake = provider(json!({
        "id": "prov-x", "api_base_url": "http://x/v1",
        "pinned_account_id": "acct-2",
    }))
    .unwrap();
    assert_eq!(snake.pinned_account_id.as_deref(), Some("acct-2"));
    // 空串与非字符串:宽容为未指定。
    for junk in [json!(""), json!(null), json!(17)] {
        let junk_provider = provider(json!({
            "id": "prov-x", "api_base_url": "http://x/v1", "pinnedAccountId": junk,
        }))
        .unwrap();
        assert_eq!(junk_provider.pinned_account_id, None);
    }
}

// ---- 20260906_01 B1:供应商级代理覆盖(宽松解析) ---------------------

#[test]
fn proxy_absent_means_inherit_none() {
    let provider = provider(json!({
        "id": "prov-x", "api_base_url": "http://x/v1",
    }))
    .unwrap();
    assert_eq!(provider.proxy, None);
    // to_dict 不产出 proxy 键(None = inherit,出站省略)。
    assert!(provider.to_dict(true).get("proxy").is_none());
}

#[test]
fn proxy_parses_direct_and_preset() {
    let direct = provider(json!({
        "id": "prov-x", "api_base_url": "http://x/v1",
        "proxy": {"mode": "direct"},
    }))
    .unwrap();
    assert_eq!(
        direct.proxy,
        Some(ProviderProxyOverride {
            mode: ProviderProxyMode::Direct,
            preset_id: None
        })
    );
    // presetId 的 camel / snake 别名都可读。
    for key in ["presetId", "preset_id"] {
        let preset = provider(json!({
            "id": "prov-x", "api_base_url": "http://x/v1",
            "proxy": {"mode": "preset", key: "clash-local"},
        }))
        .unwrap();
        assert_eq!(
            preset.proxy,
            Some(ProviderProxyOverride {
                mode: ProviderProxyMode::Preset,
                preset_id: Some("clash-local".to_owned())
            }),
            "{key}"
        );
    }
    // 出站形态:mode + presetId(camelCase)。
    let preset = provider(json!({
        "id": "prov-x", "api_base_url": "http://x/v1",
        "proxy": {"mode": "preset", "presetId": "p1"},
    }))
    .unwrap();
    assert_eq!(
        preset.to_dict(true).get("proxy"),
        Some(&json!({"mode": "preset", "presetId": "p1"}))
    );
}

#[test]
fn proxy_invalid_shapes_normalize_to_inherit() {
    // 决策 #7:代理配置错误不该让 provider 整体加载失败。
    for junk in [
        json!("direct"),
        json!(null),
        json!([]),
        json!({}),
        json!({"mode": "inherit"}),
        json!({"mode": "inherit", "presetId": "p1"}),
        json!({"mode": "round-robin"}),
        json!({"mode": "preset"}),
        json!({"mode": "preset", "presetId": "  "}),
        json!({"mode": "preset", "presetId": 17}),
    ] {
        let parsed = provider(json!({
            "id": "prov-x", "api_base_url": "http://x/v1", "proxy": junk,
        }))
        .unwrap();
        assert_eq!(parsed.proxy, None, "junk={junk}");
    }
}

#[test]
fn proxy_mode_parse_is_case_insensitive_and_strict() {
    assert_eq!(
        ProviderProxyMode::parse("DIRECT"),
        ProviderProxyMode::Direct
    );
    assert_eq!(
        ProviderProxyMode::parse(" preset "),
        ProviderProxyMode::Preset
    );
    assert_eq!(
        ProviderProxyMode::parse("custom"),
        ProviderProxyMode::Inherit
    );
    assert_eq!(ProviderProxyMode::Inherit.as_str(), "inherit");
}

// ---- 20261016_03:客户端指纹字段(宽松解析) -------------------------

#[test]
fn client_fingerprint_absent_means_off() {
    let provider = provider(json!({
        "id": "prov-x", "api_base_url": "http://x/v1",
    }))
    .unwrap();
    assert_eq!(provider.client_fingerprint, None);
    // to_dict 不产出 clientFingerprint 键(None = off,出站省略)。
    assert!(provider.to_dict(true).get("clientFingerprint").is_none());
}

#[test]
fn client_fingerprint_parses_passthrough_and_preset() {
    let passthrough = provider(json!({
        "id": "prov-x", "api_base_url": "http://x/v1",
        "clientFingerprint": {"mode": "passthrough"},
    }))
    .unwrap();
    assert_eq!(
        passthrough.client_fingerprint,
        Some(ClientFingerprintOverride {
            mode: ClientFingerprintMode::Passthrough,
            preset_id: None,
        })
    );
    // presetId 的 camel / snake 别名都可读。
    for key in ["presetId", "preset_id"] {
        let preset = provider(json!({
            "id": "prov-x", "api_base_url": "http://x/v1",
            "clientFingerprint": {"mode": "preset", key: "zcode"},
        }))
        .unwrap();
        assert_eq!(
            preset.client_fingerprint,
            Some(ClientFingerprintOverride {
                mode: ClientFingerprintMode::Preset,
                preset_id: Some("zcode".to_owned()),
            }),
            "{key}"
        );
    }
    // 出站形态:mode + presetId(camelCase)。
    let preset = provider(json!({
        "id": "prov-x", "api_base_url": "http://x/v1",
        "clientFingerprint": {"mode": "preset", "presetId": "claude-code"},
    }))
    .unwrap();
    assert_eq!(
        preset.to_dict(true).get("clientFingerprint"),
        Some(&json!({"mode": "preset", "presetId": "claude-code"}))
    );
}

#[test]
fn protocol_style_is_enum_validated() {
    for value in [
        "openai_responses",
        "openai_chat_completions",
        " OpenAI_Responses ",
    ] {
        let parsed = provider(json!({
            "id": "prov-x", "api_base_url": "http://x/v1", "type": value,
        }))
        .unwrap();
        assert!(parsed.protocol_style.is_some(), "{value}");
    }
    for junk in [json!("azure"), json!("responses"), json!(17), json!([])] {
        assert!(
            provider(json!({
                "id": "prov-x", "api_base_url": "http://x/v1", "type": junk,
            }))
            .is_err(),
            "type={junk}"
        );
    }
}

#[test]
fn client_fingerprint_invalid_shapes_normalize_to_off() {
    // 宽松解析:配置错误不该让 provider 整体加载失败。
    for junk in [
        json!("passthrough"),
        json!(null),
        json!([]),
        json!({}),
        json!({"mode": "off"}),
        json!({"mode": "off", "presetId": "zcode"}),
        json!({"mode": "impersonate"}),
        json!({"mode": "preset"}),
        json!({"mode": "preset", "presetId": "  "}),
        json!({"mode": "preset", "presetId": 17}),
    ] {
        let parsed = provider(json!({
            "id": "prov-x", "api_base_url": "http://x/v1", "clientFingerprint": junk,
        }))
        .unwrap();
        assert_eq!(parsed.client_fingerprint, None, "junk={junk}");
    }
}

#[test]
fn interactions_endpoint_and_model_wire_roundtrip() {
    let parsed = provider(json!({
        "id": "prov-x",
        "api_base_url": "https://main.example/v1",
        "protocol": "openai",
        "models": ["gemini-model"],
        "endpoints": {
            "gemini_interactions": {
                "api_base_url": "https://relay.example/v1beta/interactions?tenant=a",
                "urlMode": "full"
            }
        },
        "modelWires": {"gemini-model": "gemini_interactions"}
    }))
    .unwrap();
    let selected = parsed
        .select_endpoint(client_protocol::OPENAI, "gemini-model")
        .unwrap();
    assert_eq!(selected.source, EndpointSource::Attached);
    assert_eq!(selected.key, endpoint_wire::GEMINI_INTERACTIONS);
    assert_eq!(selected.family, ProviderProtocol::Gemini);
    assert_eq!(selected.url_mode, UrlMode::Full);
    assert_eq!(
        parsed.to_dict(true)["endpoints"]["gemini_interactions"]["api_base_url"],
        json!("https://relay.example/v1beta/interactions?tenant=a")
    );
}

#[test]
fn interactions_full_url_validation_rejects_bad_paths_and_fragments() {
    for url in [
        "https://relay.example/v1beta/not-interactions",
        "https://relay.example/v1beta/interactions/#frag",
        "https://relay.example/v1beta/interactions#frag",
    ] {
        let error = provider(json!({
            "id": "prov-x",
            "api_base_url": "https://main.example/v1",
            "protocol": "openai",
            "models": ["m"],
            "endpoints": {
                "gemini_interactions": {"api_base_url": url, "urlMode": "full"}
            }
        }))
        .unwrap_err();
        assert!(error.contains("gemini_interactions"), "{error}");
    }
    assert!(
        validate_interactions_full_url("https://relay.example/custom/interactions?tenant=a")
            .is_ok()
    );
}

#[test]
fn interactions_main_type_requires_gemini_family() {
    assert!(
        provider(json!({
            "id": "prov-x",
            "api_base_url": "https://relay.example/v1beta/interactions",
            "protocol": "openai",
            "type": "gemini_interactions",
            "urlMode": "full"
        }))
        .is_err()
    );
}
