//! 20261126_01 P1:计费口径集成测试(方案 §9 P1 验收的可自动化部分)。
//!
//! 覆盖:OpenAI 含缓存 / Anthropic 互斥 / 跨协议两向 / Gemini 原生
//! 非流式(R13,usageMetadata)/ 未定价标记 / billing 兜底 / 流式尾随
//! usage;金额与 `costSource` / `costUnpriced` / `costBreakdown` 三键
//! 断言读自落库 payload。

use axum::http::StatusCode;
use serde_json::{Value, json};
use wiremock::MockServer;
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::common::*;

/// 四价 USD 基准价目(方案 §4.6:P_in=1.25 / P_out=10 / P_cr=0.125 / P_cw=1.25)。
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

fn openai_usage_body() -> Value {
    let mut body = ok_chat();
    body["usage"] = json!({
        "prompt_tokens": 100_000,
        "completion_tokens": 1_000,
        "total_tokens": 101_000,
        "prompt_tokens_details": {"cached_tokens": 80_000},
    });
    body
}

fn anthropic_message_body() -> Value {
    json!({
        "id": "msg_1",
        "type": "message",
        "role": "assistant",
        "model": "m-test",
        "content": [{"type": "text", "text": "hello"}],
        "stop_reason": "end_turn",
        "usage": {
            "input_tokens": 20_000,
            "output_tokens": 1_000,
            "cache_read_input_tokens": 80_000,
            "cache_creation_input_tokens": 10_000,
        },
    })
}

/// 带 `cost` 全局块的装配(模型价目/汇率走配置播种)。
pub(super) async fn build_app_with_cost(
    tag: &str,
    providers: Value,
    cost: Value,
) -> (axum::Router, std::path::PathBuf) {
    let data_dir = temp_dir(tag);
    write_config_payload(
        &data_dir,
        &json!({
            "version": 2,
            "Providers": providers,
            "APIKEYS": json!([{"key": "sk-test-1", "enabled": true, "name": "t"}]),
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

/// 等首条日志行落库并断言成本字段;返回整行 payload。
async fn wait_log_row(dir: &std::path::Path) -> Value {
    use wr_app::ports::RequestLogStore as _;
    let store = wr_infra::sqlite::SqliteStore::open(dir).await.unwrap();
    let mut row: Option<Value> = None;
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
    let row = row.expect("成功请求的日志行必须落库");
    store.close().await;
    row
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn assert_cost(row: &Value, usd: f64, source: &str) {
    assert_eq!(
        row["cost_usd"],
        json!(usd),
        "cost_usd 不符: {usd} vs {}",
        row["cost_usd"]
    );
    assert_eq!(row["costSource"], json!(source));
    if source == "none" {
        assert_eq!(row["costUnpriced"], json!(true));
    } else {
        assert!(
            row.get("costUnpriced").is_none(),
            "已定价行不写 costUnpriced"
        );
        // 四项小计相加 == 该行成本(P2 验收 8 的口径)。
        let breakdown = &row["costBreakdown"];
        let sum = breakdown["inputUsd"].as_f64().unwrap()
            + breakdown["outputUsd"].as_f64().unwrap()
            + breakdown["cacheReadUsd"].as_f64().unwrap()
            + breakdown["cacheWriteUsd"].as_f64().unwrap();
        assert!(
            close(sum, usd),
            "costBreakdown 小计 {sum} 应等于 cost_usd {usd}: {breakdown}"
        );
    }
}

/// P1 验收 1:OpenAI 含缓存语义 + 四价 → $0.045(缓存读只计一次)。
#[tokio::test]
async fn non_stream_openai_inclusive_cache_costs_cache_read_once() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_usage_body()))
        .mount(&server)
        .await;
    let (app, dir) = build_app_with_cost(
        "cost-openai-inclusive",
        json!([provider_entry(
            &server.uri(),
            json!({"modelPrices": usd_prices()})
        )]),
        json!({}),
    )
    .await;
    let (status, _, _) = send_json(
        app,
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test", "messages": [{"role": "user", "content": "hi"}]}),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let row = wait_log_row(&dir).await;
    assert_cost(&row, 0.045, "model");
    let breakdown = &row["costBreakdown"];
    assert_eq!(breakdown["billableInputTokens"], json!(20_000));
    assert_eq!(breakdown["cacheInInput"], json!(true));
    assert_eq!(breakdown["priceCurrency"], json!("USD"));
    assert!((breakdown["unitPrices"]["input"].as_f64().unwrap() - 1.25).abs() < 1e-9);
    assert!((breakdown["unitPrices"]["cacheRead"].as_f64().unwrap() - 0.125).abs() < 1e-9);
    let _ = std::fs::remove_dir_all(dir);
}

/// P1 验收 2:Anthropic 互斥语义(同协议透传)→ $0.0575(缓存写计入)。
#[tokio::test]
async fn non_stream_anthropic_exclusive_cache_counts_cache_write() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(anthropic_message_body()))
        .mount(&server)
        .await;
    let (app, dir) = build_app_with_cost(
        "cost-anthropic-exclusive",
        json!([provider_entry(
            &server.uri(),
            json!({"protocol": "anthropic", "modelPrices": usd_prices()})
        )]),
        json!({}),
    )
    .await;
    let (status, _, _) = send_json(
        app,
        "/v1/messages",
        json!({
            "model": "prov-test/m-test",
            "max_tokens": 64,
            "messages": [{"role": "user", "content": "hi"}],
        }),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let row = wait_log_row(&dir).await;
    assert_cost(&row, 0.0575, "model");
    assert_eq!(row["cache_read_tokens"], json!(80_000));
    assert_eq!(row["cache_write_tokens"], json!(10_000));
    let _ = std::fs::remove_dir_all(dir);
}

/// P1 验收 3a:Anthropic 上游 → OpenAI 客户端(跨协议):$0.0575。
/// 旧实现按转换后 body 的键名推断会把输入扣成 0 且丢缓存写($0.02)。
#[tokio::test]
async fn cross_protocol_anthropic_upstream_openai_client() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(anthropic_message_body()))
        .mount(&server)
        .await;
    let (app, dir) = build_app_with_cost(
        "cost-cross-a2o",
        json!([provider_entry(
            &server.uri(),
            json!({"protocol": "anthropic", "modelPrices": usd_prices()})
        )]),
        json!({}),
    )
    .await;
    let (status, _, _) = send_json(
        app,
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test", "messages": [{"role": "user", "content": "hi"}]}),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let row = wait_log_row(&dir).await;
    assert_cost(&row, 0.0575, "model");
    // token 列取上游语义:缓存写不再是 0(D10)。
    assert_eq!(row["cache_write_tokens"], json!(10_000));
    assert_eq!(row["input_tokens"], json!(20_000));
    let _ = std::fs::remove_dir_all(dir);
}

/// P1 验收 3b:OpenAI 上游 → Anthropic 客户端(跨协议):$0.045。
/// 旧实现按转换后键名把缓存读算两次($0.145)。
#[tokio::test]
async fn cross_protocol_openai_upstream_anthropic_client() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_usage_body()))
        .mount(&server)
        .await;
    let (app, dir) = build_app_with_cost(
        "cost-cross-o2a",
        json!([provider_entry(
            &server.uri(),
            json!({"modelPrices": usd_prices()})
        )]),
        json!({}),
    )
    .await;
    let (status, _, _) = send_json(
        app,
        "/v1/messages",
        json!({
            "model": "prov-test/m-test",
            "max_tokens": 64,
            "messages": [{"role": "user", "content": "hi"}],
        }),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let row = wait_log_row(&dir).await;
    assert_cost(&row, 0.045, "model");
    let _ = std::fs::remove_dir_all(dir);
}

/// P1 验收 10(R13):Gemini 原生非流式,用量在顶层 `usageMetadata`,
/// thoughts 并入计费输出;cost 非零。
#[tokio::test]
async fn gemini_native_non_stream_reads_usage_metadata() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/models/m-test:generateContent"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "candidates": [{
                "content": {"parts": [{"text": "hello"}], "role": "model"},
                "finishReason": "STOP",
            }],
            "usageMetadata": {
                "promptTokenCount": 100_000,
                "candidatesTokenCount": 1_000,
                "thoughtsTokenCount": 8_000,
                "cachedContentTokenCount": 80_000,
                "totalTokenCount": 109_000,
            },
        })))
        .mount(&server)
        .await;
    let (app, dir) = build_app_with_cost(
        "cost-gemini-native",
        json!([provider_entry(
            &server.uri(),
            json!({"protocol": "gemini", "modelPrices": usd_prices()})
        )]),
        json!({}),
    )
    .await;
    let (status, _, _) = send_json(
        app,
        "/v1beta/models/prov-test/m-test:generateContent",
        json!({"contents": [{"role": "user", "parts": [{"text": "hi"}]}]}),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let row = wait_log_row(&dir).await;
    // promptTokenCount 含缓存:计费输入 20000;缓存读 80000×0.125;
    // 计费输出 (1000+8000)×10 → 0.025+0.01+0.09 = $0.125。
    assert_cost(&row, 0.125, "model");
    assert_eq!(row["input_tokens"], json!(100_000));
    assert_eq!(row["reasoning_tokens"], json!(8_000));
    let breakdown = &row["costBreakdown"];
    assert_eq!(breakdown["billableOutputTokens"], json!(9_000));
    assert!((breakdown["outputUsd"].as_f64().unwrap() - 0.09).abs() < 1e-9);
    let _ = std::fs::remove_dir_all(dir);
}

/// P1 验收 8:未配价 → cost_usd=0、costSource=none、costUnpriced=true。
#[tokio::test]
async fn unpriced_request_is_marked() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_usage_body()))
        .mount(&server)
        .await;
    let (app, dir) = build_app_with_cost(
        "cost-unpriced",
        json!([provider_entry(&server.uri(), json!({}))]),
        json!({}),
    )
    .await;
    let (status, _, _) = send_json(
        app,
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test", "messages": [{"role": "user", "content": "hi"}]}),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let row = wait_log_row(&dir).await;
    assert_cost(&row, 0.0, "none");
    let _ = std::fs::remove_dir_all(dir);
}

/// billing 兜底:costSource=billing,恒 USD;零缓存行金额与旧公式一致。
#[tokio::test]
async fn billing_fallback_is_marked_and_prices_like_legacy() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_usage_body()))
        .mount(&server)
        .await;
    let (app, dir) = build_app_with_cost(
        "cost-billing-fallback",
        json!([provider_entry(
            &server.uri(),
            json!({"billing": {"input_per_million": 1.25, "output_per_million": 10.0}})
        )]),
        json!({}),
    )
    .await;
    let (status, _, _) = send_json(
        app,
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test", "messages": [{"role": "user", "content": "hi"}]}),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let row = wait_log_row(&dir).await;
    // 含缓存语义 + 缓存价回退 input 价 → 与旧公式逐位一致($0.135)。
    assert_cost(&row, 0.135, "billing");
    let _ = std::fs::remove_dir_all(dir);
}

/// P1 验收 3(流式):SSE 尾随 usage 含缓存 → 同额 $0.045。
#[tokio::test]
async fn streaming_trailing_usage_with_cache_is_priced() {
    let server = MockServer::start().await;
    let sse = concat!(
        "data: {\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"created\":1,\"model\":\"m-test\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"hi\"},\"finish_reason\":null}]}\n\n",
        "data: {\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"created\":1,\"model\":\"m-test\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
        "data: {\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"created\":1,\"model\":\"m-test\",\"choices\":[],\"usage\":{\"prompt_tokens\":100000,\"completion_tokens\":1000,\"total_tokens\":101000,\"prompt_tokens_details\":{\"cached_tokens\":80000}}}\n\n",
        "data: [DONE]\n\n",
    );
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(sse, "text/event-stream"))
        .mount(&server)
        .await;
    let (app, dir) = build_app_with_cost(
        "cost-stream-cache",
        json!([provider_entry(
            &server.uri(),
            json!({"modelPrices": usd_prices()})
        )]),
        json!({}),
    )
    .await;
    let (status, _, text) = send_stream_body(
        app,
        json!({
            "model": "prov-test/m-test",
            "messages": [{"role": "user", "content": "hi"}],
            "stream": true,
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains("[DONE]"), "{text}");
    let row = wait_log_row(&dir).await;
    assert_cost(&row, 0.045, "model");
    let _ = std::fs::remove_dir_all(dir);
}

/// CNY 录入按写入时汇率折 USD(P1 验收 6)。
#[tokio::test]
async fn cny_pricing_converts_via_configured_rate() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_usage_body()))
        .mount(&server)
        .await;
    let (app, dir) = build_app_with_cost(
        "cost-cny-rate",
        json!([provider_entry(
            &server.uri(),
            json!({
                "modelPrices": {
                    "m-test": {
                        "currency": "CNY",
                        "inputPerMillion": 9.0,
                        "outputPerMillion": 72.0,
                        "cacheReadPerMillion": 0.9,
                        "cacheWritePerMillion": 9.0,
                    }
                }
            })
        )]),
        json!({"usdCnyRate": 7.2, "displayCurrency": "CNY"}),
    )
    .await;
    let (status, _, _) = send_json(
        app,
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test", "messages": [{"role": "user", "content": "hi"}]}),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let row = wait_log_row(&dir).await;
    assert_cost(&row, 0.045, "model");
    let breakdown = &row["costBreakdown"];
    assert_eq!(breakdown["priceCurrency"], json!("CNY"));
    assert!((breakdown["rate"].as_f64().unwrap() - 7.2).abs() < 1e-12);
    let _ = std::fs::remove_dir_all(dir);
}

/// 长上下文分档:全量 prompt 超阈值整单进档;恰好等于阈值不进(P1 验收 7)。
#[tokio::test]
async fn long_context_tier_pricing() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_usage_body()))
        .mount(&server)
        .await;
    let (app, dir) = build_app_with_cost(
        "cost-tier",
        json!([provider_entry(&server.uri(), json!({
            "modelPrices": {
                "m-test": {
                    "currency": "USD",
                    "inputPerMillion": 2.0,
                    "outputPerMillion": 10.0,
                    "tiers": [
                        {"aboveTokens": 272_000, "inputPerMillion": 4.0, "outputPerMillion": 15.0}
                    ],
                }
            }
        }))]),
        json!({}),
    )
    .await;
    let (status, _, _) = send_json(
        app,
        "/v1/chat/completions",
        json!({"model": "prov-test/m-test", "messages": [{"role": "user", "content": "hi"}]}),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let row = wait_log_row(&dir).await;
    // 全量 prompt = 100000(含缓存语义不加缓存)→ 低于阈值走基础价。
    assert_cost(&row, (100_000.0 * 2.0 + 1_000.0 * 10.0) / 1e6, "model");
    assert!(row["costBreakdown"].get("tierAboveTokens").is_none());
    let _ = std::fs::remove_dir_all(dir);
}
