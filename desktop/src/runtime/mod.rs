//! 运行时支撑（方案 §3.4）：通道与唤醒、后台线程、定时器、失效表与取数槽。

pub mod channel;
pub mod invalidation;
pub mod slot;
pub mod threads;
pub mod timers;
pub mod update;

/// 当前 epoch 毫秒（系统时钟；`call_logs` 的虚拟时钟方法不走这里）。
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or(0)
}
