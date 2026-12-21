//! WRouter 桌面壳（方案 20261219_02）：CPUI 原生界面 + 同进程后端。
//!
//! 模块划分见方案 §3.4：`features/` 按域聚合（P3 起 `config` / `shell` / `quickstart`），
//! `ui/` 放主题、通用控件与 i18n，`backend` / `client` / `runtime` / `platform` 为支撑层。

pub mod app;
pub mod backend;
pub mod client;
pub mod features;
pub mod log;
pub mod platform;
pub mod runtime;
pub mod ui;
pub mod widgets;

use std::sync::Arc;
use std::time::Instant;

use cpui::{Appearance, Bitmap, Options};
use cpui_desktop::SingleInstance;

use app::{DesktopApp, Runtime};
use client::management::{DEFAULT_TIMEOUT, HttpClient, ManagementApi};

/// 窗口图标（任务栏与标题栏；exe 图标由 `build.rs` 嵌入）。
const ICON_PNG: &[u8] = include_bytes!("../assets/icons/128x128.png");

/// 应用启动：装配设置 → 壳日志 → 后端就绪探测 → CPUI 窗口。
///
/// `instance` 是 `main` 第一步取得的单实例句柄（检测失败时为 `None`，仍继续运行）。
/// 返回进程退出码；启动失败已用系统消息框提示。
pub fn run(instance: Option<SingleInstance>) -> i32 {
    // 1. 装配设置与壳日志（必须在任何 tracing / 后端线程之前）。
    let settings = backend::build_settings();
    let log_dir = backend::log_dir(&settings);
    log::init(&log_dir);
    log::backend_start(
        wr_server::VERSION,
        &settings.data_dir.display().to_string(),
        &log_dir.display().to_string(),
    );

    // 2. 管理面 HTTP 客户端（只连回环；请求跑在独立线程）。
    let client: Arc<dyn ManagementApi> = match HttpClient::new(
        settings.web_port,
        settings.auth_token.clone(),
        DEFAULT_TIMEOUT,
    ) {
        Ok(client) => Arc::new(client),
        Err(message) => return fail_startup(&message),
    };

    // 3. Update 通道 + 同进程后端线程。
    let (post, rx) = runtime::channel::Post::new();
    let backend_post = post.clone();
    let handle = match backend::spawn(settings.clone(), move |event| {
        backend_post.send(runtime::channel::Update::Backend(event));
    }) {
        Ok(handle) => handle,
        Err(message) => return fail_startup(&message),
    };

    // 4. 等后端就绪（60s）。失败：系统消息框提示后退出（此时窗口尚未创建）。
    let started = Instant::now();
    if let Err(message) = handle.wait_ready(backend::READY_TIMEOUT) {
        return fail_startup(&message);
    }
    log::backend_ready(started.elapsed().as_millis(), settings.web_port);

    // 5. 主题与字体（D5/D6：Inter + MiSans 编译期内嵌；System 跟随系统亮暗）。
    let (light, _) = ui::theme::theme(false);
    let (dark, _) = ui::theme::theme(true);
    // D8：自绘标题栏 —— 不要系统标题栏，拖拽与三键由壳绘制（P3 自绘标题栏）。
    let mut options = Options::new("WRouter")
        .size(app::WINDOW_WIDTH, app::WINDOW_HEIGHT)
        .min_size(app::WINDOW_MIN_WIDTH, app::WINDOW_MIN_HEIGHT)
        .app_id(platform::single_instance::APP_ID)
        .fonts(ui::fonts::font_set())
        .themes(light, dark)
        .appearance(Appearance::System)
        .decorations(false);
    if let Ok(icon) = Bitmap::from_png(ICON_PNG) {
        options = options.icon(icon);
    }

    // 配置加载（含开机自启对账）在 `DesktopApp::new` 内发起。
    let app = DesktopApp::new(Runtime {
        post,
        rx,
        client,
        backend: handle,
        instance,
        web_port: settings.web_port,
        token: settings.auth_token.clone(),
        log_dir,
        data_dir: settings.data_dir.clone(),
    });

    match cpui::run(options, app) {
        Ok(()) => 0,
        Err(error) => {
            let message = format!("界面运行失败: {error}");
            log::fatal(&message);
            platform::system_error_box("WRouter 运行失败", &message);
            1
        }
    }
}

fn fail_startup(message: &str) -> i32 {
    log::fatal(message);
    platform::system_error_box("WRouter 启动失败", message);
    1
}
