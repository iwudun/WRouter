//! 使用统计域（P8 方案 §12）：范围与筛选、数据总览 2×2、排行榜（7 指标 ×
//! 模型 / 客户端）、活跃度热力图（53 周 × 7 天 + 当日明细弹窗）、用量趋势
//! （Token / 请求 × 面积 / 柱状 + 多列 tooltip）。

pub mod activity;
pub mod range_picker;
pub mod state;
pub mod trend;
pub mod view;

pub use state::{FetchPlan, UsageStatsUiState};
pub use view::{UsageStatsAction, UsageStatsContext, UsageStatsOutcome, view};
