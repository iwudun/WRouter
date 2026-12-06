//! 流式的 per-key 模型白名单(B-4)与 precheck 额度(A-1;按密钥的速率
//! 限制已于 2026-12-05 下线)

use super::*;

// ---------------------------------------------------------------------------
// 20261104_01 阶段二:流式的 per-key 模型白名单(B-4)与 precheck 限流(A-1)
// ---------------------------------------------------------------------------

/// B-4:流式请求的 per-key 模型白名单越权 → 提交前真实 HTTP 403,
/// 且**不触达上游**(P2 起不再伪装成 200 + SSE 信封)。
/// 非流式早有这条判定(`api_key_model_allowlist_rejects_foreign_model`),
/// 流式此前完全没接 → 白名单可被流式请求绕过。
#[tokio::test]
async fn streaming_api_key_model_allowlist_rejects_foreign_model() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(ok_sse(), "text/event-stream"))
        .mount(&server)
        .await;
    let (app, dir) = build_app(
        "stream-allowlist-reject",
        json!([provider_entry(
            &server.uri(),
            json!({"models": ["m-test", "m-extra"]})
        )]),
        json!([{"id": "k1", "key": "sk-user-1", "enabled": true, "models": ["prov-test/m-test"]}]),
    )
    .await;
    let (status, text) = send_stream(app, "prov-test/m-extra", "sk-user-1").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "提交前拒绝应返回真实状态");
    let body = error_body(&text);
    assert_eq!(body["error"]["type"], json!("model_forbidden"));
    assert_eq!(body["error"]["code"], json!("model_forbidden"));
    assert_eq!(
        body["error"]["message"],
        json!("Model 'prov-test/m-extra' is not allowed for this API key.")
    );
    assert_eq!(
        server.received_requests().await.unwrap().len(),
        0,
        "白名单拒绝必须早于打上游"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// B-4 另一侧:白名单内的模型照常转发(不误伤)。
#[tokio::test]
async fn streaming_api_key_model_allowlist_allows_listed_model() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(ok_sse(), "text/event-stream"))
        .mount(&server)
        .await;
    let (app, dir) = build_app(
        "stream-allowlist-allow",
        json!([provider_entry(&server.uri(), json!({}))]),
        json!([{"id": "k1", "key": "sk-user-1", "enabled": true, "models": ["prov-test/m-test"]}]),
    )
    .await;
    let (status, text) = send_stream(app, "prov-test/m-test", "sk-user-1").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        text.contains(r#""content":"hi""#),
        "白名单内的模型应正常出帧: {text}"
    );
    assert!(
        !text.contains("model_forbidden"),
        "白名单内的模型不该被拒: {text}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// 带路由密钥发一条流式 chat 请求(自定义请求体)。估算用量由请求体决定:
/// `messages` 为空 → 输入估算 0,单请求估算 = `max_tokens`。
async fn send_stream_with_key(app: axum::Router, body: Value) -> (StatusCode, String) {
    let request = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header("content-type", "application/json")
        .header("x-api-key", "sk-user-1")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

fn quota_body(model: &str, max_tokens: i64) -> Value {
    json!({"model": model, "messages": [], "stream": true, "max_tokens": max_tokens})
}

/// A-1:流式请求的 per-key 额度生效 —— 窗口化 Token 额度用尽后收到真实
/// HTTP 429,且**不再触达上游**。窗口用 24h 而不是默认 60s:固定窗口按
/// 绝对时间栅格换桶,短窗口在跨桶边界的用例里会偶发计数重置(1/60 的
/// 概率)→ 24h 窗口把该概率压到 1/86400。
#[tokio::test]
async fn streaming_precheck_token_quota_rejects_after_quota_exhausted() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(ok_sse(), "text/event-stream"))
        .mount(&server)
        .await;
    let (app, dir) = build_app(
        "stream-precheck-quota",
        json!([provider_entry(&server.uri(), json!({}))]),
        json!([{
            "id": "k1", "key": "sk-user-1", "enabled": true,
            "limits": {"maxTokens": 100, "quotaWindowMs": 86400000}
        }]),
    )
    .await;
    // 单请求估算 60 Token:第一发 60 ≤ 100 放行,第二发累计 120 > 100 拒绝。
    let body = quota_body("prov-test/m-test", 60);
    let (status, text) = send_stream_with_key(app.clone(), body.clone()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        text.contains(r#""content":"hi""#),
        "第一请求应在额度内放行: {text}"
    );
    let (status, text) = send_stream_with_key(app, body).await;
    assert_eq!(
        status,
        StatusCode::TOO_MANY_REQUESTS,
        "提交前额度拒绝返回真实状态"
    );
    let body = error_body(&text);
    assert_eq!(body["error"]["type"], json!("rate_limit_exceeded"));
    assert_eq!(body["error"]["code"], json!("rate_limit_exceeded"));
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Rate limit exceeded"),
        "错误文案应说明额度被越过: {body}"
    );
    assert_eq!(
        server.received_requests().await.unwrap().len(),
        1,
        "被额度拒绝的请求不得触达上游"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// 2026-12-05:按密钥的**速率限制**已下线 —— `rpm`/`tpm`/`maxRequests`
/// 等字段不再翻译成规则,配了也照常转发(流式路径不留暗门)。
#[tokio::test]
async fn streaming_per_key_rate_limits_are_retired() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(ok_sse(), "text/event-stream"))
        .mount(&server)
        .await;
    let (app, dir) = build_app(
        "stream-rate-limit-retired",
        json!([provider_entry(&server.uri(), json!({}))]),
        json!([{
            "id": "k1", "key": "sk-user-1", "enabled": true,
            "limits": {"rpm": 1, "tpm": 1, "maxRequests": 1, "windowMs": 86400000}
        }]),
    )
    .await;
    for _ in 0..3 {
        let (status, text) =
            send_stream_with_key(app.clone(), quota_body("prov-test/m-test", 60)).await;
        assert_eq!(status, StatusCode::OK, "速率限制已下线,不应再拒绝: {text}");
    }
    assert_eq!(
        server.received_requests().await.unwrap().len(),
        3,
        "三发都应触达上游"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// 顺序断言:per-key 模型白名单判定**先于**额度判定(与 JSON 路径同序),
/// 且白名单拒绝**不消耗**额度(被拒时压根没走到 precheck)。
/// 额度 100 Token,单请求估算 = `max_tokens` = 60。
#[tokio::test]
async fn streaming_allowlist_check_precedes_quota_check() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(ok_sse(), "text/event-stream"))
        .mount(&server)
        .await;
    let (app, dir) = build_app(
        "stream-gate-order",
        json!([provider_entry(
            &server.uri(),
            json!({"models": ["m-test", "m-extra"]})
        )]),
        json!([{
            "id": "k1", "key": "sk-user-1", "enabled": true,
            "models": ["prov-test/m-test"],
            "limits": {"maxTokens": 100, "quotaWindowMs": 86400000}
        }]),
    )
    .await;
    // ① 越权模型 + 60 Token:报的必须是白名单而非额度。
    let (_, text) = send_stream_with_key(app.clone(), quota_body("prov-test/m-extra", 60)).await;
    let body = error_body(&text);
    assert_eq!(
        body["error"]["type"],
        json!("model_forbidden"),
        "白名单判定必须先于额度判定: {body}"
    );
    // ② 白名单内模型 + 60 Token:放行 —— 额度未被 ① 消耗(否则累计 120 > 100)。
    let (status, text) =
        send_stream_with_key(app.clone(), quota_body("prov-test/m-test", 60)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        text.contains(r#""content":"hi""#),
        "白名单拒绝不应消耗额度: {text}"
    );
    // ③ 再来 60 Token(累计 120 > 100)→ 这次才轮额度说话。
    let (status, text) = send_stream_with_key(app, quota_body("prov-test/m-test", 60)).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    let body = error_body(&text);
    assert_eq!(
        body["error"]["type"],
        json!("rate_limit_exceeded"),
        "额度用尽后应被额度门拒绝: {body}"
    );
    let _ = std::fs::remove_dir_all(dir);
}
