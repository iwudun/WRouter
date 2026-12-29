//! P2:客户端空窗心跳（转换后 SSE）。

use super::*;
use std::time::{Duration, Instant};

#[tokio::test]
async fn translated_sse_sends_keepalive_after_first_frame() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        use std::io::{Read, Write};
        let (mut socket, _) = listener.accept().unwrap();
        let mut buf = [0u8; 8192];
        let mut head = Vec::new();
        while !head.windows(4).any(|window| window == b"\r\n\r\n") {
            let n = match socket.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            head.extend_from_slice(&buf[..n]);
        }
        socket
            .write_all(
                b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\n",
            )
            .unwrap();
        let mut send_chunk = |payload: &str| {
            socket
                .write_all(format!("{:x}\r\n{}\r\n", payload.len(), payload).as_bytes())
                .unwrap();
            socket.flush().unwrap();
        };
        // 首帧立刻到达，之后沉默 12s；客户端应在 ~10s 收到注释心跳。
        send_chunk("data: {\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"created\":1,\"model\":\"m-test\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"He\"},\"finish_reason\":null}]}\n\n");
        std::thread::sleep(Duration::from_secs(12));
        send_chunk("data: {\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"created\":1,\"model\":\"m-test\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"llo\"},\"finish_reason\":null}]}\n\n");
        send_chunk("data: [DONE]\n\n");
        socket.write_all(b"0\r\n\r\n").unwrap();
    });
    let (app, dir) = build_app(
        "keepalive-gap",
        json!([provider_entry(
            &format!("http://127.0.0.1:{port}"),
            json!({})
        )]),
        json!([]),
    )
    .await;
    let mut request = Request::builder()
        .method("POST")
        .uri("/v1/messages")
        .header("content-type", "application/json")
        .header("authorization", "Bearer test-token")
        .body(Body::from(
            json!({
                "model": "prov-test/m-test",
                "max_tokens": 16,
                "messages": [{"role": "user", "content": "hi"}],
                "stream": true
            })
            .to_string(),
        ))
        .unwrap();
    request.extensions_mut().insert(axum::extract::ConnectInfo(std::net::SocketAddr::from(([127, 0, 0, 1], 43100))));
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let started = Instant::now();
    let mut body = response.into_body();
    let mut text = String::new();
    let mut keepalive_at = None;
    loop {
        let next = tokio::time::timeout(Duration::from_secs(14), body.frame())
            .await
            .expect("body frame timeout");
        match next {
            Some(Ok(frame)) => {
                if let Some(data) = frame.data_ref() {
                    let chunk = String::from_utf8_lossy(data);
                    text.push_str(&chunk);
                    if keepalive_at.is_none() && chunk.contains(": keepalive") {
                        keepalive_at = Some(started.elapsed());
                    }
                    if chunk.contains("message_stop") {
                        break;
                    }
                }
            }
            Some(Err(error)) => panic!("body error: {error}"),
            None => break,
        }
    }
    let keepalive_at = keepalive_at.expect("应在空窗内收到注释心跳");
    assert!(
        (Duration::from_secs(9)..Duration::from_secs(13)).contains(&keepalive_at),
        "心跳应约在 10s 到达，实测 {:?}",
        keepalive_at
    );
    assert!(text.contains("He") && text.contains("llo"), "{text}");
    assert_eq!(text.matches("event: message_stop").count(), 1, "{text}");
    let _ = std::fs::remove_dir_all(dir);
}
