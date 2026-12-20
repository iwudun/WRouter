//! 运行时支撑（方案 §3.4）：通道与唤醒、后台线程、定时器、失效表与取数槽。

pub mod channel;
pub mod invalidation;
pub mod slot;
pub mod threads;
pub mod timers;
