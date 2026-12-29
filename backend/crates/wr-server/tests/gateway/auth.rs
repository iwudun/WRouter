//! 认证

use super::*;

// ---------------------------------------------------------------------------
// 认证
// ---------------------------------------------------------------------------

#[tokio::test]
async fn auth_missing_credentials_rejected_with_401() {
    let server = MockServer::start().await;
    let (app, dir) = build_app(
        "auth-missing",
        json!([provider_entry(&server.uri(), json!({}))]),
        json!([{"key": "sk-test-1", "enabled": true, "name": "t"}]),
    )
    .await;
    let (status, body, headers) = send_json_no_auth(
        app,
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test"}),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["type"], json!("authentication_error"));
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("Missing credentials")
    );
    // x-wrouter-request-id header 存在(UUID)。
    assert!(headers.get("x-wrouter-request-id").is_some());
    // mock 未被命中。
    assert_eq!(server.received_requests().await.unwrap().len(), 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn auth_invalid_key_rejected_and_valid_key_forwarded() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(ok_chat()))
        .mount(&server)
        .await;
    let (app, dir) = build_app(
        "auth-valid",
        json!([provider_entry(&server.uri(), json!({}))]),
        json!([{"key": "sk-test-1", "enabled": true, "name": "t"}]),
    )
    .await;
    let (status, body, _) = send_json(
        app.clone(),
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test"}),
        &[("Authorization", "Bearer sk-wrong")],
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["message"], json!("Invalid API key."));

    let (status, body, _) = send_json(
        app.clone(),
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test"}),
        &[("x-api-key", "sk-test-1")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["choices"][0]["message"]["content"], json!("hello"));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn auth_disabled_key_is_403_and_empty_registry_requires_key() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(ok_chat()))
        .mount(&server)
        .await;
    let (app, dir) = build_app(
        "auth-disabled",
        json!([provider_entry(&server.uri(), json!({}))]),
        json!([{"key": "sk-off", "enabled": false}]),
    )
    .await;
    let (status, body, _) = send_json_no_auth(
        app.clone(),
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test"}),
        &[("Authorization", "Bearer sk-off")],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"]["message"], json!("API key is disabled."));

    // 禁用 key 占住注册表 → 匿名仍拒绝。
    let (status, _, _) = send_json_no_auth(
        app.clone(),
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test"}),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // 管理 token 仅回环放行(internal)；外部来源一律 403。
    let (status, _, _) = send_json_no_auth_from(
        app.clone(),
        Some(LOCAL_PEER),
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test"}),
        &[("Authorization", "Bearer test-token")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body, _) = send_json_no_auth_from(
        app.clone(),
        Some(EXTERNAL_PEER),
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test"}),
        &[("Authorization", "Bearer test-token")],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        body["error"]["message"],
        json!("Management token is restricted to local requests.")
    );

    // dev-open 已移除:无任何 key 配置 + 匿名 → 401(不再放行)。
    let (app2, dir2) = build_app(
        "auth-empty-registry",
        json!([provider_entry(&server.uri(), json!({}))]),
        json!([]),
    )
    .await;
    let (status, body, _) = send_json_no_auth(
        app2,
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test"}),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("Missing credentials")
    );
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(dir2);
}

// ---------------------------------------------------------------------------
// 请求来源区分与密钥来源限制（20261226_01）
// ---------------------------------------------------------------------------

const LOCAL_PEER: &str = "127.0.0.1:43100";
const EXTERNAL_PEER: &str = "192.168.1.50:43100";

async fn wait_log_entry(dir: &std::path::Path, request_id: &str) -> Value {
    use wr_app::ports::RequestLogStore as _;
    let store = wr_infra::sqlite::SqliteStore::open(dir).await.unwrap();
    let filter = json!({"page": 1, "pageSize": 50, "status": "all"});
    for _ in 0..120 {
        let page = store.query_request_logs(&filter, &[]).await.unwrap();
        if let Some(item) = page["items"].as_array().and_then(|items| {
            items
                .iter()
                .find(|item| item["requestId"] == json!(request_id))
                .cloned()
        }) {
            store.close().await;
            return item;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    store.close().await;
    panic!("request log {request_id} not found");
}

#[tokio::test]
async fn request_source_is_logged_for_local_and_external_requests() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(ok_chat()))
        .mount(&server)
        .await;
    let (app, dir) = build_app(
        "source-log",
        json!([provider_entry(&server.uri(), json!({}))]),
        json!([{"key": "sk-test-1", "enabled": true, "name": "t"}]),
    )
    .await;

    let (status, _, _) = send_json_no_auth_from(
        app.clone(),
        Some(LOCAL_PEER),
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test"}),
        &[
            ("x-api-key", "sk-test-1"),
            ("x-request-id", "req-source-local"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let local = wait_log_entry(&dir, "req-source-local").await;
    assert_eq!(local["requestSource"], json!("local"));

    let (status, _, _) = send_json_no_auth_from(
        app.clone(),
        Some(EXTERNAL_PEER),
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test"}),
        &[
            ("x-api-key", "sk-test-1"),
            ("x-request-id", "req-source-external"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let external = wait_log_entry(&dir, "req-source-external").await;
    assert_eq!(external["requestSource"], json!("external"));
    assert_eq!(local["callerIp"], json!("127.0.0.1"));
    assert_eq!(external["callerIp"], json!("192.168.1.50"));

    // 原始 payload 键名 request_source。
    use wr_app::ports::RequestLogStore as _;
    let store = wr_infra::sqlite::SqliteStore::open(&dir).await.unwrap();
    let rows = store.list_request_logs(10).await.unwrap();
    let local_raw = rows
        .iter()
        .find(|row| row["request_id"] == json!("req-source-local"))
        .expect("local raw row");
    assert_eq!(local_raw["request_source"], json!("local"));
    assert_eq!(local_raw["caller_ip"], json!("127.0.0.1"));
    let external_raw = rows
        .iter()
        .find(|row| row["request_id"] == json!("req-source-external"))
        .expect("external raw row");
    assert_eq!(external_raw["request_source"], json!("external"));
    assert_eq!(external_raw["caller_ip"], json!("192.168.1.50"));
    store.close().await;
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn allowed_source_key_rejects_wrong_source_with_403_and_audit_row() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(ok_chat()))
        .mount(&server)
        .await;
    let (app, dir) = build_app(
        "source-restrict",
        json!([provider_entry(&server.uri(), json!({}))]),
        json!([
            {"key": "sk-local", "enabled": true, "name": "Local", "allowedSource": "local"},
            {"key": "sk-external", "enabled": true, "name": "External", "allowedSource": "external"},
            {"key": "sk-all", "enabled": true, "name": "All"}
        ]),
    )
    .await;

    // 仅本地密钥：外部来源被拒，不触达上游；审计行带来源与独立 end_reason。
    let (status, body, _) = send_json_no_auth_from(
        app.clone(),
        Some(EXTERNAL_PEER),
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test"}),
        &[
            ("x-api-key", "sk-local"),
            ("x-request-id", "req-local-denied"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        body["error"]["message"],
        json!("API key is restricted to local requests.")
    );
    assert_eq!(server.received_requests().await.unwrap().len(), 0);
    let denied = wait_log_entry(&dir, "req-local-denied").await;
    assert_eq!(denied["statusCode"], json!(403));
    assert_eq!(denied["status"], json!("failed"));
    assert_eq!(denied["endReason"], json!("source_forbidden"));
    assert_eq!(denied["requestSource"], json!("external"));
    assert_eq!(denied["callerIp"], json!("192.168.1.50"));
    assert_eq!(
        denied["error"],
        json!("API key is restricted to local requests.")
    );

    // 本地放行。
    let (status, _, _) = send_json_no_auth_from(
        app.clone(),
        Some(LOCAL_PEER),
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test"}),
        &[("x-api-key", "sk-local"), ("x-request-id", "req-local-ok")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // 仅外部密钥：本地被拒、外部放行。
    let (status, body, _) = send_json_no_auth_from(
        app.clone(),
        Some(LOCAL_PEER),
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test"}),
        &[("x-api-key", "sk-external"), ("x-request-id", "req-external-denied")],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        body["error"]["message"],
        json!("API key is restricted to external requests.")
    );
    let (status, _, _) = send_json_no_auth_from(
        app.clone(),
        Some(EXTERNAL_PEER),
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test"}),
        &[("x-api-key", "sk-external"), ("x-request-id", "req-external-ok")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // 未配置 allowedSource = 全部来源。
    for peer in [LOCAL_PEER, EXTERNAL_PEER] {
        let (status, _, _) = send_json_no_auth_from(
            app.clone(),
            Some(peer),
            "/v1/chat/completions",
            json!({"model": "prov-test/m-test"}),
            &[("x-api-key", "sk-all")],
        )
        .await;
        assert_eq!(status, StatusCode::OK, "peer={peer}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn models_endpoint_honors_source_restriction() {
    let server = MockServer::start().await;
    let (app, dir) = build_app(
        "source-models",
        json!([provider_entry(&server.uri(), json!({}))]),
        json!([{"key": "sk-local", "enabled": true, "name": "Local", "allowedSource": "local"}]),
    )
    .await;
    let status_from = |peer: &'static str| {
        let app = app.clone();
        async move {
            let mut request = Request::builder()
                .method("GET")
                .uri("/v1/models")
                .header("x-api-key", "sk-local")
                .body(Body::empty())
                .unwrap();
            let addr: std::net::SocketAddr = peer.parse().unwrap();
            request
                .extensions_mut()
                .insert(axum::extract::ConnectInfo(addr));
            app.oneshot(request).await.unwrap().status()
        }
    };
    assert_eq!(status_from(EXTERNAL_PEER).await, StatusCode::FORBIDDEN);
    assert_eq!(status_from(LOCAL_PEER).await, StatusCode::OK);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn inflight_row_carries_request_source() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(ok_chat())
                .set_delay(std::time::Duration::from_millis(300)),
        )
        .mount(&server)
        .await;
    let (app, dir, deps) = build_app_with_deps(
        "source-inflight",
        json!([provider_entry(&server.uri(), json!({}))]),
        json!([{"key": "sk-test-1", "enabled": true, "name": "t"}]),
        json!([]),
    )
    .await;
    let mut request = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header("content-type", "application/json")
        .header("x-api-key", "sk-test-1")
        .header("x-request-id", "req-inflight-source")
        .body(Body::from(json!({"model": "prov-test/m-test"}).to_string()))
        .unwrap();
    let addr: std::net::SocketAddr = LOCAL_PEER.parse().unwrap();
    request
        .extensions_mut()
        .insert(axum::extract::ConnectInfo(addr));
    let handle = tokio::spawn(async move { app.oneshot(request).await.unwrap().status() });
    let mut found = None;
    for _ in 0..80 {
        if let Some(row) = deps
            .in_flight_rows()
            .into_iter()
            .find(|row| row["requestId"] == json!("req-inflight-source"))
        {
            found = Some(row);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let row = found.expect("在途行应出现");
    assert_eq!(row["requestSource"], json!("local"));
    assert_eq!(row["callerIp"], json!("127.0.0.1"));
    assert_eq!(handle.await.unwrap(), StatusCode::OK);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn call_log_filters_by_source_and_stream() {
    let server = MockServer::start().await;
    let sse = concat!(
        "data: {\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"created\":1,\"model\":\"m-test\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"hi\"},\"finish_reason\":null}]}\n\n",
        "data: [DONE]\n\n",
    );
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(wiremock::matchers::body_partial_json(
            json!({"stream": true}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_raw(sse, "text/event-stream"))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(ok_chat()))
        .mount(&server)
        .await;
    let (app, dir) = build_app(
        "source-stream-filters",
        json!([provider_entry(&server.uri(), json!({}))]),
        json!([{"key": "sk-test-1", "enabled": true, "name": "t"}]),
    )
    .await;

    // 非流式 + 本机（回环）。
    let (status, _, _) = send_json_no_auth_from(
        app.clone(),
        Some(LOCAL_PEER),
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test"}),
        &[
            ("x-api-key", "sk-test-1"),
            ("x-request-id", "req-filter-json"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // 流式 + 外部（无 ConnectInfo 的既有 helper 按 external fail-closed）。
    let (status, _) = send_stream(app.clone(), "prov-test/m-test", "sk-test-1").await;
    assert_eq!(status, StatusCode::OK);

    use wr_app::ports::RequestLogStore as _;
    let store = wr_infra::sqlite::SqliteStore::open(&dir).await.unwrap();
    let mut ready = false;
    for _ in 0..120 {
        let page = store
            .query_request_logs(&json!({"page": 1, "pageSize": 25}), &[])
            .await
            .unwrap();
        if page["total"].as_i64().unwrap_or(0) >= 2 {
            ready = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert!(ready, "两条日志应落库");

    let page = store
        .query_request_logs(&json!({"page": 1, "pageSize": 25, "source": "local"}), &[])
        .await
        .unwrap();
    assert_eq!(page["total"], json!(1));
    assert_eq!(page["items"][0]["requestSource"], json!("local"));
    assert_eq!(page["items"][0]["isStream"], json!(false));
    assert_eq!(page["statusCounts"]["all"], json!(1), "计数跟随其他筛选");

    let page = store
        .query_request_logs(&json!({"page": 1, "pageSize": 25, "source": "external"}), &[])
        .await
        .unwrap();
    assert_eq!(page["total"], json!(1));
    assert_eq!(page["items"][0]["requestSource"], json!("external"));
    assert_eq!(page["items"][0]["isStream"], json!(true));

    let page = store
        .query_request_logs(&json!({"page": 1, "pageSize": 25, "stream": true}), &[])
        .await
        .unwrap();
    assert_eq!(page["total"], json!(1));
    assert_eq!(page["items"][0]["requestSource"], json!("external"));

    let page = store
        .query_request_logs(&json!({"page": 1, "pageSize": 25, "stream": false}), &[])
        .await
        .unwrap();
    assert_eq!(page["total"], json!(1));
    assert_eq!(page["items"][0]["requestSource"], json!("local"));

    let page = store
        .query_request_logs(
            &json!({"page": 1, "pageSize": 25, "source": "external", "stream": false}),
            &[],
        )
        .await
        .unwrap();
    assert_eq!(page["total"], json!(0));
    assert_eq!(page["statusCounts"]["all"], json!(0));
    store.close().await;
    let _ = std::fs::remove_dir_all(dir);
}
