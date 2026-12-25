//! 后台线程：SSE 读线程、请求线程、定时唤醒线程（方案 §3.1）。
//!
//! 界面侧不引入异步运行时（D3）：SSE 用阻塞 TCP 读，RPC 用 `reqwest::blocking`，
//! 定时唤醒用条件变量等待最近截止时刻；它们都只经 [`Post`] 把结果送回主线程。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Instant;

use cpui::Waker;
use serde_json::Value;

use crate::client::events::{ReconnectPolicy, SseNotice, TcpSseTransport, run_client};
use crate::client::management::{ApiMethod, ManagementApi};
use crate::runtime::channel::{Post, Update};

/// SSE 读线程句柄：`stop()` 置位后线程在 1s 内退出（读超时轮询）。
pub struct SseHandle {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl SseHandle {
    pub fn spawn(web_port: u16, token: String, post: Post) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = stop.clone();
        let emit_stop = stop.clone();
        let thread = std::thread::Builder::new()
            .name("wrouter-sse".to_owned())
            .spawn(move || {
                let mut transport = TcpSseTransport::new(web_port, token, thread_stop);
                let mut policy = ReconnectPolicy::default();
                let mut emit = |notice| {
                    // 主动 stop() 之后（关窗停机/重启连接）不再上报，避免
                    // 排空期间出现误导性的 Reconnecting 迁移。
                    if emit_stop.load(Ordering::Relaxed) {
                        return;
                    }
                    // gateway-status 是 1s 心跳（数据恒为 ok/name/version/port），
                    // 状态新鲜度由静默刷新线程按同样 3s 节奏拉取；心跳不唤醒主循环，
                    // 空闲时不产生重绘帧（§3.2 / §5.3）。
                    if let SseNotice::Event(event) = &notice
                        && event.event_type == "gateway-status"
                    {
                        return;
                    }
                    post.send(Update::Sse(notice));
                };
                run_client(&mut transport, &mut policy, &mut emit);
            })
            .ok();
        Self { stop, thread }
    }

    /// 请求停止；线程是阻塞读（1s 读超时），会在下一个超时点退出。
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// 停止并等待线程退出（测试与退出收尾用）。
    pub fn stop_and_join(mut self) {
        self.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for SseHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// 管理面 RPC 的复用工作池。同步请求短小且数量有限，固定两个常驻
/// worker 即可覆盖轮询/详情/筛选，避免每个请求新建线程造成栈与分配器
/// 堆的反复生灭。
const RPC_WORKERS: usize = 2;
/// 工作线程空闲多久后回收自己的 mimalloc 空闲页。
const RPC_IDLE_COLLECT: std::time::Duration = std::time::Duration::from_millis(300);

struct RpcJob {
    post: Post,
    client: Arc<dyn ManagementApi>,
    request_id: u64,
    method: ApiMethod,
    args: Vec<Value>,
}

#[derive(Default)]
struct RpcQueue {
    jobs: std::collections::VecDeque<RpcJob>,
    closed: bool,
}

/// 管理面同步 RPC 的复用工作池。
pub struct RpcPool {
    shared: Arc<(Mutex<RpcQueue>, Condvar)>,
    workers: Vec<JoinHandle<()>>,
}

impl RpcPool {
    pub fn spawn() -> Self {
        let shared = Arc::new((Mutex::new(RpcQueue::default()), Condvar::new()));
        let mut workers = Vec::with_capacity(RPC_WORKERS);
        for index in 0..RPC_WORKERS {
            let shared = shared.clone();
            if let Ok(handle) = std::thread::Builder::new()
                .name(format!("wrouter-rpc-{index}"))
                .spawn(move || rpc_worker(&shared))
            {
                workers.push(handle);
            }
        }
        Self { shared, workers }
    }

    pub fn submit(
        &self,
        post: Post,
        client: Arc<dyn ManagementApi>,
        request_id: u64,
        method: ApiMethod,
        args: Vec<Value>,
    ) {
        let (lock, cond) = &*self.shared;
        let mut queue = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        queue.jobs.push_back(RpcJob {
            post,
            client,
            request_id,
            method,
            args,
        });
        cond.notify_one();
    }
}

impl Drop for RpcPool {
    fn drop(&mut self) {
        let (lock, cond) = &*self.shared;
        lock.lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .closed = true;
        cond.notify_all();
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

fn rpc_worker(shared: &Arc<(Mutex<RpcQueue>, Condvar)>) {
    let (lock, cond) = &**shared;
    let mut cleaned = true;
    loop {
        let job = {
            let mut queue = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            loop {
                if let Some(job) = queue.jobs.pop_front() {
                    break Some(job);
                }
                if queue.closed {
                    break None;
                }
                if cleaned {
                    queue = cond
                        .wait(queue)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                } else {
                    let (next, timeout) = cond
                        .wait_timeout(queue, RPC_IDLE_COLLECT)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    queue = next;
                    if timeout.timed_out() && queue.jobs.is_empty() && !queue.closed {
                        drop(queue);
                        crate::platform::memory::collect_free_pages();
                        cleaned = true;
                        queue = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    }
                }
            }
        };
        let Some(job) = job else {
            return;
        };
        cleaned = false;
        let started = Instant::now();
        let result = job.client.call(job.method, job.args);
        let elapsed_ms = started.elapsed().as_millis() as u64;
        job.post.send(Update::RpcDone {
            request_id: job.request_id,
            method: job.method,
            result,
            elapsed_ms,
        });
    }
}

/// 起一次同步 RPC：独立请求线程，结果带 request id 和耗时经通道回传。
/// 仅测试夹具在无池模式下使用；生产走 [`RpcPool`]。
pub fn spawn_rpc(
    post: Post,
    client: Arc<dyn ManagementApi>,
    request_id: u64,
    method: ApiMethod,
    args: Vec<Value>,
) {
    let _ = std::thread::Builder::new()
        .name(format!("wrouter-rpc-{}", method.name()))
        .spawn(move || {
            let started = Instant::now();
            let result = client.call(method, args);
            let elapsed_ms = started.elapsed().as_millis() as u64;
            post.send(Update::RpcDone {
                request_id,
                method,
                result,
                elapsed_ms,
            });
        });
}

/// 周期静默刷新线程句柄：停止后线程在 100ms 内退出。
pub struct QuietPollerHandle {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl QuietPollerHandle {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for QuietPollerHandle {
    fn drop(&mut self) {
        self.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// 起一个周期静默刷新线程：每 `interval` 调一次 `method`，结果与上次不同才经
/// `Update::Refreshed` 回传主线程（唤醒重绘）；相同则什么都不做——SSE 心跳驱动
/// 的 3s 状态刷新因此不会让空闲界面每秒出帧（§5.3 空闲 0 帧）。失败也不唤醒，
/// 由降级轮询与失联判定处理。
pub fn spawn_quiet_poller(
    post: Post,
    client: Arc<dyn ManagementApi>,
    method: ApiMethod,
    interval: std::time::Duration,
) -> QuietPollerHandle {
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = stop.clone();
    let thread = std::thread::Builder::new()
        .name(format!("wrouter-poll-{}", method.name()))
        .spawn(move || {
            let mut last: Option<Value> = None;
            while !thread_stop.load(Ordering::Relaxed) {
                // 分段睡眠，stop() 后 100ms 内退出。
                let deadline = Instant::now() + interval;
                while Instant::now() < deadline {
                    if thread_stop.load(Ordering::Relaxed) {
                        return;
                    }
                    std::thread::sleep(
                        std::time::Duration::from_millis(100)
                            .min(deadline.saturating_duration_since(Instant::now())),
                    );
                }
                if let Ok(value) = client.call(method, Vec::new())
                    && last.as_ref() != Some(&value)
                {
                    last = Some(value.clone());
                    post.send(Update::Refreshed { method, value });
                }
            }
        })
        .ok();
    QuietPollerHandle { stop, thread }
}

/// 定时唤醒线程：等到最近截止时刻后 `waker.wake()`，让 `App::update` 跑一次。
///
/// 空闲（无截止项）时阻塞在条件变量上，不产生帧；`App::update` 每次变更
/// 定时表后调用 [`TimerWorker::set_deadline`]。
pub struct TimerWorker {
    shared: Arc<TimerShared>,
    thread: Option<JoinHandle<()>>,
}

struct TimerShared {
    state: Mutex<TimerState>,
    cond: Condvar,
}

#[derive(Default)]
struct TimerState {
    deadline: Option<Instant>,
    waker: Option<Waker>,
    stop: bool,
}

impl TimerWorker {
    pub fn spawn() -> Self {
        let shared = Arc::new(TimerShared {
            state: Mutex::new(TimerState::default()),
            cond: Condvar::new(),
        });
        let thread_shared = shared.clone();
        let thread = std::thread::Builder::new()
            .name("wrouter-timer".to_owned())
            .spawn(move || timer_loop(&thread_shared))
            .ok();
        Self { shared, thread }
    }

    pub fn set_waker(&self, waker: Waker) {
        let mut state = self.lock();
        state.waker = Some(waker);
        self.shared.cond.notify_all();
    }

    pub fn set_deadline(&self, deadline: Option<Instant>) {
        let mut state = self.lock();
        state.deadline = deadline;
        self.shared.cond.notify_all();
    }

    pub fn stop(&self) {
        let mut state = self.lock();
        state.stop = true;
        self.shared.cond.notify_all();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, TimerState> {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Drop for TimerWorker {
    fn drop(&mut self) {
        self.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn timer_loop(shared: &TimerShared) {
    loop {
        let mut state = shared
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        loop {
            if state.stop {
                return;
            }
            match state.deadline {
                None => {
                    state = shared
                        .cond
                        .wait(state)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                }
                Some(at) => {
                    let now = Instant::now();
                    if now < at {
                        let (guard, _) = shared
                            .cond
                            .wait_timeout(state, at - now)
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        state = guard;
                    } else {
                        let waker = state.waker.clone();
                        if let Some(waker) = waker {
                            state.deadline = None;
                            drop(state);
                            waker.wake();
                            break;
                        }
                        // Waker 尚未安装（首帧 ui 可能先于首次 update）：等安装后再唤醒。
                        state = shared
                            .cond
                            .wait(state)
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;
    use crate::client::error::ManagementError;

    struct FailingClient;

    impl ManagementApi for FailingClient {
        fn call(&self, method: ApiMethod, _args: Vec<Value>) -> Result<Value, ManagementError> {
            Err(ManagementError::Transport {
                method,
                message: "test".to_owned(),
            })
        }
    }

    #[test]
    fn rpc_pool_processes_jobs_on_reused_workers() {
        let (post, rx) = Post::new();
        let pool = RpcPool::spawn();
        let client: Arc<dyn ManagementApi> = Arc::new(FailingClient);
        for request_id in [10, 11, 12, 13] {
            pool.submit(
                post.clone(),
                client.clone(),
                request_id,
                ApiMethod::GetGatewayStatus,
                Vec::new(),
            );
        }
        let mut completed = Vec::new();
        while completed.len() < 4 {
            if let Update::RpcDone { request_id, .. } = rx
                .recv_timeout(Duration::from_secs(3))
                .expect("RPC 工作池应回传结果")
            {
                completed.push(request_id);
            }
        }
        completed.sort_unstable();
        assert_eq!(completed, vec![10, 11, 12, 13]);
        drop(pool);
    }

    #[test]
    fn timer_worker_wakes_when_deadline_is_due() {
        let worker = TimerWorker::spawn();
        let (tx, rx) = mpsc::channel();
        worker.set_waker(Waker::new(move || {
            let _ = tx.send(());
        }));
        worker.set_deadline(Some(Instant::now() + Duration::from_millis(30)));
        rx.recv_timeout(Duration::from_secs(2))
            .expect("到期应由定时线程唤醒");
        // 一次性触发：到期后截止项被取走，不再重复唤醒。
        worker.set_deadline(None);
        assert!(rx.recv_timeout(Duration::from_millis(80)).is_err());
    }

    #[test]
    fn timer_worker_without_deadline_does_not_wake() {
        let worker = TimerWorker::spawn();
        let (tx, rx) = mpsc::channel();
        worker.set_waker(Waker::new(move || {
            let _ = tx.send(());
        }));
        worker.set_deadline(None);
        assert!(rx.recv_timeout(Duration::from_millis(60)).is_err());
    }
}
