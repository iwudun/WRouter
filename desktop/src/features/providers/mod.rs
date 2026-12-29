//! 供应商域（方案 §10 / §11）：列表、详情基本信息、端点表、模型、密钥池、
//! 探测（连通性 / 测速）与高级设置。
//!
//! - `model` / `model_ops` / `credential_ops` / `advanced_ops`：纯配置变更与校验；
//! - `state` / `detail_state`：按 `provider.id` 键控的界面状态与状态机流程（L2 可单测）；
//! - `page` / `list` / `detail` / `endpoints` / `dialogs` / `models` / `model_form` /
//!   `models_fetch` / `credentials` / `connectivity` / `speedtest` / `advanced`：视图。

pub mod advanced;
pub mod advanced_ops;
pub mod connectivity;
pub mod credential_ops;
pub mod credentials;
pub mod detail;
pub mod dialogs;
pub mod endpoints;
pub mod list;
pub mod model;
pub mod model_catalog;
pub mod model_form;
pub mod model_ops;
pub mod models;
pub mod models_fetch;
pub mod page;
pub mod speedtest;
pub mod state;

use crate::ui::i18n::Lang;

/// 供应商视图上下文（只读输入）。
#[derive(Clone, Copy)]
pub struct ProvidersContext {
    pub lang: Lang,
    pub compact: bool,
    pub number_locale: wr_viewmodel::format::NumberUnitLocale,
}

/// 供应商视图交给应用执行的意图。
#[derive(Clone, Debug, PartialEq)]
pub enum ProvidersAction {
    /// 端点协议检测（P6）。
    DetectEndpoints {
        provider_id: String,
        seq: u64,
        tab: state::EndpointTab,
        payload: serde_json::Value,
    },
    /// 获取上游模型列表（P7）。
    FetchProviderModels {
        provider_id: String,
        seq: u64,
        payload: serde_json::Value,
    },
    /// 连通性检测（P7）。
    CheckConnectivity {
        provider_id: String,
        seq: u64,
        payload: serde_json::Value,
    },
    /// 凭据池健康统计（P7）。
    FetchCredentialStats { provider_id: String, seq: u64 },
    /// 清除账号冷却（P7）。
    ClearCredentialCooldown {
        provider_id: String,
        account_id: String,
        seq: u64,
    },
    /// 端点测速（P7）。
    SpeedTest {
        provider_id: String,
        seq: u64,
        payload: serde_json::Value,
    },
    /// 跳转设置页网络分区（代理预设管理入口）。
    OpenProxySettings,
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
