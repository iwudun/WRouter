//! 快速开始页的界面状态（页签、选中的供应商、复制反馈）。

use std::time::Duration;

/// 顶部三段页签。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QuickstartTab {
    #[default]
    Endpoint,
    Keys,
    Models,
}

/// 复制成功后的短暂反馈（对勾图标显示到 `until`，由 `ui.elapsed()` 计时）。
#[derive(Clone, Debug, PartialEq)]
pub struct CopiedFeedback {
    pub key: String,
    pub until: Duration,
}

#[derive(Debug, Default)]
pub struct QuickstartUiState {
    pub tab: QuickstartTab,
    /// 选中的供应商（按名称；空串时回落到第一个有模型的供应商）。
    pub selected_provider: String,
    /// 当前显示「已复制」的条目（同一时刻只有一个）。
    pub copied: Option<CopiedFeedback>,
}
