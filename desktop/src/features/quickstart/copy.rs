//! 快速开始页的复制小件：委托公共 [`crate::ui::feedback`]（U1 写后校验、
//! 1.3s 对勾反馈、失败 Toast）。

use cpui::Ui;

use crate::features::quickstart::state::QuickstartUiState;
use crate::ui::ClipboardFn;
use crate::ui::feedback;
use crate::ui::i18n::Lang;

pub use crate::ui::feedback::CopiedFeedback;

/// 清理到期的复制反馈；仍在显示时请求到点重绘一次。
pub fn tick_feedback(ui: &mut Ui<'_>, state: &mut QuickstartUiState) {
    feedback::tick(ui, &mut state.copied);
}

/// 某条目是否处于「已复制」反馈中。
pub fn is_copied(state: &QuickstartUiState, key: &str) -> bool {
    feedback::is_copied(&state.copied, key)
}

/// 行内复制图标按钮。
pub fn copy_button(
    ui: &mut Ui<'_>,
    lang: Lang,
    copied: bool,
    disabled: bool,
    aria_label: impl Into<String>,
    tooltip: impl Into<String>,
) -> bool {
    feedback::copy_button(ui, lang, copied, disabled, aria_label, tooltip)
}

/// 写入剪贴板并校验结果：失败如实弹 Toast（U1），绝不显示成「已复制」。
pub fn copy_value(
    ui: &mut Ui<'_>,
    state: &mut QuickstartUiState,
    clipboard: &mut ClipboardFn,
    lang: Lang,
    key: &str,
    value: &str,
) -> bool {
    feedback::copy_value(ui, &mut state.copied, clipboard, lang, key, value)
}
