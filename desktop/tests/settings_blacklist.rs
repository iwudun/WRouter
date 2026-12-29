//! 全局 IP 黑名单设置 UI：输入校验、去抖保存、配置回填与清空。

mod support;

use std::time::Duration;

use cpui::{Key, Shortcut};
use cpui_test::{Harness, Role};
use serde_json::json;
use wr_viewmodel::config::normalize_config;
use wr_viewmodel::dto::config::SecurityConfig;

use support::{FakeClient, client_for, harness, has_label, ready_state, shared_rpc};
use wrouter_desktop::app::{AppState, DesktopApp};
use wrouter_desktop::client::management::ApiMethod;
use wrouter_desktop::features::config::ConfigKernel;
use wrouter_desktop::features::shell::SettingsPage;
use wrouter_desktop::ui::i18n::Lang;

fn open_gateway(state: AppState) -> (Harness<DesktopApp>, std::sync::Arc<FakeClient>) {
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client.clone()));
    h.app.ui_state.open_settings(SettingsPage::Gateway);
    h.frame();
    (h, client)
}

#[test]
fn ip_blacklist_edits_validate_debounce_save_and_clear() {
    let state = ready_state(Lang::Zh);
    let (mut h, client) = open_gateway(state);
    assert!(
        has_label(&h, "IP 黑名单"),
        "labels={:?}",
        support::labels(&h)
    );
    assert!(h.find(Role::MultilineTextInput, "IP 黑名单").is_some());

    // 非法输入：就地提示，不写配置、不触发保存。
    h.click(Role::MultilineTextInput, "IP 黑名单");
    h.type_text("not-an-ip");
    h.frame();
    assert!(
        has_label(&h, "请输入合法的 IP 或 CIDR。"),
        "labels={:?}",
        support::labels(&h)
    );
    h.advance(Duration::from_millis(500));
    assert_eq!(client.count(ApiMethod::SaveConfig), 0, "无效输入不触发保存");
    assert!(
        h.app
            .state
            .config
            .draft()
            .unwrap()
            .security
            .as_ref()
            .is_none_or(|security| security.blocked_ips.is_empty()),
        "非法输入不改配置草稿"
    );

    // 合法输入：去抖 400ms 后保存，payload 带 security.blockedIps。
    h.click(Role::MultilineTextInput, "IP 黑名单");
    h.shortcut(Shortcut::command('a'));
    h.type_text("10.0.0.0/8, 192.168.1.7");
    h.frame();
    assert!(!has_label(&h, "请输入合法的 IP 或 CIDR。"));
    h.advance(Duration::from_millis(401));
    h.frame();
    assert_eq!(client.count(ApiMethod::SaveConfig), 1);
    let payload = &client.args(ApiMethod::SaveConfig)[0][0];
    assert_eq!(
        payload["security"]["blockedIps"],
        json!(["10.0.0.0/8", "192.168.1.7"])
    );
    assert_eq!(
        h.app
            .state
            .config
            .saved()
            .unwrap()
            .security
            .as_ref()
            .unwrap()
            .blocked_ips,
        vec!["10.0.0.0/8".to_owned(), "192.168.1.7".to_owned()]
    );

    // 清空：保存空列表（关闭黑名单），不残留旧条目。
    h.click(Role::MultilineTextInput, "IP 黑名单");
    h.shortcut(Shortcut::command('a'));
    h.key(Key::Backspace);
    h.frame();
    h.advance(Duration::from_millis(401));
    h.frame();
    assert_eq!(client.count(ApiMethod::SaveConfig), 2);
    let payload = &client.args(ApiMethod::SaveConfig)[1][0];
    assert_eq!(payload["security"]["blockedIps"], json!([]));
}

#[test]
fn ip_blacklist_prefills_existing_config_entries() {
    let mut state = ready_state(Lang::Zh);
    let mut config = support::sample_config();
    config.security = Some(SecurityConfig {
        blocked_ips: vec!["203.0.113.7".to_owned(), "10.0.0.0/8".to_owned()],
        extra: Default::default(),
    });
    state.config = ConfigKernel::ready(normalize_config(config));
    let (h, _) = open_gateway(state);
    let input = h.get(Role::MultilineTextInput, "IP 黑名单");
    assert_eq!(
        input.node.value(),
        Some("203.0.113.7\n10.0.0.0/8"),
        "已有黑名单应按行回填"
    );
}
