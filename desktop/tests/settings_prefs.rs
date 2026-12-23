//! P4 界面偏好（D18）：主题 / 语言 / 数字单位即时生效、写入 `ui-prefs.json`、
//! 重启后保留；`AppConfig.theme` 只读迁移一次。

mod support;

use std::path::PathBuf;

use cpui_test::{Harness, Role};
use serde_json::json;
use wr_viewmodel::format::NumberUnitLocale;

use support::{client_for, harness, has_label, ready_state, shared_rpc};
use wrouter_desktop::app::DesktopApp;
use wrouter_desktop::client::management::ApiMethod;
use wrouter_desktop::features::config::ConfigKernel;
use wrouter_desktop::features::prefs::{
    LanguagePreference, PrefsLoad, ThemePreference, UiPrefs, UnitPreference, load_from_dir,
    prefs_path,
};
use wrouter_desktop::features::shell::SettingsPage;
use wrouter_desktop::ui::i18n::Lang;
use wrouter_desktop::ui::theme;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "wrouter-settings-prefs-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn choose_option(h: &mut Harness<DesktopApp>, combo: &str, option: &str) {
    h.click(Role::ComboBox, combo);
    h.click(Role::ListBoxOption, option);
    h.frame();
}

#[test]
fn interface_preferences_apply_immediately_and_persist() {
    let dir = temp_dir("immediate");
    let state = ready_state(Lang::En);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let app =
        DesktopApp::for_harness_with_client(state, client.clone()).with_prefs_dir(dir.clone());
    let mut h = harness(app);
    h.app.ui_state.open_settings(SettingsPage::Interface);
    h.frame();

    // 主题：Dark 写偏好并切换外观；注入亮暗两套主题后下一帧呈现暗色。
    assert!(!h.ctx.theme().is_dark());
    choose_option(&mut h, "Theme", "Dark");
    assert_eq!(h.app.state.prefs.theme, ThemePreference::Dark);

    // 语言：Chinese 立即生效，界面文案切到中文，框架 locale 同步。
    choose_option(&mut h, "Language", "Chinese");
    assert_eq!(h.app.state.lang, Lang::Zh);
    assert!(has_label(&h, "主题"), "切换后界面文案立即走中文");
    assert!(h.app.state.prefs.language == LanguagePreference::Zh);

    // 数字单位：English (K/M/B/T) 立即生效。
    choose_option(&mut h, "Token 单位", "英文（K/M/B/T）");
    assert_eq!(h.app.state.prefs.number_units, UnitPreference::En);
    assert_eq!(h.app.state.number_locale(), NumberUnitLocale::EnUs);

    // 给 Harness 注入真实的亮 / 暗两套主题，验证暗色偏好即时生效。
    let (light, _) = theme::theme(false);
    let (mut dark, _) = theme::theme(true);
    theme::reduce_motion(&mut dark);
    h.ctx.set_themes(light, dark);
    h.frame();
    assert!(h.ctx.theme().is_dark(), "主题切换即时生效（暗色）");

    // 重启后保留：从 ui-prefs.json 重新读取得到同一偏好。
    assert_eq!(
        load_from_dir(&dir),
        PrefsLoad::Loaded(UiPrefs {
            theme: ThemePreference::Dark,
            language: LanguagePreference::Zh,
            number_units: UnitPreference::En,
            ..UiPrefs::default()
        })
    );
    let raw = std::fs::read_to_string(prefs_path(&dir)).unwrap();
    assert!(raw.contains("\"theme\": \"dark\""), "raw={raw}");
    assert!(raw.contains("\"language\": \"zh\""));
    assert!(raw.contains("\"numberUnits\": \"en\""));
    assert_eq!(
        client.count(ApiMethod::SaveConfig),
        0,
        "界面偏好不再写后端配置（D18）"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn app_config_theme_is_read_once_as_migration_seed() {
    let dir = temp_dir("seed");
    let mut state = ready_state(Lang::En);
    state.config = ConfigKernel::new();
    state.prefs = UiPrefs::default();
    state.prefs_seed_pending = true;
    state.lang = Lang::En;
    let rpc = shared_rpc(&state);
    let mut config = support::sample_config();
    config.theme = "dark".to_owned();
    let config_value =
        serde_json::to_value(wr_viewmodel::config::normalize_config(config)).unwrap();
    rpc.lock().unwrap().config = config_value;
    let client = client_for(&rpc);
    let mut app =
        DesktopApp::for_harness_with_client(state, client.clone()).with_prefs_dir(dir.clone());

    app.start_config_load(false);
    assert_eq!(
        app.state.prefs.theme,
        ThemePreference::Dark,
        "首次配置加载把 AppConfig.theme 迁入 ui-prefs"
    );
    assert!(!app.state.prefs_seed_pending);
    assert!(prefs_path(&dir).is_file(), "迁移后落盘 ui-prefs.json");

    // 第二次刷新：后端主题再变化也不再覆盖偏好（只迁移一次）。
    rpc.lock().unwrap().config["theme"] = json!("light");
    app.start_config_load(true);
    assert_eq!(app.state.prefs.theme, ThemePreference::Dark);
    assert_eq!(
        load_from_dir(&dir),
        PrefsLoad::Loaded(UiPrefs {
            theme: ThemePreference::Dark,
            ..UiPrefs::default()
        })
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn system_theme_option_label_uses_system_theme_not_active_theme() {
    let mut state = ready_state(Lang::Zh);
    state.prefs = UiPrefs {
        theme: ThemePreference::Light,
        ..UiPrefs::default()
    };
    state.system_theme_dark = true;
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.app.ui_state.open_settings(SettingsPage::Interface);
    h.frame();
    h.click(Role::ComboBox, "主题");
    let options: Vec<String> = h
        .all(Role::ListBoxOption)
        .iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .collect();
    assert!(
        options
            .iter()
            .any(|label| label.contains("跟随系统 (暗色)")),
        "显式亮色主题下系统项仍按系统暗色显示，options={options:?}"
    );
}
