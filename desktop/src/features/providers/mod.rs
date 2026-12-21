//! 供应商域（方案 §10）：列表、详情基本信息和端点表（聊天 / 决策分组与检测）。
//!
//! - `model`：纯配置变更与校验（列表、详情、端点）；
//! - `state`：按 `provider.id` 键控的界面状态与状态机流程（L2 可单测）；
//! - `page` / `list` / `detail` / `endpoints` / `dialogs`：视图与弹窗。

pub mod detail;
pub mod dialogs;
pub mod endpoints;
pub mod list;
pub mod model;
pub mod page;
pub mod state;

use crate::ui::i18n::Lang;

/// 供应商视图上下文（只读输入）。
#[derive(Clone, Copy)]
pub struct ProvidersContext {
    pub lang: Lang,
    pub compact: bool,
}

/// 供应商视图交给应用执行的意图（端点协议检测）。
#[derive(Clone, Debug, PartialEq)]
pub enum ProvidersAction {
    DetectEndpoints {
        provider_id: String,
        seq: u64,
        tab: state::EndpointTab,
        payload: serde_json::Value,
    },
}

/// 一帧的产出。
#[derive(Debug, Default, PartialEq)]
pub struct ProvidersOutcome {
    pub actions: Vec<ProvidersAction>,
}

pub use page::view;
pub use state::{
    DefaultConfirm, DetectRequest, EndpointEdit, EndpointTab, EndpointTarget,
    ModelScopeDialogState, ProvidersUiState, ToastMessage,
};
