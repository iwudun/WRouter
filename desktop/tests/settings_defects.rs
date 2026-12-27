//! P4 缺陷回归（§3.8）：L6、S8、U2 与配置保存失败回滚。

mod support;

use std::time::Duration;

use cpui::accesskit::Toggled;
use cpui::{Key, Shortcut};
use cpui_test::{Harness, Role};
use wr_viewmodel::config::normalize_config;

use support::{FakeClient, client_for, harness, has_label, ready_state, shared_rpc};
use wrouter_desktop::app::{AppState, DesktopApp};
use wrouter_desktop::client::error::ManagementError;
use wrouter_desktop::client::management::ApiMethod;
use wrouter_desktop::features::config::ConfigKernel;
use wrouter_desktop::features::shell::{Route, SettingsPage};
use wrouter_desktop::ui::i18n::Lang;

fn open_with(
    state: AppState,
    client: std::sync::Arc<FakeClient>,
    page: SettingsPage,
) -> Harness<DesktopApp> {
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.app.ui_state.open_settings(page);
    h.frame();
    h
}

fn replace_input(h: &mut Harness<DesktopApp>, name: &str, value: &str) {
    h.click(Role::TextInput, name);
    h.shortcut(Shortcut::command('a'));
    h.type_text(value);
}

#[test]
fn l6_launch_at_login_switch_is_visible_toggles_and_reconciles_autostart() {
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = open_with(state, client.clone(), SettingsPage::General);

    let toggle = h.get(Role::Switch, "开机自启");
    assert!(!toggle.node.is_disabled(), "配置已就绪时可切换");
    assert_eq!(toggle.node.toggled(), Some(Toggled::False));

    h.click(Role::Switch, "开机自启");
    h.frame();
    assert_eq!(client.count(ApiMethod::SaveConfig), 1);
    assert_eq!(
        client.args(ApiMethod::SaveConfig)[0][0]["launchAtLogin"],
        serde_json::json!(true)
    );
    assert_eq!(
        h.get(Role::Switch, "开机自启").node.toggled(),
        Some(Toggled::True)
    );
    assert_eq!(
        h.app.autostart_calls,
        vec![true],
        "保存成功后与系统登录项对账（true）"
    );

    h.click(Role::Switch, "开机自启");
    h.frame();
    assert_eq!(h.app.autostart_calls, vec![true, false]);
    assert_eq!(client.count(ApiMethod::SaveConfig), 2);
}

#[test]
fn s8_switching_settings_subpages_keeps_listen_address_draft() {
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client.clone()));

    // 从首页经管理面板进入设置（默认常规），再切到网关页。
    h.click(Role::Link, "管理");
    h.click(Role::MenuItem, "设置");
    assert_eq!(h.app.route(), &Route::Settings(SettingsPage::General));
    h.click(Role::Link, "网关");
    assert_eq!(h.app.route(), &Route::Settings(SettingsPage::Gateway));
    replace_input(&mut h, "端口", "3461");
    assert_eq!(h.app.ui_state.settings.port_draft, "3461");

    h.click(Role::Link, "网络");
    assert_eq!(h.app.route(), &Route::Settings(SettingsPage::Network));
    assert!(has_label(&h, "代理"));
    h.click(Role::Link, "网关");
    assert_eq!(h.app.route(), &Route::Settings(SettingsPage::Gateway));
    assert_eq!(
        h.get(Role::TextInput, "端口").node.value(),
        Some("3461"),
        "切换设置子页后监听地址草稿仍在（S8）"
    );
    assert_eq!(client.count(ApiMethod::SaveConfig), 0);
    h.click(Role::Button, "放弃修改");
    h.frame();
    assert_eq!(h.get(Role::TextInput, "端口").node.value(), Some("3460"));
}

#[test]
fn u2_numeric_input_invalid_prompt_and_clearing_does_not_write_zero() {
    let mut state = ready_state(Lang::Zh);
    let mut config = support::sample_config();
    config.observability.call_logs = Some(true);
    config.observability.capture_bodies = Some(true);
    config.observability.body_retention_days = Some(7);
    state.config = ConfigKernel::ready(normalize_config(config));
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = open_with(state, client.clone(), SettingsPage::CallLogs);

    assert_eq!(
        h.get(Role::TextInput, "正文保留天数").node.value(),
        Some("7")
    );
    // 清空输入框：不得静默写成 0；就地提示无效（U2）。
    h.click(Role::TextInput, "正文保留天数");
    h.shortcut(Shortcut::command('a'));
    h.key(Key::Backspace);
    h.frame();
    assert_eq!(
        h.get(Role::TextInput, "正文保留天数").node.value(),
        Some(""),
        "本地缓冲保留清空态"
    );
    assert!(
        has_label(&h, "请输入不小于 0 的整数。"),
        "无效输入就地提示，labels={:?}",
        support::labels(&h)
    );
    assert_eq!(
        h.app
            .state
            .config
            .draft()
            .unwrap()
            .observability
            .body_retention_days,
        Some(7),
        "清空不等于 0，配置草稿保持 7"
    );
    h.advance(Duration::from_millis(500));
    assert_eq!(client.count(ApiMethod::SaveConfig), 0, "无效输入不触发保存");

    // 输入合法值：去抖 400ms 后保存一次。
    h.type_text("14");
    h.advance(Duration::from_millis(401));
    h.frame();
    assert_eq!(client.count(ApiMethod::SaveConfig), 1);
    assert_eq!(
        client.args(ApiMethod::SaveConfig)[0][0]["observability"]["bodyRetentionDays"],
        serde_json::json!(14)
    );
    assert_eq!(
        h.app
            .state
            .config
            .saved()
            .unwrap()
            .observability
            .body_retention_days,
        Some(14)
    );
    assert!(!has_label(&h, "请输入不小于 0 的整数。"));
}

#[test]
fn config_save_failure_rolls_back_action_switch_and_shows_reason() {
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    let fallback = rpc.clone();
    let client = FakeClient::new(move |method, args| {
        if method == ApiMethod::SaveConfig {
            return Err(ManagementError::Rejected {
                method,
                reason: "保存被拒绝: 参数非法".to_owned(),
            });
        }
        fallback
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .handle(method, args)
    });
    let mut h = open_with(state, client, SettingsPage::RoutingFallback);
    assert_eq!(
        h.get(Role::Switch, "前缀钉扎").node.toggled(),
        Some(Toggled::False)
    );
    h.click(Role::Switch, "前缀钉扎");
    h.frame();

    assert_eq!(
        h.get(Role::Switch, "前缀钉扎").node.toggled(),
        Some(Toggled::False),
        "动作型保存失败且无更新编辑：回滚开关"
    );
    let draft = h.app.state.config.draft().unwrap();
    assert!(!draft.savings.prefix_pin.enabled);
    assert_eq!(h.app.state.config.error(), Some("保存被拒绝: 参数非法"));
    let alerts: Vec<String> = h
        .all(Role::Alert)
        .iter()
        .filter_map(|element| element.node.value().map(str::to_owned))
        .collect();
    assert!(
        alerts
            .iter()
            .any(|text| text.contains("保存被拒绝: 参数非法")),
        "全局保存失败横幅显示后端拒绝原因，alerts={alerts:?}"
    );
}
