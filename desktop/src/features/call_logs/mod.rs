//! 调用日志域（P8 方案 §12）：筛选 / 搜索防抖 / 分页 / 在途计时 / 行展开 /
//! 尝试表 / 复制 / 打开详情。
//!
//! - `state`：界面状态与状态机（筛选、防抖、世代、展开、时钟基准）；
//! - `table`：11 列宽表（列宽 / 表头 / 行单元格）；
//! - `details`：展开行（四个信息区 + 8 列尝试表）；
//! - `view`：页面主视图（工具栏、错误、卡片、分页栏）。

pub mod details;
pub mod state;
pub mod table;
pub mod view;

pub use state::{CallLogStatusFilter, CallLogsFilter, CallLogsUiState};
pub use view::{CallLogsAction, CallLogsContext, CallLogsOutcome, view};
