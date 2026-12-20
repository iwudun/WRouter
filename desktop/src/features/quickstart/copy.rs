//! 快速开始页的复制小件：写后校验（U1）、1.3s 对勾反馈、失败 Toast。

use std::time::Duration;

use cpui::Ui;

use crate::features::quickstart::state::{CopiedFeedback, QuickstartUiState};
use crate::ui::ClipboardFn;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

/// 复制成功后的对勾显示时长（对齐现版 1300ms）。
pub const COPIED_FEEDBACK: Duration = Duration::from_millis(1300);
/// 失败 Toast 的停留时长（§7.1：1.8s）。
pub const TOAST_DURATION: Duration = Duration::from_millis(1800);

/// 清理到期的复制反馈；仍在显示时请求到点重绘一次。
pub fn tick_feedback(ui: &mut Ui<'_>, state: &mut QuickstartUiState) {
    let Some(copied) = &state.copied else {
        return;
    };
    let now = ui.elapsed();
    if now >= copied.until {
        state.copied = None;
    } else {
        ui.request_repaint_after(copied.until - now);
    }
}

/// 某条目是否处于「已复制」反馈中。
pub fn is_copied(state: &QuickstartUiState, key: &str) -> bool {
    state
        .copied
        .as_ref()
        .is_some_and(|feedback| feedback.key == key)
}

/// 行内复制图标按钮。无障碍名在成功复制后变为「已复制」（对齐现版）；
/// 工具提示始终存在（纯图标按钮的硬约束，同时避免调试断言）。
pub fn copy_button(
    ui: &mut Ui<'_>,
    lang: Lang,
    copied: bool,
    disabled: bool,
    aria_label: impl Into<String>,
    tooltip: impl Into<String>,
) -> bool {
    let theme = ui.theme();
    let icon_color = if copied {
        theme.success
    } else {
        theme.muted_foreground
    };
    let name = if copied {
        t(lang, TextKey::Copied).to_owned()
    } else {
        aria_label.into()
    };
    let tip = if copied {
        t(lang, TextKey::Copied).to_owned()
    } else {
        tooltip.into()
    };
    ui.button("")
        .icon(icons::icon_source(
            if copied { "Check" } else { "Copy" },
            icon_color,
        ))
        .icon_only()
        .ghost()
        .small()
        .disabled(disabled)
        .tooltip(tip)
        .aria_label(name)
        .clicked()
}

/// 写入剪贴板并校验结果：成功进入 1.3s 对勾反馈；失败如实弹 Toast（U1），
/// 绝不把失败显示成「已复制」。
pub fn copy_value(
    ui: &mut Ui<'_>,
    state: &mut QuickstartUiState,
    clipboard: &mut ClipboardFn,
    lang: Lang,
    key: &str,
    value: &str,
) -> bool {
    if value.is_empty() {
        return false;
    }
    if (clipboard)(value) {
        state.copied = Some(CopiedFeedback {
            key: key.to_owned(),
            until: ui.elapsed() + COPIED_FEEDBACK,
        });
        ui.request_repaint_after(COPIED_FEEDBACK);
        true
    } else {
        state.copied = None;
        ui.toast(t(lang, TextKey::CopyFailed))
            .danger()
            .duration(TOAST_DURATION);
        false
    }
}
