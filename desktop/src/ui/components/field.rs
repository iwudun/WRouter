//! 表单公共小件：`FieldLabelHint` 用 CPUI 的 `hover_card` 实现（方案 §7.1）。

use cpui::{IconName, Ui};

/// 字段标签旁的问号提示：悬停 / 聚焦显示说明（`\n` 分段，逐行渲染）。
pub fn field_label_hint(ui: &mut Ui<'_>, text: &str) {
    let trigger = ui
        .button("")
        .icon(IconName::Help)
        .icon_only()
        .ghost()
        .small()
        .tooltip(text.to_owned())
        .aria_label(text.to_owned())
        .response();
    ui.hover_card(&trigger).children(|ui| {
        for line in text.split('\n') {
            if line.is_empty() {
                ui.text(" ");
            } else {
                ui.text(line).text_sm();
            }
        }
    });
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
