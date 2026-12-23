//! 快速开始页（方案 §7.1）：三步接入总览（网关地址 / 路由密钥 / 模型）。

pub mod copy;
mod endpoint_panel;
pub mod model_card;
pub mod state;
pub mod view;

pub use state::{QuickstartTab, QuickstartUiState};
pub use view::{QuickstartInput, QuickstartOutcome, view};
