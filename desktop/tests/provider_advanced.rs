//! P7 高级设置（L3，改写自 provider-advanced-settings 5 项 + provider-proxy-field
//! 8 项）：折叠区与摘要、代理字段（三档位 / 预设下拉 / 空态跳转 / 引用失效回退）、
//! 客户端指纹字段、自定义请求头编辑器（U3：行 id 稳定与同名就地提示）。

mod support;

use cpui::Shortcut;
use cpui_test::{Harness, Role};
use serde_json::{Value, json};
use wr_viewmodel::config::normalize_config;
use wr_viewmodel::dto::providers::GatewayProviderConfig;

use support::{client_for, harness_sized, ready_state, shared_rpc};
use wrouter_desktop::app::{AppState, DesktopApp};
use wrouter_desktop::features::config::ConfigKernel;
use wrouter_desktop::features::shell::{Route, SettingsPage};
use wrouter_desktop::ui::i18n::Lang;

fn make_provider(overrides: Value) -> GatewayProviderConfig {
    let mut base = json!({
        "id": "p1",
        "name": "Alpha",
        "type": "openai_chat_completions",
        "api_base_url": "https://host.test/v1",
        "models": ["m1"],
        "enabled": true,
        "accounts": [{"id": "a1", "api_key": "sk-account", "enabled": true, "label": "Key 1"}]
    });
    if let (Some(target), Some(extra)) = (base.as_object_mut(), overrides.as_object()) {
        for (key, value) in extra {
            if !value.is_null() {
                target.insert(key.clone(), value.clone());
            }
        }
    }
    serde_json::from_value(base).expect("测试供应商可反序列化")
}

fn state_with(provider: GatewayProviderConfig, presets: Value, lang: Lang) -> AppState {
    let mut state = ready_state(lang);
    let mut config: wr_viewmodel::dto::config::AppConfig = serde_json::from_value(json!({
        "APIKEYS": [],
        "Providers": [serde_json::to_value(&provider).unwrap()],
        "proxy": { "presets": presets },
    }))
    .expect("测试配置可反序列化");
    config = normalize_config(config);
    state.config = ConfigKernel::ready(config);
    state
}

fn presets_json() -> Value {
    json!([
        {"id": "clash", "name": "Clash 本地", "password": "", "port": 7890, "server": "127.0.0.1", "username": ""},
        {"id": "corp", "name": "公司网关", "password": "secret", "port": 8080, "server": "gw.corp", "username": "u"}
    ])
}

fn open(provider: GatewayProviderConfig, presets: Value, lang: Lang) -> Harness<DesktopApp> {
    let state = state_with(provider, presets, lang);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness_sized(
        DesktopApp::for_harness_with_client(state, client),
        1280.0,
        1800.0,
        false,
    );
    h.app.ui_state.navigate(Route::Providers);
    h.frame();
    h.frame();
    h
}

fn click_named(h: &mut Harness<DesktopApp>, role: Role, name: &str) {
    let element = h
        .all(role)
        .into_iter()
        .find(|element| element.name() == Some(name))
        .unwrap_or_else(|| {
            let names: Vec<String> = h
                .all(role)
                .iter()
                .filter_map(|element| element.name().map(str::to_owned))
                .collect();
            panic!("找不到 {role:?} {name}，现有={names:?}")
        });
    h.click_at(element.center());
}

fn choose_option(h: &mut Harness<DesktopApp>, combo: &str, option: &str) {
    h.click(Role::ComboBox, combo);
    h.click(Role::ListBoxOption, option);
    h.frame();
}

fn fill_input(h: &mut Harness<DesktopApp>, name: &str, value: &str) {
    h.click(Role::TextInput, name);
    h.shortcut(Shortcut::command('a'));
    if value.is_empty() {
        h.key(cpui::Key::Backspace);
    } else {
        h.type_text(value);
    }
    h.frame();
}

fn has_text(h: &Harness<DesktopApp>, needle: &str) -> bool {
    support::labels(h)
        .iter()
        .any(|label| label.contains(needle))
        || h.all(Role::Status)
            .iter()
            .any(|element| element.name().is_some_and(|name| name.contains(needle)))
        || h.all(Role::Alert).iter().any(|element| {
            element.name().is_some_and(|name| name.contains(needle))
                || element
                    .node
                    .value()
                    .is_some_and(|value| value.contains(needle))
        })
}

fn saved_provider(h: &Harness<DesktopApp>) -> GatewayProviderConfig {
    h.app
        .state
        .config
        .saved()
        .and_then(|config| config.providers.first().cloned())
        .expect("已保存供应商存在")
}

fn expand_advanced(h: &mut Harness<DesktopApp>) {
    click_named(h, Role::Button, "Advanced settings");
    h.frame();
}

// ---------------------------------------------------------------------------
// 折叠区与摘要（advanced-settings 5 项）
// ---------------------------------------------------------------------------

#[test]
fn advanced_collapsed_by_default_with_summary_line() {
    let mut h = open(
        make_provider(json!({
            "proxy": {"mode": "direct"},
            "headers": {"X-A": "1", "X-B": "2"}
        })),
        presets_json(),
        Lang::En,
    );
    assert!(h.find(Role::Button, "Advanced settings").is_some());
    // 收起态摘要只列非默认项；字段内容不渲染。
    assert!(has_text(&h, "Proxy Direct connection · Headers ×2"));
    assert!(h.find(Role::ComboBox, "Network proxy").is_none());
    // 展开后显示三个字段。
    expand_advanced(&mut h);
    assert!(h.find(Role::ComboBox, "Network proxy").is_some());
    assert!(h.find(Role::ComboBox, "Client fingerprint").is_some());
    assert!(has_text(&h, "Custom request headers"));
    // 再次点击收起。
    click_named(&mut h, Role::Button, "Advanced settings");
    h.frame();
    assert!(h.find(Role::ComboBox, "Network proxy").is_none());
}

#[test]
fn advanced_defaults_show_no_summary_and_empty_headers_state() {
    let mut h = open(make_provider(json!({})), presets_json(), Lang::En);
    expand_advanced(&mut h);
    assert!(has_text(&h, "No custom headers yet."));
    // 说明只在问号浮窗里，不占正文。
    assert!(!has_text(
        &h,
        "Follow the global default, or choose a dedicated proxy for this provider."
    ));
}

// ---------------------------------------------------------------------------
// 网络代理字段（proxy-field 8 项）
// ---------------------------------------------------------------------------

#[test]
fn proxy_field_three_modes_and_frozen_preset_select() {
    let mut h = open(make_provider(json!({})), presets_json(), Lang::En);
    expand_advanced(&mut h);
    let combo = h.get(Role::ComboBox, "Network proxy");
    assert_eq!(combo.node.value(), Some("Follow global default"));
    // 两个选择框恒显示：非自定义档位时预设框冻结并显示占位。
    let preset = h.get(Role::ComboBox, "Custom proxies");
    assert!(preset.node.is_disabled());
    assert_eq!(preset.node.value(), Some("No proxy preset selected"));
}

#[test]
fn proxy_preset_options_show_name_and_address_without_secrets() {
    let mut h = open(
        make_provider(json!({"proxy": {"mode": "preset", "presetId": "clash"}})),
        presets_json(),
        Lang::En,
    );
    expand_advanced(&mut h);
    let preset = h.get(Role::ComboBox, "Custom proxies");
    assert!(!preset.node.is_disabled());
    h.click(Role::ComboBox, "Custom proxies");
    let options: Vec<String> = h
        .all(Role::ListBoxOption)
        .iter()
        .filter_map(|option| option.name().map(str::to_owned))
        .collect();
    assert!(
        options.contains(&"Clash 本地 (127.0.0.1:7890)".to_owned()),
        "options={options:?}"
    );
    assert!(options.contains(&"公司网关 (gw.corp:8080)".to_owned()));
    // 决策 #10：凭据不得出现在展示面。
    assert!(
        !h.all(Role::ListBoxOption)
            .iter()
            .any(|option| option.name().is_some_and(|name| name.contains("secret")))
    );
    h.key(cpui::Key::Escape);
    h.frame();
}

#[test]
fn proxy_direct_and_inherit_write_and_strip_key() {
    let mut h = open(make_provider(json!({})), presets_json(), Lang::En);
    expand_advanced(&mut h);
    choose_option(&mut h, "Network proxy", "Direct connection");
    h.frame();
    assert_eq!(saved_provider(&h).proxy, Some(json!({"mode": "direct"})));
    choose_option(&mut h, "Network proxy", "Follow global default");
    h.frame();
    assert_eq!(saved_provider(&h).proxy, None);
}

#[test]
fn proxy_preset_mode_auto_selects_first_preset_and_saves() {
    let mut h = open(make_provider(json!({})), presets_json(), Lang::En);
    expand_advanced(&mut h);
    choose_option(&mut h, "Network proxy", "Use a custom proxy");
    h.frame();
    // 切到自定义代理时默认选中第一个预设（省一次点击）。
    assert_eq!(
        saved_provider(&h).proxy,
        Some(json!({"mode": "preset", "presetId": "clash"}))
    );
    // 改为第二个预设。
    choose_option(&mut h, "Custom proxies", "公司网关 (gw.corp:8080)");
    assert_eq!(
        saved_provider(&h).proxy,
        Some(json!({"mode": "preset", "presetId": "corp"}))
    );
}

#[test]
fn proxy_empty_presets_shows_guidance_and_opens_settings() {
    let mut h = open(make_provider(json!({})), json!([]), Lang::En);
    expand_advanced(&mut h);
    choose_option(&mut h, "Network proxy", "Use a custom proxy");
    h.frame();
    assert!(has_text(&h, "No custom proxies yet."));
    // 未选到合法覆盖 → 不写 proxy。
    assert_eq!(saved_provider(&h).proxy, None);
    click_named(&mut h, Role::Button, "Configure proxies in Settings");
    h.frame();
    assert_eq!(h.app.ui_state.route, Route::Settings(SettingsPage::Network));
}

#[test]
fn proxy_dangling_preset_reference_falls_back_without_rewriting() {
    let mut h = open(
        make_provider(json!({"proxy": {"mode": "preset", "presetId": "gone"}})),
        presets_json(),
        Lang::En,
    );
    expand_advanced(&mut h);
    // 悬空引用归一为跟随全局（显示回退），不主动写配置。
    assert_eq!(
        h.get(Role::ComboBox, "Network proxy").node.value(),
        Some("Follow global default")
    );
    assert_eq!(
        saved_provider(&h).proxy,
        Some(json!({"mode": "preset", "presetId": "gone"}))
    );
}

// ---------------------------------------------------------------------------
// 客户端指纹字段
// ---------------------------------------------------------------------------

#[test]
fn fingerprint_field_options_labels_and_mode_transitions() {
    let mut h = open(make_provider(json!({})), presets_json(), Lang::En);
    expand_advanced(&mut h);
    let combo = h.get(Role::ComboBox, "Client fingerprint");
    assert_eq!(combo.node.value(), Some("Off"));
    assert!(
        h.get(Role::ComboBox, "Fingerprint presets")
            .node
            .is_disabled()
    );
    h.click(Role::ComboBox, "Client fingerprint");
    let options: Vec<String> = h
        .all(Role::ListBoxOption)
        .iter()
        .filter_map(|option| option.name().map(str::to_owned))
        .collect();
    assert_eq!(
        options,
        vec![
            "Off".to_owned(),
            "Pass through client identity".to_owned(),
            "Built-in preset".to_owned()
        ]
    );
    h.click(Role::ListBoxOption, "Built-in preset");
    h.frame();
    // 进入预设档位自动选中第一个内置预设；下拉选项标明支持端点、全部可选。
    assert_eq!(
        saved_provider(&h).client_fingerprint,
        Some(json!({"mode": "preset", "presetId": "zcode"}))
    );
    h.click(Role::ComboBox, "Fingerprint presets");
    let labels: Vec<String> = h
        .all(Role::ListBoxOption)
        .iter()
        .filter_map(|option| option.name().map(str::to_owned))
        .collect();
    assert!(
        labels.contains(&"ZCode (Supports Anthropic / OpenAI Chat / Responses)".to_owned()),
        "labels={labels:?}"
    );
    assert!(labels.contains(&"Claude Code (Supports Anthropic)".to_owned()));
    assert!(
        h.all(Role::ListBoxOption)
            .iter()
            .all(|option| !option.node.is_disabled()),
        "内置预设不按协议禁选（运行时按线格式跳过注入）"
    );
    h.click(Role::ListBoxOption, "Claude Code (Supports Anthropic)");
    h.frame();
    assert_eq!(
        saved_provider(&h).client_fingerprint,
        Some(json!({"mode": "preset", "presetId": "claude-code"}))
    );
    choose_option(&mut h, "Client fingerprint", "Pass through client identity");
    assert_eq!(
        saved_provider(&h).client_fingerprint,
        Some(json!({"mode": "passthrough"}))
    );
    choose_option(&mut h, "Client fingerprint", "Off");
    assert_eq!(saved_provider(&h).client_fingerprint, None);
}

// ---------------------------------------------------------------------------
// 自定义请求头（U3）
// ---------------------------------------------------------------------------

#[test]
fn headers_editor_add_blur_commit_and_remove() {
    let mut h = open(make_provider(json!({})), presets_json(), Lang::En);
    expand_advanced(&mut h);
    assert!(has_text(&h, "No custom headers yet."));
    click_named(&mut h, Role::Button, "Add header");
    h.frame();
    assert!(h.find(Role::TextInput, "Header name").is_some());
    assert!(h.find(Role::TextInput, "Header value").is_some());
    fill_input(&mut h, "Header name", "  User-Agent  ");
    fill_input(&mut h, "Header value", "WRouter/test");
    // 失焦提交（Tab 让焦点离开输入框）：键 trim、值不 trim。
    h.key(cpui::Key::Tab);
    h.frame();
    h.frame();
    assert_eq!(
        saved_provider(&h).headers,
        Some(json!({"User-Agent": "WRouter/test"}))
    );
    // 提交后行 id 稳定：输入行不被重建，值仍在。
    let names: Vec<String> = h
        .all(Role::TextInput)
        .iter()
        .filter_map(|input| input.node.value().map(str::to_owned))
        .collect();
    assert!(
        names.iter().any(|value| value.trim() == "User-Agent"),
        "values={names:?}"
    );
    assert!(names.contains(&"WRouter/test".to_owned()));
    // 删除唯一行 → headers 摘键。
    click_named(&mut h, Role::Button, "Remove User-Agent");
    h.frame();
    h.frame();
    assert_eq!(saved_provider(&h).headers, None);
    assert!(has_text(&h, "No custom headers yet."));
}

#[test]
fn headers_editor_duplicate_key_shows_inline_hint_and_first_row_wins() {
    let mut h = open(
        make_provider(json!({"headers": {"X-Test": "1"}})),
        presets_json(),
        Lang::En,
    );
    expand_advanced(&mut h);
    // 追加一个同名（大小写不同）的请求头。
    click_named(&mut h, Role::Button, "Add header");
    h.frame();
    let name_inputs: Vec<cpui_test::Element> = h
        .all(Role::TextInput)
        .into_iter()
        .filter(|input| input.name() == Some("Header name"))
        .collect();
    assert_eq!(name_inputs.len(), 2);
    // 第二个名称输入（新增空行）。
    h.click_at(name_inputs[1].center());
    h.shortcut(Shortcut::command('a'));
    h.type_text("x-test");
    h.frame();
    h.key(cpui::Key::Tab);
    h.frame();
    h.frame();
    // U3：同名就地提示，落库首行胜出（重复行被忽略）。
    assert!(has_text(&h, "Duplicate header name."));
    assert_eq!(saved_provider(&h).headers, Some(json!({"X-Test": "1"})));
    // 修改重复行的值不影响首行。
    let values: Vec<cpui_test::Element> = h
        .all(Role::TextInput)
        .into_iter()
        .filter(|input| input.name() == Some("Header value"))
        .collect();
    h.click_at(values.last().unwrap().center());
    h.type_text("2");
    h.frame();
    h.key(cpui::Key::Tab);
    h.frame();
    h.frame();
    assert_eq!(saved_provider(&h).headers, Some(json!({"X-Test": "1"})));
}
