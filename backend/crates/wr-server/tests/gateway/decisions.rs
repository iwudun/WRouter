//! P4:决策域入口、直发与兄弟互译。

use super::*;
use wiremock::matchers::{method, path};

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
    let request = Request::builder()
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
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert_eq!(status, StatusCode::OK, "{text}");
    assert!(text.contains("0.9"), "{text}");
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
    let request = Request::builder()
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
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert_eq!(status, StatusCode::OK, "{text}");
    assert!(text.contains("\"noul\""), "{text}");
    assert!(text.contains("0.75"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}
