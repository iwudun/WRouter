//! 网关集成测试共享装配:临时配置、app 构建与请求 helper。

use super::*;

pub(super) fn seed_config(
    data_dir: &std::path::Path,
    providers: Value,
    api_keys: Value,
    model_groups: Value,
) {
    let payload = json!({
        "version": 2,
        "Providers": providers,
        "APIKEYS": api_keys,
        "modelGroups": model_groups,
    });
    write_config_payload(data_dir, &payload);
}

/// 阶段 D:带 `observability` 段的播种入口(captureBodies opt-in)。
pub(super) fn seed_config_with_observability(
    data_dir: &std::path::Path,
    providers: Value,
    api_keys: Value,
    observability: Value,
) {
    let payload = json!({
        "version": 2,
        "Providers": providers,
        "APIKEYS": api_keys,
        "modelGroups": json!([]),
        "observability": observability,
    });
    write_config_payload(data_dir, &payload);
}

/// 20260906_01 B4:带 `proxy` 段(命名预设 + 全局默认)的播种入口。
pub(super) fn seed_config_with_proxy(
    data_dir: &std::path::Path,
    providers: Value,
    api_keys: Value,
    proxy: Value,
) {
    let payload = json!({
        "version": 2,
        "Providers": providers,
        "APIKEYS": api_keys,
        "proxy": proxy,
    });
    write_config_payload(data_dir, &payload);
}

/// 2026-11-05(B-5):带 `Router.fallback`(全局失败回退)的播种入口。
/// model-chain 形态的链项是 `Provider/模型` 形态的**内部选择器**。
pub(super) fn seed_config_with_fallback(
    data_dir: &std::path::Path,
    providers: Value,
    api_keys: Value,
    fallback: Value,
) {
    let payload = json!({
        "version": 2,
        "Providers": providers,
        "APIKEYS": api_keys,
        "Router": {"fallback": fallback},
    });
    write_config_payload(data_dir, &payload);
}

pub(super) fn write_config_payload(data_dir: &std::path::Path, payload: &Value) {
    let conn = Connection::open(data_dir.join("config.sqlite")).unwrap();
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS app_config (id INTEGER PRIMARY KEY CHECK (id = 1), payload TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS secrets (name TEXT PRIMARY KEY, value TEXT NOT NULL);",
    )
    .unwrap();
    conn.execute("DELETE FROM app_config", []).unwrap();
    conn.execute("DELETE FROM secrets", []).unwrap();
    conn.execute(
        "INSERT INTO app_config(id, payload) VALUES(1, ?1)",
        [payload.to_string()],
    )
    .unwrap();
}

pub(super) fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "wr-gateway-tests-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub(super) fn provider_entry(base_url: &str, extra: Value) -> Value {
    let mut entry = json!({
        "id": "prov-test",
        "name": "prov-test",
        "api_base_url": base_url,
        "protocol": "openai",
        "models": ["m-test"],
        "max_retries": 0,
    });
    if let (Some(target), Some(obj)) = (entry.as_object_mut(), extra.as_object()) {
        for (key, value) in obj {
            target.insert(key.clone(), value.clone());
        }
    }
    entry
}

pub(super) async fn build_app(
    tag: &str,
    providers: Value,
    api_keys: Value,
) -> (axum::Router, std::path::PathBuf) {
    build_app_with_groups(tag, providers, api_keys, json!([])).await
}

/// 20260905_04:带聚合定义(modelGroups)的装配入口。
pub(super) async fn build_app_with_groups(
    tag: &str,
    providers: Value,
    api_keys: Value,
    model_groups: Value,
) -> (axum::Router, std::path::PathBuf) {
    let (app, data_dir, _) = build_app_with_deps(tag, providers, api_keys, model_groups).await;
    (app, data_dir)
}

/// 20261226_01:同时返回网关依赖（在途注册表快照等断言用）。
pub(super) async fn build_app_with_deps(
    tag: &str,
    providers: Value,
    api_keys: Value,
    model_groups: Value,
) -> (
    axum::Router,
    std::path::PathBuf,
    wr_server::gateway::SharedGatewayDeps,
) {
    let data_dir = temp_dir(tag);
    seed_config(&data_dir, providers, api_keys, model_groups);
    let mut settings = test_settings();
    settings.data_dir = data_dir.clone();
    let settings = Arc::new(settings);
    let source = Arc::new(wr_infra::sqlite_config::SqliteConfigSource::new(
        &settings.data_dir,
    ));
    let store = Arc::new(
        wr_infra::sqlite::SqliteStore::open(&data_dir)
            .await
            .unwrap(),
    );
    let deps = Arc::new(wr_server::gateway::GatewayDeps::new(
        settings.clone(),
        source,
        store,
    ));
    let app = wr_server::gateway_router(settings, deps.clone());
    (app, data_dir, deps)
}

/// 2026-11-05(B-5):带全局失败回退(`Router.fallback`)的装配入口。
pub(super) async fn build_app_with_fallback(
    tag: &str,
    providers: Value,
    api_keys: Value,
    fallback: Value,
) -> (axum::Router, std::path::PathBuf) {
    let data_dir = temp_dir(tag);
    seed_config_with_fallback(&data_dir, providers, api_keys, fallback);
    let mut settings = test_settings();
    settings.data_dir = data_dir.clone();
    let settings = Arc::new(settings);
    let source = Arc::new(wr_infra::sqlite_config::SqliteConfigSource::new(
        &settings.data_dir,
    ));
    let store = Arc::new(
        wr_infra::sqlite::SqliteStore::open(&data_dir)
            .await
            .unwrap(),
    );
    let deps = Arc::new(wr_server::gateway::GatewayDeps::new(
        settings.clone(),
        source,
        store,
    ));
    let app = wr_server::gateway_router(settings, deps);
    (app, data_dir)
}

pub(super) fn test_settings() -> wr_server::settings::Settings {
    wr_server::settings::Settings {
        app_name: "WRouter".to_owned(),
        version: wr_server::VERSION.to_owned(),
        host: "127.0.0.1".to_owned(),
        web_host: "127.0.0.1".to_owned(),
        gateway_port: 3460,
        web_port: 3462,
        proxy_port: 3463,
        data_dir: std::env::temp_dir().join("wr-gateway-tests-settings"),
        config_dir: std::env::temp_dir().join("wr-gateway-tests-config"),
        auth_token: "test-token".to_owned(),
        parent_pid: None,
        ready_file: None,
        body_retention_days: 7,
        log_retention_days: 0,
        body_capture_max_bytes: wr_domain::observability::RAW_BODY_MAX_BYTES,
        max_body_bytes: wr_server::settings::DEFAULT_MAX_BODY_BYTES,
        capabilities_file: std::path::PathBuf::from("contracts/wrouter-capabilities.json"),
        // 20261102_01 P6:托管方式(测试按独立进程语义)。
        managed_by: wr_server::service_control::ManagedBy::Process,
    }
}

/// dev-open 移除后数据面必须带凭据。非认证测试统一经 `send_json` 自动注入
/// internal token(`test_settings` 的 `auth_token="test-token"`,恒放行);
/// 认证专项测试改用 `send_json_no_auth` 精确控制请求头(含“无凭据→401”)。
pub(super) const INTERNAL_AUTH: (&str, &str) = ("authorization", "Bearer test-token");
/// 测试用回环对端地址（internal 管理 token 仅限回环来源）。
pub(super) const LOOPBACK_PEER: &str = "127.0.0.1:43210";

/// 给请求注入连接对端地址（模拟 `ConnectInfo<SocketAddr>`）。
pub(super) fn attach_peer(mut request: axum::http::Request<Body>, peer: &str) -> axum::http::Request<Body> {
    let addr: std::net::SocketAddr = peer.parse().expect("peer address");
    request
        .extensions_mut()
        .insert(axum::extract::ConnectInfo(addr));
    request
}

pub(super) fn has_auth_header(headers: &[(&str, &str)]) -> bool {
    headers.iter().any(|(name, _)| {
        let lowered = name.to_ascii_lowercase();
        lowered == "authorization" || lowered == "x-api-key" || lowered == "api-key"
    })
}

/// 无显式认证头时自动注入 internal token,再转发到 [`send_json_no_auth`]。
pub(super) async fn send_json(
    app: axum::Router,
    path: &str,
    body: Value,
    headers: &[(&str, &str)],
) -> (StatusCode, Value, axum::http::HeaderMap) {
    let mut effective = headers.to_vec();
    let injected = !has_auth_header(headers);
    if injected {
        effective.push(INTERNAL_AUTH);
    }
    // internal 管理 token 仅限回环来源：自动注入或显式携带时补回环对端地址。
    let uses_internal = injected
        || effective
            .iter()
            .any(|(_, value)| *value == INTERNAL_AUTH.1 || *value == "test-token");
    let peer = uses_internal.then_some(LOOPBACK_PEER);
    send_json_request(app, peer, path, body, &effective).await
}

/// 原样发送(不注入凭据)——认证专项测试用。
pub(super) async fn send_json_no_auth(
    app: axum::Router,
    path: &str,
    body: Value,
    headers: &[(&str, &str)],
) -> (StatusCode, Value, axum::http::HeaderMap) {
    send_json_request(app, None, path, body, headers).await
}

/// 指定连接对端地址（20261226_01：注入 `ConnectInfo<SocketAddr>`，
/// `None` 等同缺失扩展，提取器按外部 fail-closed）。
pub(super) async fn send_json_no_auth_from(
    app: axum::Router,
    peer: Option<&str>,
    path: &str,
    body: Value,
    headers: &[(&str, &str)],
) -> (StatusCode, Value, axum::http::HeaderMap) {
    send_json_request(app, peer, path, body, headers).await
}

async fn send_json_request(
    app: axum::Router,
    peer: Option<&str>,
    path: &str,
    body: Value,
    headers: &[(&str, &str)],
) -> (StatusCode, Value, axum::http::HeaderMap) {
    let mut builder = Request::builder()
        .method("POST")
        .uri(path)
        .header("content-type", "application/json");
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let mut request = builder.body(Body::from(body.to_string())).unwrap();
    if let Some(peer) = peer {
        let addr: std::net::SocketAddr = peer.parse().expect("peer address");
        request
            .extensions_mut()
            .insert(axum::extract::ConnectInfo(addr));
    }
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let response_headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let parsed = serde_json::from_slice::<Value>(&bytes)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()));
    (status, parsed, response_headers)
}

pub(super) fn ok_chat() -> Value {
    json!({
        "id": "up-ok",
        "object": "chat.completion",
        "model": "m-test",
        "choices": [{"index": 0, "message": {"role": "assistant", "content": "hello"}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2},
    })
}

// ---------------------------------------------------------------------------
// 跨分节共享的流式/聚合装配 helper(原分段内定义,按引用上移)
// ---------------------------------------------------------------------------

/// 上游 mock 的流式响应体(一条内容 delta + [DONE])。
pub(super) fn ok_sse() -> &'static str {
    concat!(
        "data: {\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"created\":1,\"model\":\"m-test\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"hi\"},\"finish_reason\":null}]}\n\n",
        "data: [DONE]\n\n",
    )
}

/// 发一条流式 chat 请求,返回 (HTTP 状态, SSE 正文)。
pub(super) async fn send_stream(
    app: axum::Router,
    model: &str,
    api_key: &str,
) -> (StatusCode, String) {
    let request = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header("content-type", "application/json")
        .header("x-api-key", api_key)
        .body(Body::from(
            json!({"model": model, "messages": [], "stream": true}).to_string(),
        ))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

/// 原样发送流式请求体,返回状态/头/正文(P5 缓存头断言用)。
pub(super) async fn send_stream_body(
    app: axum::Router,
    body: Value,
) -> (StatusCode, axum::http::HeaderMap, String) {
    send_stream_body_path(app, "/v1/chat/completions", body).await
}

pub(super) async fn send_stream_body_path(
    app: axum::Router,
    path: &str,
    body: Value,
) -> (StatusCode, axum::http::HeaderMap, String) {
    let request = Request::builder()
        .method("POST")
        .uri(path)
        .header("content-type", "application/json")
        .header(INTERNAL_AUTH.0, INTERNAL_AUTH.1)
        .body(Body::from(body.to_string()))
        .unwrap();
    let request = attach_peer(request, LOOPBACK_PEER);
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        headers,
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}

/// 提交前错误现在是真实 HTTP 状态 + JSON 错误体。
pub(super) fn error_body(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|error| panic!("错误体不是 JSON({error}): {text}"))
}

/// 内部身份发流式请求(聚合/控制链测试用)。
pub(super) async fn send_stream_internal(app: axum::Router, model: &str) -> (StatusCode, String) {
    send_stream_internal_path(app, "/v1/chat/completions", model).await
}

pub(super) async fn send_stream_internal_path(
    app: axum::Router,
    path: &str,
    model: &str,
) -> (StatusCode, String) {
    let request = Request::builder()
        .method("POST")
        .uri(path)
        .header("content-type", "application/json")
        .header(INTERNAL_AUTH.0, INTERNAL_AUTH.1)
        .body(Body::from(
            json!({"model": model, "messages": [], "stream": true}).to_string(),
        ))
        .unwrap();
    let request = attach_peer(request, LOOPBACK_PEER);
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

pub(super) fn group_provider(id: &str, base_url: &str, models: &[&str]) -> Value {
    json!({
        "id": id,
        "name": id,
        "api_base_url": base_url,
        "protocol": "openai",
        "models": models,
        "max_retries": 0,
    })
}

pub(super) fn ok_chat_model(model: &str) -> Value {
    json!({
        "id": "up-ok",
        "object": "chat.completion",
        "model": model,
        "choices": [{"index": 0, "message": {"role": "assistant", "content": "hello"}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2},
    })
}
