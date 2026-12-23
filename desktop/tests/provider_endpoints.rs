//! P6 端点表（L3，移植 `provider-endpoints.test.tsx` 22 项）：
//! 聊天 / 决策分组、Base/Full 模式、地址编辑与清空、模型范围弹窗、
//! 设为默认二次确认、Interactions 规则与协议检测。

mod support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpui::Shortcut;
use cpui_test::{Element, Harness, Role};
use serde_json::{Value, json};
use wr_viewmodel::config::normalize_config;
use wr_viewmodel::dto::providers::{
    GatewayProviderConfig, GatewayProviderEndpointDetectionResult, ProviderEndpointProtocol as Wire,
};
use wr_viewmodel::provider_endpoints::provider_endpoint_descriptor;

use support::{FakeClient, FakeRpc, client_for, harness, ready_state, shared_rpc};
use wrouter_desktop::app::{AppState, DesktopApp};
use wrouter_desktop::features::config::ConfigKernel;
use wrouter_desktop::features::providers::endpoints::detection_title;
use wrouter_desktop::features::shell::Route;
use wrouter_desktop::ui::i18n::Lang;

fn make_provider(overrides: Value) -> GatewayProviderConfig {
    let mut base = json!({
        "id": "p1",
        "name": "Alpha",
        "type": "openai_chat_completions",
        "api_base_url": "https://host.test/v1",
        "models": ["m1", "m2"],
        "enabled": true,
        "accounts": [{"id": "a1", "api_key": "sk-account", "enabled": true}]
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

fn state_with(provider: GatewayProviderConfig, lang: Lang) -> AppState {
    let mut state = ready_state(lang);
    let mut config = support::sample_config();
    config.api_keys = Vec::new();
    config.providers = vec![provider];
    state.config = ConfigKernel::ready(normalize_config(config));
    state
}

struct Open {
    h: Harness<DesktopApp>,
    rpc: Arc<Mutex<FakeRpc>>,
    client: Arc<FakeClient>,
}

fn open(provider: GatewayProviderConfig, lang: Lang) -> Open {
    let state = state_with(provider, lang);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client.clone()));
    h.app.ui_state.navigate(Route::Providers);
    h.frame();
    h.frame();
    Open { h, rpc, client }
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

fn row_element(
    h: &Harness<DesktopApp>,
    row_label: &str,
    role: Role,
    name: &str,
) -> Option<Element> {
    let label = h
        .all(Role::Label)
        .into_iter()
        .find(|element| element.name() == Some(row_label))?;
    let y = label.center().1;
    h.all(role)
        .into_iter()
        .find(|element| element.name() == Some(name) && (element.center().1 - y).abs() < 16.0)
}

fn click_in_row(h: &mut Harness<DesktopApp>, row_label: &str, role: Role, name: &str) {
    let element = row_element(h, row_label, role, name)
        .unwrap_or_else(|| panic!("在行 {row_label} 找不到 {role:?} {name}"));
    h.click_at(element.center());
}

fn fill_input(h: &mut Harness<DesktopApp>, name: &str, value: &str) {
    h.click(Role::TextInput, name);
    h.shortcut(Shortcut::command('a'));
    if value.is_empty() {
        h.key(cpui::Key::Backspace);
    } else {
        h.type_text(value);
    }
}

fn labels(h: &Harness<DesktopApp>) -> Vec<String> {
    support::labels(h)
}

fn has_label(h: &Harness<DesktopApp>, needle: &str) -> bool {
    labels(h).iter().any(|label| label.contains(needle))
}

fn has_text(h: &Harness<DesktopApp>, needle: &str) -> bool {
    has_label(h, needle)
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

fn is_toggled(element: &Element) -> bool {
    matches!(element.node.toggled(), Some(cpui::accesskit::Toggled::True))
}

fn saved_provider(h: &Harness<DesktopApp>) -> GatewayProviderConfig {
    h.app
        .state
        .config
        .saved()
        .and_then(|config| config.providers.first().cloned())
        .expect("已保存供应商存在")
}

fn detect_calls(client: &FakeClient) -> usize {
    client
        .methods()
        .into_iter()
        .filter(|method| {
            *method == wrouter_desktop::client::management::ApiMethod::DetectProviderEndpoints
        })
        .count()
}

// ---------------------------------------------------------------------------
// 聊天 / 决策分组（5 项）
// ---------------------------------------------------------------------------

#[test]
fn default_shows_chat_tab_with_five_rows() {
    let o = open(
        make_provider(json!({
            "endpoints": {
                "gemini_generate_content": {"api_base_url": "https://gemini.test/v1beta", "urlMode": "base"},
                "openai_decisions": {"api_base_url": "https://example.test/decisions", "models": ["m1"], "urlMode": "base"}
            }
        })),
        Lang::En,
    );
    let h = &o.h;
    let chat = h.get(Role::RadioButton, "Chat");
    assert!(is_toggled(&chat));
    let labels = labels(h);
    for expected in [
        "OpenAI Chat",
        "Responses",
        "Anthropic",
        "Gemini",
        "Gemini Interactions",
    ] {
        assert!(
            labels.iter().any(|label| label == expected),
            "缺 {expected}: {labels:?}"
        );
    }
    assert!(!labels.iter().any(|label| label == "OpenAI Decisions"));
    assert_eq!(
        h.all(Role::Button)
            .iter()
            .filter(|b| b.name() == Some("Base"))
            .count(),
        5
    );
}

#[test]
fn switching_tab_keeps_rows_and_adds_no_description_line() {
    let o = open(
        make_provider(json!({
            "endpoints": {
                "openai_decisions": {"api_base_url": "https://example.test/decisions", "models": ["m1"], "urlMode": "base"}
            }
        })),
        Lang::En,
    );
    let mut h = o.h;
    click_named(&mut h, Role::RadioButton, "Decision");
    h.frame();
    assert!(has_label(&h, "OpenAI Decisions"));
    assert!(has_label(&h, "System One"));
    assert!(!has_text(
        &h,
        "Decision endpoints do not participate in default routing or model wire binding."
    ));
}

#[test]
fn decision_tab_lists_configured_endpoints_without_set_as_default() {
    let o = open(
        make_provider(json!({
            "endpoints": {
                "openai_decisions": {"api_base_url": "https://example.test/decisions", "models": ["m1"], "urlMode": "base"},
                "systemone": {"api_base_url": "https://example.test/systemone", "models": ["m2"], "urlMode": "full"}
            }
        })),
        Lang::En,
    );
    let mut h = o.h;
    click_named(&mut h, Role::RadioButton, "Decision");
    h.frame();
    assert!(has_label(&h, "OpenAI Decisions"));
    assert!(has_label(&h, "System One"));
    assert!(
        !labels(&h).iter().any(|label| label == "Default"),
        "决策 Tab 不显示 Default 徽标"
    );
    click_in_row(&mut h, "OpenAI Decisions", Role::Button, "Endpoint actions");
    h.frame();
    assert!(h.find(Role::MenuItem, "Edit endpoint address").is_some());
    assert!(h.find(Role::MenuItem, "Model scope").is_some());
    assert!(
        h.find(Role::MenuItem, "Detect decision endpoints")
            .is_some()
    );
    assert!(h.find(Role::MenuItem, "Set as default").is_none());
}

#[test]
fn endpoint_actions_menu_has_no_remove_option() {
    let o = open(
        make_provider(json!({
            "endpoints": {
                "openai_decisions": {"api_base_url": "https://example.test/decisions", "models": ["m1"], "urlMode": "base"}
            }
        })),
        Lang::En,
    );
    let mut h = o.h;
    click_named(&mut h, Role::RadioButton, "Decision");
    h.frame();
    click_in_row(&mut h, "OpenAI Decisions", Role::Button, "Endpoint actions");
    h.frame();
    assert!(h.find(Role::MenuItem, "Remove endpoint").is_none());
    assert!(
        !labels(&h)
            .iter()
            .any(|label| label.contains("Remove endpoint"))
    );
}

#[test]
fn all_supported_endpoints_are_listed_without_add_menu() {
    let o = open(make_provider(json!({})), Lang::En);
    let mut h = o.h;
    assert!(!has_text(&h, "Add chat endpoint"));
    assert!(!has_text(&h, "Add decision endpoint"));
    let chat_rows = labels(&h)
        .iter()
        .filter(|label| {
            matches!(
                label.as_str(),
                "OpenAI Chat" | "Responses" | "Anthropic" | "Gemini" | "Gemini Interactions"
            )
        })
        .count();
    assert_eq!(chat_rows, 5);
    click_named(&mut h, Role::RadioButton, "Decision");
    h.frame();
    assert!(has_label(&h, "OpenAI Decisions"));
    assert!(has_label(&h, "System One"));
    assert!(!labels(&h).iter().any(|label| label == "Gemini"));
}

// ---------------------------------------------------------------------------
// URL 模式与地址编辑（7 项）
// ---------------------------------------------------------------------------

#[test]
fn base_full_control_sits_between_type_and_address() {
    let o = open(
        make_provider(json!({
            "endpoints": {
                "openai_responses": {"api_base_url": "https://example.test/v1", "urlMode": "base"}
            }
        })),
        Lang::En,
    );
    let h = &o.h;
    let label = row_element(h, "Responses", Role::Label, "Responses").expect("行标签");
    let base = row_element(h, "Responses", Role::Button, "Base").expect("Base 模式");
    let full = row_element(h, "Responses", Role::Button, "Full").expect("Full 模式");
    let address = row_element(h, "Responses", Role::Button, "Endpoint address").expect("地址");
    assert!(label.center().0 < base.center().0);
    assert!(base.center().0 < address.center().0);
    assert!(full.center().0 > base.center().0);
    assert_eq!(label.node.value(), Some("Responses"));
}

#[test]
fn endpoint_edit_exits_when_clicking_blank_area() {
    let mut o = open(make_provider(json!({})), Lang::En);
    let h = &mut o.h;
    click_named(h, Role::Button, "Default endpoint address");
    h.frame();
    assert!(
        h.find(Role::TextInput, "Default endpoint address")
            .is_some()
    );
    let blank = h.find(Role::Label, "Model endpoints").expect("端点标题");
    h.click_at(blank.center());
    h.frame();
    h.frame();
    assert!(
        h.app.ui_state.providers.editing_endpoint.is_none(),
        "点击空白区域应退出端点编辑态"
    );
    assert!(
        h.find(Role::Button, "Default endpoint address").is_some(),
        "退出编辑后恢复地址显示"
    );
}

#[test]
fn main_and_attached_endpoints_can_be_cleared_and_empty_slot_is_dropped() {
    let o = open(
        make_provider(json!({
            "endpoints": {
                "gemini_generate_content": {"api_base_url": "https://gemini.test/v1beta", "urlMode": "base"}
            }
        })),
        Lang::En,
    );
    let mut h = o.h;

    // 主端点可清空。
    click_named(&mut h, Role::Button, "Default endpoint address");
    h.frame();
    fill_input(&mut h, "Default endpoint address", "");
    click_named(&mut h, Role::Button, "Save endpoint");
    h.frame();
    h.frame();
    assert_eq!(saved_provider(&h).api_base_url.as_deref(), Some(""));

    // 附加端点清空后空槽位不落库（只剩空映射 → 摘键）。
    click_in_row(&mut h, "Gemini", Role::Button, "Endpoint address");
    h.frame();
    fill_input(&mut h, "Endpoint address", "");
    click_named(&mut h, Role::Button, "Save endpoint");
    h.frame();
    h.frame();
    assert_eq!(saved_provider(&h).endpoints, None);
}

#[test]
fn empty_default_endpoint_disables_chat_detection() {
    let o = open(make_provider(json!({"api_base_url": ""})), Lang::En);
    let button = o.h.get(Role::Button, "Detect chat protocols");
    assert!(button.node.is_disabled());
}

#[test]
fn gemini_row_shows_disabled_base_full_control() {
    let o = open(
        make_provider(json!({
            "endpoints": {
                "gemini_generate_content": {"api_base_url": "https://gemini.test/v1beta", "models": ["m1"], "urlMode": "full"}
            }
        })),
        Lang::En,
    );
    let mut h = o.h;
    assert!(has_label(&h, "Base compatibility"));
    let base = row_element(&h, "Gemini", Role::Button, "Base").expect("Base");
    let full = row_element(&h, "Gemini", Role::Button, "Full").expect("Full");
    assert!(base.node.is_disabled());
    assert!(full.node.is_disabled());
    // 禁用时点击不触发保存（P7 起打开详情会自动为存量密钥补默认名，故对比点击前后增量）。
    let saves_before = o
        .client
        .count(wrouter_desktop::client::management::ApiMethod::SaveConfig);
    h.click_at(full.center());
    h.frame();
    assert_eq!(
        o.client
            .count(wrouter_desktop::client::management::ApiMethod::SaveConfig),
        saves_before
    );
}

#[test]
fn model_scope_dialog_writes_whitelist_atomically() {
    let o = open(
        make_provider(json!({
            "modelWires": {"m1": "gemini_generate_content", "m2": "gemini_generate_content"},
            "endpoints": {
                "gemini_generate_content": {"api_base_url": "https://gemini.test/v1beta", "models": ["m1", "m2"], "urlMode": "base"}
            }
        })),
        Lang::En,
    );
    let mut h = o.h;
    click_in_row(&mut h, "Gemini", Role::Button, "2 models");
    h.frame();
    assert!(h.find(Role::Dialog, "Model scope - Gemini").is_some());
    h.click(Role::CheckBox, "m1");
    h.frame();
    assert!(has_text(&h, "Endpoint model scope conflicts with bindings"));
    click_named(&mut h, Role::Button, "Save");
    h.frame();
    h.frame();
    let saved = saved_provider(&h);
    assert_eq!(
        saved.endpoints.as_ref().unwrap()["gemini_generate_content"]["models"],
        json!(["m2"])
    );
    assert_eq!(
        saved.model_wires,
        Some(json!({"m2": "gemini_generate_content"}))
    );
}

#[test]
fn decision_scope_dialog_reports_conflict_by_decision_bindings() {
    let o = open(
        make_provider(json!({
            "decisionModelWires": {"m1": "openai_decisions", "m2": "openai_decisions"},
            "endpoints": {
                "openai_decisions": {"api_base_url": "https://example.test/decisions", "models": ["m1", "m2"], "urlMode": "base"}
            }
        })),
        Lang::En,
    );
    let mut h = o.h;
    click_named(&mut h, Role::RadioButton, "Decision");
    h.frame();
    click_in_row(&mut h, "OpenAI Decisions", Role::Button, "2 models");
    h.frame();
    assert!(
        h.find(Role::Dialog, "Model scope - OpenAI Decisions")
            .is_some()
    );
    h.click(Role::CheckBox, "m1");
    h.frame();
    assert!(has_text(&h, "Endpoint model scope conflicts with bindings"));
    click_named(&mut h, Role::Button, "Save");
    h.frame();
    h.frame();
    let saved = saved_provider(&h);
    assert_eq!(
        saved.endpoints.as_ref().unwrap()["openai_decisions"]["models"],
        json!(["m2"])
    );
    assert_eq!(
        saved.decision_model_wires,
        Some(json!({"m2": "openai_decisions"}))
    );
}

#[test]
fn new_decision_endpoint_defaults_to_all_models_and_saves() {
    let o = open(make_provider(json!({})), Lang::En);
    let mut h = o.h;
    click_named(&mut h, Role::RadioButton, "Decision");
    h.frame();
    click_in_row(&mut h, "OpenAI Decisions", Role::Button, "Endpoint address");
    h.frame();
    fill_input(&mut h, "Endpoint address", "https://example.test/decisions");
    click_named(&mut h, Role::Button, "Save endpoint");
    h.frame();
    assert!(
        h.find(Role::Dialog, "Model scope - OpenAI Decisions")
            .is_some()
    );
    let all = h.get(Role::CheckBox, "All models");
    assert!(is_toggled(&all), "新建决策端点默认全部模型");
    assert!(!h.get(Role::Button, "Save").node.is_disabled());
    click_named(&mut h, Role::Button, "Save");
    h.frame();
    h.frame();
    let saved = saved_provider(&h);
    let endpoint = saved
        .endpoints
        .as_ref()
        .and_then(|map| map.get("openai_decisions"))
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        endpoint,
        json!({"api_base_url": "https://example.test/decisions", "urlMode": "base"})
    );
    assert!(!endpoint.as_object().unwrap().contains_key("models"));
}

#[test]
fn provider_without_models_can_save_unrestricted_decision_endpoint() {
    let o = open(make_provider(json!({"models": []})), Lang::En);
    let mut h = o.h;
    click_named(&mut h, Role::RadioButton, "Decision");
    h.frame();
    click_in_row(&mut h, "OpenAI Decisions", Role::Button, "Endpoint address");
    h.frame();
    fill_input(&mut h, "Endpoint address", "https://example.test/decisions");
    click_named(&mut h, Role::Button, "Save endpoint");
    h.frame();
    assert!(
        h.find(Role::Dialog, "Model scope - OpenAI Decisions")
            .is_some()
    );
    assert!(has_text(&h, "No models configured"));
    assert!(!h.get(Role::Button, "Save").node.is_disabled());
    click_named(&mut h, Role::Button, "Save");
    h.frame();
    h.frame();
    let saved = saved_provider(&h);
    assert_eq!(
        saved
            .endpoints
            .as_ref()
            .and_then(|map| map.get("openai_decisions")),
        Some(&json!({"api_base_url": "https://example.test/decisions", "urlMode": "base"}))
    );
}

// ---------------------------------------------------------------------------
// 菜单与设为默认 / Interactions（4 项）
// ---------------------------------------------------------------------------

#[test]
fn chat_menu_unifies_items_and_default_promotion_asks_confirmation() {
    let o = open(
        make_provider(json!({
            "endpoints": {
                "gemini_generate_content": {"api_base_url": "https://gemini.test/v1beta", "models": ["m1"], "urlMode": "base"}
            }
        })),
        Lang::En,
    );
    let mut h = o.h;
    click_named(&mut h, Role::Button, "Endpoint actions");
    h.frame();
    assert!(h.find(Role::MenuItem, "Edit endpoint address").is_some());
    let scope = h.get(Role::MenuItem, "Model scope");
    let default = h.get(Role::MenuItem, "Set as default");
    assert!(scope.node.is_disabled());
    assert!(default.node.is_disabled());
    // 关闭默认行菜单（Esc），打开 Gemini 行菜单。
    h.key(cpui::Key::Escape);
    h.frame();
    click_in_row(&mut h, "Gemini", Role::Button, "Endpoint actions");
    h.frame();
    let scope = h
        .all(Role::MenuItem)
        .into_iter()
        .find(|item| item.name() == Some("Model scope"))
        .expect("Model scope");
    let default = h
        .all(Role::MenuItem)
        .into_iter()
        .find(|item| item.name() == Some("Set as default"))
        .expect("Set as default");
    assert!(!scope.node.is_disabled());
    assert!(!default.node.is_disabled());
    h.click_at(default.center());
    h.frame();
    assert!(h.find(Role::Dialog, "Set as default").is_some());
    assert!(has_text(&h, "Promoting endpoint drops model scope"));
    assert_eq!(
        saved_provider(&h).provider_type.as_deref(),
        Some("openai_chat_completions"),
        "确认前不提升"
    );
    click_named(&mut h, Role::Button, "Confirm");
    h.frame();
    h.frame();
    let saved = saved_provider(&h);
    assert_eq!(
        saved.provider_type.as_deref(),
        Some("gemini_generate_content")
    );
    assert_eq!(
        saved.api_base_url.as_deref(),
        Some("https://gemini.test/v1beta")
    );
}

#[test]
fn interactions_default_endpoint_is_editable_with_full_mode() {
    let o = open(
        make_provider(json!({
            "type": "gemini_interactions",
            "protocol": "gemini",
            "api_base_url": "https://host/v1/interactions?alt=sse",
            "urlMode": "full"
        })),
        Lang::En,
    );
    let mut h = o.h;
    assert!(!has_text(&h, "Legacy Gemini provider type is read-only"));
    let address = h.get(Role::Button, "Default endpoint address");
    assert!(!address.node.is_disabled());
    let full = row_element(&h, "Gemini Interactions", Role::Button, "Full").expect("Full");
    assert!(!full.node.is_disabled());
    click_named(&mut h, Role::Button, "Default endpoint address");
    h.frame();
    fill_input(
        &mut h,
        "Default endpoint address",
        "https://host/v1/interactions?alt=sse&x=1",
    );
    click_named(&mut h, Role::Button, "Save endpoint");
    h.frame();
    h.frame();
    assert_eq!(
        saved_provider(&h).api_base_url.as_deref(),
        Some("https://host/v1/interactions?alt=sse&x=1")
    );
}

#[test]
fn interactions_base_to_full_appends_interactions_segment() {
    let o = open(
        make_provider(json!({
            "endpoints": {
                "gemini_interactions": {"api_base_url": "https://host.test/v1beta", "urlMode": "base"}
            }
        })),
        Lang::En,
    );
    let mut h = o.h;
    click_in_row(&mut h, "Gemini Interactions", Role::Button, "Full");
    h.frame();
    h.frame();
    let saved = saved_provider(&h);
    assert_eq!(
        saved
            .endpoints
            .as_ref()
            .and_then(|map| map.get("gemini_interactions")),
        Some(&json!({"api_base_url": "https://host.test/v1beta/interactions", "urlMode": "full"}))
    );
}

#[test]
fn interactions_full_invalid_path_shows_toast_and_does_not_write() {
    let o = open(
        make_provider(json!({
            "endpoints": {
                "gemini_interactions": {"api_base_url": "https://host.test/v1/interactions?x=1", "urlMode": "full"}
            }
        })),
        Lang::En,
    );
    let mut h = o.h;
    click_in_row(
        &mut h,
        "Gemini Interactions",
        Role::Button,
        "Endpoint address",
    );
    h.frame();
    fill_input(&mut h, "Endpoint address", "https://host.test/v1/other?x=1");
    click_named(&mut h, Role::Button, "Save endpoint");
    h.frame();
    h.frame();
    assert!(has_text(
        &h,
        "Gemini Interactions Full URL must end with /interactions."
    ));
    assert_eq!(
        saved_provider(&h)
            .endpoints
            .as_ref()
            .and_then(|map| map.get("gemini_interactions")),
        Some(&json!({"api_base_url": "https://host.test/v1/interactions?x=1", "urlMode": "full"}))
    );
}

// ---------------------------------------------------------------------------
// 聊天 / 决策检测（5 项）
// ---------------------------------------------------------------------------

fn detection_report() -> Value {
    json!({
        "results": [
            {
                "baseUrl": "https://host.test/v1",
                "detectedAt": 1766000000000.0_f64,
                "durationMs": 120.0,
                "endpoint": "https://host.test/v1/chat/completions",
                "message": "ok",
                "model": "m1",
                "ok": true,
                "status": 200,
                "urlMode": "base",
                "wire": "openai_chat_completions"
            },
            {
                "baseUrl": "https://host.test/v1",
                "detectedAt": 1766000000000.0_f64,
                "durationMs": 80.0,
                "endpoint": "https://host.test/v1/responses",
                "message": "",
                "model": "m1",
                "ok": false,
                "status": 404,
                "urlMode": "base",
                "wire": "openai_responses"
            }
        ]
    })
}

#[test]
fn detect_button_sits_at_right_next_to_speed_button() {
    let opened = open(make_provider(json!({})), Lang::En);
    let h = &opened.h;
    let detect = h.get(Role::Button, "Detect chat protocols");
    let speed = h.get(Role::Button, "Manage & speed test");
    let gap = speed.rect().x - (detect.rect().x + detect.rect().w);
    assert!(
        (0.0..=12.0).contains(&gap),
        "检测按钮应紧挨右侧的测速按钮: detect={:?} speed={:?}",
        detect.rect(),
        speed.rect()
    );
}

#[test]
fn chat_detection_sends_kind_and_headers_and_shows_result_badge() {
    let mut o = open(
        make_provider(json!({"headers": {"x-custom": "yes"}})),
        Lang::En,
    );
    o.rpc.lock().unwrap().detect_report = detection_report();
    click_named(&mut o.h, Role::Button, "Detect chat protocols");
    o.h.frame();
    o.h.frame();
    assert!(o.h.find(Role::Dialog, "Detection results").is_some());
    let args = o
        .client
        .args(wrouter_desktop::client::management::ApiMethod::DetectProviderEndpoints);
    assert_eq!(args.len(), 1);
    let payload = &args[0][0];
    assert_eq!(payload["kind"], json!("chat"));
    assert_eq!(payload["apiKey"], json!("sk-account"));
    assert_eq!(payload["headers"], json!({"x-custom": "yes"}));
    assert_eq!(payload["baseUrl"], json!("https://host.test/v1"));
    assert!(has_text(&o.h, "1/2 Available"));
    assert!(o.h.find(Role::Button, "Apply and save").is_some());

    // 徽标悬停信息：含 Detected at / HTTP 200，不含 Detection time 字段名。
    let result =
        o.h.app
            .ui_state
            .providers
            .detection_for(Wire::OpenAiChatCompletions)
            .cloned()
            .expect("检测结果存在");
    assert!(result.ok);
    let title = detection_title(Lang::En, &result);
    assert!(title.starts_with("Detected at:"), "{title}");
    assert!(title.contains("HTTP 200"), "{title}");
    assert!(!title.contains("Detection time:"));
}

#[test]
fn decision_detection_sends_decision_endpoints_and_apply_keeps_models() {
    let mut o = open(
        make_provider(json!({
            "endpoints": {
                "openai_decisions": {"api_base_url": "https://old.test/decisions", "models": ["m1"], "urlMode": "base"}
            }
        })),
        Lang::En,
    );
    o.rpc.lock().unwrap().detect_report = json!({
        "results": [{
            "baseUrl": "https://decision.test/decisions",
            "detectedAt": 1766000000000.0_f64,
            "durationMs": 12.0,
            "endpoint": "https://decision.test/decisions",
            "model": "m1",
            "ok": true,
            "status": 200,
            "urlMode": "base",
            "wire": "openai_decisions"
        }]
    });
    click_named(&mut o.h, Role::RadioButton, "Decision");
    o.h.frame();
    click_named(&mut o.h, Role::Button, "Detect decision endpoints");
    o.h.frame();
    o.h.frame();
    assert!(o.h.find(Role::Dialog, "Detection results").is_some());
    let args = o
        .client
        .args(wrouter_desktop::client::management::ApiMethod::DetectProviderEndpoints);
    let payload = &args[0][0];
    assert_eq!(payload["kind"], json!("decision"));
    let endpoints = payload["endpoints"].as_array().cloned().unwrap_or_default();
    assert_eq!(endpoints.len(), 1);
    assert_eq!(endpoints[0]["wire"], json!("openai_decisions"));
    assert_eq!(endpoints[0]["models"], json!(["m1"]));
    assert_eq!(endpoints[0]["urlMode"], json!("base"));
    click_named(&mut o.h, Role::Button, "Apply and save");
    o.h.frame();
    o.h.frame();
    let saved = saved_provider(&o.h);
    assert_eq!(
        saved
            .endpoints
            .as_ref()
            .and_then(|map| map.get("openai_decisions")),
        Some(&json!({
            "api_base_url": "https://decision.test/decisions",
            "models": ["m1"],
            "urlMode": "base"
        }))
    );
    assert!(has_text(&o.h, "Endpoint applied and saved."));
}

#[test]
fn missing_api_key_skips_request_and_toasts() {
    let mut o = open(
        make_provider(json!({"accounts": [], "api_key": ""})),
        Lang::En,
    );
    click_named(&mut o.h, Role::Button, "Detect chat protocols");
    o.h.frame();
    o.h.frame();
    assert_eq!(detect_calls(&o.client), 0);
    assert!(has_text(
        &o.h,
        "Add at least one API key before detecting protocols."
    ));
}

#[test]
fn decision_endpoint_without_probe_model_skips_request() {
    let mut o = open(
        make_provider(json!({
            "models": [],
            "endpoints": {
                "openai_decisions": {"api_base_url": "https://old.test/decisions", "models": [], "urlMode": "base"}
            }
        })),
        Lang::En,
    );
    click_named(&mut o.h, Role::RadioButton, "Decision");
    o.h.frame();
    click_named(&mut o.h, Role::Button, "Detect decision endpoints");
    o.h.frame();
    o.h.frame();
    assert_eq!(detect_calls(&o.client), 0);
    assert!(has_text(
        &o.h,
        "No probe model available for decision endpoint."
    ));
}

#[test]
fn switching_tab_while_detecting_drops_stale_response() {
    let mut o = open(
        make_provider(json!({
            "endpoints": {
                "openai_decisions": {"api_base_url": "https://old.test/decisions", "models": ["m1"], "urlMode": "base"}
            }
        })),
        Lang::En,
    );
    // 手动发起一次聊天检测（不等待回包），随后切 Tab 并注入迟到结果。
    let DesktopApp {
        state, ui_state, ..
    } = &mut o.h.app;
    let request = ui_state
        .providers
        .start_detection(&state.config, "p1", None)
        .expect("可生成")
        .expect("有请求");
    assert!(ui_state.providers.detecting);
    o.h.frame();
    click_named(&mut o.h, Role::RadioButton, "Decision");
    o.h.frame();
    let result = GatewayProviderEndpointDetectionResult {
        base_url: "https://host.test/v1".to_owned(),
        model: Some("m1".to_owned()),
        ok: true,
        status: Some(200),
        url_mode: Some("base".to_owned()),
        wire: "openai_responses".to_owned(),
        ..Default::default()
    };
    o.h.app.ui_state.providers.apply_detection_report(
        &request.provider_id,
        request.seq,
        request.tab,
        Ok(vec![result]),
    );
    o.h.frame();
    assert!(o.h.find(Role::Dialog, "Detection results").is_none());
    assert!(!o.h.app.ui_state.providers.detection_dialog_open);

    // descriptor 表仍是唯一元数据源。
    assert!(provider_endpoint_descriptor(Wire::OpenAiChatCompletions).can_be_default);
}

#[test]
fn endpoint_address_hover_has_no_tooltip() {
    let mut h = open(make_provider(json!({})), Lang::En).h;
    let address = h.get(Role::Button, "Default endpoint address");
    let description = address.node.description().unwrap_or_default().to_owned();
    assert!(
        !description.contains("https://host.test/v1"),
        "端点地址不应携带地址浮窗：{description:?}"
    );
    let before = support::labels(&h);
    h.hover(Role::Button, "Default endpoint address");
    h.frame();
    h.advance(Duration::from_millis(400));
    let after = support::labels(&h);
    assert_eq!(before, after, "悬停端点地址不应出现地址信息浮窗：{after:?}");
}
