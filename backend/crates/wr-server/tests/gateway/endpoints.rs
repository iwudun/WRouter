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
    let request = Request::builder()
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
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert_eq!(status, StatusCode::OK, "{text}");
    assert!(text.contains("from attached"), "{text}");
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
    let request = Request::builder()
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
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert_eq!(status, StatusCode::OK, "{text}");
    assert!(text.contains("bound anthropic"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}
