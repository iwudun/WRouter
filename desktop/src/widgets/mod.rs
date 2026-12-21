//! 自建复合组件（方案 §3.4 / §12.1）：不认识业务类型，只接收基础类型与闭包。
//!
//! - `wide_table`：固定表头 + 双轴滚动表体的宽表（P8 调用日志）；
//! - `charts`：用量趋势自绘图表（`ui.custom_area` + `App::paint`）；
//! - `usage_calendar`：活跃度热力图（53 周 × 7 天）；
//! - `ranking`：排行榜指标 / 维度切换与列表（P8 使用统计）。

pub mod charts;
pub mod ranking;
pub mod usage_calendar;
pub mod wide_table;
