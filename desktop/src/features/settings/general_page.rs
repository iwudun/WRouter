//! 设置 · 常规子页：主题、语言、Token 单位、费用展示（币种与汇率）与开机自启。

use crate::ui::components::select::UiSelectExt;
use cpui::Ui;
use wr_viewmodel::format::DisplayCurrency;

use crate::features::config::ConfigKernel;
use crate::features::prefs::{LanguagePreference, ThemePreference, UnitPreference};
use crate::features::settings::actions::SettingsAction;
use crate::features::settings::model::{format_number, parse_positive_number, update_cost};
use crate::features::settings::options;
use crate::features::settings::state::SettingsUiState;
use crate::features::settings::widgets;
use crate::features::settings::{SettingsContext, SettingsOutcome};
use crate::ui::i18n::{TextKey, t};

pub fn view(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    kernel: &mut ConfigKernel,
    ctx: &SettingsContext<'_>,
    outcome: &mut SettingsOutcome,
) {
    let lang = ctx.lang;
    ui.column().w_fill().min_w(0.0).gap(20.0).children(|ui| {
        preferences_section(ui, t(lang, TextKey::SettingsTheme), |ui| {
            let options = options::theme_options(lang, ctx.system_theme_dark);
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

        preferences_section(ui, t(lang, TextKey::SettingsLanguage), |ui| {
            let options = options::language_options(lang, ctx.system_lang);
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

        preferences_section(ui, t(lang, TextKey::SettingsNumberUnits), |ui| {
            let options = options::unit_options(lang);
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

        cost_section(ui, state, kernel, ctx);

        let editable = kernel.can_edit();
        let current = kernel
            .draft()
            .map(|config| config.launch_at_login)
            .unwrap_or(false);
        let mut checked = current;
        if widgets::switch_row(
            ui,
            &mut checked,
            !editable,
            "Power",
            t(lang, TextKey::SettingsLaunchAtLogin),
            t(lang, TextKey::SettingsLaunchAtLoginDescription),
        ) && editable
        {
            kernel.edit_action(|config| config.launch_at_login = checked);
        }
    });
}

/// 原「费用展示」子页内容（展示币种 + 人民币时的美元兑人民币汇率），合入常规页。
fn cost_section(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    kernel: &mut ConfigKernel,
    ctx: &SettingsContext<'_>,
) {
    let lang = ctx.lang;
    let editable = kernel.can_edit();
    let cost = kernel
        .draft()
        .map(|config| config.cost.clone())
        .unwrap_or_default();
    state.rate_text.sync(format_number(cost.usd_cny_rate));
    let now = ui.elapsed();

    preferences_section(ui, t(lang, TextKey::CostDisplay), |ui| {
        ui.column().w_fill().min_w(0.0).gap(12.0).children(|ui| {
            let options = options::currency_options(lang);
            let mut selected = cost.display_currency.as_str();
            let currency_label = t(lang, TextKey::DisplayCurrency).to_owned();
            let changed = ui.field(currency_label.clone()).children(|ui| {
                ui.select_adaptive(&mut selected, &options)
                    .w_fill()
                    .disabled(!editable)
                    .aria_label(currency_label)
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
            if cost.display_currency == DisplayCurrency::Cny
                && let Some(value) = widgets::numeric_field(
                    ui,
                    lang,
                    t(lang, TextKey::USDToCNYRate),
                    &mut state.rate_text,
                    !editable,
                    parse_positive_number,
                )
            {
                kernel.edit_input(now, |config| {
                    update_cost(config, |cost| {
                        cost.usd_cny_rate = value;
                    });
                });
            }
        });
    });
}

fn preferences_section(ui: &mut Ui<'_>, title: &str, body: impl FnOnce(&mut Ui<'_>)) {
    widgets::section_header(ui, title, None);
    ui.column().w_fill().min_w(0.0).children(body);
}
