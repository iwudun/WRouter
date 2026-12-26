//! 表单公共小件：`FieldLabelHint` 用 CPUI 内建 `tooltip` 实现（方案 §7.1）。

use cpui::{IconName, Ui};

/// 字段标签旁的问号提示：悬停 / 聚焦显示说明（内建 tooltip，最大宽 320 自动换行，
/// 支持 `\n` 分段）。
///
/// 不要再叠加 `hover_card`：内建 tooltip 延迟 100ms 先出现且会自动换行，`hover_card`
/// 延迟 500ms 且不设宽时按内容单行自适应，两者同时挂载会先正常换行、随后被单行长条覆盖。
pub fn field_label_hint(ui: &mut Ui<'_>, text: &str) {
    ui.button("")
        .icon(IconName::Help)
        .icon_only()
        .ghost()
        .small()
        .tooltip(text.to_owned())
        .aria_label(text.to_owned())
        .response();
}

/// 字段标签（大写 caption，muted）+ 可选问号提示。
pub fn field_label(ui: &mut Ui<'_>, label: &str, hint: Option<&str>) {
    let muted = ui.theme().muted_foreground;
    ui.row().items_center().gap(4.0).children(|ui| {
        ui.text(label.to_uppercase())
            .text_size(11.0)
            .font_medium()
            .text_color(muted);
        if let Some(hint) = hint {
            field_label_hint(ui, hint);
        }
    });
}
