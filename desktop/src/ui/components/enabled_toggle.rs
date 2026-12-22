//! 「启用 / 已禁用」双按钮开关（供应商详情与聚合模型头部共用）。

use cpui::Ui;

use crate::ui::i18n::{Lang, TextKey, t};

/// 渲染双按钮启用开关；状态改变时返回新值。
pub fn enabled_toggle(ui: &mut Ui<'_>, enabled: bool, disabled: bool, lang: Lang) -> Option<bool> {
    let mut toggled = None;
    if ui
        .button(t(lang, TextKey::Enabled))
        .small()
        .when(enabled, |button| button.primary())
        .when(!enabled, |button| button.ghost())
        .disabled(disabled)
        .tooltip(t(lang, TextKey::Enabled).to_owned())
        .aria_label(t(lang, TextKey::Enabled).to_owned())
        .clicked()
        && !enabled
    {
        toggled = Some(true);
    }
    if ui
        .button(t(lang, TextKey::Disabled))
        .small()
        .when(!enabled, |button| button.outline())
        .when(enabled, |button| button.ghost())
        .disabled(disabled)
        .tooltip(t(lang, TextKey::Disabled).to_owned())
        .aria_label(t(lang, TextKey::Disabled).to_owned())
        .clicked()
        && enabled
    {
        toggled = Some(false);
    }
    toggled
}
