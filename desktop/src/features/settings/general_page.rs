//! 设置 · 常规子页：主题、语言、Token 单位与开机自启。

use crate::ui::components::select::UiSelectExt;
use cpui::Ui;

use crate::features::config::ConfigKernel;
use crate::features::prefs::{LanguagePreference, ThemePreference, UnitPreference};
use crate::features::settings::actions::SettingsAction;
use crate::features::settings::options;
use crate::features::settings::state::SettingsUiState;
use crate::features::settings::widgets;
use crate::features::settings::{SettingsContext, SettingsOutcome};
use crate::ui::i18n::{TextKey, t};

pub fn view(
    ui: &mut Ui<'_>,
    _state: &mut SettingsUiState,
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

fn preferences_section(ui: &mut Ui<'_>, title: &str, body: impl FnOnce(&mut Ui<'_>)) {
    widgets::section_header(ui, title, None);
    ui.column().w_fill().min_w(0.0).children(body);
}
