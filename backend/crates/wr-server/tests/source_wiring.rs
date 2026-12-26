//! 生产接线守卫（20261226_01）：`run_serve_with_shutdown` 必须把
//! `ConnectInfo<SocketAddr>` 注入网关路由器，否则回环请求会被判为局域网，
//! 仅本地密钥会被误拒、日志徽章全错。

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use rusqlite::Connection;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};
use wr_app::ports::RequestLogStore as _;
use wr_server::settings::Settings;

fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    port
}

fn http_get(port: u16, path: &str) -> Option<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    stream
        .write_all(
            format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .ok()?;
    let mut buf = String::new();
    stream.read_to_string(&mut buf).ok()?;
    Some(buf)
}

fn http_post(port: u16, path: &str, headers: &[(&str, &str)], body: &str) -> Option<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .ok()?;
    let mut request = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    request.push_str(body);
    stream.write_all(request.as_bytes()).ok()?;
    let mut buf = String::new();
    stream.read_to_string(&mut buf).ok()?;
    Some(buf)
}

fn wait_for_health(port: u16, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Some(response) = http_get(port, "/health")
            && response.starts_with("HTTP/1.1 200")
        {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

fn seed_config(data_dir: &std::path::Path, upstream_uri: &str) {
    let payload = json!({
        "version": 2,
        "Providers": [{
            "id": "prov-test",
            "name": "prov-test",
            "api_base_url": upstream_uri,
            "protocol": "openai",
            "models": ["m-test"],
            "max_retries": 0
        }],
        "APIKEYS": [{
            "key": "sk-local",
            "enabled": true,
            "name": "Local",
            "allowedSource": "local"
        }]
    });
    let connection = Connection::open(data_dir.join("config.sqlite")).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS app_config (id INTEGER PRIMARY KEY CHECK (id = 1), payload TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS secrets (name TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )
        .unwrap();
    connection.execute("DELETE FROM app_config", []).unwrap();
    connection.execute("DELETE FROM secrets", []).unwrap();
    connection
        .execute(
            "INSERT INTO app_config(id, payload) VALUES(1, ?1)",
            [payload.to_string()],
        )
        .unwrap();
}

#[test]
fn gateway_serves_loopback_requests_as_local_source() {
    let mock_rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let mock_server = mock_rt.block_on(MockServer::start());
    mock_rt.block_on(async {
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "up-ok",
                "object": "chat.completion",
                "created": 1,
                "model": "m-test",
                "choices": [{
                    "index": 0,
                    "message": {"role": "assistant", "content": "hello"},
                    "finish_reason": "stop"
                }],
                "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
            })))
            .mount(&mock_server)
            .await;
    });

    let data_dir = std::env::temp_dir().join(format!("wr-source-wiring-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    seed_config(&data_dir, &mock_server.uri());

    let mut settings = Settings::from_env();
    settings.host = "127.0.0.1".to_owned();
    settings.web_host = "127.0.0.1".to_owned();
    settings.gateway_port = free_port();
    settings.web_port = free_port();
    settings.data_dir = data_dir.clone();
    settings.config_dir = data_dir.join("config");
    settings.auth_token = "test-source-token".to_owned();
    settings.ready_file = None;
    settings.parent_pid = None;
    let gateway_port = settings.gateway_port;

    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let handle = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("构建 tokio runtime 失败");
        runtime.block_on(async move {
            wr_server::run_serve_with_shutdown(settings, async move {
                let _ = stop_rx.await;
            })
            .await
        })
    });

    assert!(
        wait_for_health(gateway_port, Duration::from_secs(60)),
        "网关面未在 60s 内就绪(port={gateway_port})"
    );
    let response = http_post(
        gateway_port,
        "/v1/chat/completions",
        &[
            ("x-api-key", "sk-local"),
            ("x-request-id", "req-real-local"),
        ],
        &json!({"model": "prov-test/m-test", "messages": []}).to_string(),
    )
    .expect("网关应响应回环请求");
    assert!(
        response.starts_with("HTTP/1.1 200"),
        "仅本地密钥经回环应放行（ConnectInfo 未接线会误判局域网→403）: {response}"
    );
    assert!(response.contains("hello"), "上游响应应透传: {response}");

    stop_tx.send(()).expect("发送停机信号失败");
    let result = handle.join().expect("后端线程 panic");
    assert!(
        result.is_ok(),
        "run_serve_with_shutdown 返回错误: {result:?}"
    );

    let check_rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    check_rt.block_on(async {
        let store = wr_infra::sqlite::SqliteStore::open(&data_dir)
            .await
            .unwrap();
        let rows = store.list_request_logs(10).await.unwrap();
        let row = rows
            .iter()
            .find(|row| row["request_id"] == json!("req-real-local"))
            .expect("回环请求应落库");
        assert_eq!(row["request_source"], json!("local"));
        let page = store
            .query_request_logs(&json!({"page": 1, "pageSize": 25}), &[])
            .await
            .unwrap();
        let item = page["items"]
            .as_array()
            .and_then(|items| {
                items
                    .iter()
                    .find(|item| item["requestId"] == json!("req-real-local"))
            })
            .expect("投影行应带平台请求");
        assert_eq!(item["requestSource"], json!("local"));
        store.close().await;
    });
    let _ = std::fs::remove_dir_all(&data_dir);
    mock_rt.shutdown_background();
}
