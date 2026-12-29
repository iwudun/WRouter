//! P4:决策域入口、直发与兄弟互译。

use super::*;
use wiremock::matchers::{header, method, path};

#[tokio::test]
async fn decisions_direct_passthrough() {
    let upstream = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/decisions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "model": "m-test",
            "answers": [{"type": "predicate", "probability": 0.9}],
            "usage": {"input_tokens": 3, "output_tokens": 1, "total_tokens": 4}
        })))
        .expect(1)
        .mount(&upstream)
        .await;
    let (app, dir) = build_app(
        "decisions-direct",
        json!([provider_entry(
            " \t ",
            json!({
                "endpoints": {
                    "openai_decisions": {
                        "api_base_url": upstream.uri(),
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
        .uri("/v1/decisions")
        .header("content-type", "application/json")
        .header("authorization", "Bearer test-token")
        .body(Body::from(
            json!({
                "model": "prov-test/m-test",
                "input": "ping",
                "questions": [{"name": "q", "type": "predicate"}]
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
    assert!(text.contains("0.9"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

async fn wait_decision_log(dir: &std::path::Path) -> Value {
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
    let row = row.expect("决策请求日志必须落库");
    store.close().await;
    row
}

#[tokio::test]
async fn decision_endpoint_uses_openai_auth_and_logs_endpoint_identity() {
    for protocol in ["anthropic", "gemini"] {
        let upstream = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/decisions"))
            .and(header("authorization", "Bearer decision-key"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "model": "m-test",
                "answers": [{"type": "predicate", "probability": 0.9}],
                "usage": {"input_tokens": 1, "output_tokens": 0, "total_tokens": 1}
            })))
            .expect(1)
            .mount(&upstream)
            .await;
        let tag = format!("decision-auth-{protocol}");
        let (app, dir) = build_app(
            &tag,
            json!([provider_entry(
                "https://main.invalid/v1",
                json!({
                    "protocol": protocol,
                    "api_key": "decision-key",
                    "endpoints": {
                        "openai_decisions": {
                            "api_base_url": upstream.uri(),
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
            "/v1/decisions",
            json!({
                "model": "prov-test/m-test",
                "input": "ping",
                "questions": [{"name": "q", "type": "predicate"}]
            }),
            &[],
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let row = wait_decision_log(&dir).await;
        assert_eq!(
            row["provider_endpoint"],
            json!({"source": "attached", "key": "openai_decisions", "wire": "openai_decisions"})
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[tokio::test]
async fn explicit_decision_binding_overrides_direct_and_translates() {
    let direct = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/decisions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "model": "m-test",
            "answers": [{"type": "predicate", "probability": 0.1}]
        })))
        .mount(&direct)
        .await;
    let bound = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/systemone"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "model": "m-test",
            "answers": {"q": {"type": "noul", "noul": 0.8}}
        })))
        .expect(1)
        .mount(&bound)
        .await;
    let (app, dir) = build_app(
        "decisions-explicit-sibling",
        json!([provider_entry(
            "https://main.invalid/v1",
            json!({
                "endpoints": {
                    "openai_decisions": {"api_base_url": direct.uri(), "urlMode": "base"},
                    "systemone": {"api_base_url": bound.uri(), "urlMode": "base"}
                },
                "decisionModelWires": {"m-test": "systemone"}
            })
        )]),
        json!([]),
    )
    .await;
    let (status, body, _) = send_json(
        app,
        "/v1/decisions",
        json!({
            "model": "prov-test/m-test",
            "input": "ping",
            "questions": [{"name": "q", "type": "predicate"}]
        }),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["answers"][0]["probability"].as_f64().unwrap() > 0.7, "{body}");
    assert!(direct.received_requests().await.unwrap().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn explicit_decision_binding_failure_never_tries_sibling() {
    let sibling = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/decisions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "model": "m-test",
            "answers": [{"type": "predicate", "probability": 0.9}]
        })))
        .mount(&sibling)
        .await;
    let bound = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/systemone"))
        .respond_with(ResponseTemplate::new(500).set_body_string("bound failed"))
        .expect(1)
        .mount(&bound)
        .await;
    let (app, dir) = build_app(
        "decisions-explicit-no-fallback",
        json!([provider_entry(
            "https://main.invalid/v1",
            json!({
                "endpoints": {
                    "openai_decisions": {"api_base_url": sibling.uri(), "urlMode": "base"},
                    "systemone": {"api_base_url": bound.uri(), "urlMode": "base"}
                },
                "decisionModelWires": {"m-test": "systemone"}
            })
        )]),
        json!([]),
    )
    .await;
    let (status, body, _) = send_json(
        app,
        "/v1/decisions",
        json!({
            "model": "prov-test/m-test",
            "input": "ping",
            "questions": [{"name": "q", "type": "predicate"}]
        }),
        &[],
    )
    .await;
    assert_ne!(status, StatusCode::OK, "{body}");
    assert!(sibling.received_requests().await.unwrap().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn systemone_translates_to_decisions_endpoint() {
    let upstream = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/decisions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "model": "m-test",
            "answers": [{"type": "predicate", "probability": 0.75}],
            "usage": {"input_tokens": 2, "output_tokens": 0, "total_tokens": 2}
        })))
        .expect(1)
        .mount(&upstream)
        .await;
    let (app, dir) = build_app(
        "decisions-translate",
        json!([provider_entry(
            "https://main.invalid/v1",
            json!({
                "endpoints": {
                    "openai_decisions": {
                        "api_base_url": upstream.uri(),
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
        .uri("/v1/systemone")
        .header("content-type", "application/json")
        .header("authorization", "Bearer test-token")
        .body(Body::from(
            json!({
                "model": "prov-test/m-test",
                "state": "ping",
                "questions": {"q": {"type": "noul"}}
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
    assert!(text.contains("\"noul\""), "{text}");
    assert!(text.contains("0.75"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}
