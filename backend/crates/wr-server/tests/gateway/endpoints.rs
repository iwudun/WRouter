//! P3:附加线格式端点选择。

use super::*;
use wiremock::matchers::{method, path};

#[tokio::test]
async fn attached_anthropic_endpoint_wins_over_main_openai() {
    let attached = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "msg_1",
            "type": "message",
            "role": "assistant",
            "model": "m-test",
            "content": [{"type": "text", "text": "from attached"}],
            "stop_reason": "end_turn",
            "usage": {"input_tokens": 1, "output_tokens": 1}
        })))
        .expect(1)
        .mount(&attached)
        .await;

    let (app, dir) = build_app(
        "endpoint-attached",
        json!([provider_entry(
            "https://main.invalid/v1",
            json!({
                "type": "openai_chat_completions",
                "endpoints": {
                    "anthropic_messages": {
                        "api_base_url": attached.uri(),
                        "urlMode": "base"
                    }
                }
            })
        )]),
        json!([]),
    )
    .await;
    let mut request = Request::builder()
        .method("POST")
        .uri("/v1/messages")
        .header("content-type", "application/json")
        .header("authorization", "Bearer test-token")
        .body(Body::from(
            json!({
                "model": "prov-test/m-test",
                "max_tokens": 16,
                "messages": [{"role": "user", "content": "hi"}]
            })
            .to_string(),
        ))
        .unwrap();
    request.extensions_mut().insert(axum::extract::ConnectInfo(std::net::SocketAddr::from(([127, 0, 0, 1], 43100))));
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert_eq!(status, StatusCode::OK, "{text}");
    assert!(text.contains("from attached"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

fn gemini_response(text: &str) -> Value {
    json!({
        "candidates": [{
            "content": {"parts": [{"text": text}], "role": "model"},
            "finishReason": "STOP"
        }],
        "usageMetadata": {"promptTokenCount": 1, "candidatesTokenCount": 1, "totalTokenCount": 2}
    })
}

#[tokio::test]
async fn openai_client_uses_attached_gemini_endpoint() {
    let attached = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1beta/models/m-test:generateContent"))
        .respond_with(ResponseTemplate::new(200).set_body_json(gemini_response("from gemini")))
        .expect(1)
        .mount(&attached)
        .await;
    let (app, dir) = build_app(
        "endpoint-gemini-openai-client",
        json!([provider_entry(
            "https://main.invalid/v1",
            json!({
                "endpoints": {
                    "gemini_generate_content": {
                        "api_base_url": format!("{}/v1beta", attached.uri()),
                        "urlMode": "base"
                    }
                },
                "modelWires": {"m-test": "gemini_generate_content"}
            })
        )]),
        json!([]),
    )
    .await;
    let (status, body, _) = send_json(
        app,
        "/v1/chat/completions",
        json!({
            "model": "prov-test/m-test",
            "messages": [{"role": "user", "content": "hi"}]
        }),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["choices"][0]["message"]["content"],
        json!("from gemini")
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn gemini_client_preserves_version_segment_on_attached_endpoint() {
    let attached = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1beta/models/m-test:generateContent"))
        .respond_with(ResponseTemplate::new(200).set_body_json(gemini_response("native gemini")))
        .expect(1)
        .mount(&attached)
        .await;
    let (app, dir) = build_app(
        "endpoint-gemini-native",
        json!([provider_entry(
            "https://main.invalid/v1",
            json!({
                "endpoints": {
                    "gemini_generate_content": {
                        "api_base_url": format!("{}/v1beta", attached.uri()),
                        "urlMode": "base"
                    }
                }
            })
        )]),
        json!([]),
    )
    .await;
    let (status, body, _) = send_json(
        app,
        "/v1beta/models/prov-test/m-test:generateContent",
        json!({"contents": [{"role": "user", "parts": [{"text": "hi"}]}]}),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["candidates"][0]["content"]["parts"][0]["text"],
        json!("native gemini")
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn streaming_gemini_client_uses_stream_action_on_attached_endpoint() {
    let attached = MockServer::start().await;
    let sse = concat!(
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"hi\"}],\"role\":\"model\"},\"index\":0}]}\n\n",
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"!\"}],\"role\":\"model\"},\"index\":0,\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":1,\"candidatesTokenCount\":1,\"totalTokenCount\":2}}\n\n",
    );
    Mock::given(method("POST"))
        .and(path("/v1beta/models/m-test:streamGenerateContent"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(sse, "text/event-stream"))
        .expect(1)
        .mount(&attached)
        .await;
    let (app, dir) = build_app(
        "endpoint-gemini-stream",
        json!([provider_entry(
            "https://main.invalid/v1",
            json!({
                "endpoints": {
                    "gemini_generate_content": {
                        "api_base_url": format!("{}/v1beta", attached.uri()),
                        "urlMode": "base"
                    }
                }
            })
        )]),
        json!([]),
    )
    .await;
    let mut request = Request::builder()
        .method("POST")
        .uri("/v1beta/models/prov-test/m-test:streamGenerateContent")
        .header("content-type", "application/json")
        .header(INTERNAL_AUTH.0, INTERNAL_AUTH.1)
        .body(Body::from(
            json!({"contents": [{"role": "user", "parts": [{"text": "hi"}]}]}).to_string(),
        ))
        .unwrap();
    request.extensions_mut().insert(axum::extract::ConnectInfo(std::net::SocketAddr::from(([127, 0, 0, 1], 43100))));
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("hi"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn gemini_binding_rejects_unsupported_embedding_matrix_before_upstream() {
    let attached = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(gemini_response("unexpected")))
        .mount(&attached)
        .await;
    let (app, dir) = build_app(
        "endpoint-gemini-unsupported",
        json!([provider_entry(
            "https://main.invalid/v1",
            json!({
                "endpoints": {
                    "gemini_generate_content": {
                        "api_base_url": format!("{}/v1beta", attached.uri()),
                        "urlMode": "base"
                    }
                },
                "modelWires": {"m-test": "gemini_generate_content"}
            })
        )]),
        json!([]),
    )
    .await;
    let (status, body, _) = send_json(
        app,
        "/v1/embeddings",
        json!({"model": "prov-test/m-test", "input": "hi"}),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("unsupported protocol combination"),
        "{body}"
    );
    assert_eq!(attached.received_requests().await.unwrap().len(), 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn model_wire_binding_overrides_client_protocol() {
    let attached = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "msg_bound",
            "type": "message",
            "role": "assistant",
            "model": "m-test",
            "content": [{"type": "text", "text": "bound anthropic"}],
            "stop_reason": "end_turn",
            "usage": {"input_tokens": 1, "output_tokens": 1}
        })))
        .expect(1)
        .mount(&attached)
        .await;

    let (app, dir) = build_app(
        "endpoint-model-wire",
        json!([provider_entry(
            "https://main.invalid/v1",
            json!({
                "type": "openai_chat_completions",
                "endpoints": {
                    "anthropic_messages": {
                        "api_base_url": attached.uri(),
                        "urlMode": "base"
                    }
                },
                "modelWires": {"m-test": "anthropic_messages"}
            })
        )]),
        json!([]),
    )
    .await;
    let mut request = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header("content-type", "application/json")
        .header("authorization", "Bearer test-token")
        .body(Body::from(
            json!({
                "model": "prov-test/m-test",
                "max_tokens": 16,
                "messages": [{"role": "user", "content": "hi"}]
            })
            .to_string(),
        ))
        .unwrap();
    request.extensions_mut().insert(axum::extract::ConnectInfo(std::net::SocketAddr::from(([127, 0, 0, 1], 43100))));
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert_eq!(status, StatusCode::OK, "{text}");
    assert!(text.contains("bound anthropic"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

async fn wait_endpoint_log(dir: &std::path::Path) -> Value {
    use wr_app::ports::RequestLogStore as _;
    let store = wr_infra::sqlite::SqliteStore::open(dir).await.unwrap();
    let mut row = None;
    for _ in 0..60 {
        if let Some(found) = store
            .list_request_logs(10)
            .await
            .unwrap()
            .into_iter()
            .next()
        {
            row = Some(found);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let row = row.expect("端点配置错误请求日志必须落库");
    store.close().await;
    row
}

#[tokio::test]
async fn blank_main_endpoint_fails_before_upstream_for_json_and_stream() {
    for stream in [false, true] {
        let decision = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(ok_chat()))
            .mount(&decision)
            .await;
        let tag = format!("endpoint-blank-main-{stream}");
        let (app, dir) = build_app(
            &tag,
            json!([provider_entry(
                " \t ",
                json!({
                    "endpoints": {
                        "openai_decisions": {
                            "api_base_url": decision.uri(),
                            "urlMode": "base"
                        }
                    }
                })
            )]),
            json!([]),
        )
        .await;
        let snapshot = wr_server::gateway::ConfigSnapshot::load(
            &wr_infra::sqlite_config::SqliteConfigSource::new(&dir),
        )
        .unwrap();
        assert!(snapshot.provider_error.is_none());
        let body = json!({
            "model": "prov-test/m-test",
            "messages": [{"role": "user", "content": "hi"}],
            "stream": stream,
        });
        let response_text = if stream {
            let (status, _, text) = send_stream_body(app, body).await;
            assert_eq!(status, StatusCode::BAD_GATEWAY, "{text}");
            text
        } else {
            let (status, body, _) = send_json(app, "/v1/chat/completions", body, &[]).await;
            assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
            body.to_string()
        };
        assert!(
            response_text.contains("Provider main endpoint api_base_url is not configured"),
            "{response_text}"
        );
        assert_eq!(decision.received_requests().await.unwrap().len(), 0);

        let row = wait_endpoint_log(&dir).await;
        let attempt = &row["retry_attempts"][0];
        assert_eq!(
            attempt["provider_endpoint"],
            json!({"source": "main", "key": "openai_chat_completions", "wire": "openai_chat_completions"})
        );
        assert_eq!(attempt["sent_offset_ms"], Value::Null);
        assert_eq!(attempt["upstream_request"], Value::Null);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[tokio::test]
async fn interactions_client_without_interactions_endpoint_is_rejected_before_upstream() {
    let upstream = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(ok_chat()))
        .mount(&upstream)
        .await;
    let (app, dir) = build_app(
        "endpoint-interactions-missing",
        json!([provider_entry(&upstream.uri(), json!({}))]),
        json!([]),
    )
    .await;
    let (status, body, _) = send_json(
        app,
        "/v1/interactions",
        json!({
            "model": "prov-test/m-test",
            "input": [{"type": "user_input", "content": [{"type": "text", "text": "hi"}]}],
            "stream": false,
        }),
        &[],
    )
    .await;
    assert!(
        matches!(status, StatusCode::BAD_REQUEST | StatusCode::BAD_GATEWAY),
        "{body}"
    );
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("unsupported protocol combination"),
        "{body}"
    );
    assert_eq!(upstream.received_requests().await.unwrap().len(), 0);
    let _ = std::fs::remove_dir_all(dir);
}
