//! P4 设置 · 网络子页（L3）：代理预设增删改与就地校验、测试代理、
//! 默认代理策略、检测目标管理与批量检测可用性弹窗。

mod support;

use std::sync::Arc;

use cpui::Shortcut;
use cpui_test::{Harness, Role};
use serde_json::json;
use wr_viewmodel::config::normalize_config;
use wr_viewmodel::dto::config::ProxyPreset;

use support::{FakeClient, client_for, harness, has_label, ready_state, shared_rpc};
use wrouter_desktop::app::{AppState, DesktopApp};
use wrouter_desktop::client::management::ApiMethod;
use wrouter_desktop::features::config::ConfigKernel;
use wrouter_desktop::features::shell::SettingsPage;
use wrouter_desktop::ui::i18n::Lang;

fn network_harness(state: AppState, client: Arc<FakeClient>) -> Harness<DesktopApp> {
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.app.ui_state.open_settings(SettingsPage::Network);
    h.frame();
    h
}

fn fill(h: &mut Harness<DesktopApp>, name: &str, value: &str) {
    h.click(Role::TextInput, name);
    h.shortcut(Shortcut::command('a'));
    h.type_text(value);
}

fn button_starting_with(h: &Harness<DesktopApp>, prefix: &str) -> String {
    h.all(Role::Button)
        .iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .find(|name| name.starts_with(prefix))
        .unwrap_or_else(|| panic!("找不到按钮前缀 {prefix}"))
}

/// 点击第一个指定名字的按钮（空态时「添加代理」同时出现在卡头与空态框）。
fn click_first_named(h: &mut Harness<DesktopApp>, name: &str) {
    let element = h
        .all(Role::Button)
        .into_iter()
        .find(|element| element.name() == Some(name))
        .unwrap_or_else(|| panic!("找不到按钮 {name}"));
    h.click_at(element.center());
}

fn choose_option(h: &mut Harness<DesktopApp>, combo: &str, option: &str) {
    h.click(Role::ComboBox, combo);
    h.click(Role::ListBoxOption, option);
    h.frame();
}

fn state_with_preset() -> AppState {
    let mut state = ready_state(Lang::Zh);
    let mut config = support::sample_config();
    config.proxy.presets = Some(vec![ProxyPreset {
        id: "preset-clash".to_owned(),
        name: "Clash".to_owned(),
        password: String::new(),
        port: 7890,
        server: "127.0.0.1".to_owned(),
        username: String::new(),
        extra: Default::default(),
    }]);
    state.config = ConfigKernel::ready(normalize_config(config));
    state
}

#[test]
fn add_edit_delete_proxy_preset_with_inline_validation() {
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = network_harness(state, client.clone());

    assert!(has_label(&h, "还没有自定义代理。"));
    click_first_named(&mut h, "添加代理");
    assert_eq!(h.all(Role::Dialog).len(), 1, "打开新增代理弹窗");
    assert!(
        has_label(&h, "请填写代理名称。"),
        "空名称就地校验，labels={:?}",
        support::labels(&h)
    );
    assert!(h.get(Role::Button, "保存").node.is_disabled());

    fill(&mut h, "代理名称", "Clash");
    fill(&mut h, "代理服务器", "127.0.0.1");
    fill(&mut h, "端口", "7890");
    h.frame();
    assert!(!has_label(&h, "请填写代理名称。"));
    assert!(!h.get(Role::Button, "保存").node.is_disabled());
    h.click(Role::Button, "保存");
    h.frame();

    assert_eq!(h.all(Role::Dialog).len(), 0, "保存后关闭弹窗");
    assert_eq!(client.count(ApiMethod::SaveConfig), 1);
    let saved = h.app.state.config.saved().unwrap();
    let presets = saved.proxy.presets.as_ref().unwrap();
    assert_eq!(presets.len(), 1);
    assert_eq!(presets[0].name, "Clash");
    assert_eq!(presets[0].port, 7890);
    assert!(has_label(&h, "127.0.0.1:7890"));
    assert!(has_label(&h, "未被使用"));

    let preset_id = h
        .app
        .state
        .config
        .saved()
        .unwrap()
        .proxy
        .presets
        .as_ref()
        .unwrap()[0]
        .id
        .clone();

    // 默认代理策略：切到自定义代理时默认引用第一个预设。
    choose_option(&mut h, "默认代理策略", "使用自定义代理");
    let saved = h.app.state.config.saved().unwrap();
    let upstream = saved.proxy.upstream.as_ref().unwrap();
    assert_eq!(upstream.mode, "preset");
    assert_eq!(upstream.preset_id, preset_id);

    // 编辑：按 id 替换，不新增条目。
    let edit_button = button_starting_with(&h, "编辑代理:");
    h.click(Role::Button, &edit_button);
    assert!(h.find(Role::Button, "编辑代理").is_some() || h.find(Role::Button, "保存").is_some());
    fill(&mut h, "代理名称", "Clash2");
    h.frame();
    h.click(Role::Button, "保存");
    h.frame();
    let saved = h.app.state.config.saved().unwrap();
    let presets = saved.proxy.presets.as_ref().unwrap();
    assert_eq!(presets.len(), 1, "编辑不新增条目");
    assert_eq!(presets[0].id, preset_id, "按 id 替换");
    assert_eq!(presets[0].name, "Clash2");
    assert!(has_label(&h, "Clash2"));

    // 删除：二次确认弹窗，确认后移除并整理悬空引用。
    let delete_button = button_starting_with(&h, "删除代理:");
    h.click(Role::Button, &delete_button);
    assert_eq!(h.all(Role::Dialog).len(), 1);
    assert!(
        h.find(Role::Dialog, "确定删除此代理？").is_some(),
        "删除前二次确认"
    );
    h.click(Role::Button, "删除");
    h.frame();
    let saved = h.app.state.config.saved().unwrap();
    assert!(saved.proxy.presets.as_ref().unwrap().is_empty());
    assert_eq!(
        saved
            .proxy
            .upstream
            .as_ref()
            .map(|upstream| upstream.preset_id.as_str()),
        Some(""),
        "删除预设后上游引用被归一清空"
    );
    assert!(has_label(&h, "还没有自定义代理。"));
}

#[test]
fn test_proxy_uses_current_draft_and_shows_result() {
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    let fallback = rpc.clone();
    let client = FakeClient::new(move |method, args| {
        if method == ApiMethod::TestProxyPreset {
            let preset = &args[0]["preset"];
            return Ok(json!({
                "ok": true,
                "proxy": format!("{}:{}", preset["server"].as_str().unwrap_or(""), preset["port"].as_i64().unwrap_or(0)),
                "targets": [{
                    "url": "https://api.openai.com",
                    "ok": true,
                    "status": 200,
                    "latencyMs": 12.4,
                    "error": null,
                }],
            }));
        }
        fallback
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .handle(method, args)
    });
    let mut h = network_harness(state, client.clone());
    click_first_named(&mut h, "添加代理");
    fill(&mut h, "代理名称", "Clash");
    fill(&mut h, "代理服务器", "127.0.0.1");
    fill(&mut h, "端口", "7890");
    h.frame();
    h.click(Role::Button, "测试代理");
    h.frame();

    let calls = client.args(ApiMethod::TestProxyPreset);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0][0]["preset"]["server"], json!("127.0.0.1"));
    assert_eq!(calls[0][0]["preset"]["port"], json!(7890));
    assert!(
        has_label(&h, "代理可用。"),
        "测试结果显示可达，labels={:?}",
        support::labels(&h)
    );
    assert!(has_label(&h, "12 ms"));
    assert!(has_label(&h, "https://api.openai.com"));
    assert_eq!(client.count(ApiMethod::SaveConfig), 0, "测试不保存草稿");

    h.click(Role::Button, "取消");
    h.frame();
    assert_eq!(h.all(Role::Dialog).len(), 0);
    assert!(
        h.app
            .state
            .config
            .saved()
            .unwrap()
            .proxy
            .presets
            .as_ref()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn check_targets_validate_add_and_remove_custom_targets() {
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = network_harness(state, client.clone());

    h.click(Role::Button, "检测目标 显示");
    h.frame();
    assert!(has_label(&h, "内置"), "内置目标带徽章");
    fill(&mut h, "检测目标", "ftp://bad");
    h.click(Role::Button, "添加");
    h.frame();
    assert!(
        has_label(&h, "仅支持 http/https 地址"),
        "非法协议就地提示，labels={:?}",
        support::labels(&h)
    );
    fill(&mut h, "检测目标", "https://api.openai.com");
    h.frame();
    h.click(Role::Button, "添加");
    h.frame();
    assert!(has_label(&h, "地址已存在。"), "重复目标就地提示");

    fill(&mut h, "检测目标", "https://new.example.com");
    h.frame();
    h.click(Role::Button, "添加");
    h.frame();
    let saved = h.app.state.config.saved().unwrap();
    assert_eq!(
        saved.proxy.test_targets.as_ref().unwrap(),
        &vec!["https://new.example.com".to_owned()]
    );
    assert!(has_label(&h, "https://new.example.com"));
    let delete_name = h
        .all(Role::Button)
        .iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .find(|name| name == "删除 https://new.example.com")
        .expect("自定义目标有删除按钮");
    h.click(Role::Button, &delete_name);
    h.frame();
    let saved = h.app.state.config.saved().unwrap();
    assert!(saved.proxy.test_targets.as_ref().unwrap().is_empty());
}

#[test]
fn proxy_check_dialog_runs_queue_and_shows_results() {
    let state = state_with_preset();
    let rpc = shared_rpc(&state);
    let fallback = rpc.clone();
    let client = FakeClient::new(move |method, args| {
        if method == ApiMethod::TestProxyPreset {
            let url = args[0]["targets"][0].as_str().unwrap_or("").to_owned();
            return Ok(json!({
                "ok": true,
                "proxy": "Clash · 127.0.0.1:7890",
                "targets": [{
                    "url": url,
                    "ok": true,
                    "status": 204,
                    "latencyMs": 5.0,
                    "error": null,
                }],
            }));
        }
        fallback
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .handle(method, args)
    });
    let mut h = network_harness(state, client.clone());
    assert!(has_label(&h, "Clash"));
    h.click(Role::Button, "检测可用性");
    assert_eq!(h.all(Role::Dialog).len(), 1);
    assert!(has_label(&h, "要检测的代理"));
    assert!(has_label(&h, "要检测的目标"));
    h.click(Role::Button, "开始检测");
    h.frame();

    assert_eq!(
        client.count(ApiMethod::TestProxyPreset),
        7,
        "默认全选全部内置目标（1 预设 × 7 目标）"
    );
    assert!(has_label(&h, "检测结果"));
    assert!(has_label(&h, "1 可用"), "统计徽标");
    assert!(has_label(&h, "0 不可用"));
    assert!(has_label(&h, "代理可用。"));
    assert!(has_label(&h, "5 ms"));
    assert!(!h.app.state.gateway_control.busy());

    h.click(Role::Button, "关闭");
    h.frame();
    assert_eq!(h.all(Role::Dialog).len(), 0);
    assert!(!h.app.ui_state.settings.proxy_check.open);
    assert!(
        h.app
            .state
            .config
            .saved()
            .unwrap()
            .proxy
            .presets
            .as_ref()
            .unwrap()
            .len()
            == 1
    );
}

#[test]
fn check_targets_header_and_proxy_check_rows_are_clickable() {
    let state = state_with_preset();
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = network_harness(state, client);

    assert!(!h.app.ui_state.settings.proxy_targets_open);
    let header = h
        .all(Role::Label)
        .into_iter()
        .find(|element| element.name() == Some("检测目标"))
        .expect("检测目标标题");
    h.click_at(header.center());
    h.frame();
    assert!(
        h.app.ui_state.settings.proxy_targets_open,
        "点击检测目标卡标题行即可展开"
    );

    h.click(Role::Button, "检测可用性");
    h.frame();
    assert!(
        !h.app.ui_state.settings.proxy_check.selection.is_empty(),
        "弹窗默认全选代理"
    );
    let clash = h
        .all(Role::Label)
        .into_iter()
        .rfind(|element| element.name() == Some("Clash"))
        .expect("弹窗内预设名称");
    h.click_at(clash.center());
    h.frame();
    assert!(
        h.app.ui_state.settings.proxy_check.selection.is_empty(),
        "点击代理名称整行即取消勾选"
    );
    assert!(h.get(Role::Button, "开始检测").node.is_disabled());
}
