//! 管理面 SSE 事件客户端（对齐 `frontend/src/lib/gateway-events.ts`，方案 §3.2）。
//!
//! - [`SseFrameParser`]：增量帧解析（空行分帧、多行 data、无 event 名缺省 message）。
//! - [`ReconnectPolicy`]：断线指数退避重连状态机（1s→2s→4s…→30s 封顶），
//!   重连成功时报告“曾断开”以触发全量刷新。
//! - [`SseTransport`] + [`run_client`]：连接循环；生产实现是阻塞 TCP 读，
//!   测试用脚本化假传输复现状态机向量。
//! - `service-stopping` 停机通告：立即停连、不再重连，且不作为业务事件上报。

use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

/// 停机通告事件类型：后端收到停机请求时给所有 SSE 连接补发一帧，然后收流。
pub const SERVICE_STOPPING_EVENT: &str = "service-stopping";

/// 重连退避：起始 1s，每次失败翻倍，封顶 30s。
pub const RECONNECT_BASE_MS: u64 = 1000;
pub const RECONNECT_MAX_MS: u64 = 30_000;

/// 心跳是 1s 一次；超过这个时长没有任何数据视为连接已死（P0 实测口径）。
pub const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(15);

/// SSE 连接状态（与 `gateway-events.ts` 的三态一致）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SseStatus {
    Connecting,
    Live,
    Reconnecting,
}

/// 一条业务事件（`event: <type>` + 已解析的 JSON data）。
#[derive(Debug, Clone, PartialEq)]
pub struct GatewayEvent {
    pub event_type: String,
    pub data: Value,
}

/// 客户端向主线程上报的通知。
#[derive(Debug, Clone, PartialEq)]
pub enum SseNotice {
    Status(SseStatus),
    Event(GatewayEvent),
    /// 从 reconnecting 恢复为 live：全量刷新活跃查询。
    Reconnected,
    /// 收到停机通告（后端正在退出）。
    ServiceStopping,
}

// ---------------------------------------------------------------------------
// SSE 帧解析（增量 buffer）
// ---------------------------------------------------------------------------

/// 一帧原始的 `event` / `data` 文本。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseFrame {
    pub event: String,
    pub data: String,
}

/// 增量 SSE 帧解析器：按行喂入任意切分的 chunk，空行分帧。
///
/// 规则对齐 `createSseFrameParser`：
/// - `event:` 取首个（`trim`），缺省 `message`；
/// - `data:` 可多行，按 `\n` 连接（只去前导空白）；
/// - `id:` / `retry:` / 注释行忽略；
/// - 没有 `data:` 行的帧丢弃。
#[derive(Debug, Default)]
pub struct SseFrameParser {
    partial: String,
    event: Option<String>,
    data: Vec<String>,
}

impl SseFrameParser {
    pub fn push(&mut self, chunk: &str) -> Vec<SseFrame> {
        let mut frames = Vec::new();
        for ch in chunk.chars() {
            match ch {
                '\n' => {
                    let line = std::mem::take(&mut self.partial);
                    self.process_line(line.strip_suffix('\r').unwrap_or(&line), &mut frames);
                }
                '\r' => {}
                other => self.partial.push(other),
            }
        }
        frames
    }

    fn process_line(&mut self, line: &str, frames: &mut Vec<SseFrame>) {
        if line.is_empty() {
            if !self.data.is_empty() {
                let event = self.event.take().unwrap_or_else(|| "message".to_owned());
                let data = std::mem::take(&mut self.data).join("\n");
                frames.push(SseFrame { event, data });
            } else {
                self.event = None;
            }
            return;
        }
        if let Some(value) = line.strip_prefix("event:") {
            if self.event.is_none() {
                self.event = Some(value.trim().to_owned());
            }
        } else if let Some(value) = line.strip_prefix("data:") {
            self.data.push(value.trim_start().to_owned());
        }
    }
}

/// 帧处理结果：是否需要停止连接（收到 `service-stopping`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameFlow {
    Continue,
    Stopping,
}

/// 把一帧转成上报通知：`service-stopping` 只通告停机、不进业务事件流；
/// 非 JSON data 帧（契约外）忽略。
pub fn handle_frame(frame: SseFrame, emit: &mut dyn FnMut(SseNotice)) -> FrameFlow {
    if frame.event == SERVICE_STOPPING_EVENT {
        emit(SseNotice::ServiceStopping);
        return FrameFlow::Stopping;
    }
    if let Ok(data) = serde_json::from_str::<Value>(&frame.data) {
        emit(SseNotice::Event(GatewayEvent {
            event_type: frame.event,
            data,
        }));
    }
    FrameFlow::Continue
}

// ---------------------------------------------------------------------------
// 重连状态机
// ---------------------------------------------------------------------------

/// 断线重连状态机（纯逻辑，可单测）。
#[derive(Debug, Clone)]
pub struct ReconnectPolicy {
    attempt: u32,
    max_backoff_ms: u64,
}

impl Default for ReconnectPolicy {
    fn default() -> Self {
        Self::new(RECONNECT_MAX_MS)
    }
}

impl ReconnectPolicy {
    pub const fn new(max_backoff_ms: u64) -> Self {
        Self {
            attempt: 0,
            max_backoff_ms,
        }
    }

    pub fn attempt(&self) -> u32 {
        self.attempt
    }

    /// 一次连接尝试开始前应报告的状态：首次 `connecting`，之后 `reconnecting`。
    pub fn opening_status(&self) -> SseStatus {
        if self.attempt == 0 {
            SseStatus::Connecting
        } else {
            SseStatus::Reconnecting
        }
    }

    /// 连接成功：重置失败计数；返回是否属于“断开后的重连成功”。
    pub fn connected(&mut self) -> bool {
        let reconnected = self.attempt > 0;
        self.attempt = 0;
        reconnected
    }

    /// 连接断开/失败：返回下一次退避时长并递增失败计数。
    pub fn lost(&mut self) -> Duration {
        let factor = 1u64 << self.attempt.min(5);
        let delay = RECONNECT_BASE_MS
            .saturating_mul(factor)
            .min(self.max_backoff_ms);
        self.attempt = self.attempt.saturating_add(1);
        Duration::from_millis(delay)
    }
}

// ---------------------------------------------------------------------------
// 连接循环（可替换传输，便于状态机测试）
// ---------------------------------------------------------------------------

/// 一次连接流结束的方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamEnd {
    /// 服务端收流或网络断开 → 走重连。
    Ended,
    /// 收到 `service-stopping` → 停止，不再重连。
    Stopping,
}

/// SSE 传输抽象：生产实现是阻塞 TCP，测试用脚本化假传输。
pub trait SseTransport {
    /// 建立连接并读到 200 响应头；成功返回 `true`。
    fn open(&mut self) -> bool;

    /// 读当前连接的事件流直到结束；每帧交给 `on_frame`。
    fn read(&mut self, on_frame: &mut dyn FnMut(SseFrame) -> FrameFlow) -> StreamEnd;

    /// 退避等待；被 `stop()` 中断时返回 `false`（不再重连）。
    fn wait(&mut self, delay: Duration) -> bool;
}

/// 运行连接循环，把状态迁移与事件/通告交给 `emit`。
pub fn run_client<T: SseTransport + ?Sized>(
    transport: &mut T,
    policy: &mut ReconnectPolicy,
    emit: &mut dyn FnMut(SseNotice),
) {
    loop {
        emit(SseNotice::Status(policy.opening_status()));
        if transport.open() {
            let reconnected = policy.connected();
            emit(SseNotice::Status(SseStatus::Live));
            if reconnected {
                emit(SseNotice::Reconnected);
            }
            let end = transport.read(&mut |frame| handle_frame(frame, emit));
            if end == StreamEnd::Stopping {
                return;
            }
        }
        emit(SseNotice::Status(SseStatus::Reconnecting));
        let delay = policy.lost();
        if !transport.wait(delay) {
            return;
        }
    }
}

// ---------------------------------------------------------------------------
// 生产传输：阻塞 TCP + 增量行读
// ---------------------------------------------------------------------------

/// 连接本机管理面 `/api/wr/events` 的阻塞传输。
pub struct TcpSseTransport {
    web_port: u16,
    token: String,
    stop: Arc<AtomicBool>,
    reader: Option<BufReader<TcpStream>>,
    parser: SseFrameParser,
    last_line: Instant,
}

impl TcpSseTransport {
    pub fn new(web_port: u16, token: String, stop: Arc<AtomicBool>) -> Self {
        Self {
            web_port,
            token,
            stop,
            reader: None,
            parser: SseFrameParser::default(),
            last_line: Instant::now(),
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

impl SseTransport for TcpSseTransport {
    fn open(&mut self) -> bool {
        self.reader = None;
        if self.stopped() {
            return false;
        }
        let addr = SocketAddr::from(([127, 0, 0, 1], self.web_port));
        let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_secs(3)) else {
            return false;
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
        let request = format!(
            "GET /api/wr/events HTTP/1.1\r\nHost: 127.0.0.1\r\nAccept: text/event-stream\r\nx-wrouter-web-auth: {}\r\nConnection: keep-alive\r\n\r\n",
            self.token
        );
        if stream.write_all(request.as_bytes()).is_err() {
            return false;
        }
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(read) if read > 0 && line.contains(" 200") => {}
            _ => return false,
        }
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => return false,
                Ok(_) if line == "\r\n" || line == "\n" => break,
                Ok(_) => {}
                Err(_) => return false,
            }
        }
        self.parser = SseFrameParser::default();
        self.last_line = Instant::now();
        self.reader = Some(reader);
        true
    }

    fn read(&mut self, on_frame: &mut dyn FnMut(SseFrame) -> FrameFlow) -> StreamEnd {
        loop {
            if self.stopped() {
                self.reader = None;
                return StreamEnd::Ended;
            }
            let Some(reader) = self.reader.as_mut() else {
                return StreamEnd::Ended;
            };
            let mut line = String::new();
            let read = reader.read_line(&mut line);
            match read {
                Ok(0) => {
                    self.reader = None;
                    return StreamEnd::Ended;
                }
                Ok(_) => {
                    self.last_line = Instant::now();
                    for frame in self.parser.push(&line) {
                        if on_frame(frame) == FrameFlow::Stopping {
                            self.reader = None;
                            return StreamEnd::Stopping;
                        }
                    }
                }
                Err(error)
                    if error.kind() == ErrorKind::WouldBlock
                        || error.kind() == ErrorKind::TimedOut =>
                {
                    if self.last_line.elapsed() > HEARTBEAT_TIMEOUT {
                        self.reader = None;
                        return StreamEnd::Ended;
                    }
                }
                Err(_) => {
                    self.reader = None;
                    return StreamEnd::Ended;
                }
            }
        }
    }

    fn wait(&mut self, delay: Duration) -> bool {
        let deadline = Instant::now() + delay;
        loop {
            if self.stopped() {
                return false;
            }
            let now = Instant::now();
            if now >= deadline {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50).min(deadline - now));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- SseFrameParser（对应 tests/lib/gatewayEvents.test.ts 的三条） ----

    #[test]
    fn parser_splits_frames_and_parses_event_data() {
        let mut parser = SseFrameParser::default();
        let mut frames = Vec::new();
        frames.extend(parser.push("event: config-changed\ndata: {\"scope\":\"providers\"}\n\n"));
        frames.extend(
            parser.push("event: gateway-status\ndata: {\"ok\":true}\n\ndata: {\"partial\":true}"),
        );
        assert_eq!(
            frames[0],
            SseFrame {
                event: "config-changed".to_owned(),
                data: "{\"scope\":\"providers\"}".to_owned(),
            }
        );
        assert_eq!(
            frames[1],
            SseFrame {
                event: "gateway-status".to_owned(),
                data: "{\"ok\":true}".to_owned(),
            }
        );
        // 未完帧残留 buffer，不产生半帧。
        assert_eq!(frames.len(), 2);
    }

    #[test]
    fn parser_handles_frames_split_across_chunks() {
        let mut parser = SseFrameParser::default();
        let mut events = Vec::new();
        events.extend(parser.push("event: log-appended\nda"));
        events.extend(parser.push("ta: {\"id\":1}\n\n"));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event, "log-appended");
        assert_eq!(events[0].data, "{\"id\":1}");
    }

    #[test]
    fn parser_defaults_event_name_to_message() {
        let mut parser = SseFrameParser::default();
        let frames = parser.push("data: {}\n\n");
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].event, "message");
    }

    #[test]
    fn parser_joins_multiline_data_and_handles_crlf() {
        let mut parser = SseFrameParser::default();
        let frames = parser.push("event: x\r\ndata: a\r\ndata: b\r\n\r\n");
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].event, "x");
        assert_eq!(frames[0].data, "a\nb");
    }

    // ---- 帧 → 通知 ----

    #[test]
    fn handle_frame_emits_json_events_and_ignores_invalid_json() {
        let mut notices = Vec::new();
        let mut emit = |notice| notices.push(notice);
        assert_eq!(
            handle_frame(
                SseFrame {
                    event: "gateway-status".to_owned(),
                    data: "{\"ok\":true,\"name\":\"WRouter\"}".to_owned(),
                },
                &mut emit
            ),
            FrameFlow::Continue
        );
        assert_eq!(
            handle_frame(
                SseFrame {
                    event: "gateway-status".to_owned(),
                    data: "not json".to_owned(),
                },
                &mut emit
            ),
            FrameFlow::Continue
        );
        assert_eq!(notices.len(), 1);
        assert_eq!(
            notices[0],
            SseNotice::Event(GatewayEvent {
                event_type: "gateway-status".to_owned(),
                data: serde_json::json!({"ok": true, "name": "WRouter"}),
            })
        );
    }

    #[test]
    fn service_stopping_is_not_a_business_event_and_stops() {
        let mut notices = Vec::new();
        let mut emit = |notice| notices.push(notice);
        let flow = handle_frame(
            SseFrame {
                event: SERVICE_STOPPING_EVENT.to_owned(),
                data: "{\"reason\":\"shutdown\"}".to_owned(),
            },
            &mut emit,
        );
        assert_eq!(flow, FrameFlow::Stopping);
        assert_eq!(notices, vec![SseNotice::ServiceStopping]);
    }

    // ---- ReconnectPolicy（对应 gatewayEvents.test.ts 的重连状态机向量） ----

    #[test]
    fn reconnect_status_sequence_and_flag() {
        let mut policy = ReconnectPolicy::default();
        assert_eq!(policy.opening_status(), SseStatus::Connecting);
        let mut statuses = vec![policy.opening_status()];
        // 第 1 次失败
        let delay = policy.lost();
        assert_eq!(delay, Duration::from_millis(1000));
        statuses.push(SseStatus::Reconnecting);
        assert_eq!(policy.opening_status(), SseStatus::Reconnecting);
        // 第 2 次失败
        let delay = policy.lost();
        assert_eq!(delay, Duration::from_millis(2000));
        assert_eq!(policy.opening_status(), SseStatus::Reconnecting);
        // 第 3 次成功
        let reconnected = policy.connected();
        assert!(reconnected);
        statuses.push(SseStatus::Live);
        assert!(statuses.contains(&SseStatus::Live));
        assert_eq!(policy.attempt(), 0);
        // 重置后再次断开：从 1s 重新开始，且下一次连接成功仍算重连恢复。
        assert_eq!(policy.lost(), Duration::from_millis(1000));
        assert!(policy.connected());
    }

    #[test]
    fn backoff_grows_exponentially_and_caps_at_max() {
        let mut policy = ReconnectPolicy::default();
        let delays: Vec<u64> = (0..7).map(|_| policy.lost().as_millis() as u64).collect();
        assert_eq!(
            delays,
            vec![1000, 2000, 4000, 8000, 16000, 30000, 30000],
            "1s/2s/4s/8s/16s/30s 封顶"
        );
        let mut small = ReconnectPolicy::new(10);
        assert_eq!(small.lost(), Duration::from_millis(10));
        assert_eq!(small.lost(), Duration::from_millis(10));
    }

    // ---- run_client 状态机（脚本化传输） ----

    /// 失败 → 失败 → 成功（收一帧后断开）→ stop。
    enum Action {
        Fail,
        Stream(Vec<SseFrame>),
    }

    struct Script {
        actions: Vec<Action>,
        delays: Vec<Duration>,
        /// wait 返回 false 的阈值（模拟 stop()）。
        stop_after: usize,
    }

    impl SseTransport for Script {
        fn open(&mut self) -> bool {
            match self.actions.first() {
                Some(Action::Fail) => {
                    self.actions.remove(0);
                    false
                }
                Some(Action::Stream(_)) => true,
                None => false,
            }
        }

        fn read(&mut self, on_frame: &mut dyn FnMut(SseFrame) -> FrameFlow) -> StreamEnd {
            match self.actions.remove(0) {
                Action::Stream(frames) => {
                    for frame in frames {
                        if on_frame(frame) == FrameFlow::Stopping {
                            return StreamEnd::Stopping;
                        }
                    }
                    StreamEnd::Ended
                }
                Action::Fail => StreamEnd::Ended,
            }
        }

        fn wait(&mut self, delay: Duration) -> bool {
            self.delays.push(delay);
            self.delays.len() < self.stop_after
        }
    }

    #[test]
    fn client_fail_fail_success_emits_statuses_reconnected_and_events() {
        let mut script = Script {
            actions: vec![
                Action::Fail,
                Action::Fail,
                Action::Stream(vec![SseFrame {
                    event: "gateway-status".to_owned(),
                    data: "{\"ok\":true,\"name\":\"WRouter\"}".to_owned(),
                }]),
            ],
            delays: Vec::new(),
            stop_after: 3,
        };
        let mut policy = ReconnectPolicy::default();
        let mut notices = Vec::new();
        run_client(&mut script, &mut policy, &mut |notice| notices.push(notice));

        let statuses: Vec<SseStatus> = notices
            .iter()
            .filter_map(|notice| match notice {
                SseNotice::Status(status) => Some(*status),
                _ => None,
            })
            .collect();
        assert_eq!(statuses[0], SseStatus::Connecting);
        assert!(statuses.contains(&SseStatus::Live));
        assert_eq!(
            notices
                .iter()
                .filter(|notice| matches!(notice, SseNotice::Reconnected))
                .count(),
            1
        );
        assert_eq!(
            script.delays,
            vec![
                Duration::from_millis(1000),
                Duration::from_millis(2000),
                // 重连成功后退避计数清零：事件流断开后的下一次重连又从 1s 起。
                Duration::from_millis(1000)
            ]
        );
        let events: Vec<&GatewayEvent> = notices
            .iter()
            .filter_map(|notice| match notice {
                SseNotice::Event(event) => Some(event),
                _ => None,
            })
            .collect();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "gateway-status");
        assert_eq!(
            events[0].data,
            serde_json::json!({"ok": true, "name": "WRouter"})
        );
        assert!(script.actions.is_empty());
    }

    #[test]
    fn client_backoff_sequence_is_1s_2s_4s() {
        struct AlwaysFail {
            calls: usize,
            delays: Vec<Duration>,
        }
        impl SseTransport for AlwaysFail {
            fn open(&mut self) -> bool {
                self.calls += 1;
                false
            }
            fn read(&mut self, _: &mut dyn FnMut(SseFrame) -> FrameFlow) -> StreamEnd {
                StreamEnd::Ended
            }
            fn wait(&mut self, delay: Duration) -> bool {
                self.delays.push(delay);
                self.delays.len() < 3
            }
        }
        let mut transport = AlwaysFail {
            calls: 0,
            delays: Vec::new(),
        };
        let mut policy = ReconnectPolicy::default();
        run_client(&mut transport, &mut policy, &mut |_| {});
        assert_eq!(transport.calls, 3);
        assert_eq!(
            transport.delays,
            vec![
                Duration::from_millis(1000),
                Duration::from_millis(2000),
                Duration::from_millis(4000)
            ]
        );
    }

    #[test]
    fn client_stops_after_first_failure_when_stopped() {
        struct StopAfterOne {
            calls: usize,
        }
        impl SseTransport for StopAfterOne {
            fn open(&mut self) -> bool {
                self.calls += 1;
                false
            }
            fn read(&mut self, _: &mut dyn FnMut(SseFrame) -> FrameFlow) -> StreamEnd {
                StreamEnd::Ended
            }
            fn wait(&mut self, _: Duration) -> bool {
                false
            }
        }
        let mut transport = StopAfterOne { calls: 0 };
        let mut policy = ReconnectPolicy::default();
        run_client(&mut transport, &mut policy, &mut |_| {});
        assert_eq!(transport.calls, 1, "stop() 后不再发起任何连接");
    }

    #[test]
    fn client_service_stopping_notifies_and_never_reconnects() {
        struct OneStop {
            calls: usize,
        }
        impl SseTransport for OneStop {
            fn open(&mut self) -> bool {
                self.calls += 1;
                true
            }
            fn read(&mut self, on_frame: &mut dyn FnMut(SseFrame) -> FrameFlow) -> StreamEnd {
                let frame = SseFrame {
                    event: SERVICE_STOPPING_EVENT.to_owned(),
                    data: "{\"reason\":\"shutdown\"}".to_owned(),
                };
                if on_frame(frame) == FrameFlow::Stopping {
                    StreamEnd::Stopping
                } else {
                    StreamEnd::Ended
                }
            }
            fn wait(&mut self, _: Duration) -> bool {
                true
            }
        }
        let mut transport = OneStop { calls: 0 };
        let mut policy = ReconnectPolicy::default();
        let mut notices = Vec::new();
        run_client(&mut transport, &mut policy, &mut |notice| {
            notices.push(notice)
        });
        assert_eq!(
            notices
                .iter()
                .filter(|notice| matches!(notice, SseNotice::ServiceStopping))
                .count(),
            1
        );
        assert!(
            !notices
                .iter()
                .any(|notice| matches!(notice, SseNotice::Event(_))),
            "停机通告不是业务事件"
        );
        assert_eq!(transport.calls, 1, "收到停机通告后不得重连");
        assert!(
            !notices
                .iter()
                .any(|notice| matches!(notice, SseNotice::Status(SseStatus::Reconnecting))),
            "停机通告不走重连状态"
        );
    }
}
