//! 容器样式（方案 §3.3）：实色卡片 + 1px 边框 + 圆角 10 + `shadow-card`。

use cpui::{Container, Style, Ui};

use crate::ui::theme::{card_shadow_color, tokens};

/// 标准卡片容器（`bg-card` + 1px border + radius 10 + shadow-card）。
pub fn card<'u, 'a>(ui: &'u mut Ui<'a>) -> Container<'u, 'a> {
    let theme = ui.theme();
    ui.container(
        Style::column()
            .bg(theme.surface)
            .border(1.0, theme.border)
            .rounded(theme.radius_lg)
            .shadow(3.0, 1.0, card_shadow_color(&theme)),
    )
}

/// 卡片 / 弹窗内的嵌套框（结果条目、折叠分区、列表组框、展示区）：在 `base` 上叠
/// 展示框底色 + 弱边框 + 圆角 8，与父级表面保持一级层次。不要手写「只有边框」的
/// 盒子——它与父级同色，深浅色下都看不出层次。
pub fn inset_box<'u, 'a>(ui: &'u mut Ui<'a>, base: Style) -> Container<'u, 'a> {
    ui.container(inset_style(ui, base))
}

/// [`inset_box`] 的样式版本：给 `ui.scroll()` 等链式容器套同一外观。
pub fn inset_style(ui: &Ui<'_>, base: Style) -> Style {
    let theme = ui.theme();
    let tokens = tokens(&theme);
    base.rounded(theme.radius)
        .border(1.0, tokens.border_subtle)
        .bg(tokens.surface_inset)
}

/// 卡片外的浅色描边行（圆角 8 + 展示框底色 + 弱边框）。
pub fn inset_row<'u, 'a>(ui: &'u mut Ui<'a>) -> Container<'u, 'a> {
    let theme = ui.theme();
    let tokens = tokens(&theme);
    ui.container(
        Style::row()
            .min_w(0.0)
            .items_center()
            .gap(8.0)
            .px(10.0)
            .py(6.0)
            .rounded(theme.radius)
            .border(1.0, tokens.border_subtle)
            .bg(tokens.surface_inset),
    )
}

/// 虚线边框的轻量容器（空态与占位）。
pub fn dashed_box<'u, 'a>(ui: &'u mut Ui<'a>) -> Container<'u, 'a> {
    let theme = ui.theme();
    let tokens = tokens(&theme);
    ui.container(
        Style::column()
            .w_fill()
            .items_center()
            .justify_center()
            .gap(8.0)
            .px(12.0)
            .py(24.0)
            .rounded(theme.radius)
            .border(1.0, tokens.border_subtle)
            .border_dashed()
            .bg(tokens.surface_inset),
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
