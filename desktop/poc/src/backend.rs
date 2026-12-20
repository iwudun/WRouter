//! 验证项 5 的后端侧：同进程托管 `wr-server`。
//!
//! 与旧壳 `desktop/src-tauri/src/backend.rs` 同一套 `run_serve_with_shutdown`，差别只在
//! 隔离：数据目录、日志目录、端口全部指向 P0 专用位置，绝不碰真实数据与现网端口。
//! `hold` 是在停机信号之后让服务继续跑的时长，用来模拟「有在途请求要排空」。

use std::net::TcpListener;
use std::path::PathBuf;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use wr_server::settings::Settings;

/// 后端就绪等待上限。
pub const READY_TIMEOUT: Duration = Duration::from_secs(60);

/// 现网端口，P0 一律避开。
const RESERVED: [u16; 4] = [3460, 3461, 3462, 3463];

#[derive(Debug)]
pub enum Event {
    Ready(Result<(), String>),
    Exited(Result<(), String>),
}

pub struct Handle {
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    crash: Option<tokio::sync::oneshot::Sender<()>>,
    pub settings: Settings,
}

impl Handle {
    /// 请求优雅停机；只发一次。
    pub fn stop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }

    /// 模拟后端线程异常退出：直接丢弃服务 future。
    pub fn crash(&mut self) {
        if let Some(crash) = self.crash.take() {
            let _ = crash.send(());
        }
    }
}

pub struct Launch {
    pub handle: Handle,
    pub root: PathBuf,
}

/// 取三个当前空闲的回环端口（监听后立刻释放，留给后端去绑）。
fn free_ports() -> Result<(u16, u16, u16), String> {
    let mut picked = Vec::new();
    while picked.len() < 3 {
        let port = TcpListener::bind(("127.0.0.1", 0))
            .map_err(|error| format!("取空闲端口失败: {error}"))?
            .local_addr()
            .map_err(|error| error.to_string())?
            .port();
        if !RESERVED.contains(&port) && !picked.contains(&port) {
            picked.push(port);
        }
    }
    Ok((picked[0], picked[1], picked[2]))
}

/// 启动后端线程。`root` 是 P0 专用数据目录（须是绝对路径）。
pub fn launch(
    root: PathBuf,
    hold: Duration,
    on_event: impl Fn(Event) + Send + Sync + 'static,
) -> Result<Launch, String> {
    if !root.is_absolute() {
        return Err(format!("数据目录必须是绝对路径: {}", root.display()));
    }
    if !root.join("p0-marker").is_file() {
        // 只在空目录里落标记：目录里已有别的东西就不往里写。
        if root.exists() && root.read_dir().map_err(|e| e.to_string())?.next().is_some() {
            return Err(format!(
                "数据目录非空且没有 P0 标记，拒绝使用: {}",
                root.display()
            ));
        }
        std::fs::create_dir_all(&root).map_err(|error| format!("建数据目录失败: {error}"))?;
        std::fs::write(root.join("p0-marker"), b"wrouter poc p0 data dir\n")
            .map_err(|error| format!("写标记失败: {error}"))?;
    }
    let (gateway_port, web_port, proxy_port) = free_ports()?;
    let log_dir = root.join("logs");
    // SAFETY: 进程还只有一个线程，此后不再改这些环境变量。
    unsafe {
        std::env::set_var("WROUTER_DATA_DIR", &root);
        std::env::set_var("WROUTER_LOG_DIR", &log_dir);
        std::env::set_var("WROUTER_GATEWAY_PORT", gateway_port.to_string());
        std::env::set_var("WROUTER_WEB_PORT", web_port.to_string());
        std::env::set_var("WROUTER_PROXY_PORT", proxy_port.to_string());
        std::env::set_var("WROUTER_MANAGED_BY", "embedded");
        std::env::set_var("WROUTER_SERVE_UI", "0");
    }
    let mut settings = Settings::from_env();
    settings.host = "127.0.0.1".to_owned();
    settings.web_host = "127.0.0.1".to_owned();
    settings.serve_ui = false;
    settings.parent_pid = None;
    settings.ready_file = None;
    settings.gateway_port = gateway_port;
    settings.web_port = web_port;
    settings.proxy_port = proxy_port;
    if !wr_server::logging::init_with_file(&log_dir) {
        eprintln!("[poc] 文件日志未安装(可能已初始化): {}", log_dir.display());
    }
    wr_server::install_panic_hook();
    eprintln!(
        "[poc] 后端启动 data_dir={} gateway=127.0.0.1:{gateway_port} web=127.0.0.1:{web_port} proxy=127.0.0.1:{proxy_port}",
        root.display()
    );

    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let (crash_tx, crash_rx) = tokio::sync::oneshot::channel::<()>();
    let on_event: std::sync::Arc<dyn Fn(Event) + Send + Sync> = std::sync::Arc::new(on_event);
    let on_event_in = on_event.clone();
    let settings_out = settings.clone();
    std::thread::Builder::new()
        .name("wrouter-poc-backend".to_owned())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    let message = format!("构建 tokio runtime 失败: {error}");
                    on_event(Event::Ready(Err(message.clone())));
                    on_event(Event::Exited(Err(message)));
                    return;
                }
            };
            let result = runtime.block_on(async move {
                let on_event = on_event_in;
                // 与旧壳一致：服务 future 不是 Send，直接在本线程的 runtime 上推进。
                let mut server = Box::pin(wr_server::run_serve_with_shutdown(
                    settings.clone(),
                    async move {
                        let _ = stop_rx.await;
                        tokio::time::sleep(hold).await;
                    },
                ));
                let readiness = tokio::select! {
                    biased;
                    result = &mut server => Err(match result {
                        Ok(()) => "后端已提前退出(未报错)".to_owned(),
                        Err(error) => format!("后端启动失败: {error}"),
                    }),
                    result = health_probe(web_port) => result,
                };
                match readiness {
                    Ok(()) => {
                        on_event(Event::Ready(Ok(())));
                        tokio::select! {
                            result = server.as_mut() => result
                                .map_err(|error| format!("后端异常结束: {error}")),
                            // 模拟异常退出：离开本块时服务 future 被直接丢弃。
                            _ = crash_rx => Err("模拟：后端线程异常退出".to_owned()),
                        }
                    }
                    Err(message) => {
                        on_event(Event::Ready(Err(message.clone())));
                        drop(server);
                        Err(message)
                    }
                }
            });
            on_event(Event::Exited(result));
        })
        .map_err(|error| format!("启动后端线程失败: {error}"))?;

    Ok(Launch {
        handle: Handle {
            stop: Some(stop_tx),
            crash: Some(crash_tx),
            settings: settings_out,
        },
        root,
    })
}

/// 轮询管理面健康端点，直到就绪或超时。
async fn health_probe(web_port: u16) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + READY_TIMEOUT;
    loop {
        if health_ok(web_port).await {
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(format!(
                "后端启动超时({}s,管理面端口 {web_port})",
                READY_TIMEOUT.as_secs()
            ));
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

async fn health_ok(web_port: u16) -> bool {
    let Ok(mut stream) = tokio::net::TcpStream::connect(("127.0.0.1", web_port)).await else {
        return false;
    };
    let request = "GET /api/v1/health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n";
    if stream.write_all(request.as_bytes()).await.is_err() {
        return false;
    }
    let mut buffer = [0u8; 128];
    let Ok(Ok(read)) = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut buffer)).await
    else {
        return false;
    };
    String::from_utf8_lossy(&buffer[..read]).starts_with("HTTP/1.1 200")
}
