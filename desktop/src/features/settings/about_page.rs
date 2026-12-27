//! 设置 · 关于子页：应用信息与字体署名。

use cpui::Ui;

use crate::features::settings::state::SettingsUiState;
use crate::features::settings::{SettingsContext, SettingsOutcome};
use crate::ui::components::surface;
use crate::ui::i18n::{TextKey, t};
use crate::ui::icons;

pub fn view(
    ui: &mut Ui<'_>,
    _state: &mut SettingsUiState,
    ctx: &SettingsContext<'_>,
    _outcome: &mut SettingsOutcome,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let info = ctx.app_info.data();
    let name = info
        .map(|info| info.name.trim())
        .filter(|name| !name.is_empty())
        .unwrap_or("WRouter")
        .to_owned();
    let version = info
        .map(|info| info.version.trim())
        .filter(|version| !version.is_empty())
        .unwrap_or("-")
        .to_owned();

    surface::card(ui)
        .w_fill()
        .min_w(0.0)
        .p(16.0)
        .gap(12.0)
        .children(|ui| {
            ui.row().items_center().gap(12.0).children(|ui| {
                if let Some(logo) = icons::logo() {
                    ui.image(&logo).size(44.0, 44.0);
                }
                ui.column().w_fill().min_w(0.0).gap(2.0).children(|ui| {
                    ui.text(name).text_size(15.0).font_semibold().truncate();
                    ui.text(format!("v{version}"))
                        .text_size(11.0)
                        .text_color(theme.muted_foreground);
                });
            });
            ui.text(t(lang, TextKey::SettingsAboutDescription))
                .text_size(12.5)
                .line_height(20.0)
                .text_color(theme.muted_foreground);
            ui.separator();
            ui.text(t(lang, TextKey::FontAttribution))
                .text_size(11.0)
                .line_height(16.0)
                .text_color(theme.muted_foreground);
        });
}
