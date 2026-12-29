//! P4 设置 · 网关页的监听地址与外部区块用例（L3，移植
//! `settings-router-address.test.tsx` 8 项 + 外部网关地址/防火墙命令复制）。

mod support;

use std::sync::{Arc, Mutex};

use cpui::Shortcut;
use cpui::accesskit::Toggled;
use cpui_test::{Harness, Role};
use serde_json::json;
use wr_viewmodel::dto::{GatewayExternalEndpoint, RuntimeControl};

use support::{
    FakeClient, client_for, harness, has_label, ready_state, set_runtime_control, shared_rpc,
};
use wrouter_desktop::app::{AppState, DesktopApp};
use wrouter_desktop::client::error::ManagementError;
use wrouter_desktop::client::management::ApiMethod;
use wrouter_desktop::features::prefs::LanguagePreference;
use wrouter_desktop::features::shell::SettingsPage;
use wrouter_desktop::ui::i18n::Lang;

fn gateway_harness(state: AppState, client: Arc<FakeClient>) -> Harness<DesktopApp> {
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.app.ui_state.open_settings(SettingsPage::Gateway);
    h.frame();
    h
}

fn fill_input(h: &mut Harness<DesktopApp>, name: &str, value: &str) {
    h.click(Role::TextInput, name);
    h.shortcut(Shortcut::command('a'));
    h.type_text(value);
}

fn status_texts(h: &Harness<DesktopApp>) -> Vec<String> {
    h.all(Role::Status)
        .iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .collect()
}

fn external_control(endpoints: Vec<GatewayExternalEndpoint>) -> RuntimeControl {
    RuntimeControl {
        ok: true,
        managed_by: "embedded".to_owned(),
        can_pause: true,
        can_exit: false,
        exit_action: "exitApp".to_owned(),
        gateway_state: "running".to_owned(),
        gateway_enabled: true,
        gateway_endpoint: "http://127.0.0.1:3460".to_owned(),
        gateway_bind_host: "0.0.0.0".to_owned(),
        external_endpoints: endpoints,
        management_endpoint: "http://127.0.0.1:3462".to_owned(),
        gateway_address_source: "config".to_owned(),
        ..Default::default()
    }
}

#[test]
fn address_inputs_only_change_local_draft_without_save_config() {
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = gateway_harness(state, client.clone());
    assert_eq!(
        h.get(Role::TextInput, "主机").node.value(),
        Some("127.0.0.1")
    );
    assert_eq!(h.get(Role::TextInput, "端口").node.value(), Some("3460"));

    fill_input(&mut h, "主机", "127.0.0.2");
    fill_input(&mut h, "端口", "3461");
    h.advance(std::time::Duration::from_millis(500));
    assert_eq!(h.app.ui_state.settings.host_draft, "127.0.0.2");
    assert_eq!(h.app.ui_state.settings.port_draft, "3461");
    assert_eq!(
        client.count(ApiMethod::SaveConfig),
        0,
        "本地草稿不触发 saveConfig"
    );
    assert_eq!(client.count(ApiMethod::ApplyGatewayAddress), 0);
}

#[test]
fn apply_address_calls_dedicated_rpc_refreshes_three_states_and_toasts() {
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = gateway_harness(state, client.clone());
    fill_input(&mut h, "端口", "3461");
    h.click(Role::Button, "应用地址");
    h.frame();

    assert_eq!(
        client.args(ApiMethod::ApplyGatewayAddress),
        vec![vec![json!({"host": "127.0.0.1", "port": 3461})]]
    );
    assert_eq!(client.count(ApiMethod::GetConfig), 1, "应用后刷新配置");
    assert_eq!(
        client.count(ApiMethod::GetRuntimeControl),
        1,
        "应用后刷新运行状态"
    );
    assert_eq!(
        client.count(ApiMethod::GetGatewayStatus),
        1,
        "应用后刷新网关状态"
    );
    let status = status_texts(&h);
    assert!(
        status.iter().any(|text| text.contains("监听地址已应用")),
        "成功提示在结果返回之后弹出，status={status:?}"
    );
    assert_eq!(
        h.app.state.config.saved().and_then(|config| config.port),
        Some(3461)
    );
    assert_eq!(h.get(Role::TextInput, "端口").node.value(), Some("3461"));
    assert!(h.app.state.gateway_control.apply_error.is_none());
}

#[test]
fn discard_changes_restores_local_draft_without_apply_or_save() {
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = gateway_harness(state, client.clone());
    fill_input(&mut h, "端口", "3461");
    assert_eq!(h.get(Role::TextInput, "端口").node.value(), Some("3461"));
    h.click(Role::Button, "放弃修改");
    h.frame();
    assert_eq!(h.get(Role::TextInput, "端口").node.value(), Some("3460"));
    assert_eq!(h.app.ui_state.settings.port_draft, "3460");
    assert_eq!(client.count(ApiMethod::ApplyGatewayAddress), 0);
    assert_eq!(client.count(ApiMethod::SaveConfig), 0);
}

#[test]
fn environment_fixed_address_disables_editing_and_apply() {
    let mut state = ready_state(Lang::Zh);
    let mut control = state.runtime_control.data().cloned().unwrap();
    control.gateway_address_source = "env".to_owned();
    set_runtime_control(&mut state, control);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let h = gateway_harness(state, client);

    assert!(has_label(
        &h,
        "当前网关地址由环境变量固定，请修改启动配置后重启"
    ));
    assert!(h.get(Role::TextInput, "主机").node.is_disabled());
    assert!(h.get(Role::TextInput, "端口").node.is_disabled());
    assert!(
        h.get(Role::Button, "应用地址").node.is_disabled(),
        "env 固定地址时应用按钮禁用"
    );
    assert!(
        h.get(Role::Switch, "允许外部访问").node.is_disabled(),
        "env 固定地址时外部网关开关禁用"
    );
}

#[test]
fn apply_failure_keeps_input_and_shows_reason() {
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    let fallback = rpc.clone();
    let client = FakeClient::new(move |method, args| {
        if method == ApiMethod::ApplyGatewayAddress {
            return Err(ManagementError::Rejected {
                method,
                reason: "port in use".to_owned(),
            });
        }
        fallback
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .handle(method, args)
    });
    let mut h = gateway_harness(state, client);
    fill_input(&mut h, "端口", "3461");
    h.click(Role::Button, "应用地址");
    h.frame();

    assert!(
        has_label(&h, "port in use"),
        "应用失败应显示后端原因，labels={:?}",
        support::labels(&h)
    );
    assert_eq!(
        h.get(Role::TextInput, "端口").node.value(),
        Some("3461"),
        "失败保留用户输入"
    );
    assert_eq!(
        h.app.state.gateway_control.apply_error.as_deref(),
        Some("port in use")
    );
    assert!(h.app.state.gateway_control.apply_in_flight.is_none());
    assert!(
        !h.get(Role::Button, "应用地址").node.is_disabled(),
        "失败后可直接重试（保留输入、按钮恢复可用）"
    );
    assert!(
        !h.get(Role::Button, "放弃修改").node.is_disabled(),
        "失败后草稿仍是脏值，可一键放弃更改"
    );
    h.click(Role::Button, "放弃修改");
    h.frame();
    assert_eq!(h.get(Role::TextInput, "端口").node.value(), Some("3460"));
    assert!(h.app.state.gateway_control.apply_error.is_none());
    assert!(
        !has_label(&h, "port in use"),
        "放弃修改同时清除上一次应用失败提示"
    );
}

#[test]
fn empty_host_does_not_show_non_loopback_warning() {
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = gateway_harness(state, client);
    h.click(Role::TextInput, "主机");
    h.shortcut(Shortcut::command('a'));
    h.key(cpui::Key::Backspace);
    h.frame();
    assert!(
        h.get(Role::Button, "应用地址").node.is_disabled(),
        "空主机不可应用"
    );
    assert!(
        !has_label(&h, "网关将监听非回环地址"),
        "空主机不应出现非回环监听警告"
    );
}

#[test]
fn enabling_lan_access_applies_wildcard_bind_host() {
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = gateway_harness(state, client.clone());
    let toggle = h.get(Role::Switch, "允许外部访问");
    assert!(!toggle.node.is_disabled());
    assert_eq!(toggle.node.toggled(), Some(Toggled::False));
    h.click(Role::Switch, "允许外部访问");
    h.frame();
    assert_eq!(
        client.args(ApiMethod::ApplyGatewayAddress),
        vec![vec![json!({"host": "0.0.0.0", "port": 3460})]]
    );
    assert_eq!(
        h.get(Role::Switch, "允许外部访问").node.toggled(),
        Some(Toggled::True),
        "成功后开关依据已生效绑定（0.0.0.0）"
    );
}

#[test]
fn external_enabled_shows_addresses_guide_and_can_turn_off() {
    let mut state = ready_state(Lang::Zh);
    set_runtime_control(
        &mut state,
        external_control(vec![GatewayExternalEndpoint {
            address: "192.168.1.10".to_owned(),
            interface_name: "以太网".to_owned(),
            endpoint: "http://192.168.1.10:3460".to_owned(),
            ..Default::default()
        }]),
    );
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let records = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = records.clone();
    let mut h = gateway_harness(state, client.clone());
    h.app.ui_state.set_clipboard(move |text| {
        sink.lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(text.to_owned());
        true
    });
    h.frame();

    assert_eq!(
        h.get(Role::Switch, "允许外部访问").node.toggled(),
        Some(Toggled::True)
    );
    assert!(has_label(&h, "外部网关地址"));
    assert!(has_label(&h, "http://192.168.1.10:3460"));
    assert!(has_label(&h, "以太网"), "外部网关地址应带接口名");
    assert!(has_label(&h, "curl http://192.168.1.10:3460/health"));
    assert!(
        has_label(&h, "在主机防火墙放行入站 TCP（专用网络）。"),
        "外部接入引导第一步"
    );
    // 防火墙命令按平台生成（Windows → netsh，Linux → firewall-cmd）。
    let expected_firewall = if wrouter_desktop::features::gateway::platform_is_windows() {
        "netsh advfirewall firewall add rule name=\"WRouter Gateway\" dir=in action=allow protocol=TCP localport=3460 profile=private"
    } else {
        "sudo firewall-cmd --add-port=3460/tcp --permanent && sudo firewall-cmd --reload"
    };
    assert!(
        has_label(&h, expected_firewall),
        "外部区块应显示当前平台的防火墙命令，labels={:?}",
        support::labels(&h)
    );

    // 复制外部网关端点 + 防火墙命令，并出现 1.3s 对勾反馈。
    h.click(Role::Button, "复制地址 http://192.168.1.10:3460");
    assert_eq!(
        records
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_slice(),
        ["http://192.168.1.10:3460"]
    );
    assert!(h.find(Role::Button, "已复制").is_some());
    h.advance(std::time::Duration::from_millis(1400));
    assert!(h.find(Role::Button, "已复制").is_none());
    h.click(Role::Button, "复制防火墙命令");
    assert_eq!(
        records
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_slice(),
        ["http://192.168.1.10:3460", expected_firewall]
    );

    // 关闭开关 → 应用回 127.0.0.1。
    h.click(Role::Switch, "允许外部访问");
    h.frame();
    assert_eq!(
        client.args(ApiMethod::ApplyGatewayAddress),
        vec![vec![json!({"host": "127.0.0.1", "port": 3460})]]
    );
    assert!(
        !has_label(&h, "外部网关地址"),
        "关闭后回到回环监听，不再展示外部区块"
    );
}

#[test]
fn external_enabled_without_addresses_shows_hint() {
    let mut state = ready_state(Lang::Zh);
    set_runtime_control(&mut state, external_control(Vec::new()));
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let h = gateway_harness(state, client);
    assert!(has_label(
        &h,
        "未检测到可用的外部地址，请检查主机的网络连接。"
    ));
}

fn mixed_external_endpoints() -> Vec<GatewayExternalEndpoint> {
    vec![
        GatewayExternalEndpoint {
            address: "192.168.1.4".to_owned(),
            interface_name: "以太网 2".to_owned(),
            endpoint: "http://192.168.1.4:3460".to_owned(),
            recommended: true,
            virtual_adapter: false,
            ..Default::default()
        },
        GatewayExternalEndpoint {
            address: "172.22.64.1".to_owned(),
            interface_name: "vEthernet (Default Switch)".to_owned(),
            endpoint: "http://172.22.64.1:3460".to_owned(),
            recommended: false,
            virtual_adapter: true,
            ..Default::default()
        },
        GatewayExternalEndpoint {
            address: "192.168.150.1".to_owned(),
            interface_name: "VMware Network Adapter VMnet8".to_owned(),
            endpoint: "http://192.168.150.1:3460".to_owned(),
            recommended: false,
            virtual_adapter: true,
            ..Default::default()
        },
    ]
}

fn temp_prefs_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "wrouter-external-selection-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn external_selection_lists_auto_and_persists_choice_without_touching_config() {
    let dir = temp_prefs_dir("selection");
    let mut state = ready_state(Lang::Zh);
    // UpdatePrefs 会按 ui-prefs 的 language 重新解析界面语言，夹具需与 state.lang 一致。
    state.prefs.language = LanguagePreference::Zh;
    set_runtime_control(&mut state, external_control(mixed_external_endpoints()));
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let app =
        DesktopApp::for_harness_with_client(state, client.clone()).with_prefs_dir(dir.clone());
    let mut h = harness(app);
    h.app.ui_state.open_settings(SettingsPage::Gateway);
    h.frame();

    assert_eq!(
        h.get(Role::RadioButton, "自动（推荐）").node.toggled(),
        Some(Toggled::True),
        "未选择时默认自动推荐"
    );
    assert_eq!(
        h.get(Role::RadioButton, "http://192.168.1.4:3460")
            .node
            .toggled(),
        Some(Toggled::False)
    );
    assert!(
        h.find(Role::RadioButton, "http://172.22.64.1:3460")
            .is_some(),
        "所有检测到的地址都应列出供选择"
    );
    assert!(has_label(&h, "推荐"));
    assert!(has_label(&h, "虚拟网卡"));
    assert!(has_label(
        &h,
        "虚拟网卡通常仅本机虚拟机、WSL 或容器可达，其他外部设备可能无法访问。"
    ));
    assert!(has_label(
        &h,
        "选择快速开始页展示的外部网关地址；切换仅影响展示，网关仍监听全部网卡（0.0.0.0）。"
    ));
    assert!(has_label(&h, "curl http://192.168.1.4:3460/health"));

    h.click(Role::RadioButton, "http://172.22.64.1:3460");
    h.frame();
    assert_eq!(
        h.app.state.prefs.external_address.as_deref(),
        Some("172.22.64.1")
    );
    assert_eq!(
        h.get(Role::RadioButton, "http://172.22.64.1:3460")
            .node
            .toggled(),
        Some(Toggled::True)
    );
    assert_eq!(
        h.get(Role::RadioButton, "自动（推荐）").node.toggled(),
        Some(Toggled::False)
    );
    assert!(has_label(&h, "curl http://172.22.64.1:3460/health"));
    let raw = std::fs::read_to_string(wrouter_desktop::features::prefs::prefs_path(&dir)).unwrap();
    assert!(
        raw.contains("\"externalAddress\": \"172.22.64.1\""),
        "raw={raw}"
    );
    assert_eq!(
        client.count(ApiMethod::SaveConfig),
        0,
        "选择展示地址只写 ui-prefs.json，不改后端配置"
    );

    // 复制按钮不触发整行选择。
    h.click(Role::Button, "复制地址 http://192.168.1.4:3460");
    h.frame();
    assert_eq!(
        h.app.state.prefs.external_address.as_deref(),
        Some("172.22.64.1")
    );

    // 选回自动（点击整行文字也生效，不只点圆点）：清空偏好并从偏好文件省略该键。
    h.click(Role::Label, "自动（推荐）");
    h.frame();
    assert_eq!(h.app.state.prefs.external_address, None);
    let raw = std::fs::read_to_string(wrouter_desktop::features::prefs::prefs_path(&dir)).unwrap();
    assert!(
        !raw.contains("externalAddress"),
        "自动模式不落键，raw={raw}"
    );
    assert!(has_label(&h, "curl http://192.168.1.4:3460/health"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stale_external_selection_warns_and_falls_back_to_recommended() {
    let mut state = ready_state(Lang::Zh);
    set_runtime_control(&mut state, external_control(mixed_external_endpoints()));
    state.prefs.external_address = Some("10.0.0.9".to_owned());
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let h = gateway_harness(state, client);

    assert_eq!(
        h.get(Role::RadioButton, "自动（推荐）").node.toggled(),
        Some(Toggled::True),
        "失效选择回退到自动推荐"
    );
    assert!(
        support::labels(&h).iter().any(|label| {
            label.contains("原选择的外部地址不可用，已回退到推荐地址") && label.contains("10.0.0.9")
        }),
        "设置页应提示失效的原选择，labels={:?}",
        support::labels(&h)
    );
    assert!(has_label(&h, "curl http://192.168.1.4:3460/health"));
}
