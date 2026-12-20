//! 复制反馈小件（U1 / §7.1）：写入后校验、1.3s 对勾、失败 Toast。
//!
//! 快速开始、设置等人机复制入口共用这一份实现，避免多处复制按钮口径漂移。

use std::time::Duration;

use cpui::Ui;

use crate::ui::ClipboardFn;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

/// 复制成功后的对勾显示时长（对齐现版 1300ms）。
pub const COPIED_FEEDBACK: Duration = Duration::from_millis(1300);
/// 失败 Toast 的停留时长（§7.1：1.8s）。
pub const TOAST_DURATION: Duration = Duration::from_millis(1800);

/// 复制成功后的短暂反馈（对勾图标显示到 `until`，由 `ui.elapsed()` 计时）。
#[derive(Clone, Debug, PartialEq)]
pub struct CopiedFeedback {
    pub key: String,
    pub until: Duration,
}

/// 清理到期的复制反馈；仍在显示时请求到点重绘一次。
pub fn tick(ui: &mut Ui<'_>, copied: &mut Option<CopiedFeedback>) {
    let Some(feedback) = copied.as_ref() else {
        return;
    };
    let now = ui.elapsed();
    if now >= feedback.until {
        *copied = None;
    } else {
        ui.request_repaint_after(feedback.until - now);
    }
}

/// 某条目是否处于「已复制」反馈中。
pub fn is_copied(copied: &Option<CopiedFeedback>, key: &str) -> bool {
    copied.as_ref().is_some_and(|feedback| feedback.key == key)
}

/// 行内复制图标按钮。无障碍名在成功复制后变为「已复制」；工具提示始终存在
/// （纯图标按钮的硬约束，同时避免调试断言）。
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
    copied: &mut Option<CopiedFeedback>,
    clipboard: &mut ClipboardFn,
    lang: Lang,
    key: &str,
    value: &str,
) -> bool {
    if value.is_empty() {
        return false;
    }
    if (clipboard)(value) {
        *copied = Some(CopiedFeedback {
            key: key.to_owned(),
            until: ui.elapsed() + COPIED_FEEDBACK,
        });
        ui.request_repaint_after(COPIED_FEEDBACK);
        true
    } else {
        *copied = None;
        ui.toast(t(lang, TextKey::CopyFailed))
            .danger()
            .duration(TOAST_DURATION);
        false
    }
}
