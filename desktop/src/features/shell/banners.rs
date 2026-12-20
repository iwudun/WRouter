//! 全局错误横幅（§7.1）：失联提示、网关启动失败、配置加载失败（带重试）、
//! 保存失败（带关闭）。

use cpui::Ui;

use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

/// 后端失联（SSE 连续 3 秒无事件）：提示 + 「重新检测」。
pub fn unreachable_banner(ui: &mut Ui<'_>, lang: Lang, recheck_clicked: &mut bool) {
    ui.alert(t(lang, TextKey::BackendUnreachableHint))
        .title(t(lang, TextKey::BackendNotResponding))
        .danger();
    ui.row().w_fill().justify_end().children(|ui| {
        if ui
            .button(t(lang, TextKey::ReCheck))
            .outline()
            .small()
            .clicked()
        {
            *recheck_clicked = true;
        }
    });
}

/// 网关启动失败：标题 + 原因 + 「服务」跳到设置网关页。
pub fn gateway_error_banner(
    ui: &mut Ui<'_>,
    lang: Lang,
    detail: &str,
    open_settings_clicked: &mut bool,
) {
    let theme = ui.theme();
    ui.alert(detail.to_owned())
        .title(t(lang, TextKey::ServiceFailedToStart))
        .danger();
    ui.row().w_fill().justify_end().children(|ui| {
        if ui
            .button(t(lang, TextKey::Server))
            .outline()
            .small()
            .icon(icons::icon_source("Settings", theme.foreground))
            .clicked()
        {
            *open_settings_clicked = true;
        }
    });
}

/// 配置加载失败（S3）：原因 + 「重试」。
pub fn config_load_failed_banner(
    ui: &mut Ui<'_>,
    lang: Lang,
    message: &str,
    retry_clicked: &mut bool,
) {
    ui.alert(message.to_owned())
        .title(t(lang, TextKey::ConfigLoadFailed))
        .danger();
    ui.row().w_fill().justify_end().children(|ui| {
        if ui
            .button(t(lang, TextKey::Retry))
            .outline()
            .small()
            .clicked()
        {
            *retry_clicked = true;
        }
    });
}

/// 保存失败（含 K10 后端拒绝原因）：可关闭，显示原因。
pub fn save_error_banner(ui: &mut Ui<'_>, message: &str, dismiss: &mut bool) {
    if ui.alert(message.to_owned()).danger().closable().closed() {
        *dismiss = true;
    }
}
