//! 业务域按域聚合（方案 §3.4）：视图、状态、弹窗同目录。
//!
//! P3 落地 `config`（配置保存内核）、`shell`（应用框架）与 `quickstart`（快速开始）。

pub mod config;
pub mod gateway;
pub mod prefs;
pub mod quickstart;
pub mod settings;
pub mod shell;
