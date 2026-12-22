//! 带显示切换的密码输入框（P7 方案 §11）。
//!
//! 默认以掩码显示（CPUI `text_input().password()`），右侧眼睛按钮切换明文
//! （`Show` / `Hide` 无障碍名）。

use cpui::Ui;

use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

/// 密码输入框的本帧交互结果。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PasswordFieldResult {
    /// 回车提交。
    pub submitted: bool,
    /// 输入框失去焦点（调用方按场景决定是否延迟提交）。
    pub lost_focus: bool,
    /// 点击了显示/隐藏切换（不应视为编辑提交）。
    pub toggled: bool,
}

/// 行内密码输入：`text` 为本地缓冲（不在此处提交）。`small` 使用紧凑控件高度
/// （行内编辑对齐旧版 `h-6`，弹窗保持默认高度）。
#[allow(clippy::too_many_arguments)]
pub fn password_field(
    ui: &mut Ui<'_>,
    text: &mut String,
    revealed: &mut bool,
    lang: Lang,
    aria_label: &str,
    placeholder: &str,
    disabled: bool,
    autofocus: bool,
    small: bool,
) -> PasswordFieldResult {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let mut result = PasswordFieldResult::default();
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
            let builder = if autofocus {
                builder.autofocus()
            } else {
                builder
            };
            let builder = if small { builder.small() } else { builder };
            let response = builder.response();
            result.submitted = response.submitted();
            result.lost_focus = response.lost_focus();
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
                result.toggled = true;
            }
        });
    result
}
