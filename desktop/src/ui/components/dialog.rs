//! 弹窗通用部件：右上角关闭叉号。

use cpui::Ui;

use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

/// 在弹窗内容区右上角渲染关闭叉号（绝对定位，不占内容流）；返回是否被点击。
///
/// 点击后由调用方走各自关闭路径（重置状态并 `ui.close_dialog(key)`）。无障碍名与提示用
/// 「关闭弹窗」，避免与弹窗底部文字「关闭」按钮重名。
pub fn close_dialog_button(ui: &mut Ui<'_>, lang: Lang) -> bool {
    let theme = ui.theme();
    let label = t(lang, TextKey::CloseDialog).to_owned();
    ui.button("")
        .icon(icons::icon_source("X", theme.muted_foreground))
        .icon_only()
        .ghost()
        .small()
        .absolute()
        .top(16.0)
        .right(12.0)
        .tooltip(label.clone())
        .aria_label(label)
        .clicked()
}

/// 二次确认弹窗结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmDialogResult {
    /// 仍在显示（未操作）。
    Open,
    /// 点击了确认按钮（弹窗已关闭）。
    Confirmed,
    /// 取消 / 关闭叉号 / Esc / 点遮罩（弹窗已关闭）。
    Canceled,
}

/// 二次确认弹窗（替换 CPUI `alert_dialog`，另带右上角关闭叉号）。
///
/// 语义与 `ui.alert_dialog` 一致：`confirmed` 时关闭并返回 [`Confirmed`]，
/// 取消 / 关闭叉号 / Esc / 点遮罩时关闭并返回 [`Canceled`]。
#[allow(clippy::too_many_arguments)]
pub fn confirm_dialog(
    ui: &mut Ui<'_>,
    lang: Lang,
    key: &str,
    title: String,
    description: String,
    cancel_label: String,
    confirm_label: String,
    danger: bool,
) -> ConfirmDialogResult {
    let theme = ui.theme();
    let mut confirmed = false;
    let mut canceled = false;
    ui.open_dialog(key);
    let _ = ui.dialog(key).title(title).children(|ui| {
        canceled |= close_dialog_button(ui, lang);
        // 说明紧贴标题（与 CPUI AlertDialog 的标题 / 正文间距一致）：对话框内容区
        // 子项间距为 2×spacing，用负上边距抵消到 0.75×spacing。
        ui.text(description).muted().mt(-(theme.spacing * 1.25));
        ui.row()
            .w_fill()
            .gap(theme.spacing)
            .justify_end()
            .children(|ui| {
                if ui.button(cancel_label).outline().clicked() {
                    canceled = true;
                }
                let clicked = if danger {
                    ui.button(confirm_label).danger().clicked()
                } else {
                    ui.button(confirm_label).primary().clicked()
                };
                if clicked {
                    confirmed = true;
                }
            });
    });
    if ui.dialog_dismissed(key) {
        canceled = true;
    }
    if confirmed {
        ui.close_dialog(key);
        ConfirmDialogResult::Confirmed
    } else if canceled {
        ui.close_dialog(key);
        ConfirmDialogResult::Canceled
    } else {
        ConfirmDialogResult::Open
    }
}
