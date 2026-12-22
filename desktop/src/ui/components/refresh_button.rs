//! 刷新按钮反馈（对齐旧版 `RefreshButton`）：本地后端毫秒级返回时也保证
//! 最短旋转 450ms，随后闪 650ms 绿色对勾；旋转期间禁用防重复请求。

use std::time::Duration;

use cpui::Ui;

use crate::ui::icons;

/// 最短旋转时长（旧版 `REFRESH_MIN_SPIN_MS`）。
pub const REFRESH_MIN_SPIN: Duration = Duration::from_millis(450);
/// 完成后对勾停留时长（旧版 `REFRESH_CHECK_MS`）。
pub const REFRESH_DONE: Duration = Duration::from_millis(650);

/// 刷新按钮的反馈状态（挂在各域 UI 状态上）。
#[derive(Debug, Default)]
pub struct RefreshButtonState {
    spinner_started: Option<Duration>,
    done_until: Option<Duration>,
}

impl RefreshButtonState {
    pub fn reset(&mut self) {
        self.spinner_started = None;
        self.done_until = None;
    }
}

/// 渲染刷新按钮；返回 `true` 表示本帧需要发起刷新。
pub fn refresh_button(
    ui: &mut Ui<'_>,
    state: &mut RefreshButtonState,
    loading: bool,
    aria_label: String,
    tooltip: String,
) -> bool {
    let now = ui.elapsed();
    if let Some(done_until) = state.done_until {
        if now >= done_until {
            state.done_until = None;
            state.spinner_started = None;
        } else {
            ui.request_repaint_after(done_until - now);
        }
    }
    if state.done_until.is_none()
        && let Some(started) = state.spinner_started
        && !loading
    {
        let min_done = started + REFRESH_MIN_SPIN;
        if now >= min_done {
            state.spinner_started = None;
            let done_until = now + REFRESH_DONE;
            state.done_until = Some(done_until);
            ui.request_repaint_after(REFRESH_DONE);
        } else {
            ui.request_repaint_after(min_done - now);
        }
    }
    let done = state.done_until.is_some();
    let spinning = state.spinner_started.is_some();
    let theme = ui.theme();
    let color = if done {
        theme.success
    } else {
        theme.muted_foreground
    };
    let icon = if done { "Check" } else { "RefreshCw" };
    let mut button = ui
        .button("")
        .icon(icons::icon_source(icon, color))
        .icon_only()
        .outline()
        .small()
        .disabled(spinning)
        .tooltip(tooltip)
        .aria_label(aria_label);
    if !done && (spinning || loading) {
        button = button.loading(true);
    }
    let clicked = button.clicked();
    if clicked && state.spinner_started.is_none() && state.done_until.is_none() {
        state.spinner_started = Some(now);
        ui.request_repaint_after(REFRESH_MIN_SPIN);
        return true;
    }
    false
}
