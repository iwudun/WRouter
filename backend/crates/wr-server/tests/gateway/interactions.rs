//! Google Interactions 原生 Relay 与 OpenAI → Interactions 转换集成测试。

use super::*;
use wiremock::matchers::{method, path};

fn interactions_provider(base_url: &str) -> Value {
    provider_entry(
        base_url,
        json!({
            "protocol": "gemini",
            "type": "gemini_interactions",
        }),
    )
}

async fn post_raw(
    app: axum::Router,
    path: &str,
    body: Vec<u8>,
    headers: &[(&str, &str)],
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let mut builder = Request::builder()
        .method("POST")
        .uri(path)
        .header("content-type", "application/json");
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    if !headers.iter().any(|(name, _)| {
        name.eq_ignore_ascii_case("authorization")
            || name.eq_ignore_ascii_case("x-api-key")
            || name.eq_ignore_ascii_case("api-key")
    }) {
        builder = builder.header(INTERNAL_AUTH.0, INTERNAL_AUTH.1);
    }
    let mut request = builder.body(Body::from(body)).unwrap();
    let uses_internal = !headers.iter().any(|(name, _)| {
        name.eq_ignore_ascii_case("authorization")
            || name.eq_ignore_ascii_case("x-api-key")
            || name.eq_ignore_ascii_case("api-key")
    }) || headers
        .iter()
        .any(|(_, value)| *value == INTERNAL_AUTH.1 || *value == "test-token");
    if uses_internal {
        request
            .extensions_mut()
            .insert(axum::extract::ConnectInfo(std::net::SocketAddr::from((
                [127, 0, 0, 1],
                43100,
            ))));
    }
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, headers, bytes.to_vec())
}

async fn post_native_json(
    app: axum::Router,
    path: &str,
    body: Value,
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    post_raw(app, path, body.to_string().into_bytes(), &[]).await
}

fn native_request(stream: bool) -> Value {
    json!({
        "model": "prov-test/m-test",
        "input": [{"type": "user_input", "content": [{"type": "text", "text": "hi"}]}],
        "stream": stream,
    })
}

fn completed_interaction() -> Value {
    json!({
        "id": "interaction_1",
        "status": "completed",
        "model": "upstream-model",
        "steps": [{
            "type": "model_output",
            "content": [{"type": "text", "text": "hello"}],
        }],
        "usage": {
            "total_input_tokens": 3,
            "total_output_tokens": 2,
            "total_tokens": 5,
        },
    })
}

fn completed_sse() -> &'static str {
    concat!(
        "event: interaction.created\ndata: {\"event_type\":\"interaction.created\",\"interaction\":{\"id\":\"interaction_1\",\"status\":\"in_progress\",\"model\":\"upstream-model\"}}\n\n",
        "event: step.start\ndata: {\"event_type\":\"step.start\",\"step_index\":0,\"step\":{\"type\":\"model_output\",\"content\":[]}}\n\n",
        "event: step.delta\ndata: {\"event_type\":\"step.delta\",\"step_index\":0,\"delta\":{\"type\":\"text\",\"text\":\"hello\"}}\n\n",
        "event: step.stop\ndata: {\"event_type\":\"step.stop\",\"step_index\":0,\"step\":{\"type\":\"model_output\"}}\n\n",
        "event: interaction.completed\ndata: {\"event_type\":\"interaction.completed\",\"interaction\":{\"id\":\"interaction_1\",\"status\":\"completed\",\"model\":\"upstream-model\",\"usage\":{\"total_input_tokens\":3,\"total_output_tokens\":2,\"total_tokens\":5}}}\n\n",
    )
}

fn sse_json_values(text: &str) -> Vec<Value> {
    let normalized = text.replace("\r\n", "\n");
    normalized
        .split("\n\n")
        .filter_map(|block| {
            let data = block
                .lines()
                .filter_map(|line| line.strip_prefix("data:"))
                .map(str::trim_start)
                .collect::<Vec<_>>()
                .join("\n");
            if data.is_empty() || data == "[DONE]" {
                None
            } else {
                Some(serde_json::from_str(&data).expect("SSE data must be JSON"))
            }
        })
        .collect()
}

async fn wait_logs(dir: &std::path::Path, expected: usize) -> Vec<Value> {
    use wr_app::ports::RequestLogStore as _;
    let store = wr_infra::sqlite::SqliteStore::open(dir).await.unwrap();
    let mut rows = Vec::new();
    for _ in 0..100 {
        rows = store.list_request_logs(50).await.unwrap();
        if rows.len() >= expected {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    store.close().await;
    assert!(
        rows.len() >= expected,
        "expected {expected} log rows, got {rows:?}"
    );
    rows
}

async fn build_interactions_app_with_config(
    tag: &str,
    providers: Value,
    router: Value,
    reliability: Value,
) -> (axum::Router, std::path::PathBuf) {
    let data_dir = temp_dir(tag);
    write_config_payload(
        &data_dir,
        &json!({
            "version": 2,
            "Providers": providers,
            "APIKEYS": json!([]),
            "Router": router,
            "reliability": reliability,
        }),
    );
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

#[tokio::test]
async fn native_non_stream_preserves_bytes_and_patches_only_model_span() {
    for client_path in ["/v1/interactions", "/v1beta/interactions"] {
        let server = MockServer::start().await;
        let upstream_body = "{\n  \"future_server_field\" : {\"nested\":[1,true,null]},\n  \"id\":\"interaction_1\", \"status\":\"completed\", \"model\":\"upstream-model\",\n  \"steps\":[{\"type\":\"model_output\",\"content\":[{\"type\":\"text\",\"text\":\"hello\"}]}],\n  \"usage\":{\"total_input_tokens\":3,\"total_output_tokens\":2,\"total_tokens\":5}\n}\n";
        Mock::given(method("POST"))
            .and(path("/interactions"))
            .respond_with(
                ResponseTemplate::new(200).set_body_raw(upstream_body, "application/json"),
            )
            .expect(1)
            .mount(&server)
            .await;
        let (app, dir) = build_app(
            "interactions-native-json-byte-exact",
            json!([interactions_provider(&server.uri())]),
            json!([]),
        )
        .await;
        let client_raw = "{ \"model\" : \"prov-test/m-test\" , \"input\":[{\"type\":\"user_input\",\"content\":[{\"type\":\"text\",\"text\":\"hi\"}]}], \"stream\":false , \"future_client_field\":1e0 }\n";
        let (status, _, bytes) =
            post_raw(app, client_path, client_raw.as_bytes().to_vec(), &[]).await;
        assert_eq!(status, StatusCode::OK, "{client_path}");
        assert_eq!(
            bytes,
            upstream_body.as_bytes(),
            "native response must be byte-exact"
        );
        let received = server.received_requests().await.unwrap();
        assert_eq!(received.len(), 1);
        assert_eq!(received[0].url.path(), "/interactions");
        assert_eq!(
            received[0].body,
            "{ \"model\" : \"m-test\" , \"input\":[{\"type\":\"user_input\",\"content\":[{\"type\":\"text\",\"text\":\"hi\"}]}], \"stream\":false , \"future_client_field\":1e0 }\n".as_bytes(),
            "only the model value span may change"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[tokio::test]
async fn native_non_stream_google_error_is_raw_and_invalid_error_is_wrapped() {
    for client_path in ["/v1/interactions", "/v1beta/interactions"] {
        let server = MockServer::start().await;
        let google_error = "{\n  \"error\": {\"code\": 429, \"message\": \"slow down\", \"status\": \"RESOURCE_EXHAUSTED\"}\n}\n";
        Mock::given(method("POST"))
            .and(path("/interactions"))
            .respond_with(ResponseTemplate::new(429).set_body_raw(google_error, "application/json"))
            .expect(1)
            .mount(&server)
            .await;
        let (app, dir) = build_app(
            "interactions-native-google-error",
            json!([interactions_provider(&server.uri())]),
            json!([]),
        )
        .await;
        let (status, _, bytes) = post_native_json(app, client_path, native_request(false)).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            bytes,
            google_error.as_bytes(),
            "Google error must remain raw"
        );
        let _ = std::fs::remove_dir_all(dir);

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/interactions"))
            .respond_with(
                ResponseTemplate::new(400)
                    .set_body_raw("{\"message\":\"bad upstream\"}", "application/json"),
            )
            .expect(1)
            .mount(&server)
            .await;
        let (app, dir) = build_app(
            "interactions-native-invalid-error",
            json!([interactions_provider(&server.uri())]),
            json!([]),
        )
        .await;
        let (status, _, bytes) = post_native_json(app, client_path, native_request(false)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["error"]["code"], json!(400));
        assert_eq!(body["error"]["status"], json!("invalid_request_error"));
        assert_eq!(body["error"]["message"], json!("bad upstream"));
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[tokio::test]
async fn native_sse_preserves_seven_event_types_opaque_and_extensions() {
    let server = MockServer::start().await;
    let sse = concat!(
        ": heartbeat\r\nid: evt_001\r\nretry: 1000\r\nevent: interaction.created\r\ndata: {\"event_type\":\"interaction.created\",\"interaction\":{\"id\":\"interaction_1\",\"status\":\"in_progress\",\"model\":\"upstream-model\"}}\r\n\r\n",
        "event: interaction.status_update\r\nid: evt_002\r\ndata: {\"event_type\":\"interaction.status_update\",\r\ndata: \"status\":\"in_progress\",\"usage\":{\"total_input_tokens\":3}}\r\n\r\n",
        "event: step.start\r\ndata: {\"event_type\":\"step.start\",\"step_index\":0,\"step\":{\"type\":\"model_output\",\"content\":[]}}\r\n\r\n",
        "event: step.delta\r\ndata: {\"event_type\":\"step.delta\",\"step_index\":0,\"delta\":{\"type\":\"text\",\"text\":\"hello\"}}\r\n\r\n",
        "event: step.stop\r\ndata: {\"event_type\":\"step.stop\",\"step_index\":0,\"step\":{\"type\":\"model_output\"}}\r\n\r\n",
        "event: future.opaque\r\nid: opaque_1\r\ndata: {\"event_type\":\"future.opaque\",\"opaque\":{\"keep\":[1,true,null]}}\r\n\r\n",
        "event: interaction.completed\r\ndata: {\"event_type\":\"interaction.completed\",\"interaction\":{\"id\":\"interaction_1\",\"status\":\"completed\",\"model\":\"upstream-model\"}}\r\n\r\n",
        "event: error\r\ndata: {\"event_type\":\"error\",\"error\":{\"code\":\"INTERNAL\",\"message\":\"tail diagnostic\"}}\r\n\r\n",
    );
    Mock::given(method("POST"))
        .and(path("/interactions"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(sse, "text/event-stream"))
        .expect(1)
        .mount(&server)
        .await;
    let (app, dir) = build_app(
        "interactions-native-sse-seven-events",
        json!([interactions_provider(&server.uri())]),
        json!([]),
    )
    .await;
    let (status, headers, bytes) =
        post_native_json(app, "/v1/interactions", native_request(true)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers.get("content-type").unwrap(), "text/event-stream");
    assert_eq!(
        bytes,
        sse.as_bytes(),
        "all SSE extension bytes must survive"
    );
    let text = String::from_utf8(bytes).unwrap();
    for event in [
        "interaction.created",
        "interaction.status_update",
        "step.start",
        "step.delta",
        "step.stop",
        "interaction.completed",
        "error",
    ] {
        assert!(text.contains(event), "missing {event}: {text}");
    }
    assert!(text.contains("future.opaque"));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn native_sse_continues_emitting_complete_frames_after_terminal() {
    let server = MockServer::start().await;
    let tail = concat!(
        "event: future.after_terminal\r\nid: tail_1\r\ndata: {\"event_type\":\"future.after_terminal\",\"keep\":true}\r\n\r\n",
        ": terminal tail comment\r\n\r\n",
    );
    let sse = format!("{}{tail}", completed_sse());
    Mock::given(method("POST"))
        .and(path("/interactions"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(sse.clone(), "text/event-stream"))
        .expect(1)
        .mount(&server)
        .await;
    let (app, dir) = build_app(
        "interactions-native-sse-terminal-tail",
        json!([interactions_provider(&server.uri())]),
        json!([]),
    )
    .await;
    let (status, _, bytes) =
        post_native_json(app, "/v1beta/interactions", native_request(true)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        bytes,
        sse.as_bytes(),
        "complete tail frames must still be emitted"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn native_sse_finishes_within_budget_when_upstream_hangs_after_terminal() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        use std::io::{Read, Write};
        let (mut socket, _) = listener.accept().unwrap();
        let mut buf = [0u8; 8192];
        let mut head = Vec::new();
        while !head.windows(4).any(|window| window == b"\r\n\r\n") {
            let n = socket.read(&mut buf).unwrap();
            if n == 0 {
                return;
            }
            head.extend_from_slice(&buf[..n]);
        }
        socket
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\n")
            .unwrap();
        let payload = completed_sse();
        socket
            .write_all(format!("{:x}\r\n{}\r\n", payload.len(), payload).as_bytes())
            .unwrap();
        socket.flush().unwrap();
        std::thread::sleep(std::time::Duration::from_secs(5));
    });
    let (app, dir) = build_app(
        "interactions-native-sse-terminal-hang",
        json!([interactions_provider(&format!("http://127.0.0.1:{port}"))]),
        json!([]),
    )
    .await;
    let started = std::time::Instant::now();
    let (status, _, bytes) = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        post_native_json(app, "/v1/interactions", native_request(true)),
    )
    .await
    .expect("terminal Interactions stream must not wait for upstream EOF");
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, completed_sse().as_bytes());
    assert!(
        started.elapsed() < std::time::Duration::from_millis(1000),
        "500ms terminal drain budget exceeded: {:?}",
        started.elapsed()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn native_sse_eof_fragment_is_raw_and_logged_incomplete() {
    let server = MockServer::start().await;
    let sse = format!(
        "{}event: future.fragment\r\ndata: {{\"event_type\":\"future.fragment\",\"unterminated\":true}}",
        completed_sse()
    );
    Mock::given(method("POST"))
        .and(path("/interactions"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(sse.clone(), "text/event-stream"))
        .expect(1)
        .mount(&server)
        .await;
    let (app, dir) = build_app(
        "interactions-native-sse-eof-fragment",
        json!([interactions_provider(&server.uri())]),
        json!([]),
    )
    .await;
    let (status, _, bytes) = post_native_json(app, "/v1/interactions", native_request(true)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        bytes,
        sse.as_bytes(),
        "EOF fragment must be emitted verbatim"
    );
    let rows = wait_logs(&dir, 1).await;
    assert_eq!(rows[0]["stream_incomplete"], json!(true), "{rows:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn native_sse_requires_continuation_is_not_logged_as_success() {
    let server = MockServer::start().await;
    let sse = concat!(
        "event: interaction.created\ndata: {\"event_type\":\"interaction.created\",\"interaction\":{\"id\":\"interaction_cont\",\"status\":\"in_progress\",\"model\":\"upstream-model\"}}\n\n",
        "event: interaction.status_update\ndata: {\"event_type\":\"interaction.status_update\",\"status\":\"requires_continuation\",\"continuation_token\":\"opaque\"}\n\n",
        "event: interaction.completed\ndata: {\"event_type\":\"interaction.completed\",\"interaction\":{\"id\":\"interaction_cont\",\"status\":\"requires_continuation\",\"continuation_token\":\"opaque\"}}\n\n",
    );
    Mock::given(method("POST"))
        .and(path("/interactions"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(sse, "text/event-stream"))
        .expect(1)
        .mount(&server)
        .await;
    let (app, dir) = build_app(
        "interactions-native-sse-requires-continuation",
        json!([interactions_provider(&server.uri())]),
        json!([]),
    )
    .await;
    let (status, _, bytes) = post_native_json(app, "/v1/interactions", native_request(true)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, sse.as_bytes());
    let rows = wait_logs(&dir, 1).await;
    assert_ne!(rows[0]["stream_end_reason"], json!("completed"), "{rows:?}");
    assert_eq!(rows[0]["status"], json!(502), "{rows:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn interactions_response_representation_mismatch_is_502_before_commit() {
    for (stream, content_type, body) in [
        (
            true,
            "application/json",
            "{\"id\":\"interaction_1\",\"status\":\"completed\"}",
        ),
        (false, "text/event-stream", completed_sse()),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/interactions"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(body, content_type))
            .expect(1)
            .mount(&server)
            .await;
        let (app, dir) = build_app(
            "interactions-representation-mismatch",
            json!([interactions_provider(&server.uri())]),
            json!([]),
        )
        .await;
        let (status, headers, bytes) =
            post_native_json(app, "/v1/interactions", native_request(stream)).await;
        assert_eq!(status, StatusCode::BAD_GATEWAY, "stream={stream}");
        assert_eq!(headers.get("content-type").unwrap(), "application/json");
        let error: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(error["error"]["code"], json!(502), "{error}");
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[tokio::test]
async fn interactions_background_and_aggregate_are_rejected_before_upstream() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/interactions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(completed_interaction()))
        .mount(&server)
        .await;
    let (app, dir) = build_app(
        "interactions-background-reject",
        json!([interactions_provider(&server.uri())]),
        json!([]),
    )
    .await;
    let mut background = native_request(false);
    background["background"] = json!(true);
    let (status, _, bytes) = post_native_json(app, "/v1/interactions", background).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("background")
    );
    assert_eq!(server.received_requests().await.unwrap().len(), 0);
    let _ = std::fs::remove_dir_all(dir);

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(completed_interaction()))
        .mount(&server)
        .await;
    let (app, dir) = build_app_with_groups(
        "interactions-aggregate-reject",
        json!([interactions_provider(&server.uri())]),
        json!([]),
        json!([{
            "id": "g1",
            "name": "agg",
            "strategy": "first",
            "targets": [{"providerId": "prov-test", "model": "m-test"}],
        }]),
    )
    .await;
    let mut aggregate = native_request(false);
    aggregate["model"] = json!("wrouter/agg");
    let (status, _, _) = post_native_json(app, "/v1/interactions", aggregate).await;
    assert!(
        matches!(status, StatusCode::BAD_REQUEST | StatusCode::BAD_GATEWAY),
        "aggregate must be rejected before upstream: {status}"
    );
    assert_eq!(server.received_requests().await.unwrap().len(), 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn interactions_failures_never_retry_or_fallback_and_do_not_wait() {
    for stream in [false, true] {
        for failure in ["connect", "500", "429"] {
            let primary = MockServer::start().await;
            let fallback = MockServer::start().await;
            if failure == "500" {
                Mock::given(method("POST"))
                    .and(path("/interactions"))
                    .respond_with(ResponseTemplate::new(500).set_body_json(json!({
                        "error": {"code": 500, "message": "boom", "status": "INTERNAL"}
                    })))
                    .expect(1)
                    .mount(&primary)
                    .await;
            } else if failure == "429" {
                Mock::given(method("POST"))
                    .and(path("/interactions"))
                    .respond_with(ResponseTemplate::new(429).set_body_json(json!({
                        "error": {"code": 429, "message": "slow down", "status": "RESOURCE_EXHAUSTED"}
                    })))
                    .expect(1)
                    .mount(&primary)
                    .await;
            }
            Mock::given(method("POST"))
                .respond_with(ResponseTemplate::new(200).set_body_json(completed_interaction()))
                .mount(&fallback)
                .await;
            let primary_url = if failure == "connect" {
                "http://127.0.0.1:9".to_owned()
            } else {
                primary.uri()
            };
            let providers = json!([
                provider_entry(
                    &primary_url,
                    json!({
                        "id": "prov-a",
                        "name": "prov-a",
                        "protocol": "gemini",
                        "type": "gemini_interactions",
                        "max_retries": 3,
                    })
                ),
                provider_entry(
                    &fallback.uri(),
                    json!({
                        "id": "prov-b",
                        "name": "prov-b",
                        "protocol": "gemini",
                        "type": "gemini_interactions",
                        "max_retries": 3,
                    })
                ),
            ]);
            let (app, dir) = build_interactions_app_with_config(
                "interactions-no-retry-fallback",
                providers,
                json!({"fallback": {"mode": "model-chain", "retryCount": 0, "models": ["prov-b/m-test"]}}),
                json!({"retryBudget": 1}),
            )
            .await;
            let mut body = native_request(stream);
            body["model"] = json!("prov-a/m-test");
            let (status, _, _) = post_native_json(app, "/v1/interactions", body).await;
            assert_eq!(
                status,
                match failure {
                    "500" => StatusCode::INTERNAL_SERVER_ERROR,
                    "429" => StatusCode::TOO_MANY_REQUESTS,
                    _ => StatusCode::BAD_GATEWAY,
                },
                "failure={failure} stream={stream}"
            );
            if failure != "connect" {
                assert_eq!(primary.received_requests().await.unwrap().len(), 1);
            }
            assert_eq!(
                fallback.received_requests().await.unwrap().len(),
                0,
                "Interactions must not fall back: failure={failure} stream={stream}"
            );
            let rows = wait_logs(&dir, 1).await;
            assert_eq!(
                rows[0]["retry_attempts"].as_array().unwrap().len(),
                1,
                "{rows:?}"
            );
            assert_eq!(
                rows[0]["retry_attempts"][0]["wait_ms"],
                json!(0.0),
                "{rows:?}"
            );
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

#[tokio::test]
async fn interactions_idempotency_key_does_not_replay_two_requests() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/interactions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(completed_interaction()))
        .expect(2)
        .mount(&server)
        .await;
    let (app, dir) = build_interactions_app_with_config(
        "interactions-idempotency-passthrough",
        json!([interactions_provider(&server.uri())]),
        json!({"fallback": {"mode": "off", "retryCount": 0, "models": []}}),
        json!({"retryBudget": 1, "idempotency": {"enabled": true}}),
    )
    .await;
    for _ in 0..2 {
        let (status, _, _) = post_raw(
            app.clone(),
            "/v1/interactions",
            native_request(false).to_string().into_bytes(),
            &[("idempotency-key", "same-key")],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn chat_to_interactions_json_preserves_text_usage_tools_and_requested_model() {
    let server = MockServer::start().await;
    let mut upstream = completed_interaction();
    upstream["steps"] = json!([
        {"type": "model_output", "content": [{"type": "text", "text": "hello"}]},
        {"type": "function_call", "id": "call_1", "name": "lookup", "arguments": {"q": "x"}},
    ]);
    upstream["usage"] = json!({
        "total_input_tokens": 7,
        "total_output_tokens": 4,
        "total_tokens": 11,
        "total_cached_tokens": 2,
    });
    Mock::given(method("POST"))
        .and(path("/interactions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(upstream))
        .expect(1)
        .mount(&server)
        .await;
    let (app, dir) = build_app(
        "chat-to-interactions-json",
        json!([interactions_provider(&server.uri())]),
        json!([]),
    )
    .await;
    let request = json!({
        "model": "prov-test/m-test",
        "messages": [
            {"role": "system", "content": "be brief"},
            {"role": "user", "content": "hi"},
            {"role": "assistant", "content": null, "tool_calls": [{
                "id": "call_old", "type": "function",
                "function": {"name": "lookup", "arguments": "{\"q\":\"old\"}"}
            }]},
            {"role": "tool", "tool_call_id": "call_old", "content": "{\"ok\":true}"},
        ],
        "tools": [{"type": "function", "function": {
            "name": "lookup", "description": "lookup",
            "parameters": {"type": "object", "properties": {"q": {"type": "string"}}}
        }}],
        "temperature": 0.2,
        "max_tokens": 32,
    });
    let (status, body, _) = send_json(app, "/v1/chat/completions", request, &[]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["model"], json!("prov-test/m-test"));
    assert_eq!(body["choices"][0]["message"]["content"], json!("hello"));
    assert_eq!(body["choices"][0]["finish_reason"], json!("tool_calls"));
    assert_eq!(
        body["choices"][0]["message"]["tool_calls"][0]["function"]["name"],
        json!("lookup")
    );
    assert_eq!(body["usage"]["prompt_tokens"], json!(7));
    assert_eq!(body["usage"]["completion_tokens"], json!(4));
    assert_eq!(body["usage"]["total_tokens"], json!(11));
    assert_eq!(
        body["usage"]["prompt_tokens_details"]["cached_tokens"],
        json!(2)
    );

    let received = server.received_requests().await.unwrap();
    assert_eq!(received[0].url.path(), "/interactions");
    let sent: Value = serde_json::from_slice(&received[0].body).unwrap();
    assert_eq!(sent["model"], json!("m-test"));
    assert_eq!(sent["store"], json!(false));
    assert_eq!(sent["stream"], json!(false));
    assert_eq!(sent["system_instruction"], json!("be brief"));
    assert_eq!(sent["generation_config"]["max_output_tokens"], json!(32));
    assert_eq!(sent["input"][1]["type"], json!("function_call"));
    assert_eq!(sent["input"][2]["type"], json!("function_result"));
    assert_eq!(sent["tools"][0]["name"], json!("lookup"));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn responses_to_interactions_json_preserves_tool_usage_and_requested_model() {
    let server = MockServer::start().await;
    let mut upstream = completed_interaction();
    upstream["steps"] = json!([
        {"type": "function_call", "id": "call_1", "name": "lookup", "arguments": {"q": "x"}},
    ]);
    upstream["usage"] = json!({
        "total_input_tokens": 8,
        "total_output_tokens": 3,
        "total_tokens": 11,
    });
    Mock::given(method("POST"))
        .and(path("/interactions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(upstream))
        .expect(1)
        .mount(&server)
        .await;
    let (app, dir) = build_app(
        "responses-to-interactions-json",
        json!([interactions_provider(&server.uri())]),
        json!([]),
    )
    .await;
    let request = json!({
        "model": "prov-test/m-test",
        "instructions": "be brief",
        "input": [
            {"role": "user", "content": [{"type": "input_text", "text": "hi"}]},
            {"type": "function_call", "id": "fc_1", "call_id": "call_old", "name": "lookup", "arguments": "{\"q\":\"old\"}"},
            {"type": "function_call_output", "call_id": "call_old", "output": "{\"ok\":true}"},
        ],
        "tools": [{"type": "function", "name": "lookup", "parameters": {"type": "object"}}],
    });
    let (status, body, _) = send_json(app, "/v1/responses", request, &[]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["object"], json!("response"));
    assert_eq!(body["model"], json!("prov-test/m-test"));
    assert_eq!(body["status"], json!("completed"));
    assert_eq!(
        body["output"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["type"] == json!("function_call"))
            .count(),
        1,
        "{body}"
    );
    let tool = body["output"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["type"] == json!("function_call"))
        .unwrap();
    assert_eq!(tool["name"], json!("lookup"));
    let arguments: Value = serde_json::from_str(tool["arguments"].as_str().unwrap()).unwrap();
    assert_eq!(arguments, json!({"q": "x"}));
    assert_eq!(body["usage"]["input_tokens"], json!(8));
    assert_eq!(body["usage"]["output_tokens"], json!(3));
    assert_eq!(body["usage"]["total_tokens"], json!(11));

    let received = server.received_requests().await.unwrap();
    let sent: Value = serde_json::from_slice(&received[0].body).unwrap();
    assert_eq!(sent["model"], json!("m-test"));
    assert_eq!(sent["input"][1]["type"], json!("function_call"));
    assert_eq!(sent["input"][2]["type"], json!("function_result"));
    assert_eq!(sent["tools"][0]["type"], json!("function"));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn chat_to_interactions_sse_preserves_text_usage_and_requested_model() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/interactions"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(completed_sse(), "text/event-stream"))
        .expect(1)
        .mount(&server)
        .await;
    let (app, dir) = build_app(
        "chat-to-interactions-sse",
        json!([interactions_provider(&server.uri())]),
        json!([]),
    )
    .await;
    let request = json!({
        "model": "prov-test/m-test",
        "messages": [{"role": "user", "content": "hi"}],
        "stream": true,
    });
    let (status, _, text) = send_stream_body(app, request).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let values = sse_json_values(&text);
    let content: String = values
        .iter()
        .filter_map(|value| value.pointer("/choices/0/delta/content"))
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(content, "hello", "{values:?}");
    assert!(
        values
            .iter()
            .any(|value| value["model"] == json!("prov-test/m-test")),
        "{values:?}"
    );
    assert!(
        values
            .iter()
            .any(|value| value["choices"][0]["finish_reason"] == json!("stop")),
        "{values:?}"
    );
    assert!(
        values
            .iter()
            .any(|value| value["usage"]["total_tokens"] == json!(5)),
        "{values:?}"
    );
    assert!(text.contains("data: [DONE]"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn responses_to_interactions_sse_preserves_tool_usage_and_requested_model() {
    let server = MockServer::start().await;
    let sse = concat!(
        "event: interaction.created\ndata: {\"event_type\":\"interaction.created\",\"interaction\":{\"id\":\"interaction_tool\",\"status\":\"in_progress\",\"model\":\"upstream-model\"}}\n\n",
        "event: step.start\ndata: {\"event_type\":\"step.start\",\"step_index\":0,\"step\":{\"type\":\"function_call\",\"id\":\"call_1\",\"name\":\"lookup\",\"arguments\":{}}}\n\n",
        "event: step.delta\ndata: {\"event_type\":\"step.delta\",\"step_index\":0,\"delta\":{\"type\":\"function_arguments\",\"arguments\":\"{\\\"q\\\":\\\"x\\\"}\"}}\n\n",
        "event: step.stop\ndata: {\"event_type\":\"step.stop\",\"step_index\":0,\"step\":{\"type\":\"function_call\",\"id\":\"call_1\",\"name\":\"lookup\",\"arguments\":{\"q\":\"x\"}}}\n\n",
        "event: interaction.completed\ndata: {\"event_type\":\"interaction.completed\",\"interaction\":{\"id\":\"interaction_tool\",\"status\":\"requires_action\",\"model\":\"upstream-model\",\"steps\":[{\"type\":\"function_call\",\"id\":\"call_1\",\"name\":\"lookup\",\"arguments\":{\"q\":\"x\"}}],\"usage\":{\"total_input_tokens\":8,\"total_output_tokens\":3,\"total_tokens\":11}}}\n\n",
    );
    Mock::given(method("POST"))
        .and(path("/interactions"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(sse, "text/event-stream"))
        .expect(1)
        .mount(&server)
        .await;
    let (app, dir) = build_app(
        "responses-to-interactions-tool-sse",
        json!([interactions_provider(&server.uri())]),
        json!([]),
    )
    .await;
    let request = json!({
        "model": "prov-test/m-test",
        "input": [{"type": "message", "role": "user", "content": [{"type": "input_text", "text": "hi"}]}],
        "tools": [{"type": "function", "name": "lookup", "parameters": {"type": "object"}}],
        "stream": true,
    });
    let (status, _, text) = send_stream_body_path(app, "/v1/responses", request).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let values = sse_json_values(&text);
    assert!(
        values
            .iter()
            .any(|value| value["type"] == json!("response.output_item.done")
                && value["item"]["type"] == json!("function_call")
                && value["item"]["name"] == json!("lookup")),
        "{values:?}"
    );
    let completed = values
        .iter()
        .find(|value| value["type"] == json!("response.completed"))
        .unwrap_or_else(|| panic!("response.completed missing: {values:?}"));
    assert_eq!(completed["response"]["model"], json!("prov-test/m-test"));
    assert_eq!(completed["response"]["usage"]["input_tokens"], json!(8));
    assert_eq!(completed["response"]["usage"]["output_tokens"], json!(3));
    assert_eq!(completed["response"]["usage"]["total_tokens"], json!(11));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn interactions_conversion_rejects_state_builtin_multimodal_and_signature_before_upstream() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(completed_interaction()))
        .mount(&server)
        .await;
    let (app, dir) = build_app(
        "interactions-conversion-reject-matrix",
        json!([interactions_provider(&server.uri())]),
        json!([]),
    )
    .await;
    let cases = [
        (
            "/v1/chat/completions",
            json!({
                "model": "prov-test/m-test",
                "messages": [{"role": "user", "content": "hi"}],
                "previous_response_id": "resp_state",
            }),
            "previous_response_id",
        ),
        (
            "/v1/responses",
            json!({
                "model": "prov-test/m-test",
                "input": "hi",
                "previous_interaction_id": "interaction_state",
            }),
            "previous_interaction_id",
        ),
        (
            "/v1/chat/completions",
            json!({
                "model": "prov-test/m-test",
                "messages": [{"role": "user", "content": "hi"}],
                "tools": [{"type": "web_search"}],
            }),
            "built-in tool",
        ),
        (
            "/v1/chat/completions",
            json!({
                "model": "prov-test/m-test",
                "messages": [{"role": "user", "content": [
                    {"type": "text", "text": "describe"},
                    {"type": "image_url", "image_url": {"url": "https://example.invalid/image.png"}},
                ]}],
            }),
            "only supports text content",
        ),
        (
            "/v1/responses",
            json!({
                "model": "prov-test/m-test",
                "input": [{"type": "reasoning", "encrypted_content": "opaque"}],
            }),
            "encrypted or signed reasoning",
        ),
        (
            "/v1/responses",
            json!({
                "model": "prov-test/m-test",
                "input": [{"role": "user", "content": [{"type": "input_text", "text": "hi", "thoughtSignature": "signed"}]}],
            }),
            "reasoning signatures",
        ),
    ];
    for (path, body, expected) in cases {
        let (status, response, _) = send_json(app.clone(), path, body, &[]).await;
        assert!(
            matches!(status, StatusCode::BAD_REQUEST | StatusCode::BAD_GATEWAY),
            "{path} expected {expected}: {response}"
        );
        assert!(
            response["error"]["message"]
                .as_str()
                .unwrap()
                .contains(expected),
            "{path} expected {expected}: {response}"
        );
    }
    assert_eq!(server.received_requests().await.unwrap().len(), 0);
    let _ = std::fs::remove_dir_all(dir);
}
