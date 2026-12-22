//! 自建复合组件（方案 §3.4 / §12.1）：不认识业务类型，只接收基础类型与闭包。
//!
//! - `wide_table`：固定表头 + 双轴滚动表体的宽表（P8 调用日志）；
//! - `charts`：用量趋势自绘图表（`ui.custom_area` + `App::paint`）；
//! - `usage_calendar`：活跃度热力图（53 周 × 7 天）；
//! - `ranking`：排行榜指标 / 维度切换与列表（P8 使用统计）；
//! - `json_tree`：尝试卡同步小树（受控展开集 + 加载更多 U7）；
//! - `log_body`：正文查看器（后台解析服务 + 虚拟化树 + 过滤 / 全屏 / 复制）；
//! - `markdown`：响应正文 Markdown 渲染；
//! - `model_meta`：模型卡片元信息行（模态 / Token / 协议与价格徽标）；
//! - `conversation`：请求正文会话查看器。

pub mod charts;
pub mod conversation;
pub mod json_tree;
pub mod log_body;
pub mod markdown;
pub mod model_meta;
pub mod ranking;
pub mod usage_calendar;
pub mod wide_table;
