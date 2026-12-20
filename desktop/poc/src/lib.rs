//! WRouter 前端 CPUI 原生重构 P0 预研（方案 20261219_02 §4）。
//!
//! 八项验证里七项各占一页，见 `pages`；第 8 项是安装冒烟，见 `packaging/`。
//! 产出是决策依据，不进发布物。
//!
//! 做成库 + 可执行文件两截：`tests/` 里的 cpui-test 用例直接驱动这些页面，
//! 不开窗口就能量布局与绘制成本、断言输入法与拖拽收缩这些行为。

pub mod backend;
pub mod metrics;
pub mod pages;
pub mod procinfo;
pub mod theme;

use std::sync::OnceLock;
use std::sync::mpsc::Sender;
use std::time::Instant;

use cpui::Waker;

/// 进程启动时刻（首帧时间的基准）。
pub fn start() -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

/// 后台线程回主线程的消息，统一由 `App::update` 排空。
#[derive(Debug)]
pub enum Msg {
    Backend(backend::Event),
    Json(pages::json_tree::Loaded),
    Sse(pages::sse::Event),
}

/// 消息 + 唤醒：后台线程只靠它和主线程说话。
#[derive(Clone)]
pub struct Post {
    tx: Sender<Msg>,
    waker: Waker,
}

impl Post {
    pub fn new(tx: Sender<Msg>, waker: Waker) -> Post {
        Post { tx, waker }
    }

    pub fn send(&self, msg: Msg) {
        let _ = self.tx.send(msg);
        self.waker.wake();
    }
}
