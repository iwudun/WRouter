//! 关于页「检查更新」：查询 GitHub 最新 Release 的界面状态流转与下载页跳转。

mod support;

use cpui_test::Role;
use wr_viewmodel::dto::AppInfo;
use wr_viewmodel::update_check::UpdateVerdict;

use support::{client_for, harness, has_label, ready_state, shared_rpc};
use wrouter_desktop::app::DesktopApp;
use wrouter_desktop::features::settings::update::UpdateCheckPhase;
use wrouter_desktop::features::shell::SettingsPage;
use wrouter_desktop::ui::i18n::Lang;

const RELEASE_URL: &str = "https://github.com/iwudun/WRouter/releases/tag/v0.3.5";

fn about_app(lang: Lang) -> cpui_test::Harness<DesktopApp> {
    let state = ready_state(lang);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.app.ui_state.open_settings(SettingsPage::About);
    h.frame();
    h
}

fn available() -> UpdateVerdict {
    UpdateVerdict::Available {
        latest: "v0.3.5".to_owned(),
        url: RELEASE_URL.to_owned(),
    }
}

#[test]
fn check_update_reports_new_version_and_opens_release_page() {
    let mut h = about_app(Lang::Zh);
    assert!(h.find(Role::Button, "检查更新").is_some());
    assert!(!has_label(&h, "发现新版本"));

    h.click(Role::Button, "检查更新");
    h.frame();
    assert_eq!(
        h.app.ui_state.settings.update_check.phase,
        UpdateCheckPhase::Checking
    );
    assert!(
        h.find(Role::Button, "检查中").is_some(),
        "检查期间按钮显示加载态"
    );
    assert!(h.find(Role::Button, "检查更新").is_none());

    h.app.complete_update_check(Ok(available()));
    h.frame();
    assert!(has_label(&h, "发现新版本 v0.3.5"));
    assert!(h.find(Role::Button, "前往下载").is_some());
    assert!(h.find(Role::Button, "检查更新").is_some());

    h.click(Role::Button, "前往下载");
    h.frame();
    assert_eq!(h.app.opened_urls, vec![RELEASE_URL.to_owned()]);
}

#[test]
fn up_to_date_then_failure_states_keep_retry_available() {
    let mut h = about_app(Lang::Zh);
    h.click(Role::Button, "检查更新");
    h.frame();
    h.app.complete_update_check(Ok(UpdateVerdict::UpToDate {
        latest: "v0.3.5".to_owned(),
    }));
    h.frame();
    assert!(has_label(&h, "已是最新版本"));
    assert!(h.find(Role::Button, "前往下载").is_none());

    h.click(Role::Button, "检查更新");
    h.frame();
    assert_eq!(
        h.app.ui_state.settings.update_check.phase,
        UpdateCheckPhase::Checking
    );
    h.app
        .complete_update_check(Err("GitHub API 返回 HTTP 403".to_owned()));
    h.frame();
    assert!(has_label(&h, "检查更新失败"));
    assert_eq!(
        h.app.ui_state.settings.update_check.phase,
        UpdateCheckPhase::Failed {
            reason: "GitHub API 返回 HTTP 403".to_owned(),
        }
    );
    assert!(h.find(Role::Button, "检查更新").is_some());
}

#[test]
fn dev_version_hides_check_button() {
    let mut state = ready_state(Lang::Zh);
    let generation = state.app_info.begin();
    state.app_info.apply(
        generation,
        Ok(AppInfo {
            name: "WRouter".to_owned(),
            version: "0.0.0-dev".to_owned(),
            ..Default::default()
        }),
    );
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.app.ui_state.open_settings(SettingsPage::About);
    h.frame();
    assert!(has_label(&h, "v0.0.0-dev"));
    assert!(h.find(Role::Button, "检查更新").is_none());
}

#[test]
fn english_labels_follow_language() {
    let mut h = about_app(Lang::En);
    h.click(Role::Button, "Check for Updates");
    h.frame();
    assert!(h.find(Role::Button, "Checking").is_some());
    h.app.complete_update_check(Ok(available()));
    h.frame();
    assert!(has_label(&h, "New version available v0.3.5"));
    assert!(h.find(Role::Button, "Go to Download").is_some());
}
