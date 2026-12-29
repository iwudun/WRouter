//! 全局 IP 黑名单（`security.blockedIps`）与密钥 IP 白名单集成测试。

use super::*;
use std::sync::Arc;

#[tokio::test]
async fn blocked_ip_rejected_before_auth_and_hot_reload_after_config_change() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(ok_chat()))
        .mount(&server)
        .await;
    let dir = temp_dir("ip-block");
    let base_payload = |blocked: Option<Value>| {
        let mut payload = json!({
            "version": 2,
            "Providers": [provider_entry(&server.uri(), json!({}))],
            "APIKEYS": [{"key": "sk-test-1", "enabled": true, "name": "t"}],
        });
        if let Some(blocked) = blocked {
            payload["security"] = json!({"blockedIps": blocked});
        }
        payload
    };
    write_config_payload(&dir, &base_payload(Some(json!(["192.168.1.50"]))));
    let mut settings = test_settings();
    settings.data_dir = dir.clone();
    let settings = Arc::new(settings);
    let source = Arc::new(wr_infra::sqlite_config::SqliteConfigSource::new(
        &settings.data_dir,
    ));
    let store = Arc::new(wr_infra::sqlite::SqliteStore::open(&dir).await.unwrap());
    let deps = Arc::new(wr_server::gateway::GatewayDeps::new(
        settings.clone(),
        source,
        store,
    ));
    let app = wr_server::gateway_router(settings, deps.clone());

    let chat_request = |peer: &str| {
        attach_peer(
            Request::builder()
                .method("POST")
                .uri("/v1/chat/completions")
                .header("content-type", "application/json")
                .header("x-api-key", "sk-test-1")
                .body(Body::from(json!({"model": "prov-test/m-test"}).to_string()))
                .unwrap(),
            peer,
        )
    };

    // 黑名单命中：读 body / 认证之前 403，不触达上游。
    let response = app
        .clone()
        .oneshot(chat_request("192.168.1.50:43100"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let body: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(body["error"]["type"], json!("ip_blocked"));
    assert_eq!(server.received_requests().await.unwrap().len(), 0);

    // 未命中黑名单的同密钥请求放行。
    let response = app
        .clone()
        .oneshot(chat_request("10.0.0.8:43100"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    // 保存配置后（persist + invalidate_snapshot）黑名单立即失效。
    write_config_payload(&dir, &base_payload(None));
    deps.invalidate_snapshot().await;
    let response = app
        .clone()
        .oneshot(chat_request("192.168.1.50:43100"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn allowed_ips_key_restricts_peer_ip_and_records_caller_ip() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(ok_chat()))
        .mount(&server)
        .await;
    let (app, dir) = build_app(
        "allowed-ips",
        json!([provider_entry(&server.uri(), json!({}))]),
        json!([{
            "key": "sk-cidr",
            "enabled": true,
            "name": "CIDR",
            "allowedIps": ["10.118.0.0/16", "192.168.1.7"]
        }]),
    )
    .await;

    let (status, body, _) = send_json_no_auth_from(
        app.clone(),
        Some("10.118.9.9:43100"),
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test"}),
        &[("x-api-key", "sk-cidr"), ("x-request-id", "req-ip-ok")],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body, _) = send_json_no_auth_from(
        app.clone(),
        Some("10.119.0.1:43100"),
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test"}),
        &[("x-api-key", "sk-cidr"), ("x-request-id", "req-ip-denied")],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        body["error"]["message"],
        json!("API key is not allowed from this IP address.")
    );

    // 缺少连接对端地址：白名单 fail-closed。
    let (status, _, _) = send_json_no_auth(
        app.clone(),
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test"}),
        &[("x-api-key", "sk-cidr")],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 审计行记录调用方 IP 与拒绝原因。
    use wr_app::ports::RequestLogStore as _;
    let store = wr_infra::sqlite::SqliteStore::open(&dir).await.unwrap();
    let mut found = None;
    for _ in 0..120 {
        let page = store
            .query_request_logs(&json!({"page": 1, "pageSize": 25, "status": "all"}), &[])
            .await
            .unwrap();
        if let Some(item) = page["items"].as_array().and_then(|items| {
            items
                .iter()
                .find(|item| item["requestId"] == json!("req-ip-denied"))
                .cloned()
        }) {
            found = Some(item);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let denied = found.expect("拒绝审计行应落库");
    assert_eq!(denied["endReason"], json!("source_forbidden"));
    assert_eq!(denied["callerIp"], json!("10.119.0.1"));
    store.close().await;
    let _ = std::fs::remove_dir_all(dir);
}
