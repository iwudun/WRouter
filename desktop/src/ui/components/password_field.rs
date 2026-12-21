//! 带显示切换的密码输入框（P7 方案 §11）。
//!
//! 默认以掩码显示（CPUI `text_input().password()`），右侧眼睛按钮切换明文
//! （`Show` / `Hide` 无障碍名）。

use cpui::Ui;

use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

/// 行内密码输入：`text` 为本地缓冲（不在此处提交）；返回 `true` 表示本次
/// 回车提交（调用方据此提交编辑；失焦不提交，避免点击本行保存按钮时
/// 按下即越过编辑态导致布局切换的竞态）。
pub fn password_field(
    ui: &mut Ui<'_>,
    text: &mut String,
    revealed: &mut bool,
    lang: Lang,
    aria_label: &str,
    placeholder: &str,
    disabled: bool,
) -> bool {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let mut submitted = false;
    ui.row()
        .w_fill()
        .min_w(0.0)
        .items_center()
        .gap(4.0)
        .children(|ui| {
            let builder = ui
                .text_input(text)
                .w_fill()
                .aria_label(aria_label.to_owned())
                .placeholder(placeholder.to_owned())
                .disabled(disabled);
            let builder = if *revealed {
                builder
            } else {
                builder.password()
            };
            let response = builder.response();
            if response.submitted() {
                submitted = true;
            }
            let toggle_label = if *revealed {
                t(lang, TextKey::Hide).to_owned()
            } else {
                t(lang, TextKey::Show).to_owned()
            };
            let icon = if *revealed { "EyeOff" } else { "Eye" };
            if ui
                .button("")
                .icon(icons::icon_source(icon, muted))
                .icon_only()
                .ghost()
                .small()
                .disabled(disabled)
                .tooltip(toggle_label.clone())
                .aria_label(toggle_label)
                .clicked()
            {
                *revealed = !*revealed;
            }
        });
    submitted
}
