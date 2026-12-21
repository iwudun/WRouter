//! 聚合模型域（方案 §9）：模型分组列表、编辑面板（成员 / 权重 / 粘性 / 优先级 /
//! 拖拽排序）、快捷添加弹窗与删除确认。
//!
//! - `model`：纯配置 mutator 与校验；
//! - `state`：界面本地状态与状态机流程（L2 可单测）；
//! - `panel`：编辑面板与快捷添加弹窗；
//! - `page`：模型管理页（标签页 + 分组列表 + 删除确认）。

pub mod model;
pub mod page;
pub mod panel;
pub mod state;

use crate::ui::i18n::Lang;

/// 模型分组视图上下文（只读输入）。
#[derive(Clone, Copy)]
pub struct ModelGroupsContext {
    pub lang: Lang,
    pub compact: bool,
}

pub use page::view;
pub use state::ModelGroupsUiState;
