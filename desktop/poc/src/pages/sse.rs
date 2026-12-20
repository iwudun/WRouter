//! 验证项 5（闸门）：SSE 与壳生命周期。
//!
//! 后端同进程托管（`crate::backend`），SSE 在独立线程里阻塞读，事件经通道回主线程，
//! 由 `App::update` 排空；`Waker` 负责唤醒。合并口径对齐 `gateway-events.ts`：
//! config / callLogs / usage 三组 300ms 去抖，status 组最小间隔 3 秒，重连 1s→30s 退避，
//! 非 live 时 5 秒降级轮询。
//!
//! 注意：`request_repaint_after` 触发的重绘**不会**跑 `App::update`，所以截止时间在这里
//! 由 `ui` 幂等地处理（取走标记与置「在途」在同一遍完成，多跑几遍不会重复发请求）。

use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use cpui::Ui;

const DEBOUNCE: Duration = Duration::from_millis(300);
const STATUS_MIN_INTERVAL: Duration = Duration::from_secs(3);
/// 心跳是 1 秒一次；超过这个时长没有事件视为连接已死。
const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(15);
const BACKOFF_START: Duration = Duration::from_secs(1);
const BACKOFF_MAX: Duration = Duration::from_secs(30);
const DEGRADED_POLL: Duration = Duration::from_secs(5);
/// 后端不可达多久算失联。
const UNREACHABLE_AFTER: Duration = Duration::from_secs(3);
const RPC_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub enum Event {
    State(SseState),
    Received {
        conn: u64,
        event: String,
        data: String,
    },
    Rpc {
        method: &'static str,
        ok: bool,
        ms: f64,
        conn: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SseState {
    Idle,
    Connecting,
    Live,
    Backoff { attempt: u32, delay_ms: u64 },
    Stopped,
}

#[derive(Debug, PartialEq)]
pub enum Phase {
    NotStarted,
    Starting,
    Ready,
    Failed(String),
    Draining { since: Instant },
    Exited(Result<(), String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Domain {
    Config,
    CallLogs,
    Usage,
    Status,
}

impl Domain {
    const ALL: [Domain; 4] = [
        Domain::Config,
        Domain::CallLogs,
        Domain::Usage,
        Domain::Status,
    ];

    fn method(self) -> &'static str {
        match self {
            Domain::Config => "getConfig",
            Domain::CallLogs => "getCallLogs",
            Domain::Usage => "getUsageStats",
            Domain::Status => "getGatewayStatus",
        }
    }

    /// 事件名 → 失效域（对齐 `eventInvalidationTargets`）。
    fn invalidated_by(event: &str) -> Option<Domain> {
        match event {
            "config-changed" => Some(Domain::Config),
            "call-logs" | "request-finished" | "log-appended" => Some(Domain::CallLogs),
            "usage" | "usage-updated" => Some(Domain::Usage),
            "gateway-status" | "service-stopping" => Some(Domain::Status),
            _ => None,
        }
    }
}

/// 一个域的脏标记：何时被标脏、上次重取是何时。
#[derive(Clone, Copy, Default)]
struct Dirty {
    marked: Option<Instant>,
    fetched: Option<Instant>,
}

pub struct Sse {
    pub post: Option<crate::Post>,
    /// 停机信号之后让服务继续跑多久（模拟在途请求排空）。
    pub hold: Duration,
    backend: Option<crate::backend::Launch>,
    pub phase: Phase,
    token: String,
    web_port: u16,
    pub sse: SseState,
    /// 连接代数：线程带旧代数回传的事件直接丢。
    conn: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    counts: BTreeMap<String, u64>,
    pub total: u64,
    pub last_event: Option<Instant>,
    pub log: VecDeque<String>,
    dirty: [Dirty; 4],
    last_degraded_poll: Option<Instant>,
    pub unreachable: bool,
    rpc_in_flight: bool,
    /// 方法 → (成功, 失败, 最大耗时 ms)。
    pub rpc_stats: BTreeMap<&'static str, (u32, u32, f64)>,
    /// 观测：排空用了多久。
    pub drain_ms: Option<f64>,
    pub ready_ms: Option<f64>,
    started_at: Option<Instant>,
    /// 自动场景：进页面即启动后端，跑满这么久后请求关窗。
    pub auto_run: Option<Duration>,
    auto_started: Option<Instant>,
}

impl Sse {
    pub fn new(hold: Duration) -> Sse {
        Sse {
            post: None,
            hold,
            backend: None,
            phase: Phase::NotStarted,
            token: String::new(),
            web_port: 0,
            sse: SseState::Idle,
            conn: Arc::new(AtomicU64::new(0)),
            stop: Arc::new(AtomicBool::new(false)),
            counts: BTreeMap::new(),
            total: 0,
            last_event: None,
            log: VecDeque::new(),
            dirty: [Dirty::default(); 4],
            last_degraded_poll: None,
            unreachable: false,
            rpc_in_flight: false,
            rpc_stats: BTreeMap::new(),
            drain_ms: None,
            ready_ms: None,
            started_at: None,
            auto_run: None,
            auto_started: None,
        }
    }

    /// 启动后端。数据目录是 P0 专用临时目录，端口由 `backend::launch` 挑空闲回环端口。
    pub fn start(&mut self) {
        if self.backend.is_some() || self.post.is_none() {
            return;
        }
        self.auto_started.get_or_insert_with(Instant::now);
        let root = self.poc_root();
        let post = self.post.clone().expect("已检查");
        match crate::backend::launch(root, self.hold, move |event| {
            post.send(crate::Msg::Backend(event))
        }) {
            Ok(launch) => {
                self.web_port = launch.handle.settings.web_port;
                self.token = launch.handle.settings.auth_token.clone();
                self.phase = Phase::Starting;
                self.started_at = Some(Instant::now());
                self.note(format!("后端线程已起，数据目录 {}", launch.root.display()));
                self.backend = Some(launch);
            }
            Err(message) => {
                self.phase = Phase::Failed(message.clone());
                self.note(format!("后端启动失败：{message}"));
            }
        }
    }

    fn poc_root(&self) -> PathBuf {
        std::env::temp_dir().join("wrouter-poc-data")
    }

    fn note(&mut self, line: String) {
        let stamp = chrono_like(Instant::now());
        self.log.push_front(format!("{stamp} {line}"));
        while self.log.len() > 40 {
            self.log.pop_back();
        }
    }

    pub fn on_backend(&mut self, event: crate::backend::Event) {
        match event {
            crate::backend::Event::Ready(result) => match result {
                Ok(()) => {
                    self.ready_ms = self.started_at.map(|t| t.elapsed().as_secs_f64() * 1000.0);
                    self.phase = Phase::Ready;
                    self.note("后端就绪".to_owned());
                    self.start_stream();
                }
                Err(message) => {
                    self.phase = Phase::Failed(message.clone());
                    self.note(format!("后端启动失败：{message}"));
                }
            },
            crate::backend::Event::Exited(result) => {
                let drain = self
                    .drain_started()
                    .map(|since| since.elapsed().as_secs_f64() * 1000.0);
                self.drain_ms = drain;
                self.stop.store(true, Ordering::Relaxed);
                match &result {
                    Ok(()) => self.note("后端正常停机".to_owned()),
                    Err(message) => self.note(format!("后端异常结束：{message}")),
                }
                self.backend = None;
                self.phase = Phase::Exited(result);
            }
        }
    }

    fn drain_started(&self) -> Option<Instant> {
        match self.phase {
            Phase::Draining { since } => Some(since),
            _ => None,
        }
    }

    fn start_stream(&mut self) {
        let conn = self.conn.fetch_add(1, Ordering::SeqCst) + 1;
        self.stop.store(false, Ordering::Relaxed);
        let post = self.post.clone().expect("start 只在拿到 Waker 之后调用");
        std::thread::Builder::new()
            .name("wrouter-poc-sse".to_owned())
            .spawn({
                let (token, web_port, stop, current) = (
                    self.token.clone(),
                    self.web_port,
                    self.stop.clone(),
                    self.conn.clone(),
                );
                move || sse_loop(post, web_port, token, conn, stop, current)
            })
            .expect("启动 SSE 线程");
    }

    pub fn on_event(&mut self, event: Event) {
        let current = self.conn.load(Ordering::SeqCst);
        match event {
            Event::State(state) => {
                if let SseState::Backoff { attempt, delay_ms } = state {
                    self.note(format!("SSE 重连退避：第 {attempt} 次，{delay_ms} ms"));
                }
                if state == SseState::Live {
                    self.unreachable = false;
                    self.note("SSE 已连接".to_owned());
                }
                self.sse = state;
            }
            Event::Received { conn, event, data } => {
                if conn != current {
                    return; // 过期连接的事件直接丢
                }
                *self.counts.entry(event.clone()).or_insert(0) += 1;
                self.total += 1;
                self.last_event = Some(Instant::now());
                if let Some(domain) = Domain::invalidated_by(&event) {
                    let slot = self.slot(domain);
                    if slot.marked.is_none() {
                        slot.marked = Some(Instant::now());
                    }
                    if event == "service-stopping" {
                        self.note(format!("收到 service-stopping：{}", truncate(&data, 120)));
                    }
                } else {
                    self.note(format!("未映射事件 {event}：{}", truncate(&data, 120)));
                }
            }
            Event::Rpc {
                method,
                ok,
                ms,
                conn,
            } => {
                if conn != current {
                    return;
                }
                self.rpc_in_flight = false;
                let entry = self.rpc_stats.entry(method).or_insert((0, 0, 0.0));
                if ok {
                    entry.0 += 1;
                } else {
                    entry.1 += 1;
                }
                entry.2 = entry.2.max(ms);
                if !ok {
                    self.note(format!("{method} 失败（{} ms）", ms as u32));
                }
            }
        }
    }

    fn slot(&mut self, domain: Domain) -> &mut Dirty {
        &mut self.dirty[domain as usize]
    }

    /// 第一个到期的域：去抖到了，或 status 组距上次重取已满 3 秒。
    fn due(&self, now: Instant) -> Option<Domain> {
        Domain::ALL.into_iter().find(|domain| {
            let dirty = &self.dirty[*domain as usize];
            let Some(marked) = dirty.marked else {
                return false;
            };
            let wait = if *domain == Domain::Status {
                STATUS_MIN_INTERVAL
            } else {
                DEBOUNCE
            };
            let since_fetch = dirty
                .fetched
                .map(|t| now.saturating_duration_since(t))
                .unwrap_or(DEBOUNCE.max(STATUS_MIN_INTERVAL));
            now.duration_since(marked) >= DEBOUNCE && since_fetch >= wait
        })
    }

    fn next_deadline(&self, now: Instant) -> Option<Duration> {
        Domain::ALL
            .iter()
            .filter_map(|domain| {
                let dirty = &self.dirty[*domain as usize];
                let marked = dirty.marked?;
                let wait = if *domain == Domain::Status {
                    STATUS_MIN_INTERVAL
                } else {
                    DEBOUNCE
                };
                let since_fetch = dirty
                    .fetched
                    .map(|t| now.saturating_duration_since(t))
                    .unwrap_or(DEBOUNCE.max(STATUS_MIN_INTERVAL));
                let remaining = DEBOUNCE
                    .saturating_sub(now.saturating_duration_since(marked))
                    .max(wait.saturating_sub(since_fetch));
                Some(remaining)
            })
            .min()
    }

    /// 截止时间表。在 `ui` 里调用，必须幂等。
    fn deadlines(&mut self, ui: &mut Ui<'_>) {
        if self.phase != Phase::Ready {
            return;
        }
        let now = Instant::now();
        let live = self.sse == SseState::Live;
        // 失联判定：live 但太久没有心跳。
        if live
            && self.last_event.is_some_and(|last| {
                now.duration_since(last) > UNREACHABLE_AFTER + Duration::from_secs(1)
            })
        {
            self.unreachable = true;
        }
        // 非 live：降级轮询。
        if !live
            && self
                .last_degraded_poll
                .is_none_or(|t| now.duration_since(t) >= DEGRADED_POLL)
        {
            self.last_degraded_poll = Some(now);
            self.slot(Domain::Status).marked = Some(now);
        }
        if !self.rpc_in_flight
            && let Some(domain) = self.due(now)
        {
            let slot = self.slot(domain);
            slot.marked = None;
            slot.fetched = Some(now);
            self.rpc_in_flight = true;
            let method = domain.method();
            let post = self.post.clone().expect("Ready 之前已拿到 Waker");
            let (token, web_port, conn) = (
                self.token.clone(),
                self.web_port,
                self.conn.load(Ordering::SeqCst),
            );
            std::thread::Builder::new()
                .name(format!("wrouter-poc-rpc-{method}"))
                .spawn(move || rpc(post, web_port, token, method, conn))
                .expect("启动请求线程");
        }
        if let Some(next) = self.next_deadline(now) {
            ui.request_repaint_after(next.max(Duration::from_millis(16)));
        }
        // 自动场景：跑满后请求关窗，走 close_requested → 排空 → Exited。
        if let (Some(run), Some(started)) = (self.auto_run, self.auto_started)
            && now.duration_since(started) >= run
        {
            self.auto_started = None;
            self.auto_run = None;
            ui.request_close();
        }
    }

    /// 关窗请求：后端还在就先排空，窗口先留着（返回 false）。
    pub fn close_requested(&mut self) -> bool {
        let running = matches!(self.phase, Phase::Ready | Phase::Starting);
        if running || matches!(self.phase, Phase::Draining { .. }) {
            if running {
                self.phase = Phase::Draining {
                    since: Instant::now(),
                };
                if let Some(backend) = self.backend.as_mut() {
                    backend.handle.stop();
                }
                self.note("关窗请求：开始排空（界面保持响应）".to_owned());
            }
            return false;
        }
        true
    }

    /// 后端已收尾，可以真正关窗了。
    pub fn ready_to_close(&self) -> bool {
        matches!(self.phase, Phase::Exited(_))
    }

    /// 模拟后端异常退出。
    pub fn crash(&mut self) {
        if let Some(backend) = self.backend.as_mut() {
            backend.handle.crash();
            self.note("已请求模拟后端异常退出".to_owned());
        }
    }

    pub fn ui(&mut self, ui: &mut Ui<'_>) {
        self.deadlines(ui);
        if self.auto_run.is_some()
            && self.auto_started.is_none()
            && matches!(self.phase, Phase::NotStarted)
        {
            self.start();
            // 拿到 Waker 之前 `start` 是空操作（实测首帧 `ui` 可能先于首次 `App::update`），起了才记起点。
            if !matches!(self.phase, Phase::NotStarted) {
                self.auto_started = Some(Instant::now());
            }
        }
        let running = matches!(self.phase, Phase::Ready | Phase::Starting);
        let draining = matches!(self.phase, Phase::Draining { .. });
        ui.column().fill().p(16.0).gap(10.0).children(|ui| {
            ui.row().gap(8.0).items_center().children(|ui| {
                ui.text("后端").font_semibold();
                let label = match &self.phase {
                    Phase::NotStarted => "未启动".to_owned(),
                    Phase::Starting => "启动中……".to_owned(),
                    Phase::Ready => "运行中".to_owned(),
                    Phase::Failed(message) => format!("启动失败：{message}"),
                    Phase::Draining { since } => {
                        format!("排空中…… {} ms", since.elapsed().as_millis())
                    }
                    Phase::Exited(Ok(())) => "已正常停机".to_owned(),
                    Phase::Exited(Err(message)) => format!("已异常退出：{message}"),
                };
                let badge = ui.badge(label);
                let badge = match &self.phase {
                    Phase::Ready => badge.success(),
                    Phase::Starting | Phase::Draining { .. } => badge.warning(),
                    Phase::Failed(_) | Phase::Exited(Err(_)) => badge.danger(),
                    _ => badge,
                };
                drop(badge);
                if !running
                    && !draining
                    && ui
                        .button("启动后端（隔离数据目录与端口）")
                        .primary()
                        .small()
                        .clicked()
                {
                    self.start();
                }
                if self.phase == Phase::Ready
                    && let Some(backend) = self.backend.as_ref()
                {
                    let root = backend.root.display().to_string();
                    let ports = (
                        backend.handle.settings.gateway_port,
                        backend.handle.settings.web_port,
                        backend.handle.settings.proxy_port,
                    );
                    ui.text(format_args!(
                        "网关 {} / 管理 {} / 代理 {}　数据目录 {root}",
                        ports.0, ports.1, ports.2
                    ))
                    .muted();
                }
            });
            ui.row().gap(8.0).items_center().children(|ui| {
                if running && !draining {
                    if ui.button("模拟后端异常退出").danger().small().clicked() {
                        self.crash();
                    }
                    if ui.button("停止并关闭窗口").small().clicked() {
                        ui.request_close();
                    }
                }
                if draining {
                    ui.spinner();
                    ui.text("正在停止后端：这一段里拖动窗口、切页面，界面应保持响应。")
                        .muted();
                }
            });

            match &self.phase {
                Phase::Exited(Err(message)) | Phase::Failed(message) => {
                    ui.column().w_fill().children(|ui| {
                        ui.alert(format_args!("WRouter 后端已停止：{message}"))
                            .danger();
                    });
                }
                Phase::Exited(Ok(())) => {
                    ui.column().w_fill().children(|ui| {
                        ui.alert("后端已正常停机，窗口即将关闭。");
                    });
                }
                _ => {}
            }

            ui.card().p(12.0).gap(6.0).children(|ui| {
                ui.text("SSE 与事件").font_semibold();
                let state = match self.sse {
                    SseState::Idle => "Idle".to_owned(),
                    SseState::Connecting => "Connecting".to_owned(),
                    SseState::Live => "Live".to_owned(),
                    SseState::Backoff { attempt, delay_ms } => {
                        format!("Backoff（第 {attempt} 次，{delay_ms} ms）")
                    }
                    SseState::Stopped => "Stopped".to_owned(),
                };
                let last = self
                    .last_event
                    .map(|t| t.elapsed().as_millis())
                    .map(|ms| format!("{ms} ms 前"))
                    .unwrap_or_else(|| "—".to_owned());
                ui.text(format_args!(
                    "状态 {state}　事件 {} 个　最近事件 {last}　失联：{}　请求在途：{}",
                    self.total,
                    if self.unreachable { "是" } else { "否" },
                    if self.rpc_in_flight { "是" } else { "否" }
                ))
                .w_fill();
                ui.text(format_args!(
                    "启动到就绪 {} ms　排空耗时 {} ms",
                    self.ready_ms
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "—".to_owned()),
                    self.drain_ms
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "—".to_owned())
                ))
                .muted();
                ui.row().gap(8.0).flex_wrap().children(|ui| {
                    for (event, count) in &self.counts {
                        ui.badge(format_args!("{event} ×{count}"));
                    }
                });
                ui.text("事件 → 重取（去抖 300ms / status 组 3s）").muted();
                for (method, (ok, failed, max_ms)) in &self.rpc_stats {
                    ui.text(format_args!(
                        "{method}：成功 {ok}，失败 {failed}，最大 {} ms",
                        *max_ms as u32
                    ))
                    .mono()
                    .text_size(11.0);
                }
            });
            ui.card().p(12.0).gap(4.0).children(|ui| {
                ui.text("事件日志（新的在前）").font_semibold();
                for line in &self.log {
                    ui.text(line).mono().text_size(11.0).w_fill();
                }
            });
        });
        if draining {
            // 排空期间持续出帧：既让转圈动起来，也用来统计这段时间的帧。
            ui.request_repaint();
        }
    }

    pub fn report(&self) -> serde_json::Value {
        serde_json::json!({
            "ready_ms": self.ready_ms,
            "drain_ms": self.drain_ms,
            "events_total": self.total,
            "events": self.counts,
            "rpc": self.rpc_stats.iter().map(|(k, (ok, failed, max_ms))| (k.to_owned(), serde_json::json!({"ok": ok, "failed": failed, "max_ms": max_ms}))).collect::<BTreeMap<_, _>>(),
        })
    }
}

/// SSE 线程：连接 → 阻塞读 → 断开后按 1s→30s 退避重连。
fn sse_loop(
    post: crate::Post,
    web_port: u16,
    token: String,
    conn: u64,
    stop: Arc<AtomicBool>,
    current: Arc<AtomicU64>,
) {
    let alive = |stop: &AtomicBool, current: &AtomicU64| {
        !stop.load(Ordering::Relaxed) && current.load(Ordering::Relaxed) == conn
    };
    let mut attempt = 0u32;
    while alive(&stop, &current) {
        post.send(crate::Msg::Sse(Event::State(SseState::Connecting)));
        match stream(web_port, &token, &stop, &current, conn, &post) {
            Ok(()) => {}
            Err(error) => post.send(crate::Msg::Sse(Event::Received {
                conn,
                event: ":error".to_owned(),
                data: error.to_string(),
            })),
        }
        if !alive(&stop, &current) {
            break;
        }
        attempt += 1;
        let delay = BACKOFF_START
            .saturating_mul(1u32 << attempt.min(5))
            .min(BACKOFF_MAX);
        post.send(crate::Msg::Sse(Event::State(SseState::Backoff {
            attempt,
            delay_ms: delay.as_millis() as u64,
        })));
        let deadline = Instant::now() + delay;
        while Instant::now() < deadline {
            if !alive(&stop, &current) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    post.send(crate::Msg::Sse(Event::State(SseState::Stopped)));
}

fn stream(
    web_port: u16,
    token: &str,
    stop: &AtomicBool,
    current: &AtomicU64,
    conn: u64,
    post: &crate::Post,
) -> std::io::Result<()> {
    let mut stream = TcpStream::connect(("127.0.0.1", web_port))?;
    // 每秒醒一次看停止标志；真实前端靠 AbortController 断流。
    stream.set_read_timeout(Some(Duration::from_secs(1)))?;
    write!(
        stream,
        "GET /api/wr/events HTTP/1.1\r\nHost: 127.0.0.1\r\nAccept: text/event-stream\r\nx-wrouter-web-auth: {token}\r\nConnection: keep-alive\r\n\r\n"
    )?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    if !line.starts_with("HTTP/1.1 200") {
        return Err(std::io::Error::other(format!(
            "非 200 响应：{}",
            line.trim()
        )));
    }
    loop {
        line.clear();
        let read = reader.read_line(&mut line)?;
        if read == 0 {
            return Ok(());
        }
        if line == "\r\n" || line == "\n" {
            break;
        }
    }
    post.send(crate::Msg::Sse(Event::State(SseState::Live)));

    let (mut event, mut data) = (String::new(), String::new());
    let mut idle = Instant::now();
    loop {
        if stop.load(Ordering::Relaxed) || current.load(Ordering::Relaxed) != conn {
            return Ok(());
        }
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => return Ok(()),
            Ok(_) => {}
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock
                    || error.kind() == std::io::ErrorKind::TimedOut =>
            {
                if idle.elapsed() > HEARTBEAT_TIMEOUT {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "心跳超时",
                    ));
                }
                continue;
            }
            Err(error) => return Err(error),
        }
        let text = line.trim_end();
        if text.is_empty() {
            if !event.is_empty() || !data.is_empty() {
                post.send(crate::Msg::Sse(Event::Received {
                    conn,
                    event: std::mem::take(&mut event),
                    data: std::mem::take(&mut data),
                }));
                idle = Instant::now();
            }
            continue;
        }
        if let Some(value) = text.strip_prefix("event:") {
            event = value.trim().to_owned();
        } else if let Some(value) = text.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(value.trim_start());
        }
    }
}

/// 同步 RPC（`reqwest` blocking）跑在独立线程，界面侧没有异步运行时。
fn rpc(post: crate::Post, web_port: u16, token: String, method: &'static str, conn: u64) {
    let started = Instant::now();
    let ok = (|| -> Result<bool, String> {
        let client = reqwest::blocking::Client::builder()
            .timeout(RPC_TIMEOUT)
            .build()
            .map_err(|e| e.to_string())?;
        let response = client
            .post(format!("http://127.0.0.1:{web_port}/api/wr/rpc"))
            .header("x-wrouter-web-auth", token)
            .json(&serde_json::json!({ "method": method, "args": {} }))
            .send()
            .map_err(|e| e.to_string())?;
        if !response.status().is_success() {
            return Ok(false);
        }
        let body: serde_json::Value = response.json().map_err(|e| e.to_string())?;
        Ok(body.get("ok").and_then(|v| v.as_bool()).unwrap_or(false))
    })();
    post.send(crate::Msg::Sse(Event::Rpc {
        method,
        ok: ok.unwrap_or(false),
        ms: started.elapsed().as_secs_f64() * 1000.0,
        conn,
    }));
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        let head: String = text.chars().take(max).collect();
        format!("{head}…")
    }
}

/// 日志时间戳：相对进程启动的秒数。
fn chrono_like(_now: Instant) -> String {
    let elapsed = crate::start().elapsed();
    format!("[{:>7.2}s]", elapsed.as_secs_f64())
}
