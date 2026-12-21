//! 业务域按域聚合（方案 §3.4）：视图、状态、弹窗同目录。
//!
//! P3 落地 `config`（配置保存内核）、`shell`（应用框架）与 `quickstart`（快速开始）。

pub mod api_keys;
pub mod call_log_detail;
pub mod call_logs;
pub mod config;
pub mod gateway;
pub mod model_groups;
pub mod prefs;
pub mod providers;
pub mod quickstart;
pub mod settings;
pub mod shell;
pub mod usage_stats;
