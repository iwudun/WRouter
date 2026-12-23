//! 快速开始页视觉基线（方案 §7.3）：亮 / 暗 × 中 / 英，外加紧凑布局与
//! 密钥 / 模型面板；基线图用 `CPUI_UPDATE_SNAPSHOTS=1` 录制。

mod support;

use cpui_test::Role;
use support::{app_with_recorder, harness_sized, ready_state, set_gateway, set_runtime_control};
use wr_viewmodel::dto::GatewayNetworkEndpoint;
use wrouter_desktop::app::AppState;
use wrouter_desktop::ui::i18n::Lang;

fn snapshot(lang: Lang, dark: bool, width: f32, height: f32, name: &str) {
    let (app, _) = app_with_recorder(ready_state(lang));
    let h = harness_sized(app, width, height, dark);
    h.assert_snapshot(name);
}

fn lan_state() -> AppState {
    let mut state = ready_state(Lang::Zh);
    set_gateway(
        &mut state,
        "http://0.0.0.0:3460",
        vec![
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
        ],
    );
    let mut control = state.runtime_control.data().cloned().unwrap();
    control.gateway_bind_host = "0.0.0.0".to_owned();
    set_runtime_control(&mut state, control);
    state
}

#[test]
fn quickstart_light_dark_and_languages() {
    snapshot(Lang::Zh, false, 1280.0, 820.0, "quickstart-light-zh");
    snapshot(Lang::Zh, true, 1280.0, 820.0, "quickstart-dark-zh");
    snapshot(Lang::En, false, 1280.0, 820.0, "quickstart-light-en");
    snapshot(Lang::En, true, 1280.0, 820.0, "quickstart-dark-en");
}

#[test]
fn quickstart_compact_layout() {
    snapshot(Lang::Zh, false, 700.0, 820.0, "quickstart-compact-zh");
}

#[test]
fn quickstart_keys_and_models_panels() {
    let (app, _) = app_with_recorder(ready_state(Lang::Zh));
    let mut h = harness_sized(app, 1280.0, 820.0, false);
    h.click(Role::Tab, "2、获取路由密钥");
    h.assert_snapshot("quickstart-keys-zh");

    let (app, _) = app_with_recorder(ready_state(Lang::Zh));
    let mut h = harness_sized(app, 1280.0, 820.0, false);
    h.click(Role::Tab, "3、获取模型");
    h.assert_snapshot("quickstart-models-zh");
}

#[test]
fn quickstart_lan_single_endpoint_snapshot() {
    let (app, _) = app_with_recorder(lan_state());
    harness_sized(app, 1280.0, 820.0, false).assert_snapshot("quickstart-lan-zh");

    let (app, _) = app_with_recorder(lan_state());
    harness_sized(app, 700.0, 1200.0, false).assert_snapshot("quickstart-lan-compact-zh");
}
