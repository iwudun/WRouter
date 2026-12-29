//! 后端**同进程**托管（方案 §5.1）。
//!
//! 后端跑在独立线程 + 独立 tokio runtime 上，复用 CLI 同一套
//! [`wr_server::run_serve_with_shutdown`]。关闭窗口 → 停机信号 → 双面优雅停机 →
//! WAL checkpoint 落库 → 线程退出 → 壳收到退出事件后再关窗退出进程。

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use wr_server::settings::Settings;

/// 后端就绪等待上限（秒）。
pub const READY_TIMEOUT: Duration = Duration::from_secs(60);

/// 随包契约文件名（安装器放进安装目录，与 exe 同级）。
pub const CAPABILITIES_FILENAME: &str = "wrouter-capabilities.json";

/// 后端线程生命周期事件（经 `Update` 通道回传主线程）。
#[derive(Debug, Clone)]
pub enum BackendEvent {
    /// 启动结果：管理面 + 网关面双面监听成功或失败原因。
    Ready(Result<(), String>),
    /// 退出结果：`Ok(())` = 收到停机信号后的正常停机；`Err` = 异常结束。
    Exited(Result<(), String>),
}

/// 后端线程句柄：负责「等就绪」与「停机」。
pub struct BackendHandle {
    ready: Receiver<Result<(), String>>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl BackendHandle {
    /// 阻塞等待后端就绪（管理面 + 网关面双面监听成功）。
    pub fn wait_ready(&self, timeout: Duration) -> Result<(), String> {
        match self.ready.recv_timeout(timeout) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(message)) => Err(message),
            Err(RecvTimeoutError::Timeout) => Err(format!("后端启动超时({}s)", timeout.as_secs())),
            Err(RecvTimeoutError::Disconnected) => Err("后端线程意外退出".to_string()),
        }
    }

    /// 发停机信号（不阻塞等待线程收尾）。重复调用无效果。
    pub fn stop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }

    /// 等后端线程收尾（双面优雅停机 + WAL checkpoint）。
    pub fn join(&mut self) {
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }

    /// 停机并等待收尾。
    pub fn shutdown(&mut self) {
        self.stop();
        self.join();
    }
}

impl Drop for BackendHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// 启动后端线程（同进程）。生命周期事件经 `on_event` 回传，调用方负责
/// `wait_ready` 与停机。`on_event` 在就绪时也会收到 [`BackendEvent::Ready`]。
pub fn spawn(
    settings: Settings,
    on_event: impl Fn(BackendEvent) + Send + Sync + 'static,
) -> Result<BackendHandle, String> {
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let web_port = settings.web_port;
    let on_event = std::sync::Arc::new(on_event);

    let thread = std::thread::Builder::new()
        .name("wrouter-backend".to_owned())
        .spawn(move || {
            // 内嵌后端只服务本机管理面与网关；按核数开满 Tokio worker 会
            // 给每个线程留栈和 allocator 堆，这里封顶 4 个并限制阻塞池。
            let workers = std::thread::available_parallelism()
                .map_or(2, |value| value.get())
                .clamp(2, 4);
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(workers)
                .max_blocking_threads(8)
                // worker 线程空闲时顺手回收自己堆里的 mimalloc 空闲页：
                // 请求响应缓冲常在 worker 上分配、跨线程释放，UI 线程的
                // mi_collect 收不到这些留存。
                .on_thread_park(crate::platform::memory::collect_free_pages_throttled)
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    let message = format!("构建 tokio runtime 失败: {error}");
                    let _ = ready_tx.send(Err(message.clone()));
                    on_event(BackendEvent::Ready(Err(message.clone())));
                    on_event(BackendEvent::Exited(Err(message)));
                    return;
                }
            };
            let on_event_exit = on_event.clone();
            let final_result = runtime.block_on(async move {
                // 后端 future 不是 Send（wr-server 的 shutdown_request_logs 在 await
                // 之间持有 MutexGuard），不能 tokio::spawn：直接在本线程 runtime 上
                // block_on；就绪探测用 select! 与服务器并行推进，不能把探测写进
                // select! 分支体里 await（那样服务器 future 暂停轮询 → 健康检查死锁）。
                let mut server =
                    Box::pin(wr_server::run_serve_with_shutdown(settings, async move {
                        let _ = stop_rx.await;
                    }));
                let readiness = tokio::select! {
                    biased;
                    result = &mut server => Err(match result {
                        Ok(()) => "后端已提前退出(未报错)".to_string(),
                        Err(error) => format!("后端启动失败: {error}"),
                    }),
                    result = health_probe(web_port) => result,
                };
                match readiness {
                    Ok(()) => {
                        let _ = ready_tx.send(Ok(()));
                        on_event(BackendEvent::Ready(Ok(())));
                        match server.await {
                            Ok(()) => Ok(()),
                            Err(error) => Err(format!("后端异常结束: {error}")),
                        }
                    }
                    Err(message) => {
                        let _ = ready_tx.send(Err(message.clone()));
                        on_event(BackendEvent::Ready(Err(message.clone())));
                        // 启动失败 → 丢弃服务器 future（取消本次启动）。
                        drop(server);
                        Err(message)
                    }
                }
            });
            on_event_exit(BackendEvent::Exited(final_result));
        })
        .map_err(|error| format!("启动后端线程失败: {error}"))?;

    Ok(BackendHandle {
        ready: ready_rx,
        stop: Some(stop_tx),
        thread: Some(thread),
    })
}

/// 轮询管理面健康端点，直到服务就绪或超时。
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

/// 裸 TCP 打一次 `GET /api/v1/health`（免认证），判断管理面是否已服务。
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

// ---------------------------------------------------------------------------
// 设置装配
// ---------------------------------------------------------------------------

/// 装配桌面壳的后端设置（方案 §5.1）：
///
/// - 只监听回环 `127.0.0.1`（网关面与管理面都固定回环，外部网关开关由运行期
///   `applyGatewayAddress` 切换）；
/// - 不再托管任何前端静态资源（D1 不再使用浏览器）；
/// - `capabilities_file` 指向随包契约文件（与 exe 同级，见 [`resolve_capabilities_file`]）；
/// - 没有父进程探活、没有 ready 文件；
/// - 数据目录默认 `%APPDATA%\WRouter\data`（`WROUTER_DATA_DIR` 可覆盖）。
pub fn build_settings() -> Settings {
    if std::env::var_os("WROUTER_DATA_DIR").is_none() {
        let data_dir = default_data_dir();
        // SAFETY: 桌面壳启动早期（单线程、任何子线程创建之前）设置进程级环境
        // 变量，此后不再修改 → 不存在与其他线程的并发读写。
        unsafe {
            std::env::set_var("WROUTER_DATA_DIR", &data_dir);
        }
    }
    // 告知后端「托管方式 = embedded」：桌面壳内嵌时拒绝页面「停止服务」。
    unsafe {
        std::env::set_var("WROUTER_MANAGED_BY", "embedded");
    }
    let mut settings = Settings::from_env();
    settings.host = "127.0.0.1".to_owned();
    settings.web_host = "127.0.0.1".to_owned();
    settings.parent_pid = None;
    settings.ready_file = None;
    let env_override = std::env::var_os("WROUTER_CAPABILITIES_FILE").is_some();
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    settings.capabilities_file = resolve_capabilities_file(
        exe_dir.as_deref(),
        env_override,
        settings.capabilities_file.clone(),
    );
    settings
}

/// 解析能力契约文件位置：显式环境变量优先；否则找 exe 同级的随包文件；
/// 都没有时保留 `Settings::from_env` 的源码树默认值（开发态）。
pub fn resolve_capabilities_file(
    exe_dir: Option<&Path>,
    env_override: bool,
    default: PathBuf,
) -> PathBuf {
    if env_override {
        return default;
    }
    if let Some(dir) = exe_dir {
        let packaged = dir.join(CAPABILITIES_FILENAME);
        if packaged.is_file() {
            return packaged;
        }
    }
    default
}

/// 桌面壳的默认数据目录（不区分构建类型，统一运行态路径）。
fn default_data_dir() -> PathBuf {
    production_data_dir()
}

/// 桌面壳运行日志目录（与后端日志同目录）。
///
/// - `WROUTER_LOG_DIR` 显式覆盖；
/// - Windows / macOS → 数据目录的同级 `logs/`；
/// - Linux → 数据目录内 `logs/`。
pub fn log_dir(settings: &Settings) -> PathBuf {
    if let Some(dir) = std::env::var_os("WROUTER_LOG_DIR") {
        return PathBuf::from(dir);
    }
    resolve_log_dir(&settings.data_dir)
}

fn resolve_log_dir(data_dir: &Path) -> PathBuf {
    if cfg!(any(target_os = "windows", target_os = "macos")) {
        data_dir
            .parent()
            .map(|parent| parent.join("logs"))
            .unwrap_or_else(|| data_dir.join("logs"))
    } else {
        data_dir.join("logs")
    }
}

/// 发布态数据目录（Windows `%APPDATA%\WRouter\data`，Linux `~/.wrouter`）。
fn production_data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        let appdata = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| home_dir().map(|home| home.join("AppData").join("Roaming")))
            .unwrap_or_else(|| PathBuf::from("."));
        appdata.join("WRouter").join("data")
    }
    #[cfg(target_os = "macos")]
    {
        home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Library")
            .join("Application Support")
            .join("WRouter")
            .join("data")
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".wrouter")
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    #[test]
    #[cfg(target_os = "windows")]
    fn windows_production_data_dir_matches_convention() {
        let expected = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .expect("Windows 宿主应有 APPDATA")
            .join("WRouter")
            .join("data");
        assert_eq!(super::production_data_dir(), expected);
    }

    #[test]
    #[cfg(all(unix, not(target_os = "macos")))]
    fn linux_production_data_dir_matches_service_convention() {
        let expected = std::env::var_os("HOME")
            .map(PathBuf::from)
            .expect("Linux 宿主应有 HOME")
            .join(".wrouter");
        assert_eq!(super::production_data_dir(), expected);
    }

    #[test]
    fn production_log_dir_matches_platform_convention() {
        let data = super::production_data_dir();
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        let expected = data.parent().expect("生产数据目录应有父目录").join("logs");
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let expected = data.join("logs");
        assert_eq!(super::resolve_log_dir(&data), expected);
    }

    #[test]
    fn capabilities_prefers_packaged_file_next_to_exe() {
        let dir = std::env::temp_dir().join(format!("wrouter-caps-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let default = dir.join("fallback.json");
        // 目录里没有随包文件 → 保留默认（开发态源码树路径）。
        assert_eq!(
            super::resolve_capabilities_file(Some(&dir), false, default.clone()),
            default
        );
        // 环境变量覆盖优先于随包文件。
        std::fs::write(dir.join(super::CAPABILITIES_FILENAME), b"{}").unwrap();
        assert_eq!(
            super::resolve_capabilities_file(Some(&dir), true, default.clone()),
            default
        );
        assert_eq!(
            super::resolve_capabilities_file(Some(&dir), false, default),
            dir.join(super::CAPABILITIES_FILENAME)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
