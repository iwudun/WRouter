//! 设置域（方案 §8）：框架、七个子页与领域状态。
//!
//! - `general_page`：应用组（含费用展示的币种与汇率）；
//! - `about_page`：关于（单独的「关于」分组，排在设置列表最后一组）；
//! - `gateway_page` / `network_page`：连接与网络组；
//! - `routing_page`：请求处理组；
//! - `logs_page` / `data_page`：日志与数据组；
//! - `proxy_dialog` / `proxy_check`：网络子页的新增编辑弹窗与批量检测弹窗；
//! - `state`：设置域界面本地状态（S8：草稿、弹窗、导出结果归属域状态）；
//! - `model`：配置纯 mutator 与输入校验；
//! - `widgets`：共用小件（开关行、键值行、提示盒、U2 数值输入）。

pub mod about_page;
pub mod actions;
pub mod data_page;
pub mod gateway_page;
pub mod general_page;
pub mod ip_blacklist;
pub mod logs_page;
pub mod model;
pub mod network_page;
pub mod options;
pub mod proxy_check;
pub mod proxy_dialog;
pub mod routing_page;
pub mod state;
pub mod update;
pub mod view;
pub mod widgets;

pub use actions::SettingsAction;
pub use state::{ExportState, SettingsUiState};
pub use view::{SettingsContext, SettingsOutcome, view};
