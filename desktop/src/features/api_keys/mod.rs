//! 路由密钥域（方案 §9）：列表、创建 / 编辑 / 删除、启停、额度与用量、
//! 创建成功弹窗与复制反馈。
//!
//! - `state`：界面本地状态与纯状态机流程（L2 可脱离界面单测）；
//! - `view`：列表页与工具栏；
//! - `dialogs`：新建 / 编辑 / 创建成功 / 删除确认弹窗。

pub mod dialogs;
pub mod state;
pub mod view;

pub use state::{
    ApiKeySaveRequest, ApiKeySaveSuccess, ApiKeyStatusFilter, ApiKeysUiState, CreatedKey,
};
pub use view::{ApiKeysAction, ApiKeysContext, ApiKeysOutcome, view};
