//! P3 快速开始页的 cpui-test 用例：移植现版 `quickstart.test.tsx` 的 7 项，
//! 补 U1 复制失败回归与空态跳转。

mod support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpui::accesskit::Toggled;
use cpui_test::{Harness, Role};
use serde_json::json;
use wr_viewmodel::dto::GatewayExternalEndpoint;

use support::{
    FakeClient, app_with_failing_copy, app_with_recorder, client_for, harness, has_label,
    ready_state, set_gateway, set_runtime_control, shared_rpc,
};
use wrouter_desktop::app::{AppState, DesktopApp};
use wrouter_desktop::client::error::ManagementError;
use wrouter_desktop::client::management::ApiMethod;
use wrouter_desktop::features::shell::{Route, SettingsPage};
use wrouter_desktop::ui::i18n::Lang;

fn zh_harness() -> (Harness<DesktopApp>, Arc<Mutex<Vec<String>>>) {
    let (app, records) = app_with_recorder(ready_state(Lang::Zh));
    (harness(app), records)
}

fn enable_external_control(state: &mut AppState) {
    let mut control = state
        .runtime_control
        .data()
        .cloned()
        .expect("runtime control");
    control.gateway_bind_host = "0.0.0.0".to_owned();
    set_runtime_control(state, control);
}

fn copied_values(records: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
    records
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

#[test]
fn step_cards_navigate_to_address_keys_and_models() {
    let mut h = harness(app_with_recorder(ready_state(Lang::Zh)).0);
    h.click(Role::Button, "管理地址");
    assert_eq!(
        h.app.route(),
        &Route::Settings(SettingsPage::Gateway),
        "管理地址跳到设置网关页"
    );

    let mut h = harness(app_with_recorder(ready_state(Lang::Zh)).0);
    h.click(Role::Button, "管理密钥");
    assert_eq!(h.app.route(), &Route::ApiKeys, "管理密钥跳到路由密钥页");

    let mut h = harness(app_with_recorder(ready_state(Lang::Zh)).0);
    h.click(Role::Button, "管理模型");
    assert_eq!(h.app.route(), &Route::Providers, "管理模型跳到模型管理页");
}

#[test]
fn step_card_body_click_switches_tab() {
    let mut h = harness(app_with_recorder(ready_state(Lang::Zh)).0);
    let description = h
        .find(Role::Label, "复制下方路由密钥，作为客户端的 API Key。")
        .expect("第二步卡片说明");
    h.click_at(description.center());
    h.frame();
    assert!(
        has_label(&h, "路由密钥 · 1"),
        "点击卡片说明等留白区域也应切到对应页签"
    );
    let description = h
        .find(
            Role::Label,
            "复制下方「供应商/模型」名称填入客户端的模型字段。",
        )
        .expect("第三步卡片说明");
    h.click_at(description.center());
    h.frame();
    assert!(has_label(&h, "模型 · 2"));
}

#[test]
fn gateway_and_protocol_copy_buttons_copy_expected_values() {
    let (mut h, records) = zh_harness();
    assert!(has_label(&h, "本地网关地址"));
    assert!(has_label(&h, "外部网关地址"));
    assert!(
        h.find(
            Role::Button,
            "仅本机可访问（127.0.0.1），不对外部开放。调用需携带路由密钥。"
        )
        .is_some(),
        "本地网关标题应带问号浮窗"
    );
    assert!(
        h.find(
            Role::Button,
            "开启后，外部设备可通过上方地址访问网关；调用需携带路由密钥。使用明文 HTTP，仅建议在可信网络中开启。"
        )
        .is_some(),
        "外部网关标题应带整理后的问号浮窗"
    );
    assert!(
        has_label(&h, "开启后，外部设备可使用这里的地址访问网关。"),
        "外部网关关闭时右栏给出开启说明"
    );
    assert!(
        h.find(Role::Label, "http://127.0.0.1:3460").is_some(),
        "本地网关展示地址应在本地列内"
    );
    assert!(
        h.find(
            Role::Label,
            "POST http://127.0.0.1:3460/v1/chat/completions"
        )
        .is_some(),
        "协议端点路径应带 POST 展示"
    );
    assert!(
        h.find(Role::Label, "POST http://127.0.0.1:3460/v1/messages")
            .is_some()
    );

    h.click(Role::Button, "复制地址 http://127.0.0.1:3460");
    assert_eq!(copied_values(&records), ["http://127.0.0.1:3460"]);
    assert!(
        h.find(Role::Button, "已复制").is_some(),
        "复制成功后按钮变为已复制（对勾）"
    );
    h.advance(Duration::from_millis(1400));
    assert!(
        h.find(Role::Button, "已复制").is_none(),
        "1.3 秒后复制反馈恢复"
    );

    h.click(Role::Button, "复制 OpenAI 兼容 · 本地网关地址");
    assert_eq!(
        copied_values(&records),
        [
            "http://127.0.0.1:3460",
            "http://127.0.0.1:3460/v1/chat/completions"
        ]
    );
    assert!(h.find(Role::Button, "已复制").is_some());
}

#[test]
fn routing_keys_tab_shows_name_masked_key_status_and_copy() {
    let (mut h, records) = zh_harness();
    h.click(Role::Tab, "2、获取路由密钥");
    assert!(has_label(&h, "路由密钥 · 1"));
    assert!(h.find(Role::Label, "ZCode").is_some(), "名称在最左列");
    assert!(
        h.find(Role::Label, "sk-qui******cret").is_some(),
        "掩码密钥在条目中间"
    );
    assert!(h.find(Role::Label, "启用").is_some(), "状态徽章在右侧");
    assert!(
        h.find(Role::Button, "前往路由密钥").is_none(),
        "不显示多余的前往按钮"
    );

    h.click(Role::Button, "复制路由密钥 ZCode");
    assert_eq!(copied_values(&records), ["sk-quickstart-secret"]);
    assert!(h.find(Role::Button, "已复制").is_some());
}

#[test]
fn models_tab_has_no_copy_all_or_manage_buttons() {
    let (mut h, _) = zh_harness();
    h.click(Role::Tab, "3、获取模型");
    assert!(
        h.find(Role::Button, "复制全部").is_none(),
        "模型页不显示复制全部"
    );
    assert!(
        h.find(Role::Button, "前往模型管理").is_none(),
        "模型页不显示前往模型管理"
    );
}

#[test]
fn models_tab_lists_providers_switchable_and_copies_full_name() {
    let (mut h, records) = zh_harness();
    h.click(Role::Tab, "3、获取模型");
    assert!(has_label(&h, "模型 · 2"));
    assert!(
        h.find(Role::Link, "Provider A").is_some(),
        "供应商列表含 Provider A"
    );
    assert!(h.find(Role::Link, "Provider B").is_some());
    assert!(
        h.find(Role::Label, "Provider A/model-a").is_some(),
        "默认选中第一个有模型的供应商"
    );
    assert!(
        h.find(Role::Label, "Provider B/model-b").is_none(),
        "未选中的供应商模型不展示"
    );

    h.click(Role::Link, "Provider B");
    assert_eq!(h.app.ui_state.quickstart.selected_provider, "Provider B");
    assert!(h.find(Role::Label, "Provider B/model-b").is_some());
    assert!(h.find(Role::Label, "Provider A/model-a").is_none());

    h.click(Role::Button, "复制 Provider B/model-b");
    assert_eq!(copied_values(&records), ["Provider B/model-b"]);
    assert!(h.find(Role::Button, "已复制").is_some());
}

#[test]
fn external_endpoints_list_under_gateway_address_and_wildcard_falls_back_to_loopback() {
    let mut state = ready_state(Lang::Zh);
    set_gateway(
        &mut state,
        "http://0.0.0.0:3460",
        vec![GatewayExternalEndpoint {
            address: "192.168.1.10".to_owned(),
            interface_name: "以太网".to_owned(),
            endpoint: "http://192.168.1.10:3460".to_owned(),
            recommended: true,
            ..Default::default()
        }],
    );
    enable_external_control(&mut state);
    let (app, records) = app_with_recorder(state);
    let mut h = harness(app);
    assert!(
        h.find(Role::Label, "http://127.0.0.1:3460").is_some(),
        "0.0.0.0 展示回落为 127.0.0.1"
    );
    assert!(!has_label(&h, "0.0.0.0:3460"), "界面不展示通配地址");
    assert!(has_label(&h, "本地网关地址"));
    assert!(has_label(&h, "外部网关地址"));
    assert!(has_label(&h, "http://192.168.1.10:3460"));
    assert!(!has_label(&h, "以太网"), "快速开始卡片不再展示网卡接口名");
    assert!(
        !has_label(&h, "其他电脑使用上方外部网关地址访问，并携带路由密钥。"),
        "说明文字已并入问号浮窗"
    );
    h.click(Role::Button, "复制地址 http://192.168.1.10:3460");
    assert_eq!(copied_values(&records), ["http://192.168.1.10:3460"]);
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

#[test]
fn external_section_shows_only_recommended_or_selected_address() {
    // 自动/默认：只显示后端推荐地址，不把其余虚拟网卡地址铺满页面。
    let mut state = ready_state(Lang::Zh);
    set_gateway(
        &mut state,
        "http://0.0.0.0:3460",
        mixed_external_endpoints(),
    );
    enable_external_control(&mut state);
    let (app, records) = app_with_recorder(state);
    let mut h = harness(app);
    assert!(has_label(&h, "http://192.168.1.4:3460"));
    assert!(!has_label(&h, "http://172.22.64.1:3460"));
    assert!(!has_label(&h, "http://192.168.150.1:3460"));
    assert!(!has_label(&h, "vEthernet (Default Switch)"));
    h.click(Role::Button, "复制地址 http://192.168.1.4:3460");
    assert_eq!(copied_values(&records), ["http://192.168.1.4:3460"]);

    // 指定虚拟网卡：只显示选中的那一条，并保留虚拟网卡标记。
    let mut state = ready_state(Lang::Zh);
    set_gateway(
        &mut state,
        "http://0.0.0.0:3460",
        mixed_external_endpoints(),
    );
    enable_external_control(&mut state);
    state.prefs.external_address = Some("172.22.64.1".to_owned());
    let (app, records) = app_with_recorder(state);
    let mut h = harness(app);
    assert!(has_label(&h, "http://172.22.64.1:3460"));
    assert!(
        !has_label(&h, "vEthernet (Default Switch)"),
        "不展示网卡接口名"
    );
    assert!(has_label(&h, "虚拟网卡"));
    assert!(has_label(
        &h,
        "虚拟网卡通常仅本机虚拟机、WSL 或容器可达，其他外部设备可能无法访问。"
    ));
    assert!(!has_label(&h, "http://192.168.1.4:3460"));
    assert!(!has_label(&h, "以太网 2"));
    h.click(Role::Button, "复制地址 http://172.22.64.1:3460");
    assert_eq!(copied_values(&records), ["http://172.22.64.1:3460"]);

    // 偏好地址失效：回退显示推荐地址，不展示失效值。
    let mut state = ready_state(Lang::Zh);
    set_gateway(
        &mut state,
        "http://0.0.0.0:3460",
        mixed_external_endpoints(),
    );
    enable_external_control(&mut state);
    state.prefs.external_address = Some("10.0.0.9".to_owned());
    let (app, _) = app_with_recorder(state);
    let h = harness(app);
    assert!(has_label(&h, "http://192.168.1.4:3460"));
    assert!(!has_label(&h, "10.0.0.9"));
}

#[test]
fn gateway_panel_splits_local_and_lan_protocol_paths() {
    let mut state = ready_state(Lang::Zh);
    set_gateway(
        &mut state,
        "http://0.0.0.0:3460",
        vec![GatewayExternalEndpoint {
            address: "192.168.1.10".to_owned(),
            interface_name: "以太网".to_owned(),
            endpoint: "http://192.168.1.10:3460".to_owned(),
            recommended: true,
            ..Default::default()
        }],
    );
    enable_external_control(&mut state);
    let (app, records) = app_with_recorder(state);
    let mut h = harness(app);

    assert!(has_label(&h, "本地网关地址"));
    assert!(has_label(&h, "外部网关地址"));
    for base in ["http://127.0.0.1:3460", "http://192.168.1.10:3460"] {
        assert!(has_label(&h, base));
        for suffix in [
            "/v1/chat/completions",
            "/v1/messages",
            "/v1/responses",
            "/v1beta/models/...:generateContent",
        ] {
            assert!(
                has_label(&h, &format!("POST {base}{suffix}")),
                "缺少协议路径 POST {base}{suffix}，labels={:?}",
                support::labels(&h)
            );
        }
    }

    h.click(Role::Button, "复制地址 http://127.0.0.1:3460");
    h.click(Role::Button, "复制 OpenAI 兼容 · 本地网关地址");
    h.click(Role::Button, "复制地址 http://192.168.1.10:3460");
    h.click(Role::Button, "复制 Anthropic 兼容 · 外部网关地址");
    assert_eq!(
        copied_values(&records),
        [
            "http://127.0.0.1:3460",
            "http://127.0.0.1:3460/v1/chat/completions",
            "http://192.168.1.10:3460",
            "http://192.168.1.10:3460/v1/messages",
        ]
    );
}

#[test]
fn external_quick_switch_applies_wildcard_and_back() {
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client.clone()));

    assert_eq!(
        h.get(Role::Switch, "允许外部访问").node.toggled(),
        Some(Toggled::False)
    );
    assert!(has_label(&h, "http://127.0.0.1:3460"));
    assert!(!has_label(&h, "http://192.168.1.10:3460"));
    assert!(has_label(&h, "开启后，外部设备可使用这里的地址访问网关。"));

    h.click(Role::Switch, "允许外部访问");
    h.frame();
    assert_eq!(
        client.args(ApiMethod::ApplyGatewayAddress),
        vec![vec![json!({"host": "0.0.0.0", "port": 3460})]]
    );
    assert_eq!(
        h.get(Role::Switch, "允许外部访问").node.toggled(),
        Some(Toggled::True)
    );
    assert!(has_label(&h, "http://192.168.1.10:3460"));
    assert!(has_label(
        &h,
        "POST http://192.168.1.10:3460/v1/chat/completions"
    ));
    assert!(!has_label(&h, "以太网"), "卡片不展示网卡接口名");
    assert!(!has_label(&h, "开启后，外部设备可使用这里的地址访问网关。"));

    h.click(Role::Switch, "允许外部访问");
    h.frame();
    let calls = client.args(ApiMethod::ApplyGatewayAddress);
    assert_eq!(calls.len(), 2, "calls={calls:?}");
    assert_eq!(calls[1], vec![json!({"host": "127.0.0.1", "port": 3460})]);
    assert_eq!(
        h.get(Role::Switch, "允许外部访问").node.toggled(),
        Some(Toggled::False)
    );
    assert!(!has_label(&h, "http://192.168.1.10:3460"));
    assert!(has_label(&h, "开启后，外部设备可使用这里的地址访问网关。"));
}

#[test]
fn external_quick_switch_disabled_states_show_reason() {
    let mut state = ready_state(Lang::Zh);
    let mut control = state.runtime_control.data().cloned().unwrap();
    control.gateway_address_source = "env".to_owned();
    set_runtime_control(&mut state, control);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let h = harness(DesktopApp::for_harness_with_client(state, client));
    assert!(h.get(Role::Switch, "允许外部访问").node.is_disabled());
    assert!(
        support::labels(&h)
            .iter()
            .any(|label| label.contains("当前网关地址由环境变量固定")),
        "labels={:?}",
        support::labels(&h)
    );

    let mut state = ready_state(Lang::Zh);
    let mut control = state.runtime_control.data().cloned().unwrap();
    control.gateway_enabled = false;
    control.gateway_state = "stopped".to_owned();
    set_runtime_control(&mut state, control);
    let h = harness(DesktopApp::for_harness(state));
    assert!(h.get(Role::Switch, "允许外部访问").node.is_disabled());
    assert!(has_label(&h, "请先恢复网关，再修改路由地址"));

    let mut state = ready_state(Lang::Zh);
    let mut control = state.runtime_control.data().cloned().unwrap();
    control.gateway_state = "applying".to_owned();
    set_runtime_control(&mut state, control);
    let h = harness(DesktopApp::for_harness(state));
    assert!(h.get(Role::Switch, "允许外部访问").node.is_disabled());
    assert!(has_label(&h, "正在切换网关地址"));
}

#[test]
fn external_quick_switch_failure_shows_backend_reason_and_recovers() {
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
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.click(Role::Switch, "允许外部访问");
    h.frame();
    assert!(
        has_label(&h, "port in use"),
        "开关失败应就地显示后端原因，labels={:?}",
        support::labels(&h)
    );
    assert_eq!(
        h.app.state.gateway_control.apply_error.as_deref(),
        Some("port in use")
    );
    assert_eq!(
        h.get(Role::Switch, "允许外部访问").node.toggled(),
        Some(Toggled::False)
    );
    assert!(
        !h.get(Role::Switch, "允许外部访问").node.is_disabled(),
        "失败后可直接重试"
    );
}

#[test]
fn model_card_shows_metadata_and_only_copy_action() {
    let (mut h, _) = zh_harness();
    h.click(Role::Tab, "3、获取模型");
    let name = h.get(Role::Label, "Provider A/model-a");
    let copy = h.get(Role::Button, "复制 Provider A/model-a");
    let gap = copy.rect().x - (name.rect().x + name.rect().w);
    assert!(
        (0.0..=12.0).contains(&gap),
        "复制按钮应紧挨模型名称: model={:?} copy={:?}",
        name.rect(),
        copy.rect()
    );
    assert!(
        has_label(&h, "¥1 / ¥2"),
        "价格徽标显示输入 / 输出单价，labels={:?}",
        support::labels(&h)
    );
    assert!(has_label(&h, "51.2万"), "上下文窗口按中文单位格式化");
    assert!(has_label(&h, "6.6万"), "最大输出 Token 按中文单位格式化");
    assert!(h.find(Role::Button, "编辑模型").is_none());
    assert!(h.find(Role::Button, "移除").is_none());
}

#[test]
fn copy_failure_shows_toast_instead_of_copied_state() {
    // U1：复制失败仍提示「已复制」——写入校验失败必须如实提示且不进已复制态。
    let mut h = harness(app_with_failing_copy(ready_state(Lang::Zh)));
    h.click(Role::Button, "复制地址 http://127.0.0.1:3460");
    assert!(
        h.find(Role::Button, "已复制").is_none(),
        "复制失败不得显示已复制"
    );
    assert!(
        h.app.ui_state.quickstart.copied.is_none(),
        "失败不进入对勾反馈状态"
    );
    let status: Vec<Option<String>> = h
        .all(Role::Status)
        .iter()
        .map(|element| element.name().map(str::to_owned))
        .collect();
    assert!(
        status
            .iter()
            .flatten()
            .any(|name| name.contains("复制失败")),
        "应弹出复制失败 Toast，status={status:?}"
    );
}

#[test]
fn empty_states_navigate_to_management_pages() {
    let mut state = ready_state(Lang::Zh);
    let mut config = support::sample_config();
    config.api_keys.clear();
    config.providers.clear();
    state.config = wrouter_desktop::features::config::ConfigKernel::ready(config);

    let mut h = harness(DesktopApp::for_harness(state));
    h.click(Role::Tab, "2、获取路由密钥");
    assert!(has_label(&h, "未配置路由密钥"));
    h.click(Role::Button, "创建路由密钥");
    assert_eq!(h.app.route(), &Route::ApiKeys);

    let mut state = ready_state(Lang::Zh);
    let mut config = support::sample_config();
    config.api_keys.clear();
    config.providers.clear();
    state.config = wrouter_desktop::features::config::ConfigKernel::ready(config);
    let mut h = harness(DesktopApp::for_harness(state));
    h.click(Role::Tab, "3、获取模型");
    assert!(has_label(&h, "未配置模型"));
    h.click(Role::Button, "添加模型供应商");
    assert_eq!(h.app.route(), &Route::Providers);
}

#[test]
fn quickstart_renders_unavailable_config_state() {
    let mut state: AppState = ready_state(Lang::Zh);
    state.config = wrouter_desktop::features::config::ConfigKernel::new();
    let generation = state.config.begin_load();
    state
        .config
        .apply_loaded(generation, Err("读取配置失败: boom".to_owned()));
    let h = harness(DesktopApp::for_harness(state));
    assert!(
        has_label(&h, "配置加载失败"),
        "配置未加载时面板提示不可用（错误与重试由外壳横幅承担）"
    );
}

#[test]
fn manage_address_deep_link_remembers_settings_page() {
    let mut h = harness(DesktopApp::for_harness(ready_state(Lang::Zh)));
    h.app.ui_state.last_settings_page = SettingsPage::About;
    h.click(Role::Button, "管理地址");
    assert_eq!(h.app.route(), &Route::Settings(SettingsPage::Gateway));
    assert_eq!(
        h.app.ui_state.last_settings_page,
        SettingsPage::Gateway,
        "深链打开设置也要更新侧栏设置入口记住的子页"
    );
    h.click(Role::Link, "返回应用");
    assert_eq!(h.app.route(), &Route::Quickstart);
    h.click(Role::Link, "管理");
    h.click(Role::MenuItem, "设置");
    assert_eq!(h.app.route(), &Route::Settings(SettingsPage::Gateway));
}

#[test]
fn models_tab_shows_protocol_and_decision_badges() {
    let mut state = ready_state(Lang::En);
    let mut config = support::sample_config();
    config.providers[0].model_wires = Some(json!({"model-a": "gemini_generate_content"}));
    config.providers[0].decision_model_wires = Some(json!({"model-a": "systemone"}));
    state.config = wrouter_desktop::features::config::ConfigKernel::ready(config);
    let mut h = harness(DesktopApp::for_harness(state));
    h.click(Role::Tab, "3、Get models");
    assert!(
        has_label(&h, "Gemini"),
        "快速开始模型卡应显示聊天协议绑定徽标，labels={:?}",
        support::labels(&h)
    );
    assert!(
        has_label(&h, "System One"),
        "快速开始模型卡应显示决策协议绑定徽标，labels={:?}",
        support::labels(&h)
    );
}
