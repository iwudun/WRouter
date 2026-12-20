//! 容器样式（方案 §3.3）：实色卡片 + 1px 边框 + 圆角 10 + `shadow-card`。

use cpui::{Container, Style, Ui};

use crate::ui::theme::card_shadow_color;

/// 标准卡片容器（`bg-card` + 1px border + radius 10 + shadow-card）。
pub fn card<'u, 'a>(ui: &'u mut Ui<'a>) -> Container<'u, 'a> {
    let theme = ui.theme();
    ui.container(
        Style::column()
            .bg(theme.surface)
            .border(1.0, theme.border)
            .rounded(theme.radius_lg)
            .shadow(10.0, 2.0, card_shadow_color(&theme)),
    )
}

/// 卡片外的浅色描边行（`rounded-md border border-border bg-muted/20`）。
pub fn inset_row<'u, 'a>(ui: &'u mut Ui<'a>) -> Container<'u, 'a> {
    let theme = ui.theme();
    ui.container(
        Style::row()
            .min_w(0.0)
            .items_center()
            .gap(8.0)
            .px(10.0)
            .py(6.0)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.45)),
    )
}

/// 虚线边框的轻量容器（空态与占位）。
pub fn dashed_box<'u, 'a>(ui: &'u mut Ui<'a>) -> Container<'u, 'a> {
    let theme = ui.theme();
    ui.container(
        Style::column()
            .w_fill()
            .items_center()
            .justify_center()
            .gap(8.0)
            .px(12.0)
            .py(24.0)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .border_dashed()
            .bg(theme.muted.alpha(0.25)),
    )
}

/// 错误横幅容器（`border-destructive/30 bg-destructive/5`）。
pub fn error_banner<'u, 'a>(ui: &'u mut Ui<'a>) -> Container<'u, 'a> {
    let theme = ui.theme();
    ui.container(
        Style::row()
            .w_fill()
            .min_h(36.0)
            .items_start()
            .gap(10.0)
            .px(12.0)
            .py(8.0)
            .rounded(theme.radius)
            .border(1.0, theme.danger.alpha(0.30))
            .bg(theme.danger.alpha(0.05)),
    )
}
