//! `Update` 通道与唤醒（方案 §3.1 / §3.2）。
//!
//! 后台线程只经通道回传结果，`Post::send` 顺带唤醒主循环。`App::update`
//! 是唯一排空通道与变更状态的位置；首帧 `ui` 可能先于首次 `update`（P0 实测），
//! 因此线程在 Waker 安装前发出的消息只进通道不唤醒，首次 `update` 安装 Waker
//! 后会立刻排空它们。

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use cpui::Waker;
use serde_json::Value;
use wr_viewmodel::update_check::UpdateVerdict;

use crate::backend::BackendEvent;
use crate::client::error::ManagementError;
use crate::client::events::SseNotice;
use crate::client::management::ApiMethod;

/// 后台回传主线程的全部消息。携带 request id / generation 的结果由状态层判过期。
#[derive(Debug)]
pub enum Update {
    /// 后端线程生命周期（就绪 / 退出）。
    Backend(BackendEvent),
    /// SSE 事件流通知（状态迁移、业务事件、重连、停机通告）。
    Sse(SseNotice),
    /// 一次同步 RPC 的结果。
    RpcDone {
        request_id: u64,
        method: ApiMethod,
        result: Result<Value, ManagementError>,
        elapsed_ms: u64,
    },
    /// 周期静默刷新的结果：只有与上次不同的值才会回传（不唤醒无变化的空闲界面）。
    Refreshed { method: ApiMethod, value: Value },
    /// 一次应用更新检查（查询 GitHub 最新 Release）的结果。
    UpdateCheckDone {
        seq: u64,
        result: Result<UpdateVerdict, String>,
    },
}

/// 消息发送端 + 可后装的唤醒器（可跨线程克隆）。
#[derive(Clone)]
pub struct Post {
    tx: Sender<Update>,
    waker: Arc<Mutex<Option<Waker>>>,
}

impl Post {
    /// 建一对通道端点；Waker 在 `App::update` 里通过 [`Post::install_waker`] 装上。
    pub fn new() -> (Post, Receiver<Update>) {
        let (tx, rx) = mpsc::channel();
        (
            Post {
                tx,
                waker: Arc::new(Mutex::new(None)),
            },
            rx,
        )
    }

    pub fn send(&self, update: Update) {
        let _ = self.tx.send(update);
        let waker = self
            .waker
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// 安装主循环的 Waker（幂等；首次安装后，通道里已有的消息会在下一次
    /// `update` 被排空）。
    pub fn install_waker(&self, waker: Waker) {
        let mut slot = self
            .waker
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if slot.is_none() {
            *slot = Some(waker);
        }
    }

    pub fn has_waker(&self) -> bool {
        self.waker
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_some()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn message_sent_before_waker_is_buffered_and_drained_later() {
        let (post, rx) = Post::new();
        assert!(!post.has_waker());
        post.send(Update::Backend(BackendEvent::Exited(Ok(()))));
        // 没有 Waker 时不报错、不丢消息。
        assert!(matches!(
            rx.try_recv(),
            Ok(Update::Backend(BackendEvent::Exited(Ok(()))))
        ));

        let wakes = Arc::new(AtomicUsize::new(0));
        let counter = wakes.clone();
        post.install_waker(Waker::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
        }));
        assert!(post.has_waker());
        post.send(Update::Backend(BackendEvent::Exited(Ok(()))));
        assert_eq!(wakes.load(Ordering::Relaxed), 1);
        let _ = rx.try_recv();
    }

    #[test]
    fn waker_is_only_installed_once() {
        let (post, _rx) = Post::new();
        let first = Arc::new(AtomicUsize::new(0));
        let second = Arc::new(AtomicUsize::new(0));
        let first_counter = first.clone();
        let second_counter = second.clone();
        post.install_waker(Waker::new(move || {
            first_counter.fetch_add(1, Ordering::Relaxed);
        }));
        post.install_waker(Waker::new(move || {
            second_counter.fetch_add(1, Ordering::Relaxed);
        }));
        post.send(Update::Backend(BackendEvent::Exited(Ok(()))));
        assert_eq!(first.load(Ordering::Relaxed), 1);
        assert_eq!(second.load(Ordering::Relaxed), 0);
    }
}
