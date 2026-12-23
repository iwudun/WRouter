//! P4 设置域视觉基线（方案 §8.4）：六个子页的亮 / 暗与紧凑布局快照。
//! 基线图用 `CPUI_UPDATE_SNAPSHOTS=1` 录制。

mod support;

use cpui_test::Harness;
use wr_viewmodel::config::normalize_config;
use wr_viewmodel::dto::GatewayNetworkEndpoint;
use wr_viewmodel::dto::config::ProxyPreset;

use support::{harness_sized, ready_state, set_runtime_control};
use wrouter_desktop::app::{AppState, DesktopApp};
use wrouter_desktop::features::config::ConfigKernel;
use wrouter_desktop::features::shell::SettingsPage;
use wrouter_desktop::ui::i18n::Lang;

fn state_with_preset() -> AppState {
    let mut state = ready_state(Lang::Zh);
    let mut config = support::sample_config();
    config.proxy.presets = Some(vec![ProxyPreset {
        id: "preset-clash".to_owned(),
        name: "Clash".to_owned(),
        password: "secret".to_owned(),
        port: 7890,
        server: "127.0.0.1".to_owned(),
        username: "user".to_owned(),
        extra: Default::default(),
    }]);
    state.config = ConfigKernel::ready(normalize_config(config));
    state
}

fn open(page: SettingsPage, dark: bool, width: f32, height: f32) -> Harness<DesktopApp> {
    let state = if page == SettingsPage::Network {
        state_with_preset()
    } else {
        ready_state(Lang::Zh)
    };
    let mut app = DesktopApp::for_harness(state);
    app.ui_state.open_settings(page);
    harness_sized(app, width, height, dark)
}

#[test]
fn settings_gateway_snapshots() {
    open(SettingsPage::Gateway, false, 1280.0, 820.0).assert_snapshot("settings-gateway-light-zh");
    open(SettingsPage::Gateway, true, 1280.0, 820.0).assert_snapshot("settings-gateway-dark-zh");
    open(SettingsPage::Gateway, false, 700.0, 820.0).assert_snapshot("settings-gateway-compact-zh");
}

fn state_with_lan_endpoints() -> AppState {
    let mut state = ready_state(Lang::Zh);
    let mut control = state.runtime_control.data().cloned().unwrap();
    control.gateway_bind_host = "0.0.0.0".to_owned();
    control.network_endpoints = vec![
        GatewayNetworkEndpoint {
            address: "192.168.1.4".to_owned(),
            interface_name: "以太网 2".to_owned(),
            endpoint: "http://192.168.1.4:3460".to_owned(),
            recommended: true,
            virtual_adapter: false,
            ..Default::default()
        },
        GatewayNetworkEndpoint {
            address: "172.22.64.1".to_owned(),
            interface_name: "vEthernet (Default Switch)".to_owned(),
            endpoint: "http://172.22.64.1:3460".to_owned(),
            recommended: false,
            virtual_adapter: true,
            ..Default::default()
        },
        GatewayNetworkEndpoint {
            address: "192.168.150.1".to_owned(),
            interface_name: "VMware Network Adapter VMnet8".to_owned(),
            endpoint: "http://192.168.150.1:3460".to_owned(),
            recommended: false,
            virtual_adapter: true,
            ..Default::default()
        },
    ];
    set_runtime_control(&mut state, control);
    state
}

#[test]
fn settings_gateway_lan_selection_snapshots() {
    let mut app = DesktopApp::for_harness(state_with_lan_endpoints());
    app.ui_state.open_settings(SettingsPage::Gateway);
    harness_sized(app, 1280.0, 1100.0, false).assert_snapshot("settings-gateway-lan-light-zh");

    let mut app = DesktopApp::for_harness(state_with_lan_endpoints());
    app.ui_state.open_settings(SettingsPage::Gateway);
    harness_sized(app, 700.0, 1200.0, false).assert_snapshot("settings-gateway-lan-compact-zh");
}

#[test]
fn settings_network_and_cache_snapshots() {
    open(SettingsPage::Network, false, 1280.0, 820.0).assert_snapshot("settings-network-light-zh");
    open(SettingsPage::CacheFallback, false, 1280.0, 820.0)
        .assert_snapshot("settings-cache-light-zh");
}

#[test]
fn settings_logs_interface_about_snapshots() {
    open(SettingsPage::LogsData, false, 1280.0, 820.0).assert_snapshot("settings-logs-light-zh");
    open(SettingsPage::Interface, false, 1280.0, 820.0)
        .assert_snapshot("settings-interface-light-zh");
    open(SettingsPage::Interface, true, 1280.0, 820.0)
        .assert_snapshot("settings-interface-dark-zh");
    open(SettingsPage::About, false, 1280.0, 820.0).assert_snapshot("settings-about-light-zh");
    open(SettingsPage::About, true, 1280.0, 820.0).assert_snapshot("settings-about-dark-zh");
}
