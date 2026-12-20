//! 后端生命周期：同进程 spawn → wait_ready → 停机信号 → 排空退出（P1 验收）。
//!
//! 用独立临时数据目录与空闲回环端口，绝不触碰真实数据与现网端口。

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use wrouter_desktop::backend::{self, BackendEvent};

fn free_ports(count: usize) -> Vec<u16> {
    let mut picked = Vec::new();
    while picked.len() < count {
        let port = TcpListener::bind(("127.0.0.1", 0))
            .expect("pick free port")
            .local_addr()
            .expect("local addr")
            .port();
        if !picked.contains(&port) && !(3460..=3463).contains(&port) {
            picked.push(port);
        }
    }
    picked
}

#[test]
fn spawn_wait_ready_stop_and_drain_exits_cleanly() {
    let ports = free_ports(3);
    let root: PathBuf =
        std::env::temp_dir().join(format!("wrouter-desktop-lifecycle-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);

    let mut settings = wr_server::settings::Settings::from_env();
    settings.data_dir = root.join("data");
    settings.config_dir = root.join("data").join("config");
    settings.host = "127.0.0.1".to_owned();
    settings.web_host = "127.0.0.1".to_owned();
    settings.gateway_port = ports[0];
    settings.web_port = ports[1];
    settings.proxy_port = ports[2];
    settings.serve_ui = false;
    settings.parent_pid = None;
    settings.ready_file = None;
    settings.auth_token = "lifecycle-token".to_owned();
    settings.capabilities_file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("contracts")
        .join("wrouter-capabilities.json");

    let (tx, rx) = mpsc::channel();
    let mut handle = backend::spawn(settings, move |event| {
        let _ = tx.send(event);
    })
    .expect("spawn backend thread");

    handle
        .wait_ready(Duration::from_secs(60))
        .expect("backend ready within 60s");
    match rx.recv_timeout(Duration::from_secs(10)) {
        Ok(BackendEvent::Ready(Ok(()))) => {}
        other => panic!("首个生命周期事件应为 Ready(Ok(())): {other:?}"),
    }

    // 停掉后台服务：应优雅排空并以 Ok 退出。
    let stopped_at = Instant::now();
    handle.stop();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(BackendEvent::Exited(result)) => {
                assert!(result.is_ok(), "正常停机应返回 Ok: {result:?}");
                break;
            }
            Ok(BackendEvent::Ready(_)) => {}
            Err(error) => panic!("后端未在期限内退出: {error}"),
        }
    }
    assert!(
        stopped_at.elapsed() < Duration::from_secs(30),
        "排空退出不应超时"
    );
    handle.join();
    let _ = std::fs::remove_dir_all(&root);
}
