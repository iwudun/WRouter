//! 配置域公共内核（方案 §3.2 / §7.1）：保存通道与编辑缓冲。
//!
//! P3 落地状态机与测试；P4 起设置域、P5~P7 各域经这里改配置。

pub mod buffer;
pub mod kernel;

pub use buffer::TextEditBuffer;
pub use kernel::{
    ConfigEffect, ConfigKernel, ConfigPhase, LoadOutcome, OptimisticEdit, SAVE_DEBOUNCE, SaveKind,
    SaveRequest,
};
