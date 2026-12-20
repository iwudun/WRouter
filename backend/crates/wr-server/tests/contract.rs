//! P2 RPC 往返契约测试（方案 §3.5 / §6.3）。
//!
//! 起 in-process 管理面（tower oneshot），用类型化客户端调用界面调用面的
//! **23 个方法全集**：每个回包反序列化为 `wr_viewmodel::dto` 的 DTO，断言
//! 类型化字段（字段改名 / 类型变化 / 字段丢失即失败），并断言 DTO 往返
//! 无损（未建模字段经 `#[serde(flatten)]` 保留，逐字段等价）。

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tower::ServiceExt;
use wr_infra::sqlite::SqliteStore;
use wr_server::settings::Settings;
use wr_viewmodel::dto::*;
use wr_viewmodel::equality::deep_equal;

fn test_settings(tag: &str) -> Settings {
    let data_dir =
        std::env::temp_dir().join(format!("wr-contract-tests-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data_dir);
    let mut settings = Settings::from_env();
    settings.data_dir = data_dir.clone();
    settings.config_dir = data_dir.join("config");
    settings.auth_token = "test-admin-token".to_owned();
    // 契约测试固定托管方式为独立进程：stopService 走成功回执分支，不受
    // 宿主环境变量影响。
    settings.managed_by = wr_server::service_control::ManagedBy::Process;
    settings
}

async fn build_app(tag: &str) -> (axum::Router, Arc<SqliteStore>, Arc<Settings>) {
    let settings = Arc::new(test_settings(tag));
    let source = Arc::new(wr_infra::sqlite_config::SqliteConfigSource::new(
        &settings.data_dir,
    ));
    let store = Arc::new(SqliteStore::open(&settings.data_dir).await.unwrap());
    let deps = Arc::new(wr_server::gateway::GatewayDeps::new(
        settings.clone(),
        source,
        store.clone(),
    ));
    (
        wr_server::management_router(settings.clone(), deps, store.clone()),
        store,
        settings,
    )
}

/// 类型化客户端：每次调用走一次 oneshot，返回 `value` 或错误信封详情。
#[derive(Clone)]
struct ContractClient {
    app: axum::Router,
    token: String,
}

impl ContractClient {
    fn new(app: axum::Router) -> Self {
        Self {
            app,
            token: "test-admin-token".to_owned(),
        }
    }

    async fn call_raw(&self, method: &str, args: Value) -> (StatusCode, Value) {
        let body = json!({"method": method, "args": args});
        let request = Request::builder()
            .method("POST")
            .uri("/api/wr/rpc")
            .header("x-wrouter-web-auth", &self.token)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, value)
    }

    /// 调用 RPC 并返回 `value`（非 200 或 `ok != true` 直接 panic）。
    async fn call(&self, method: &str, args: Value) -> Value {
        let (status, body) = self.call_raw(method, args).await;
        assert_eq!(status, StatusCode::OK, "{method} 应成功: {body}");
        assert_eq!(
            body["ok"],
            Value::Bool(true),
            "{method} 信封 ok=true: {body}"
        );
        body.get("value").cloned().unwrap_or(Value::Null)
    }

    /// 类型化解析 + 无损往返断言：字段改名 / 类型变化 / 字段丢失都会失败。
    fn typed<T>(method: &str, raw: Value) -> T
    where
        T: Serialize + DeserializeOwned,
    {
        let dto: T = serde_json::from_value(raw.clone())
            .unwrap_or_else(|error| panic!("{method} 回包无法解析为 DTO: {error}\nraw={raw}"));
        let back = serde_json::to_value(&dto).expect("DTO 必须可序列化");
        assert!(
            deep_equal(&back, &raw),
            "{method} 的 DTO 往返必须无损\nDTO: {back}\nraw: {raw}"
        );
        dto
    }

    async fn typed_call<T>(&self, method: &str, args: Value) -> T
    where
        T: Serialize + DeserializeOwned,
    {
        let raw = self.call(method, args).await;
        Self::typed(method, raw)
    }
}

async fn engine_write(store: &Arc<SqliteStore>, sql: &'static str, params: Vec<Value>) {
    store
        .engine()
        .write(move |connection| {
            let params: Vec<rusqlite::types::Value> = params
                .into_iter()
                .map(|value| match value {
                    Value::String(text) => rusqlite::types::Value::Text(text),
                    Value::Number(number) => {
                        if let Some(int) = number.as_i64() {
                            rusqlite::types::Value::Integer(int)
                        } else {
                            rusqlite::types::Value::Real(number.as_f64().unwrap_or(0.0))
                        }
                    }
                    _ => rusqlite::types::Value::Null,
                })
                .collect();
            connection
                .execute(sql, rusqlite::params_from_iter(params))
                .map_err(|e| wr_app::ports::PortError::storage(e.to_string()))?;
            Ok(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn contract_rpc_roundtrip_covers_all_interface_methods() {
    let (app, store, settings) = build_app("rpc-contract").await;
    let client = ContractClient::new(app);

    // ---- 1. getAppInfo ----
    let info: AppInfo = client.typed_call("getAppInfo", json!([])).await;
    assert_eq!(info.name, "WRouter");
    assert!(!info.version.is_empty());
    assert_eq!(info.ports.gateway, i64::from(settings.gateway_port));
    assert_eq!(info.ports.web, i64::from(settings.web_port));
    assert_eq!(info.data_dir, settings.data_dir.to_string_lossy());
    assert_eq!(info.config_dir, settings.config_dir.to_string_lossy());
    assert!(!info.platform.is_empty());

    // ---- 2. getConfig（初始配置） ----
    let config: AppConfig = client.typed_call("getConfig", json!([])).await;
    assert_eq!(config.version, 2);
    assert_eq!(config.theme, "system");
    assert!(!config.launch_at_login);
    assert!(config.providers.is_empty());

    // ---- 3. saveConfig（含未建模字段保留 + 校验后回读） ----
    let mut draft = client.call("getConfig", json!([])).await;
    draft["Providers"] = json!([{
        "id": "p-contract",
        "name": "Contract",
        "api_base_url": "https://api.example.com/v1",
        "protocol": "openai",
        "type": "openai_chat_completions",
        "models": ["m1"],
        "customProviderField": "keep-me"
    }]);
    draft["cost"] = json!({"displayCurrency": "USD", "usdCnyRate": 7.35});
    draft["observability"] =
        json!({"callLogs": true, "captureBodies": true, "bodyRetentionDays": 7});
    draft["launchAtLogin"] = json!(true);
    let saved: AppConfig = client
        .typed_call("saveConfig", json!([draft.clone()]))
        .await;
    assert_eq!(saved.providers.len(), 1);
    assert_eq!(saved.providers[0].id.as_deref(), Some("p-contract"));
    assert_eq!(saved.providers[0].name_str(), "Contract");
    assert_eq!(saved.providers[0].models_slice(), ["m1".to_owned()]);
    assert_eq!(
        saved.providers[0].provider_type.as_deref(),
        Some("openai_chat_completions")
    );
    assert_eq!(
        saved.providers[0].extra.get("customProviderField"),
        Some(&json!("keep-me")),
        "未建模字段必须保留"
    );
    assert_eq!(
        saved.cost.display_currency,
        wr_viewmodel::format::DisplayCurrency::Usd
    );
    assert_eq!(saved.cost.usd_cny_rate, 7.35);
    assert_eq!(saved.launch_at_login, true);
    assert_eq!(saved.observability.call_logs, Some(true));
    // 回包同样满足无损往返。
    let saved_raw = client.call("getConfig", json!([])).await;
    let reread: AppConfig = ContractClient::typed("getConfig", saved_raw);
    assert_eq!(reread.providers.len(), 1);

    // ---- 4. saveApiKeys ----
    let saved_keys: AppConfig = client
        .typed_call(
            "saveApiKeys",
            json!([[
                {
                    "id": "key-contract",
                    "key": "sk-contract",
                    "name": "Contract Key",
                    "enabled": true,
                    "createdAt": "2026-12-20T00:00:00Z",
                    "limits": {"maxTokens": 1000, "quotaLifetime": true}
                }
            ]]),
        )
        .await;
    assert_eq!(saved_keys.api_keys.len(), 1);
    assert_eq!(saved_keys.api_keys[0].id.as_deref(), Some("key-contract"));
    assert_eq!(saved_keys.api_keys[0].key.as_deref(), Some("sk-contract"));
    let limits = saved_keys.api_keys[0].limits.as_ref().unwrap();
    assert_eq!(limits.max_tokens, Some(1000));
    assert_eq!(limits.quota_lifetime, Some(true));

    // 播种用量与请求日志（供 usage / callLogs / lastUsed / detail / trace 使用）。
    let now_epoch: i64 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let bucket = now_epoch - now_epoch.rem_euclid(3600);
    engine_write(
        &store,
        "INSERT OR REPLACE INTO usage_rollup(bucket_epoch, model, upstream_model, requested_model, \
         provider, client, api_key_id, api_key_name, request_count, error_count, input_tokens, \
         output_tokens, total_tokens, cache_tokens, cost_usd) \
         VALUES(?1, 'm1', '', 'm1', 'p-contract', 'client-1', 'key-contract', 'Contract Key', 1, 0, 10, 5, 15, 0, 0.5)",
        vec![json!(bucket)],
    )
    .await;
    // 落库行的真实形状：`status` 是数值 HTTP 码（投影时推导 ok/status 文本）。
    let log_payload = json!({
        "request_id": "req-contract",
        "created_at": "2026-12-20T10:00:00Z",
        "method": "POST",
        "path": "/v1/chat/completions",
        "protocol": "openai_chat_completions",
        "model": "m1",
        "provider": "p-contract",
        "provider_name": "Contract",
        "provider_attempts": ["p-contract"],
        "status": 200,
        "is_stream": false,
        "duration_ms": 12.5,
        "first_byte_ms": 5.0,
        "input_tokens": 10,
        "output_tokens": 5,
        "reasoning_tokens": 0,
        "cache_read_tokens": 0,
        "cache_write_tokens": 0,
        "total_tokens": 15,
        "cost_usd": 0.5,
        "api_key_id": "key-contract",
        "api_key_name": "Contract Key",
        "retry_attempts": []
    });
    engine_write(
        &store,
        "INSERT OR REPLACE INTO request_logs(request_id, created_at, payload) VALUES(?1, ?2, ?3)",
        vec![
            json!("req-contract"),
            json!("2026-12-20T10:00:00Z"),
            json!(log_payload.to_string()),
        ],
    )
    .await;
    // trace 行的 payload 列存完整条目 JSON（`{created_at, kind, payload}`）。
    engine_write(
        &store,
        "INSERT OR REPLACE INTO request_log_trace(request_id, ordinal, created_at, kind, payload) \
         VALUES('req-contract', 0, '2026-12-20T10:00:00Z', 'sse_event', \
         '{\"created_at\":\"2026-12-20T10:00:00Z\",\"kind\":\"sse_event\",\"payload\":{\"choices\":[]}}')",
        Vec::new(),
    )
    .await;

    // ---- 5. getApiKeyQuotaUsage ----
    let quota_raw = client.call("getApiKeyQuotaUsage", json!([])).await;
    let quota = wr_viewmodel::usage::parse_quota_usage_entries(&quota_raw);
    let entry: &ApiKeyQuotaUsageEntry = quota.get("key-contract").expect("配额用量条目存在");
    assert_eq!(entry.total_tokens, Some(15));
    assert_eq!(entry.cost_usd, Some(0.5));
    assert_eq!(entry.lifetime, Some(true));
    assert_eq!(entry.totals.as_ref().unwrap().request_count, 1);
    // 单条条目也做 DTO 无损往返。
    if let Some(raw_entry) = quota_raw.get("key-contract") {
        let _: ApiKeyQuotaUsageEntry =
            ContractClient::typed("getApiKeyQuotaUsage", raw_entry.clone());
    }

    // ---- 6. getApiKeyLastUsed ----
    let last_used: ApiKeyLastUsedMap = client.typed_call("getApiKeyLastUsed", json!([])).await;
    assert!(
        last_used
            .get("key-contract")
            .is_some_and(|value| value.starts_with("2026-12-20T10:00:00")),
        "最近使用时间：{last_used:?}"
    );

    // ---- 7. getGatewayStatus ----
    let gateway: GatewayStatus = client.typed_call("getGatewayStatus", json!([])).await;
    assert!(gateway.ok);
    assert_eq!(gateway.name, "WRouter");
    assert_eq!(gateway.ports.gateway, i64::from(settings.gateway_port));
    assert!(
        gateway.endpoint.starts_with("http://"),
        "endpoint 为展示用地址: {}",
        gateway.endpoint
    );
    assert!(!gateway.state.is_empty());
    assert!(gateway.gateway_enabled);

    // ---- 8. getRuntimeControl ----
    let control: RuntimeControl = client.typed_call("getRuntimeControl", json!([])).await;
    assert!(control.ok);
    assert_eq!(control.managed_by, "process");
    assert!(control.can_pause);
    assert!(control.can_exit);
    assert_eq!(control.exit_action, "stopService");
    assert!(!control.gateway_bind_host.is_empty());
    assert!(!control.management_endpoint.is_empty());
    assert_eq!(control.gateway_address_source, "default");

    // ---- 9. setGatewayEnabled(暂停 / 恢复) ----
    let paused: SetGatewayEnabledResult =
        client.typed_call("setGatewayEnabled", json!([false])).await;
    assert!(!paused.enabled);
    assert_eq!(paused.state, "stopped");
    let resumed: SetGatewayEnabledResult =
        client.typed_call("setGatewayEnabled", json!([true])).await;
    assert!(resumed.enabled);
    // 回执按「意图」给状态：测试未真正监听网关端口，故为 starting/running。
    assert!(matches!(resumed.state.as_str(), "starting" | "running"));

    // ---- 10. applyGatewayAddress（同地址 → 早返回成功；env 来源则验证拒绝信封） ----
    let apply_args = json!([{
        "host": control.gateway_bind_host,
        "port": settings.gateway_port
    }]);
    if control.gateway_address_source == "env" {
        let (status, body) = client.call_raw("applyGatewayAddress", apply_args).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["detail"]["error"]["code"], "BAD_REQUEST");
        assert_eq!(body["detail"]["error"]["method"], "applyGatewayAddress");
    } else {
        let applied: ApplyGatewayAddressResult =
            client.typed_call("applyGatewayAddress", apply_args).await;
        assert!(applied.ok);
        assert_eq!(applied.gateway_address_source, "default");
        assert!(!applied.gateway_endpoint.is_empty());
        assert!(!applied.management_endpoint.is_empty());
    }

    // ---- 11. exportData ----
    let export: ExportEnvelope = client.typed_call("exportData", json!([])).await;
    assert_eq!(export.schema, "wrouter.config");
    assert_eq!(export.schema_version, 2);
    assert!(export.config.is_object());

    // ---- 12. getUsageStats ----
    let stats: UsageStatsSnapshot = client.typed_call("getUsageStats", json!(["7d", {}])).await;
    assert_eq!(stats.range, "7d");
    assert!(!stats.generated_at.is_empty());
    assert!(stats.totals.request_count >= 1);
    assert!(stats.totals.total_tokens >= 15);
    assert!(!stats.series.is_empty());
    assert!(
        stats
            .series
            .iter()
            .any(|point| point.totals.request_count >= 1),
        "序列应包含播种的用量"
    );

    // ---- 13. getCallLogs ----
    let logs: CallLogPage = client
        .typed_call("getCallLogs", json!([{"pageSize": 25}]))
        .await;
    let item = logs
        .items
        .iter()
        .find(|item| item.request_id == "req-contract")
        .expect("播种的日志行应出现在列表");
    assert_eq!(item.status, "completed");
    assert!(item.ok);
    assert_eq!(item.status_code, 200);
    assert_eq!(item.total_tokens, 15);
    assert_eq!(item.provider.as_deref(), Some("p-contract"));
    assert_eq!(item.api_key_id.as_deref(), Some("key-contract"));
    assert_eq!(item.model_label, "Contract/m1");
    assert!(logs.page >= 1);
    assert!(logs.page_size >= 1);
    assert!(logs.status_counts.all >= 1);
    assert!(logs.total_rows >= 1);

    // ---- 14. getRequestLogDetail ----
    let detail: RequestLogDetail = client
        .typed_call(
            "getRequestLogDetail",
            json!([{"request_id": "req-contract"}]),
        )
        .await;
    assert_eq!(
        detail.extra.get("request_id"),
        Some(&json!("req-contract")),
        "详情行应带 request_id"
    );
    assert_eq!(detail.extra.get("total_tokens"), Some(&json!(15)));

    // ---- 15. getRequestLogTrace ----
    let trace: RequestLogTracePage = client
        .typed_call(
            "getRequestLogTrace",
            json!([{"request_id": "req-contract"}]),
        )
        .await;
    assert_eq!(trace.items.len(), 1);
    assert_eq!(trace.items[0].kind, "sse_event");
    assert_eq!(trace.total, 1);

    // ---- 16. getProviderCredentialStats ----
    let stats: ProviderCredentialStats = client
        .typed_call("getProviderCredentialStats", json!([{}]))
        .await;
    // 未配置凭据池：providers 为空数组（类型化字段可访问即可）。
    assert!(stats.providers.iter().all(|p| !p.provider_id.is_empty()));

    // ---- 17. clearCredentialCooldown ----
    let cleared: ClearCredentialCooldownResult = client
        .typed_call(
            "clearCredentialCooldown",
            json!([{"providerId": "p-contract", "accountId": "a1"}]),
        )
        .await;
    assert_eq!(cleared.provider_id, "p-contract");
    assert_eq!(cleared.account_id, "a1");
    // 幂等：对未冷却账号调用仍返回 cleared=true。
    assert!(cleared.cleared);

    // ---- 18. testApiEndpoints（本机未监听端口 → 快速失败，不访问外网） ----
    let speed_raw = client
        .call(
            "testApiEndpoints",
            json!([{"urls": ["http://127.0.0.1:1/"], "timeoutSecs": 2}]),
        )
        .await;
    let speed_items = speed_raw
        .as_array()
        .expect("testApiEndpoints 返回结果数组")
        .clone();
    assert_eq!(speed_items.len(), 1);
    let speed: GatewayEndpointSpeedTestResult =
        ContractClient::typed("testApiEndpoints", speed_items[0].clone());
    assert_eq!(speed.url, "http://127.0.0.1:1");
    assert!(speed.latency.is_none(), "不可达地址 latency=null");
    assert!(speed.error.is_some(), "不可达地址应带错误");

    // ---- 19. testProxyPreset（同端口 1 的不可达代理） ----
    let proxy_result: ProxyPresetTestResult = client
        .typed_call(
            "testProxyPreset",
            json!([{
                "preset": {
                    "id": "p-contract",
                    "name": "Contract Proxy",
                    "password": "",
                    "port": 1,
                    "server": "127.0.0.1",
                    "username": ""
                },
                "targets": ["http://127.0.0.1:1/"]
            }]),
        )
        .await;
    assert_eq!(proxy_result.proxy, "preset:Contract Proxy@127.0.0.1:1");
    assert_eq!(proxy_result.targets.len(), 1);
    assert_eq!(proxy_result.targets[0].url, "http://127.0.0.1:1/");
    assert!(!proxy_result.ok);
    assert!(!proxy_result.targets[0].ok);

    // ---- 20. fetchProviderModels（连接拒绝 → ok=false 的类型化结果） ----
    let fetched: GatewayProviderModelsFetchResult = client
        .typed_call(
            "fetchProviderModels",
            json!([{"baseUrl": "http://127.0.0.1:1", "protocol": "openai_chat_completions"}]),
        )
        .await;
    assert!(!fetched.ok);
    assert!(fetched.models.is_empty());

    // ---- 21. detectProviderEndpoints（chat kind，连接拒绝 → results 可解析） ----
    let detected: GatewayProviderEndpointDetectionReport = client
        .typed_call(
            "detectProviderEndpoints",
            json!([{"kind": "chat", "baseUrl": "http://127.0.0.1:1", "apiKey": "sk-test"}]),
        )
        .await;
    assert!(!detected.results.is_empty());
    assert!(detected.results.iter().all(|result| !result.ok));
    assert!(
        detected
            .results
            .iter()
            .all(|result| !result.wire.is_empty())
    );

    // ---- 22. checkProviderConnectivity（连接拒绝 → 失败报告） ----
    let report: GatewayProviderConnectivityCheckReport = client
        .typed_call(
            "checkProviderConnectivity",
            json!([{
                "apiKey": "sk-test",
                "candidates": [{
                    "baseUrl": "http://127.0.0.1:1",
                    "protocols": ["openai_chat_completions"],
                    "source": "custom"
                }],
                "models": ["m1"]
            }]),
        )
        .await;
    assert!(!report.results.is_empty());
    assert!(report.results.iter().all(|result| !result.supported));
    assert!(!report.failed.is_empty());
    assert!(report.passed.is_empty());

    // ---- 23. stopService（最后调用：独立进程 → 「已受理」回执） ----
    let stop: StopServiceResult = client.typed_call("stopService", json!([])).await;
    assert!(stop.ok);
    assert!(stop.stopping);
    assert_eq!(stop.restart_hint, control.restart_hint);
}
