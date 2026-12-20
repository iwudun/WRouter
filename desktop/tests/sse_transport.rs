//! SSE 传输层回环测试：假 TCP 服务端 → `TcpSseTransport` → 帧解析与停机通告。

use std::io::{BufRead, BufReader, Write};
use std::net::{Shutdown, TcpListener};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::thread;

use serde_json::json;
use wrouter_desktop::client::events::{
    FrameFlow, GatewayEvent, SseFrame, SseNotice, SseTransport, StreamEnd, TcpSseTransport,
    handle_frame,
};

fn serve_once(response: &'static str, expect_token: &'static str) -> (u16, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind listener");
    let port = listener.local_addr().unwrap().port();
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        let mut reader = BufReader::new(stream.try_clone().expect("clone stream"));
        let mut head = String::new();
        loop {
            let mut line = String::new();
            let read = reader.read_line(&mut line).expect("read request");
            if read == 0 {
                break;
            }
            let blank = line == "\r\n" || line == "\n";
            head.push_str(&line);
            if blank {
                break;
            }
        }
        assert!(
            head.starts_with("GET /api/wr/events HTTP/1.1"),
            "请求行: {head}"
        );
        assert!(
            head.to_ascii_lowercase().contains(&format!(
                "x-wrouter-web-auth: {}",
                expect_token.to_ascii_lowercase()
            )),
            "缺少鉴权头: {head}"
        );
        stream
            .write_all(response.as_bytes())
            .expect("write response");
        stream.flush().expect("flush");
        let _ = stream.shutdown(Shutdown::Write);
    });
    (port, handle)
}

#[test]
fn tcp_transport_reads_events_then_stops_on_service_stopping() {
    let response = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: keep-alive\r\n\r\n\
        event: gateway-status\ndata: {\"ok\":true,\"name\":\"WRouter\"}\n\n\
        event: service-stopping\ndata: {\"reason\":\"shutdown\",\"ts\":1}\n\n";
    let (port, server) = serve_once(response, "test-token");
    let mut transport = TcpSseTransport::new(
        port,
        "test-token".to_owned(),
        Arc::new(AtomicBool::new(false)),
    );
    assert!(transport.open(), "200 响应应视为连接成功");
    let mut notices = Vec::new();
    let end = transport
        .read(&mut |frame: SseFrame| handle_frame(frame, &mut |notice| notices.push(notice)));
    assert_eq!(end, StreamEnd::Stopping);
    server.join().expect("server thread");
    assert_eq!(
        notices,
        vec![
            SseNotice::Event(GatewayEvent {
                event_type: "gateway-status".to_owned(),
                data: json!({"ok": true, "name": "WRouter"}),
            }),
            SseNotice::ServiceStopping,
        ],
        "停机通告不进业务事件流，且收到后停止读取"
    );
}

#[test]
fn tcp_transport_open_fails_on_non_200() {
    let response = "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let (port, server) = serve_once(response, "wrong-token");
    let mut transport = TcpSseTransport::new(
        port,
        "wrong-token".to_owned(),
        Arc::new(AtomicBool::new(false)),
    );
    assert!(!transport.open(), "非 200 响应不能建立连接");
    server.join().expect("server thread");
}

#[test]
fn tcp_transport_open_fails_when_port_closed() {
    // 取一个当前没有监听的端口（绑定后立刻释放）。
    let port = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let mut transport = TcpSseTransport::new(
        port,
        "test-token".to_owned(),
        Arc::new(AtomicBool::new(false)),
    );
    assert!(
        !transport.open(),
        "连接被拒时 open 返回 false（走重连退避）"
    );
}

#[test]
fn read_loop_continues_after_regular_frame() {
    // 验证 handle_frame 对普通帧返回 Continue（可继续读）。
    let mut notices = Vec::new();
    let flow = handle_frame(
        SseFrame {
            event: "config-changed".to_owned(),
            data: "{\"scope\":\"providers\"}".to_owned(),
        },
        &mut |notice| notices.push(notice),
    );
    assert_eq!(flow, FrameFlow::Continue);
    assert_eq!(notices.len(), 1);
}
