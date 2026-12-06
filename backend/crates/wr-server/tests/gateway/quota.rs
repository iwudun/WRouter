//! 20261129_01:路由密钥持久额度门集成测试(金额限额 / 「总共」Token)。
//!
//! 路径:真实转发 → 落库(rollup 同事务)→ 下一请求触发 `quota_gate`。
//! 覆盖:金额 402(USD 直通 / CNY ÷ 汇率)、「总共」Token 429、
//! 拒绝行 `end_reason=quota_exceeded`。

use axum::http::StatusCode;
use serde_json::{Value, json};
use wiremock::MockServer;
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::common::*;

/// 单价(USD/1M):in 1.25 / out 10;usage 100k+1k → 每请求 $0.135。
fn usd_prices() -> Value {
    json!({
        "m-test": {
            "currency": "USD",
            "inputPerMillion": 1.25,
            "outputPerMillion": 10.0,
            "cacheReadPerMillion": 0.125,
            "cacheWritePerMillion": 1.25,
        }
    })
}

fn usage_body() -> Value {
    let mut body = ok_chat();
    body["usage"] = json!({
        "prompt_tokens": 100_000,
        "completion_tokens": 1_000,
        "total_tokens": 101_000,
    });
    body
}

fn quota_key(limits: Value) -> Value {
    json!([{
        "id": "key-quota",
        "key": "sk-quota-test-key",
        "enabled": true,
        "name": "quota",
        "limits": limits,
    }])
}

/// 装配:provider(带价目)+ 密钥(带额度)+ cost 块。
async fn build_quota_app(
    tag: &str,
    upstream: &str,
    api_keys: Value,
    cost: Value,
) -> (axum::Router, std::path::PathBuf) {
    let data_dir = temp_dir(tag);
    write_config_payload(
        &data_dir,
        &json!({
            "version": 2,
            "Providers": json!([provider_entry(
                upstream,
                json!({"modelPrices": usd_prices()})
            )]),
            "APIKEYS": api_keys,
            "cost": cost,
        }),
    );
    let mut settings = test_settings();
    settings.data_dir = data_dir.clone();
    let settings = std::sync::Arc::new(settings);
    let source = std::sync::Arc::new(wr_infra::sqlite_config::SqliteConfigSource::new(
        &settings.data_dir,
    ));
    let store = std::sync::Arc::new(
        wr_infra::sqlite::SqliteStore::open(&data_dir)
            .await
            .unwrap(),
    );
    let deps = std::sync::Arc::new(wr_server::gateway::GatewayDeps::new(
        settings.clone(),
        source,
        store,
    ));
    let app = wr_server::gateway_router(settings, deps);
    (app, data_dir)
}

/// 轮询等落库行数达到 `expected`(成功行与 rollup 同事务,行可见即
/// 额度门可读)。
async fn wait_log_count(dir: &std::path::Path, expected: usize) {
    use wr_app::ports::RequestLogStore as _;
    let store = wr_infra::sqlite::SqliteStore::open(dir).await.unwrap();
    let mut rows: Vec<Value> = Vec::new();
    for _ in 0..80 {
        rows = store.list_request_logs(50).await.unwrap();
        if rows.len() >= expected {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    store.close().await;
    assert!(
        rows.len() >= expected,
        "日志行应落库 ≥{expected},实际 {}",
        rows.len()
    );
}

/// 轮询等一条 `stream_end_reason=quota_exceeded` 的拒绝行落库(拒绝
/// 响应先于日志 drain 返回,不能同步假设已可见)。
async fn wait_rejected_row(dir: &std::path::Path) -> Value {
    use wr_app::ports::RequestLogStore as _;
    let store = wr_infra::sqlite::SqliteStore::open(dir).await.unwrap();
    let mut found: Option<Value> = None;
    for _ in 0..80 {
        let rows = store.list_request_logs(50).await.unwrap();
        if let Some(row) = rows
            .iter()
            .find(|row| row["stream_end_reason"] == json!("quota_exceeded"))
        {
            found = Some(row.clone());
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    store.close().await;
    found.expect("拒绝行应带 stream_end_reason=quota_exceeded")
}

async fn send_with_key(
    app: axum::Router,
    body: Value,
) -> (StatusCode, Value, axum::http::HeaderMap) {
    send_json_no_auth(
        app,
        "/v1/chat/completions",
        body,
        &[("x-api-key", "sk-quota-test-key")],
    )
    .await
}

/// 金额限额(USD 直通):$0.2 窗口,每请求 $0.135 → 前两笔放行,第三笔 402。
#[tokio::test]
async fn cost_quota_rejects_after_accumulated_usd_exceeds_limit() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(usage_body()))
        .mount(&server)
        .await;
    let (app, dir) = build_quota_app(
        "quota-cost-usd",
        &server.uri(),
        quota_key(json!({"maxCost": 0.2, "maxCostCurrency": "USD", "quotaWindowMs": 86_400_000})),
        json!({}),
    )
    .await;
    let body =
        json!({"model": "prov-test/m-test", "messages": [{"role": "user", "content": "hi"}]});

    let (status, _, _) = send_with_key(app.clone(), body.clone()).await;
    assert_eq!(status, StatusCode::OK);
    wait_log_count(&dir, 1).await;

    let (status, _, _) = send_with_key(app.clone(), body.clone()).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "第二笔 used=$0.135 仍低于 $0.2,放行"
    );
    wait_log_count(&dir, 2).await;

    let (status, payload, _) = send_with_key(app, body).await;
    assert_eq!(status, StatusCode::PAYMENT_REQUIRED);
    assert_eq!(payload["error"]["code"], json!("budget_exceeded"));
    // 拒绝行落库:stream_end_reason=quota_exceeded,details 带 metric=cost
    let rejected = wait_rejected_row(&dir).await;
    assert_eq!(rejected["quota"]["metric"], json!("cost"));
    assert_eq!(rejected["quota"]["configuredCurrency"], json!("USD"));
}

/// 金额限额(CNY):¥0.35 ÷ 7.2 ≈ $0.0486 < 单笔 $0.135 → 第二笔 402。
#[tokio::test]
async fn cost_quota_converts_cny_limit_by_rate() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(usage_body()))
        .mount(&server)
        .await;
    let (app, dir) = build_quota_app(
        "quota-cost-cny",
        &server.uri(),
        quota_key(json!({"maxCost": 0.35, "quotaWindowMs": 86_400_000})),
        json!({"usdCnyRate": 7.2}),
    )
    .await;
    let body =
        json!({"model": "prov-test/m-test", "messages": [{"role": "user", "content": "hi"}]});

    let (status, _, _) = send_with_key(app.clone(), body.clone()).await;
    assert_eq!(status, StatusCode::OK);
    wait_log_count(&dir, 1).await;

    let (status, payload, _) = send_with_key(app, body).await;
    assert_eq!(status, StatusCode::PAYMENT_REQUIRED);
    assert_eq!(payload["error"]["code"], json!("budget_exceeded"));
}

/// 「总共」Token:quotaLifetime + maxTokens=50,单笔实际 101_000 →
/// 第二笔 429(metric=total,lifetime)。首笔放行同时证明内存估算
/// 预扣已被跳过(quotaLifetime 不产生 tpm 规则)。
#[tokio::test]
async fn lifetime_token_quota_rejects_on_actual_tokens() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(usage_body()))
        .mount(&server)
        .await;
    let (app, dir) = build_quota_app(
        "quota-lifetime-tokens",
        &server.uri(),
        quota_key(json!({"maxTokens": 50, "quotaLifetime": true})),
        json!({}),
    )
    .await;
    let body =
        json!({"model": "prov-test/m-test", "messages": [{"role": "user", "content": "hi"}]});

    let (status, _, _) = send_with_key(app.clone(), body.clone()).await;
    assert_eq!(status, StatusCode::OK, "首笔放行(quotaLifetime 无内存预扣)");
    wait_log_count(&dir, 1).await;

    let (status, payload, _) = send_with_key(app, body).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(payload["error"]["code"], json!("rate_limit_exceeded"));

    let rejected = wait_rejected_row(&dir).await;
    assert_eq!(rejected["quota"]["metric"], json!("total"));
    assert_eq!(rejected["quota"]["lifetime"], json!(true));
}

/// 快路径:未配 maxCost/quotaLifetime 的密钥多次请求不受持久门影响
/// (无拒绝行;窗口化 Token 才有内存预扣,这里连 Token 也没配)。
/// 夹具故意配 `rpm: 1` —— 按密钥的速率限制已于 2026-12-05 下线,连发
/// 三次也不该被 429。
#[tokio::test]
async fn keys_without_quota_fields_pass_repeatedly() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(usage_body()))
        .mount(&server)
        .await;
    let (app, dir) = build_quota_app(
        "quota-fast-path",
        &server.uri(),
        quota_key(json!({"rpm": 1})),
        json!({}),
    )
    .await;
    let body =
        json!({"model": "prov-test/m-test", "messages": [{"role": "user", "content": "hi"}]});
    for _ in 0..3 {
        let (status, _, _) = send_with_key(app.clone(), body.clone()).await;
        assert_eq!(status, StatusCode::OK);
    }
    wait_log_count(&dir, 3).await;
    use wr_app::ports::RequestLogStore as _;
    let store = wr_infra::sqlite::SqliteStore::open(&dir).await.unwrap();
    let rows = store.list_request_logs(10).await.unwrap();
    store.close().await;
    assert!(
        !rows
            .iter()
            .any(|row| row["stream_end_reason"] == json!("quota_exceeded")),
        "无额度字段不应有拒绝行"
    );
}
