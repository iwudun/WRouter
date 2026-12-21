//! 日志详情与正文查看器域（P9 方案 §13）：详情页状态机、主视图、三个标签页、
//! 概览卡与弹窗（cURL 重放 / 流事件查看器）。
//!
//! - `state`：目标绑定、detail / trace 取数槽（世代丢弃）、派生缓存；
//! - `view`：详情页主视图（头部、概览、状态卡与三标签页壳）；
//! - `request_tab` / `response_tab` / `attempts_tab`：三个标签页；
//! - `overview`：概览卡；`shared`：复制 / 另存 / 头折叠块；
//! - `dialogs`：cURL 重放与流事件查看器弹窗。

pub mod attempts_tab;
pub mod dialogs;
pub mod overview;
pub mod request_tab;
pub mod response_tab;
pub mod shared;
pub mod state;
pub mod view;

pub use state::{
    CallLogDetailAction, CallLogDetailContext, CallLogDetailOutcome, CallLogDetailUiState,
    DetailTab, RequestBodyMode, ResponseBodyMode,
};
pub use view::view;
