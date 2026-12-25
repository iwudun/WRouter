//! 自绘标题栏（D8）：拖拽区 + 最小化 / 最大化（还原）/ 关闭。
//!
//! 最大化状态没有回调，每帧读 `ui.window_maximized()`；最大化按钮用
//! `.maximize_button()` 保留 Windows 11 的 Snap Layouts。关闭键走
//! `ui.request_close()`，由 `App::close_requested` 决定排空后再关。

use cpui::{IconName, Ui};

use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::tokens::TITLE_BAR_HEIGHT;

/// 窗口控制键宽度（对齐现版 `w-11` = 44px）。
const CONTROL_WIDTH: f32 = 44.0;

/// 声明整行拖拽标题栏（含右侧三键）。
pub fn title_bar(ui: &mut Ui<'_>, lang: Lang) {
    let theme = ui.theme();
    let chrome = crate::ui::theme::tokens(&theme).chrome;
    let maximized = ui.window_maximized();
    ui.row()
        .w_fill()
        .h(TITLE_BAR_HEIGHT)
        .bg(chrome)
        .items_center()
        .drag_window()
        .children(|ui| {
            ui.spacer();
            if ui
                .button("")
                .icon(IconName::Minus)
                .ghost()
                .small()
                .w(CONTROL_WIDTH)
                .tooltip(t(lang, TextKey::Minimize))
                .aria_label(t(lang, TextKey::Minimize))
                .clicked()
            {
                ui.minimize_window();
            }
            let maximize_key = if maximized {
                TextKey::Restore
            } else {
                TextKey::Maximize
            };
            if ui
                .button("")
                .icon(if maximized {
                    IconName::WindowRestore
                } else {
                    IconName::WindowMaximize
                })
                .ghost()
                .small()
                .w(CONTROL_WIDTH)
                .maximize_button()
                .tooltip(t(lang, maximize_key))
                .aria_label(t(lang, maximize_key))
                .clicked()
            {
                ui.set_window_maximized(!maximized);
            }
            if ui
                .button("")
                .icon(IconName::Close)
                .ghost()
                .small()
                .w(CONTROL_WIDTH)
                .tooltip(t(lang, TextKey::Close))
                .aria_label(t(lang, TextKey::Close))
                .clicked()
            {
                ui.request_close();
            }
        });
}
