//! 设置 · 界面子页（方案 D18 / §8.1）：主题、语言、数字单位写 `ui-prefs.json`
//! 即时生效；费用展示写配置。

use crate::ui::components::select::UiSelectExt;
use cpui::Ui;
use wr_viewmodel::format::DisplayCurrency;

use crate::features::config::ConfigKernel;
use crate::features::prefs::{LanguagePreference, ThemePreference, UnitPreference};
use crate::features::settings::actions::SettingsAction;
use crate::features::settings::model::{format_number, parse_positive_number, update_cost};
use crate::features::settings::state::SettingsUiState;
use crate::features::settings::widgets;
use crate::features::settings::{SettingsContext, SettingsOutcome};
use crate::ui::components::surface;
use crate::ui::i18n::{Lang, TextKey, t};

pub fn view(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    kernel: &mut ConfigKernel,
    ctx: &SettingsContext<'_>,
    outcome: &mut SettingsOutcome,
) {
    let lang = ctx.lang;
    ui.column().w_fill().min_w(0.0).gap(20.0).children(|ui| {
        // ---- 主题 ----
        preferences_section(ui, lang, t(lang, TextKey::SettingsTheme), |ui| {
            let system_value = if ctx.system_theme_dark {
                t(lang, TextKey::SettingsThemeDark)
            } else {
                t(lang, TextKey::SettingsThemeLight)
            };
            let options: [(&'static str, String); 3] = [
                (
                    "system",
                    format!("{} ({system_value})", t(lang, TextKey::SettingsThemeSystem)),
                ),
                ("light", t(lang, TextKey::SettingsThemeLight).to_owned()),
                ("dark", t(lang, TextKey::SettingsThemeDark).to_owned()),
            ];
            let mut selected = ctx.prefs.theme.as_str();
            if ui
                .select_adaptive(&mut selected, &options)
                .w_fill()
                .aria_label(t(lang, TextKey::SettingsTheme).to_owned())
                .changed()
            {
                let mut next = ctx.prefs.clone();
                next.theme = ThemePreference::parse(selected);
                outcome.actions.push(SettingsAction::UpdatePrefs(next));
            }
        });

        // ---- 语言 ----
        preferences_section(ui, lang, t(lang, TextKey::SettingsLanguage), |ui| {
            let system_value = if ctx.system_lang == Lang::Zh {
                t(lang, TextKey::SettingsLanguageChinese)
            } else {
                t(lang, TextKey::SettingsLanguageEnglish)
            };
            let options: [(&'static str, String); 3] = [
                (
                    "system",
                    format!(
                        "{} ({system_value})",
                        t(lang, TextKey::SettingsLanguageSystem)
                    ),
                ),
                ("zh", t(lang, TextKey::SettingsLanguageChinese).to_owned()),
                ("en", t(lang, TextKey::SettingsLanguageEnglish).to_owned()),
            ];
            let mut selected = ctx.prefs.language.as_str();
            if ui
                .select_adaptive(&mut selected, &options)
                .w_fill()
                .aria_label(t(lang, TextKey::SettingsLanguage).to_owned())
                .changed()
            {
                let mut next = ctx.prefs.clone();
                next.language = LanguagePreference::parse(selected);
                outcome.actions.push(SettingsAction::UpdatePrefs(next));
            }
        });

        // ---- 数字单位 ----
        preferences_section(ui, lang, t(lang, TextKey::SettingsNumberUnits), |ui| {
            let options: [(&'static str, String); 3] = [
                (
                    "system",
                    t(lang, TextKey::SettingsNumberUnitsSystem).to_owned(),
                ),
                ("zh", t(lang, TextKey::SettingsNumberUnitsZh).to_owned()),
                ("en", t(lang, TextKey::SettingsNumberUnitsEn).to_owned()),
            ];
            let mut selected = ctx.prefs.number_units.as_str();
            if ui
                .select_adaptive(&mut selected, &options)
                .w_fill()
                .aria_label(t(lang, TextKey::SettingsNumberUnits).to_owned())
                .changed()
            {
                let mut next = ctx.prefs.clone();
                next.number_units = UnitPreference::parse(selected);
                outcome.actions.push(SettingsAction::UpdatePrefs(next));
            }
        });

        if let Some(error) = ctx.prefs_error {
            widgets::danger_box(ui, error);
        }

        // ---- 费用展示（配置）----
        widgets::section_header(ui, t(lang, TextKey::CostDisplay), None);
        let editable = kernel.can_edit();
        let Some(config) = kernel.draft().cloned() else {
            surface::card(ui)
                .w_fill()
                .min_w(0.0)
                .p(12.0)
                .children(|ui| widgets::config_missing(ui, lang, kernel.phase()));
            return;
        };
        let cost = config.cost;
        state.rate_text.sync(format_number(cost.usd_cny_rate));
        let now = ui.elapsed();
        surface::card(ui)
            .w_fill()
            .min_w(0.0)
            .p(12.0)
            .children(|ui| {
                ui.grid_cols(if ctx.compact { 1 } else { 2 })
                    .w_fill()
                    .gap(12.0)
                    .children(|ui| {
                        let options: [(&'static str, String); 2] = [
                            ("CNY", t(lang, TextKey::CNY).to_owned()),
                            ("USD", t(lang, TextKey::USD).to_owned()),
                        ];
                        let mut selected = cost.display_currency.as_str();
                        let changed = ui
                            .field(t(lang, TextKey::DisplayCurrency).to_owned())
                            .children(|ui| {
                                ui.select_adaptive(&mut selected, &options)
                                    .disabled(!editable)
                                    .aria_label(t(lang, TextKey::DisplayCurrency).to_owned())
                                    .changed()
                            });
                        if changed && editable {
                            let currency = if selected == "USD" {
                                DisplayCurrency::Usd
                            } else {
                                DisplayCurrency::Cny
                            };
                            kernel.edit_action(|config| {
                                update_cost(config, |cost| {
                                    cost.display_currency = currency;
                                });
                            });
                        }
                        if cost.display_currency == DisplayCurrency::Cny {
                            ui.column().w(220.0).max_w(220.0).gap(4.0).children(|ui| {
                                if let Some(value) = widgets::numeric_field(
                                    ui,
                                    lang,
                                    t(lang, TextKey::USDToCNYRate),
                                    &mut state.rate_text,
                                    !editable,
                                    parse_positive_number,
                                ) {
                                    kernel.edit_input(now, |config| {
                                        update_cost(config, |cost| {
                                            cost.usd_cny_rate = value;
                                        });
                                    });
                                }
                            });
                        }
                    });
            });
    });
}

fn preferences_section(ui: &mut Ui<'_>, _lang: Lang, title: &str, body: impl FnOnce(&mut Ui<'_>)) {
    widgets::section_header(ui, title, None);
    ui.column().w_fill().min_w(0.0).children(body);
}
