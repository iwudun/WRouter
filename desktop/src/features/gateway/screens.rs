//! 桌面语义的全屏停机与失联态（方案 §8.1，修 L13）。
//!
//! - 停机：关闭窗口 → 「正在停止」全屏态直到后端进程退出；超时给出可观测提示；
//! - 失联：连续 3 秒没有后端响应 → 全屏「后端失去响应」，显示错误与日志目录，
//!   提供「重新检测」与「退出应用」；不再出现面向浏览器的文案。

use cpui::{Style, Ui};

use crate::ui::components::surface;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

/// 失联全屏页产出的意图。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct UnreachableOutcome {
    pub recheck: bool,
}

/// 关闭窗口后的停机全屏态（排空期间保持响应；到点重绘驱动转圈）。
pub fn draining_screen(ui: &mut Ui<'_>, lang: Lang, timed_out: bool, log_dir: &str) {
    let theme = ui.theme();
    ui.column()
        .fill()
        .items_center()
        .justify_center()
        .gap(10.0)
        .p(24.0)
        .children(|ui| {
            ui.spinner().size(22.0);
            ui.text(t(lang, TextKey::StoppingService)).font_semibold();
            ui.text(t(
                lang,
                TextKey::TheStopRequestWasAcceptedWaitingForTheProcessToExit,
            ))
            .muted();
            if timed_out {
                ui.container(
                    Style::column()
                        .w(520.0)
                        .max_w(520.0)
                        .p(12.0)
                        .gap(8.0)
                        .rounded(theme.radius)
                        .border(1.0, theme.danger.alpha(0.30))
                        .bg(theme.danger.alpha(0.05)),
                )
                .children(|ui| {
                    ui.text(t(lang, TextKey::BackendExitTimedOut))
                        .text_size(11.0)
                        .text_color(theme.danger);
                    ui.text(format!("{}: {log_dir}", t(lang, TextKey::LogDirectory)))
                        .mono()
                        .text_size(11.0)
                        .text_color(theme.muted_foreground);
                });
            }
        });
    ui.request_repaint();
}

/// 后端失去响应的全屏页：错误、日志目录、「重新检测」与「退出应用」。
pub fn unreachable_screen(
    ui: &mut Ui<'_>,
    lang: Lang,
    error: Option<&str>,
    log_dir: &str,
) -> UnreachableOutcome {
    let theme = ui.theme();
    let mut outcome = UnreachableOutcome::default();
    ui.column()
        .fill()
        .items_center()
        .justify_center()
        .p(24.0)
        .children(|ui| {
            surface::card(ui)
                .w_fill()
                .max_w(560.0)
                .p(20.0)
                .gap(12.0)
                .children(|ui| {
                    ui.row().items_center().gap(10.0).children(|ui| {
                        ui.container(
                            Style::row()
                                .w(36.0)
                                .h(36.0)
                                .items_center()
                                .justify_center()
                                .rounded(theme.radius)
                                .bg(theme.danger.alpha(0.12)),
                        )
                        .children(|ui| {
                            icons::draw(ui, "ServerCrash", 18.0, theme.danger);
                        });
                        ui.text(t(lang, TextKey::BackendNotResponding))
                            .text_size(15.0)
                            .font_semibold();
                    });
                    ui.text(t(lang, TextKey::BackendUnreachableHint))
                        .text_size(11.0)
                        .line_height(16.0)
                        .text_color(theme.muted_foreground);
                    if let Some(error) = error.map(str::trim).filter(|text| !text.is_empty()) {
                        ui.container(
                            Style::column()
                                .w_fill()
                                .p(10.0)
                                .rounded(theme.radius)
                                .border(1.0, theme.danger.alpha(0.30))
                                .bg(theme.danger.alpha(0.05)),
                        )
                        .children(|ui| {
                            ui.text(error)
                                .text_size(11.0)
                                .text_color(theme.danger)
                                .w_fill();
                        });
                    }
                    surface::inset_row(ui).w_fill().children(|ui| {
                        ui.text(t(lang, TextKey::LogDirectory))
                            .text_size(11.0)
                            .font_medium()
                            .text_color(theme.muted_foreground);
                        ui.text(log_dir.to_owned())
                            .mono()
                            .text_size(11.0)
                            .text_color(theme.foreground)
                            .w_fill();
                    });
                    ui.row().w_fill().gap(8.0).justify_end().children(|ui| {
                        if ui
                            .button(t(lang, TextKey::ReCheck))
                            .outline()
                            .small()
                            .icon(icons::icon_source("RefreshCw", theme.foreground))
                            .clicked()
                        {
                            outcome.recheck = true;
                        }
                        if ui
                            .button(t(lang, TextKey::ExitApp))
                            .danger()
                            .small()
                            .icon(icons::icon_source("LogOut", theme.danger_foreground))
                            .clicked()
                        {
                            ui.request_close();
                        }
                    });
                });
        });
    outcome
}
