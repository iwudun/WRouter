//! WRouter 视图模型（方案 20261219_02 §6 / §3.1）。
//!
//! `recursion_limit`：DTO 全字段往返测试的 `json!` 样本嵌套较深，宏展开
//! 需要比默认 128 更高的递归上限。
#![recursion_limit = "256"]
//!
//! 纯逻辑 crate：管理面 DTO（无损往返）、配置与网关展示归一、接入域逻辑、
//! 日志解析与流聚合、格式化、错误文案。**不依赖** tokio / axum / reqwest /
//! rusqlite，也不依赖任何 UI；所有函数可脱离运行环境单测。
//!
//! 口径统一（方案 §3.8）：
//! - L3 正文全文筛选缓存污染在 [`logs::body_core`] 修正；
//! - L4 缓存率收敛为 [`format::cache_hit_rate`]；
//! - L7 多模态请求体协议识别在 [`logs::body_preview`] 修正；
//! - L12 耗时 / 日期时间 / 百分比格式化收敛为 [`format`] 与 [`datetime`]；
//! - L9 后端为唯一校验权威：本 crate 只保留界面即时提示所需的形态归一，
//!   不再镜像后端校验规则（见 [`providers::is_valid_model_price_entry`] 的说明）。

/// 界面语言（格式化与错误文案翻译用；日期时间与数字单位都跟随它，L12）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    Zh,
    En,
}

impl Lang {
    pub fn is_zh(self) -> bool {
        self == Self::Zh
    }
}

pub mod api_keys;
pub mod call_log_detail;
pub mod call_logs;
pub mod common;
pub mod config;
pub mod datetime;
pub mod dto;
pub mod equality;
pub mod error_i18n;
pub mod format;
pub mod logs;
pub mod model_groups;
pub mod network;
pub mod options;
pub mod provider_endpoints;
pub mod providers;
pub mod proxy_presets;
pub mod router_fallback;
pub mod rpc_error;
pub mod update_check;
pub mod url;
pub mod usage;
pub mod usage_activity;
pub mod usage_view;

/// 请求来源枚举（本地 / 外部）重导出，供桌面壳与后端共用同一词表。
pub use wr_domain::ip_match::IpCidr;
pub use wr_domain::request_source::RequestSource;
