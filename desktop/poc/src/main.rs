//! WRouter 前端 CPUI 原生重构 P0 预研（方案 20261219_02 §4）的窗口程序。
//!
//! 八项验证里七项各占一页，左侧导航切换；产出是决策依据，不进发布物。
//!
//! 运行参数（均可选）：
//! - `--page <1..7>`：启动后直接进入该页
//! - `--size <宽>x<高>`：窗口尺寸（逻辑像素），默认 1280x820
//! - `--dark`：暗色主题
//! - `--fonts <目录>`：InterVariable / MiSans 字体所在目录；缺省读 `WROUTER_POC_FONTS`
//! - `--font-mode <system|regular|full>`：系统字体 / Inter + MiSans Regular / 再加 Semibold
//! - `--reduce-motion`：关闭动效
//! - `--drain-ms <毫秒>`：停机信号后让后端继续跑多久（模拟在途请求排空）
//! - `--auto <场景>`：无人值守跑完一个场景后退出，结果以 `[poc] {json}` 打到 stderr
//! - `--selfcheck`：不开窗口，确认进程能起、字体能加载后退出（安装冒烟用）
//!
//! 自动场景：`first-frame`、`idle`、`scroll`、`bars`、`chart`、`json`、`sse`。

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpui::{App, AppControl, Appearance, IconName, MotionEffects, Options, Ui, Window};

use wrouter_poc::metrics::Metrics;
use wrouter_poc::pages::Page;
use wrouter_poc::theme::Tokens;
use wrouter_poc::{Msg, Post, pages, procinfo, start, theme};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Auto {
    FirstFrame,
    Idle,
    Scroll,
    Bars,
    Chart,
    Json,
    Sse,
}

/// 自动场景的运行时长。
const AUTO_RUN: Duration = Duration::from_secs(6);
/// 空闲测量前的预热。
const IDLE_WARMUP: Duration = Duration::from_secs(3);
/// 空闲测量的窗口。
const IDLE_WINDOW: Duration = Duration::from_secs(5);
/// 自动场景的看门狗间隔。
const WATCHDOG: Duration = Duration::from_millis(500);
/// SSE 场景的上限：6 秒运行 + 最长 12 秒排空 + 余量，超了按「排空卡住」报告而不是挂着。
const SSE_TIMEOUT: Duration = Duration::from_secs(90);

struct Args {
    page: Option<Page>,
    size: (f32, f32),
    dark: bool,
    fonts: PathBuf,
    font_mode: theme::FontMode,
    reduce_motion: bool,
    drain: Duration,
    auto: Option<Auto>,
    selfcheck: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        page: None,
        size: (1280.0, 820.0),
        dark: false,
        fonts: std::env::var_os("WROUTER_POC_FONTS")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir),
        font_mode: theme::FontMode::Full,
        reduce_motion: false,
        drain: Duration::ZERO,
        auto: None,
        selfcheck: false,
    };
    let mut values = std::env::args().skip(1);
    while let Some(arg) = values.next() {
        let mut next = |name: &str| values.next().ok_or_else(|| format!("{name} 缺少参数值"));
        match arg.as_str() {
            "--page" => {
                let value = next("--page")?;
                let number: usize = value.parse().map_err(|_| "--page 要 1..7")?;
                args.page = Some(
                    pages::PAGES
                        .get(number - 1)
                        .map(|entry| entry.1)
                        .ok_or("--page 要 1..7")?,
                );
            }
            "--size" => {
                let value = next("--size")?;
                let (w, h) = value.split_once('x').ok_or("--size 形如 1280x820")?;
                args.size = (
                    w.parse().map_err(|_| "--size 宽不是数字")?,
                    h.parse().map_err(|_| "--size 高不是数字")?,
                );
            }
            "--dark" => args.dark = true,
            "--fonts" => args.fonts = PathBuf::from(next("--fonts")?),
            "--font-mode" => {
                args.font_mode = match next("--font-mode")?.as_str() {
                    "system" => theme::FontMode::System,
                    "regular" => theme::FontMode::RegularOnly,
                    "full" => theme::FontMode::Full,
                    _ => return Err("--font-mode 取 system / regular / full".to_owned()),
                }
            }
            "--reduce-motion" => args.reduce_motion = true,
            "--drain-ms" => {
                let value: u64 = next("--drain-ms")?
                    .parse()
                    .map_err(|_| "--drain-ms 不是数字")?;
                args.drain = Duration::from_millis(value);
            }
            "--auto" => {
                args.auto = Some(match next("--auto")?.as_str() {
                    "first-frame" => Auto::FirstFrame,
                    "idle" => Auto::Idle,
                    "scroll" => Auto::Scroll,
                    "bars" => Auto::Bars,
                    "chart" => Auto::Chart,
                    "json" => Auto::Json,
                    "sse" => Auto::Sse,
                    other => return Err(format!("未知场景 {other}")),
                });
            }
            "--selfcheck" => args.selfcheck = true,
            other => return Err(format!("未知参数 {other}")),
        }
    }
    Ok(args)
}

struct PoC {
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    post: Option<Post>,
    page: Page,
    dark: bool,
    custom_titlebar: bool,
    reduce_motion: bool,
    metrics: Metrics,
    tokens: Tokens,
    chart: pages::chart::Chart,
    markdown: pages::markdown::Markdown,
    json_tree: pages::json_tree::JsonTree,
    ime_font: pages::ime_font::ImeFont,
    sse: pages::sse::Sse,
    interact: pages::interact::Interact,
    render: pages::render::Render,
    display: Arc<Mutex<Option<String>>>,
    auto: Option<AutoRun>,
}

struct AutoRun {
    kind: Auto,
    ready: bool,
    started: Option<Instant>,
    /// 场景开始时的帧数与样本起点，用来只统计场景期间的帧。
    frames_a: u64,
    samples_a: usize,
    idle_armed: bool,
    idle_a: Option<procinfo::ProcSample>,
    idle_deadline: Option<Instant>,
    /// 排空开始时的帧数。
    drain_frames_a: Option<u64>,
}

fn report(value: serde_json::Value) {
    eprintln!("[poc] {value}");
}

/// 显示器信息另起线程取（PowerShell 慢），页面里只读结果。
fn spawn_display_probe(display: Arc<Mutex<Option<String>>>) {
    std::thread::spawn(move || {
        let script = "Get-CimInstance Win32_VideoController | ForEach-Object { \"$($_.Name) $($_.CurrentHorizontalResolution)x$($_.CurrentVerticalResolution)@$($_.CurrentRefreshRate)Hz\" }";
        let text = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| "显示器信息不可用".to_owned());
        *display.lock().unwrap_or_else(|e| e.into_inner()) = Some(text);
    });
}

impl PoC {
    fn new(args: &Args) -> PoC {
        let (tx, rx) = std::sync::mpsc::channel();
        let page = args.page.unwrap_or(Page::Chart);
        let auto = args.auto.map(|kind| AutoRun {
            kind,
            ready: false,
            started: None,
            frames_a: 0,
            samples_a: 0,
            idle_armed: false,
            idle_a: None,
            idle_deadline: None,
            drain_frames_a: None,
        });
        let mut poc = PoC {
            tx,
            rx,
            post: None,
            page,
            dark: args.dark,
            custom_titlebar: false,
            reduce_motion: args.reduce_motion,
            metrics: Metrics::default(),
            tokens: theme::theme(args.dark).1,
            chart: pages::chart::Chart::new(),
            markdown: pages::markdown::Markdown::new(pages::markdown::SAMPLE),
            json_tree: pages::json_tree::JsonTree::new(),
            ime_font: pages::ime_font::ImeFont::new(),
            sse: pages::sse::Sse::new(args.drain),
            interact: pages::interact::Interact::new(),
            render: pages::render::Render::new(),
            display: Arc::new(Mutex::new(None)),
            auto,
        };
        // 自动场景落到的页面与开关。
        match args.auto {
            Some(Auto::Scroll) => {
                poc.page = Page::Render;
                poc.render.mode = pages::render::Mode::ScrollList;
                poc.render.auto = true;
            }
            Some(Auto::Bars) => {
                poc.page = Page::Render;
                poc.render.mode = pages::render::Mode::Bars;
            }
            Some(Auto::Chart) => {
                poc.page = Page::Chart;
                poc.chart.force_repaint = true;
                poc.chart.auto_sweep = true;
            }
            Some(Auto::Json) => {
                poc.page = Page::JsonTree;
                poc.json_tree.size = pages::json_tree::Size::M4;
            }
            Some(Auto::Sse) => {
                poc.page = Page::Sse;
                poc.sse.auto_run = Some(AUTO_RUN);
            }
            _ => {}
        }
        poc
    }

    fn auto_tick(&mut self, ui: &mut Ui<'_>) {
        let now = Instant::now();
        let metrics = &self.metrics;
        let mut done: Option<serde_json::Value> = None;
        if self.auto.is_some() {
            // 看门狗：界面静止时不会再进 `ui`，截止判断就永远轮不到；定时重绘保证场景能跑完。
            ui.request_repaint_after(WATCHDOG);
        }
        if let Some(auto) = self.auto.as_mut() {
            match auto.kind {
                Auto::FirstFrame => {
                    if let Some(first) = metrics.first_frame_at {
                        done = Some(serde_json::json!({
                            "scenario": "first-frame",
                            "first_frame_ms": first.as_secs_f64() * 1000.0,
                            "frames": metrics.frames_seen,
                            "proc": procinfo::sample(),
                        }));
                    } else {
                        // 首帧要等下一帧才被记入：主动再要一帧。
                        ui.request_repaint();
                    }
                }
                Auto::Idle => {
                    if !auto.idle_armed {
                        if now.duration_since(start()) >= IDLE_WARMUP {
                            auto.idle_armed = true;
                            auto.idle_a = procinfo::sample();
                            auto.frames_a = metrics.frames_seen;
                            auto.idle_deadline = Some(now + IDLE_WINDOW);
                            ui.request_repaint_after(IDLE_WINDOW);
                        } else {
                            ui.request_repaint_after(
                                IDLE_WARMUP.saturating_sub(now.duration_since(start())),
                            );
                        }
                    } else if auto.idle_deadline.is_some_and(|deadline| now >= deadline) {
                        let sample_b = procinfo::sample();
                        let cpu = match (auto.idle_a, sample_b) {
                            (Some(a), Some(b)) => {
                                Some(procinfo::delta(a, b, IDLE_WINDOW.as_secs_f64()))
                            }
                            _ => None,
                        };
                        done = Some(serde_json::json!({
                            "scenario": "idle",
                            "window_s": IDLE_WINDOW.as_secs_f64(),
                            "frames_in_window": metrics.frames_seen.saturating_sub(auto.frames_a),
                            "updates_total": metrics.updates,
                            "cpu": cpu,
                            "proc": sample_b,
                        }));
                    } else if let Some(deadline) = auto.idle_deadline {
                        ui.request_repaint_after(deadline.saturating_duration_since(now));
                    }
                }
                Auto::Scroll | Auto::Bars | Auto::Chart | Auto::Json => {
                    let ready = match auto.kind {
                        Auto::Json => {
                            if self.json_tree.load == pages::json_tree::Load::Ready && !auto.ready {
                                self.json_tree.expand_all();
                                self.json_tree.auto_scroll = true;
                            }
                            self.json_tree.load == pages::json_tree::Load::Ready
                        }
                        _ => true,
                    };
                    if !auto.ready && ready {
                        auto.ready = true;
                        auto.started = Some(now);
                        auto.frames_a = metrics.frames_seen;
                        auto.samples_a = metrics.samples.len().saturating_sub(1);
                    }
                    if auto
                        .started
                        .is_some_and(|started| now.duration_since(started) >= AUTO_RUN)
                    {
                        let stats = metrics.since(auto.samples_a);
                        let extra = match auto.kind {
                            Auto::Json => self.json_tree.report(),
                            Auto::Chart => {
                                serde_json::json!({ "paint_max_us": self.chart.paint_max_us, "paint_count": self.chart.paint_count })
                            }
                            _ => serde_json::Value::Null,
                        };
                        done = Some(serde_json::json!({
                            "scenario": format!("{:?}", auto.kind).to_lowercase(),
                            "window_s": AUTO_RUN.as_secs_f64(),
                            "frames": stats,
                            "ui_max_ms": metrics.ui_max.as_secs_f64() * 1000.0,
                            "paint_max_us": metrics.paint_max_us,
                            "proc": procinfo::sample(),
                            "extra": extra,
                        }));
                    }
                }
                Auto::Sse => {
                    auto.started.get_or_insert(now);
                    if matches!(self.sse.phase, pages::sse::Phase::Draining { .. })
                        && auto.drain_frames_a.is_none()
                    {
                        auto.drain_frames_a = Some(metrics.frames_seen);
                        auto.samples_a = metrics.samples.len().saturating_sub(1);
                    }
                    // 停机完成、启动失败、或超时（排空卡住）都算场景结束；窗口先关掉的情况在 `update` 里报告。
                    let outcome = sse_outcome(&self.sse.phase);
                    let timeout = outcome.is_none()
                        && now.duration_since(auto.started.unwrap_or(now)) >= SSE_TIMEOUT;
                    if let Some(outcome) = outcome.or(timeout.then(|| "running".to_owned())) {
                        done = Some(self.sse_report(outcome, timeout));
                    }
                }
            }
        }
        if let Some(value) = done {
            report(value);
            self.auto = None;
            ui.quit();
        }
    }

    /// 排空开始的那一帧记一次，用来只统计排空期间的帧。
    fn mark_drain(&mut self) {
        let metrics = &self.metrics;
        if let Some(auto) = self.auto.as_mut()
            && matches!(self.sse.phase, pages::sse::Phase::Draining { .. })
            && auto.drain_frames_a.is_none()
        {
            auto.drain_frames_a = Some(metrics.frames_seen);
            auto.samples_a = metrics.samples.len().saturating_sub(1);
        }
    }

    fn sse_report(&self, outcome: String, timeout: bool) -> serde_json::Value {
        let drain = self.auto.as_ref().and_then(|auto| {
            auto.drain_frames_a.map(|frames_a| {
                (
                    self.metrics.frames_seen.saturating_sub(frames_a),
                    self.metrics.since(auto.samples_a),
                )
            })
        });
        serde_json::json!({
            "scenario": "sse",
            "outcome": outcome,
            "timeout": timeout,
            "sse": self.sse.report(),
            "drain_frames": drain.as_ref().map(|(frames, _)| *frames),
            "drain_frame_stats": drain.as_ref().map(|(_, stats)| stats.clone()),
            "ui_max_ms": self.metrics.ui_max.as_secs_f64() * 1000.0,
            "updates": self.metrics.updates,
            "update_max_ms": self.metrics.update_max.as_secs_f64() * 1000.0,
            "first_ui": self.metrics.first_ui.map(|(updates, at)| serde_json::json!({"updates_before": updates, "at_ms": at.as_secs_f64() * 1000.0})),
            "proc": procinfo::sample(),
        })
    }

    fn nav(
        ui: &mut Ui<'_>,
        page: &mut Page,
        dark: &mut bool,
        reduce_motion: &mut bool,
        custom_titlebar: &mut bool,
    ) {
        // 字体集在启动时定死（0.4.1 不能运行时换字体），所以字体方式不在这里切，看启动参数 --font-mode。
        ui.column().w(216.0).fill().p(10.0).gap(4.0).children(|ui| {
            ui.column().p(6.0).children(|ui| {
                ui.text("P0 预研").font_semibold();
            });
            for (number, target, title) in pages::PAGES {
                let selected = *page == target;
                if ui
                    .button(format_args!("{number}  {title}"))
                    .ghost()
                    .small()
                    .w_fill()
                    .when(selected, |button| button.primary())
                    .clicked()
                {
                    *page = target;
                }
            }
            ui.spacer();
            ui.column().p(6.0).children(|ui| {
                ui.text("开关").font_semibold();
            });
            ui.switch(dark, "暗色主题");
            ui.switch(reduce_motion, "减少动效");
            ui.switch(custom_titlebar, "自绘标题栏");
        });
    }

    fn title_bar(ui: &mut Ui<'_>) {
        let maximized = ui.window_maximized();
        ui.row()
            .w_fill()
            .h(36.0)
            .px(12.0)
            .gap(8.0)
            .items_center()
            .drag_window()
            .children(|ui| {
                ui.text("WRouter P0 · CPUI 0.4.1 预研").font_semibold();
                ui.text("标题栏可拖动；最大化按钮在 Win11 上悬停应出 Snap Layouts")
                    .muted();
                ui.spacer();
                // 纯图标按钮必须带 tooltip（CPUI 调试构建会断言），它同时是无障碍名称。
                if ui
                    .button("")
                    .icon(IconName::ChevronDown)
                    .icon_only()
                    .ghost()
                    .small()
                    .tooltip("最小化")
                    .clicked()
                {
                    ui.minimize_window();
                }
                if ui
                    .button("")
                    .icon(IconName::Copy)
                    .icon_only()
                    .ghost()
                    .small()
                    .maximize_button()
                    .tooltip(if maximized { "还原" } else { "最大化" })
                    .clicked()
                {
                    ui.set_window_maximized(!maximized);
                }
                if ui
                    .button("")
                    .icon(IconName::Close)
                    .icon_only()
                    .ghost()
                    .small()
                    .danger()
                    .tooltip("关闭")
                    .clicked()
                {
                    ui.request_close();
                }
            });
    }
}

impl App for PoC {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let started = Instant::now();
        ui.profile_frames(true);
        // 主题：token 映射自 globals.css；减少动效时把 motion 置 0 并关掉各效果的动效。
        let (mut light, light_tokens) = theme::theme(false);
        let (mut dark, dark_tokens) = theme::theme(true);
        if self.reduce_motion {
            for theme in [&mut light, &mut dark] {
                theme.motion = 0.0;
                let mut effects = MotionEffects::all();
                effects.scroll = false;
                effects.reorder = false;
                effects.popup = false;
                effects.feedback = false;
                theme.motion_effects = effects;
            }
        }
        self.tokens = if self.dark { dark_tokens } else { light_tokens };
        ui.set_themes(light, dark);
        ui.set_appearance(if self.dark {
            Appearance::Dark
        } else {
            Appearance::Light
        });

        let display = self
            .display
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(|| "显示器信息读取中……".to_owned());
        let PoC {
            dark,
            page,
            custom_titlebar,
            reduce_motion,
            metrics,
            tokens,
            chart,
            markdown,
            json_tree,
            ime_font,
            sse,
            interact,
            render,
            ..
        } = self;
        ui.column().fill().children(|ui| {
            if *custom_titlebar {
                PoC::title_bar(ui);
            }
            ui.row().fill().children(|ui| {
                PoC::nav(ui, page, dark, reduce_motion, custom_titlebar);
                ui.vertical_separator();
                ui.column().fill().children(|ui| match *page {
                    Page::Chart => chart.ui(ui),
                    Page::Markdown => markdown.ui(ui),
                    Page::JsonTree => json_tree.ui(ui),
                    Page::ImeFont => ime_font.ui(ui, dark),
                    Page::Sse => sse.ui(ui),
                    Page::Interact => interact.ui(ui),
                    Page::Render => render.ui(ui, metrics, &display),
                });
            });
        });
        let _ = tokens;
        self.metrics.tick(ui, start(), started);
        self.auto_tick(ui);
    }

    fn paint(&mut self, tag: u32, frame: &mut cpui::Frame<'_>, rect: cpui::Rect) {
        let started = Instant::now();
        self.chart.paint(tag, frame, rect);
        self.metrics.on_paint(started.elapsed());
    }

    fn close_requested(&mut self, _window: Window) -> bool {
        self.sse.close_requested()
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        let started = Instant::now();
        if self.post.is_none() {
            let post = Post::new(self.tx.clone(), app.waker());
            self.json_tree.post = Some(post.clone());
            self.sse.post = Some(post.clone());
            self.post = Some(post);
            self.json_tree.on_post();
        }
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Backend(event) => self.sse.on_backend(event),
                Msg::Json(loaded) => self.json_tree.on_loaded(loaded),
                Msg::Sse(event) => self.sse.on_event(event),
            }
        }
        self.metrics.on_update(started.elapsed());
        self.mark_drain();
        if self.sse.ready_to_close() {
            app.close_window(Window::MAIN);
        }
        if app.windows().is_empty() {
            // 窗口关了就不会再进 `ui`：SSE 场景的报告在这里出。
            if self
                .auto
                .as_ref()
                .is_some_and(|auto| auto.kind == Auto::Sse)
            {
                let outcome = sse_outcome(&self.sse.phase).unwrap_or_else(|| "closed".to_owned());
                report(self.sse_report(outcome, false));
                self.auto = None;
            }
            app.quit();
        }
    }
}

/// SSE 场景结束的原因：停机完成、启动失败；还在跑返回 `None`。
fn sse_outcome(phase: &pages::sse::Phase) -> Option<String> {
    match phase {
        pages::sse::Phase::Exited(Ok(())) => Some("ok".to_owned()),
        pages::sse::Phase::Exited(Err(message)) => Some(format!("err: {message}")),
        pages::sse::Phase::Failed(message) => Some(format!("failed: {message}")),
        _ => None,
    }
}

fn main() {
    start();
    let args = match parse_args() {
        Ok(args) => args,
        Err(message) => {
            eprintln!("wrouter-poc: {message}");
            std::process::exit(2);
        }
    };
    let fonts = theme::font_set(&args.fonts, args.font_mode);
    if args.selfcheck {
        // 不开窗口：能加载字体、能建字体系统，就说明运行库齐全。
        let check = cpui::FontSystem::new(&fonts)
            .map(|_| ())
            .map_err(|error| error.to_string());
        let ok = check.is_ok();
        let error = check.err();
        let value = serde_json::json!({
            "scenario": "selfcheck",
            "ok": ok,
            "error": error,
            "ui_fonts": fonts.ui.iter().map(|spec| format!("{spec:?}")).collect::<Vec<_>>(),
            "pid": std::process::id(),
            "exe": std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default(),
        });
        report(value);
        std::process::exit(if ok { 0 } else { 1 });
    }

    let listed = fonts
        .ui
        .iter()
        .map(|spec| format!("{spec:?}"))
        .collect::<Vec<_>>();
    let mut options = Options::new("WRouter P0 · CPUI 0.4.1 预研")
        .size(args.size.0, args.size.1)
        .min_size(720.0, 480.0)
        .fonts(fonts)
        .decorations(true);
    // 主题：亮暗两套都交给 CPUI，运行时按 Appearance 切换。
    let (mut light, _) = theme::theme(false);
    let (mut dark, _) = theme::theme(true);
    if args.reduce_motion {
        for theme in [&mut light, &mut dark] {
            theme.motion = 0.0;
        }
    }
    options = options.themes(light, dark).appearance(if args.dark {
        Appearance::Dark
    } else {
        Appearance::Light
    });
    let poc = PoC::new(&args);
    spawn_display_probe(poc.display.clone());
    report(serde_json::json!({
        "scenario": "start",
        "size": args.size,
        "font_mode": format!("{:?}", args.font_mode),
        "fonts": listed,
        "auto": args.auto.map(|kind| format!("{kind:?}")),
        "cpui": "0.4.1",
    }));
    if let Err(error) = cpui::run(options, poc) {
        eprintln!("[poc] 运行失败：{error}");
        std::process::exit(1);
    }
}
