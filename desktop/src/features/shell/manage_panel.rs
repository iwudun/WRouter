//! 左下角「管理」面板：顶层入口 + 可扩展的二级快捷设置面板。

use cpui::{Align, Response, Side, Theme, Ui};
use wr_viewmodel::format::DisplayCurrency;

use crate::app::AppState;
use crate::features::prefs::{LanguagePreference, ThemePreference, UnitPreference};
use crate::features::settings::actions::SettingsAction;
use crate::features::settings::model::update_cost;
use crate::features::shell::SettingsPage;
use crate::features::shell::state::UiState;
use crate::features::shell::view::ShellActions;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;
use crate::ui::theme::segmented_theme;

const MANAGE_PANEL_WIDTH: f32 = 248.0;
const QUICK_PANEL_WIDTH: f32 = 280.0;

pub fn view(
    ui: &mut Ui<'_>,
    trigger: Response,
    app: &mut AppState,
    ui_state: &mut UiState,
    actions: &mut ShellActions,
) {
    let lang = app.lang;
    let last_settings_page = ui_state.last_settings_page;
    let mut open_page = None;
    ui.popover(&trigger)
        .side(Side::Top)
        .align(Align::Start)
        .w(MANAGE_PANEL_WIDTH)
        .children(|ui| {
            let theme = ui.theme();
            if ui
                .menu_item(t(lang, TextKey::NavSettings))
                .icon(icons::icon_source("Settings", theme.muted_foreground))
                .clicked()
            {
                open_page = Some(last_settings_page);
            }
            ui.submenu(t(lang, TextKey::AppearanceAndDisplay))
                .icon(icons::icon_source("Palette", theme.muted_foreground))
                .children(|ui| quick_settings(ui, app, lang, theme, actions));
            ui.menu_separator();
            if ui
                .menu_item(t(lang, TextKey::AboutWRouter))
                .icon(icons::icon_source("Info", theme.muted_foreground))
                .clicked()
            {
                open_page = Some(SettingsPage::About);
            }
        });
    if let Some(page) = open_page {
        ui_state.open_settings(page);
    }
}

fn quick_settings(
    ui: &mut Ui<'_>,
    app: &mut AppState,
    lang: Lang,
    theme: Theme,
    actions: &mut ShellActions,
) {
    ui.column()
        .w(QUICK_PANEL_WIDTH)
        .p(10.0)
        .gap(12.0)
        .children(|ui| {
            quick_block(ui, t(lang, TextKey::SettingsTheme), |ui| {
                let mut selected = app.prefs.theme.as_str();
                let changed = ui.with_theme(segmented_theme(&theme), |ui| {
                    ui.segmented(&mut selected)
                        .small()
                        .w_fill()
                        .aria_label(t(lang, TextKey::SettingsTheme))
                        .children(|group| {
                            group.item("system", t(lang, TextKey::SettingsThemeSystem));
                            group.item("light", t(lang, TextKey::SettingsThemeLight));
                            group.item("dark", t(lang, TextKey::SettingsThemeDark));
                        })
                });
                if changed {
                    let mut next = app.prefs.clone();
                    next.theme = ThemePreference::parse(selected);
                    actions.settings.push(SettingsAction::UpdatePrefs(next));
                }
            });

            quick_block(ui, t(lang, TextKey::SettingsLanguage), |ui| {
                let mut selected = app.prefs.language.as_str();
                let changed = ui.with_theme(segmented_theme(&theme), |ui| {
                    ui.segmented(&mut selected)
                        .small()
                        .w_fill()
                        .aria_label(t(lang, TextKey::SettingsLanguage))
                        .children(|group| {
                            group.item("system", t(lang, TextKey::SettingsLanguageSystem));
                            group.item("zh", t(lang, TextKey::SettingsLanguageChinese));
                            group.item("en", t(lang, TextKey::SettingsLanguageEnglish));
                        })
                });
                if changed {
                    let mut next = app.prefs.clone();
                    next.language = LanguagePreference::parse(selected);
                    actions.settings.push(SettingsAction::UpdatePrefs(next));
                }
            });

            quick_block(ui, t(lang, TextKey::DisplayCurrency), |ui| {
                let editable = app.config.can_edit();
                let mut selected = app
                    .config
                    .draft()
                    .map(|config| config.cost.display_currency.as_str())
                    .unwrap_or("CNY");
                if editable {
                    let changed = ui.with_theme(segmented_theme(&theme), |ui| {
                        ui.segmented(&mut selected)
                            .small()
                            .w_fill()
                            .aria_label(t(lang, TextKey::DisplayCurrency))
                            .children(|group| {
                                group.item("CNY", t(lang, TextKey::CNY));
                                group.item("USD", t(lang, TextKey::USD));
                            })
                    });
                    if changed {
                        let currency = if selected == "USD" {
                            DisplayCurrency::Usd
                        } else {
                            DisplayCurrency::Cny
                        };
                        app.config.edit_action(|config| {
                            update_cost(config, |cost| cost.display_currency = currency);
                        });
                    }
                } else {
                    ui.text(t(
                        lang,
                        if selected == "USD" {
                            TextKey::USD
                        } else {
                            TextKey::CNY
                        },
                    ))
                    .text_size(12.5)
                    .text_color(theme.muted_foreground);
                    ui.text(t(lang, TextKey::ConfigNotLoadedHint))
                        .text_size(11.0)
                        .text_color(theme.muted_foreground);
                }
            });

            quick_block(ui, t(lang, TextKey::SettingsNumberUnits), |ui| {
                let mut selected = app.prefs.number_units.as_str();
                let changed = ui.with_theme(segmented_theme(&theme), |ui| {
                    ui.segmented(&mut selected)
                        .small()
                        .w_fill()
                        .aria_label(t(lang, TextKey::SettingsNumberUnits))
                        .children(|group| {
                            group.item("system", t(lang, TextKey::SettingsNumberUnitsSystem));
                            group.item("zh", t(lang, TextKey::UnitsCompactZh));
                            group.item("en", t(lang, TextKey::UnitsCompactEn));
                        })
                });
                if changed {
                    let mut next = app.prefs.clone();
                    next.number_units = UnitPreference::parse(selected);
                    actions.settings.push(SettingsAction::UpdatePrefs(next));
                }
            });

            if let Some(error) = app.prefs_error.as_deref() {
                ui.text(error.to_owned())
                    .text_size(11.0)
                    .text_color(theme.danger);
            }
        });
}

fn quick_block(ui: &mut Ui<'_>, label: &str, body: impl FnOnce(&mut Ui<'_>)) {
    let theme = ui.theme();
    ui.column().w_fill().min_w(0.0).gap(4.0).children(|ui| {
        ui.text(label.to_owned())
            .text_size(11.0)
            .font_medium()
            .text_color(theme.muted_foreground);
        body(ui);
    });
}
