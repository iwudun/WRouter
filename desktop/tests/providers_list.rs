//! P6 供应商列表（L3，`providers-list` 2 项 + 列表 / 详情 / 删除流程）与
//! 缺陷回归 S2（名称缓冲）、S4（切换供应商无残留）、S5（保存回包后反馈）。

mod support;

use std::sync::Arc;
use std::time::Duration;

use cpui::Key;
use cpui_test::{Harness, Role};
use serde_json::{Value, json};
use wr_viewmodel::config::normalize_config;
use wr_viewmodel::dto::providers::GatewayProviderConfig;

use support::{FakeClient, client_for, harness, ready_state, shared_rpc};
use wrouter_desktop::app::{AppState, DesktopApp};
use wrouter_desktop::client::error::ManagementError;
use wrouter_desktop::client::management::ApiMethod;
use wrouter_desktop::features::config::ConfigKernel;
use wrouter_desktop::features::shell::{ModelManagementTab, Route};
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

fn state_with(providers: Vec<GatewayProviderConfig>, lang: Lang) -> AppState {
    let mut state = ready_state(lang);
    let mut config = support::sample_config();
    config.api_keys = Vec::new();
    config.providers = providers;
    state.config = ConfigKernel::ready(normalize_config(config));
    state
}

fn open(state: AppState) -> Harness<DesktopApp> {
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    open_with_client(state, client)
}

fn open_with_client(state: AppState, client: Arc<FakeClient>) -> Harness<DesktopApp> {
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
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

fn fill_input(h: &mut Harness<DesktopApp>, name: &str, value: &str) {
    h.click(Role::TextInput, name);
    h.shortcut(cpui::Shortcut::command('a'));
    h.type_text(value);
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

fn saved_providers(h: &Harness<DesktopApp>) -> Vec<GatewayProviderConfig> {
    h.app
        .state
        .config
        .saved()
        .map(|config| config.providers.clone())
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// providers-list 2 项：拖拽身份稳定（保存链路克隆对象后仍可排序）
// ---------------------------------------------------------------------------

#[test]
fn provider_identity_survives_cloned_save_roundtrip_and_reorders_twice() {
    let state = state_with(
        vec![
            make_provider(json!({"id": "p1", "name": "Alpha"})),
            make_provider(json!({"id": "p2", "name": "Beta"})),
            make_provider(json!({"id": "p3", "name": "Gamma"})),
        ],
        Lang::En,
    );
    let mut h = open(state);
    assert!(h.find(Role::Button, "Alpha · Enabled").is_some());
    assert!(h.find(Role::Button, "Gamma · Enabled").is_some());

    // 保存回包（克隆后的对象）替换草稿后，行身份仍按 id 稳定。
    let cloned = h.app.state.config.draft().cloned().expect("草稿存在");
    h.app.state.config.apply_server_config(cloned);
    h.frame();

    // 连续两次排序：第二次基于回包里的新对象/新顺序仍能提交。
    for order in [["p3", "p1", "p2"], ["p2", "p3", "p1"]] {
        let DesktopApp {
            state, ui_state, ..
        } = &mut h.app;
        let keys: Vec<String> = order.iter().map(|key| (*key).to_owned()).collect();
        assert!(
            ui_state
                .providers
                .reorder_providers(&mut state.config, &keys),
            "排序应被受理"
        );
        h.frame();
        h.frame();
    }
    let ids: Vec<String> = saved_providers(&h)
        .iter()
        .map(|provider| provider.id.clone().unwrap_or_default())
        .collect();
    assert_eq!(ids, vec!["p2", "p3", "p1"]);
    // 行按钮顺序与保存后的顺序一致。
    let row_names: Vec<String> = h
        .all(Role::Button)
        .iter()
        .filter_map(|button| button.name().map(str::to_owned))
        .filter(|name| name.ends_with(" · Enabled"))
        .collect();
    assert_eq!(
        row_names,
        vec!["Beta · Enabled", "Gamma · Enabled", "Alpha · Enabled"]
    );
}

#[test]
fn reorder_failure_rolls_back_order_and_shows_error() {
    let state = state_with(
        vec![
            make_provider(json!({"id": "p1", "name": "Alpha"})),
            make_provider(json!({"id": "p2", "name": "Beta"})),
        ],
        Lang::En,
    );
    let rpc = shared_rpc(&state);
    let shared = rpc.clone();
    let client = FakeClient::new(move |method, args| {
        if method == ApiMethod::SaveConfig {
            return Err(ManagementError::Rejected {
                method,
                reason: "保存被拒绝：boom".to_owned(),
            });
        }
        shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .handle(method, args)
    });
    let mut h = open_with_client(state, client);
    let DesktopApp {
        state, ui_state, ..
    } = &mut h.app;
    let keys = vec!["p2".to_owned(), "p1".to_owned()];
    assert!(
        ui_state
            .providers
            .reorder_providers(&mut state.config, &keys)
    );
    h.frame();
    h.frame();
    let draft_ids: Vec<String> = h
        .app
        .state
        .config
        .draft()
        .map(|config| {
            config
                .providers
                .iter()
                .map(|provider| provider.id.clone().unwrap_or_default())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(draft_ids, vec!["p1", "p2"], "保存失败顺序回滚");
    assert!(h.app.state.config.error().is_some());
    assert!(has_text(&h, "保存被拒绝：boom"));
}

// ---------------------------------------------------------------------------
// 列表 / 详情 / 删除全流程
// ---------------------------------------------------------------------------

#[test]
fn search_filters_by_name_model_and_url() {
    let state = state_with(
        vec![
            make_provider(json!({"id": "p1", "name": "Alpha", "models": ["gpt-4o"]})),
            make_provider(json!({"id": "p2", "name": "Beta", "models": ["claude-3"]})),
        ],
        Lang::En,
    );
    let mut h = open(state);
    fill_input(&mut h, "Search providers and models", "gpt");
    h.frame();
    assert!(h.find(Role::Button, "Alpha · Enabled").is_some());
    assert!(h.find(Role::Button, "Beta · Enabled").is_none());

    fill_input(&mut h, "Search providers and models", "zzz");
    h.frame();
    assert!(has_text(&h, "No matching providers and models"));
}

#[test]
fn empty_list_shows_hint_and_add_creates_default_provider() {
    let state = state_with(Vec::new(), Lang::En);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = open_with_client(state, client);
    assert!(has_text(&h, "No providers configured"));
    assert!(has_text(&h, "Click Add to create one"));
    assert!(has_text(&h, "Select a provider to view details"));

    click_named(&mut h, Role::Button, "Add provider");
    h.frame();
    h.frame();
    let rpc_config = rpc.lock().unwrap().config.clone();
    let providers = rpc_config["Providers"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(providers.len(), 1);
    assert_eq!(providers[0]["name"], json!("New provider 1"));
    assert_eq!(providers[0]["id"], json!("provider"));
    assert_eq!(providers[0]["type"], json!("openai_chat_completions"));
    assert_eq!(providers[0]["protocol"], json!("openai"));
    assert_eq!(providers[0]["enabled"], json!(true));
    assert_eq!(providers[0]["models"], json!([]));
    assert!(providers[0].get("api_base_url").is_none() || providers[0]["api_base_url"].is_null());
    assert_eq!(
        h.app.ui_state.providers.selected_id.as_deref(),
        Some("provider")
    );
    assert!(h.find(Role::Button, "New provider 1 · Enabled").is_some());
}

#[test]
fn add_failure_keeps_old_selection_and_shows_reason() {
    let state = state_with(
        vec![
            make_provider(json!({"id": "p1", "name": "Alpha"})),
            make_provider(json!({"id": "p2", "name": "Beta"})),
        ],
        Lang::En,
    );
    let rpc = shared_rpc(&state);
    let shared = rpc.clone();
    let client = FakeClient::new(move |method, args| {
        if method == ApiMethod::SaveConfig {
            return Err(ManagementError::Rejected {
                method,
                reason: "新增被拒绝：disk full".to_owned(),
            });
        }
        shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .handle(method, args)
    });
    let mut h = open_with_client(state, client);
    assert_eq!(h.app.ui_state.providers.selected_id.as_deref(), Some("p1"));
    click_named(&mut h, Role::Button, "Add provider");
    h.frame();
    h.frame();
    assert_eq!(
        h.app
            .state
            .config
            .draft()
            .map(|config| config.providers.len()),
        Some(2),
        "保存失败回滚草稿"
    );
    assert_eq!(
        h.app.ui_state.providers.selected_id.as_deref(),
        Some("p1"),
        "保存失败不选中新条目（S5）"
    );
    assert!(h.app.ui_state.providers.pending_created_id.is_none());
    assert!(has_text(&h, "新增被拒绝：disk full"));
}

#[test]
fn enable_switch_saves_immediately_and_delete_requires_confirmation() {
    let state = state_with(
        vec![
            make_provider(json!({"id": "p1", "name": "Alpha"})),
            make_provider(json!({"id": "p2", "name": "Beta"})),
        ],
        Lang::En,
    );
    let mut h = open(state);

    // 启用 / 禁用即时保存（双按钮开关：点「已禁用」）。
    click_named(&mut h, Role::Button, "Disabled");
    h.frame();
    h.frame();
    assert_eq!(saved_providers(&h)[0].enabled, Some(false));
    assert!(h.find(Role::Button, "Alpha · Disabled").is_some());

    // 删除确认（按 id 键控）：取消不删。
    click_named(&mut h, Role::Button, "Remove Alpha");
    h.frame();
    assert!(h.find(Role::Dialog, "Delete Provider").is_some());
    assert!(has_text(&h, "Delete this provider from the configuration?"));
    assert!(has_text(&h, "Name: Alpha"));
    assert!(has_text(&h, "Request URL: https://host.test/v1"));
    assert!(has_text(
        &h,
        "This action is applied immediately to the draft config and will auto-save with other changes."
    ));
    click_named(&mut h, Role::Button, "Cancel");
    h.frame();
    assert_eq!(saved_providers(&h).len(), 2);

    // 再确认删除：立即落库并自动选中剩余供应商。
    click_named(&mut h, Role::Button, "Remove Alpha");
    h.frame();
    click_named(&mut h, Role::Button, "Delete");
    h.frame();
    h.frame();
    let saved = saved_providers(&h);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].id.as_deref(), Some("p2"));
    assert_eq!(h.app.ui_state.providers.selected_id.as_deref(), Some("p2"));
    assert!(has_text(&h, "Beta"));
    assert!(!has_text(&h, "Select a provider to view details"));
}

// ---------------------------------------------------------------------------
// 缺陷回归 S2 / S4 / S5
// ---------------------------------------------------------------------------

#[test]
fn s2_name_input_keeps_typing_after_save_echo_and_validates() {
    let state = state_with(
        vec![
            make_provider(json!({"id": "p1", "name": "Alpha"})),
            make_provider(json!({"id": "p2", "name": "Beta"})),
        ],
        Lang::En,
    );
    let mut h = open(state);

    // 重名 → 提示并恢复原值。
    fill_input(&mut h, "Provider name", " beta ");
    h.key(Key::Enter);
    h.frame();
    assert!(has_text(&h, "Provider name already exists."));
    assert_eq!(
        h.get(Role::TextInput, "Provider name").node.value(),
        Some("Alpha")
    );

    // 保留名 → 提示并恢复原值。
    fill_input(&mut h, "Provider name", "wrouter");
    h.key(Key::Enter);
    h.frame();
    assert!(has_text(&h, "This provider name is reserved."));
    assert_eq!(
        h.get(Role::TextInput, "Provider name").node.value(),
        Some("Alpha")
    );

    // 合法名称：trim 后落库。
    fill_input(&mut h, "Provider name", "  Gamma  ");
    h.key(Key::Enter);
    h.frame();
    h.frame();
    assert_eq!(saved_providers(&h)[0].name.as_deref(), Some("Gamma"));
    assert_eq!(
        h.get(Role::TextInput, "Provider name").node.value(),
        Some("Gamma")
    );

    // S2：正在输入时保存回包（克隆配置）到达，不覆盖未提交的输入。
    fill_input(&mut h, "Provider name", "Gamma Draft");
    h.frame();
    let echo = h.app.state.config.draft().cloned().expect("草稿存在");
    h.app.state.config.apply_server_config(echo);
    h.frame();
    assert_eq!(
        h.get(Role::TextInput, "Provider name").node.value(),
        Some("Gamma Draft")
    );
}

#[test]
fn s4_switching_provider_clears_endpoint_edit_and_detection_state() {
    let state = state_with(
        vec![
            make_provider(json!({
                "id": "p1",
                "name": "Alpha",
                "endpoints": {
                    "gemini_generate_content": {"api_base_url": "https://g.test/v1beta", "urlMode": "base"}
                }
            })),
            make_provider(json!({
                "id": "p2",
                "name": "Beta",
                "api_base_url": "https://beta.test/v1"
            })),
        ],
        Lang::En,
    );
    let mut h = open(state);
    assert_eq!(h.app.ui_state.providers.selected_id.as_deref(), Some("p1"));

    // 开始编辑默认端点并写入未提交文本。
    click_named(&mut h, Role::Button, "Default endpoint address");
    h.frame();
    let input = h.get(Role::TextInput, "Default endpoint address");
    h.click_at(input.center());
    h.shortcut(cpui::Shortcut::command('a'));
    h.type_text("https://draft.test/v1");
    h.frame();

    // 切到另一个供应商：编辑输入与检测态不残留。
    let DesktopApp {
        state, ui_state, ..
    } = &mut h.app;
    let detection = wr_viewmodel::dto::providers::GatewayProviderEndpointDetectionResult {
        base_url: "https://host.test/v1".to_owned(),
        ok: true,
        url_mode: Some("base".to_owned()),
        wire: "openai_chat_completions".to_owned(),
        ..Default::default()
    };
    ui_state.providers.detections = vec![detection];
    ui_state.providers.select("p2");
    ui_state.providers.sync(&state.config, Lang::En);
    h.frame();
    h.frame();
    assert!(
        h.find(Role::TextInput, "Default endpoint address")
            .is_none()
    );
    assert_eq!(h.app.ui_state.providers.selected_id.as_deref(), Some("p2"));
    assert!(h.app.ui_state.providers.detections.is_empty());
    assert!(has_text(&h, "Beta"));
    // 详情切到 Beta；Alpha 的未提交编辑草稿既未残留也未写入配置。
    let draft = h.app.state.config.draft().cloned().expect("草稿存在");
    let alpha = draft
        .providers
        .iter()
        .find(|provider| provider.id.as_deref() == Some("p1"))
        .cloned()
        .expect("Alpha 存在");
    assert_eq!(alpha.api_base_url.as_deref(), Some("https://host.test/v1"));
    assert!(h.find(Role::Button, "Default endpoint address").is_some());
}

#[test]
fn s5_endpoint_applied_toast_waits_for_save_response() {
    let state = state_with(
        vec![make_provider(json!({"id": "p1", "name": "Alpha"}))],
        Lang::En,
    );
    let rpc = shared_rpc(&state);
    let shared = rpc.clone();
    let client = FakeClient::new(move |method, args| {
        if method == ApiMethod::DetectProviderEndpoints {
            return Ok(json!({
                "results": [{
                    "baseUrl": "https://new.test/v1",
                    "detectedAt": 1766000000000.0_f64,
                    "durationMs": 32.0,
                    "endpoint": "https://new.test/v1/chat/completions",
                    "message": "ok",
                    "model": "m1",
                    "ok": true,
                    "status": 200,
                    "urlMode": "base",
                    "wire": "openai_chat_completions"
                }]
            }));
        }
        shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .handle(method, args)
    });
    let mut h = open_with_client(state, client);
    click_named(&mut h, Role::RadioButton, "Chat");
    click_named(&mut h, Role::Button, "Detect chat protocols");
    h.frame();
    h.frame();
    assert!(h.find(Role::Dialog, "Detection results").is_some());
    click_named(&mut h, Role::Button, "Apply and save");
    h.frame();
    h.frame();
    // 保存回包成功后才出现成功提示与落库地址。
    assert_eq!(
        saved_providers(&h)[0].api_base_url.as_deref(),
        Some("https://new.test/v1")
    );
    assert!(has_text(&h, "Endpoint applied and saved."));
    assert!(h.find(Role::Dialog, "Detection results").is_none());
}

// ---------------------------------------------------------------------------
// 模型管理页标签计数徽章与供应商行右侧图标浮窗
// ---------------------------------------------------------------------------

#[test]
fn model_management_tabs_use_count_badges_and_switch() {
    let state = state_with(
        vec![
            make_provider(json!({"id": "p1", "name": "Alpha"})),
            make_provider(json!({"id": "p2", "name": "Beta"})),
        ],
        Lang::En,
    );
    let mut h = open(state);
    assert!(h.find(Role::Tab, "Providers 2").is_some());
    assert!(h.find(Role::Tab, "Model groups 0").is_some());

    h.click(Role::Tab, "Model groups 0");
    h.frame();
    h.frame();
    assert_eq!(
        h.app.ui_state.model_management_tab,
        ModelManagementTab::ModelGroups
    );
    assert!(h.find(Role::Tab, "Providers 2").is_some());
    assert!(h.find(Role::Tab, "Model groups 0").is_some());
}

#[test]
fn provider_row_tooltips_show_only_on_right_side_icons() {
    let state = state_with(
        vec![make_provider(
            json!({"id": "p1", "name": "Alpha", "models": ["m1", "m2"]}),
        )],
        Lang::En,
    );
    let mut h = open(state);
    let row = h.get(Role::Button, "Alpha · Enabled");
    let row_rect = row.rect();
    let row_center_y = row_rect.y + row_rect.h / 2.0;
    // 行主体不再挂整行摘要（旧版会写入按钮 tooltip/description）。
    let description = row.node.description().unwrap_or_default().to_owned();
    assert!(
        !description.contains("https://host.test/v1") && !description.contains("Network proxy"),
        "行主体不应携带整行摘要：{description:?}"
    );

    // 悬停行主体并等过渡稳定，作为右侧图标浮窗的对照基线。
    h.move_to((row_rect.x + 72.0, row_center_y));
    h.frame();
    h.advance(Duration::from_millis(400));
    let baseline = h.snapshot().pixels.clone();

    // 右侧模型数徽章：应出现对应浮窗（装饰节点浮窗不进入无障碍树，用像素变化判定）。
    let badge_x = row_rect.x + row_rect.w - 63.0;
    h.move_to((badge_x, row_center_y));
    h.frame();
    h.advance(Duration::from_millis(400));
    let badge_changed = changed_pixels(&baseline, &h.snapshot().pixels);
    assert!(
        badge_changed > 100,
        "悬停模型数徽章应显示浮窗，变化像素={badge_changed}"
    );

    // 回到行主体待浮窗消失，再验证右侧代理图标。
    h.move_to((row_rect.x + 72.0, row_center_y));
    h.frame();
    h.advance(Duration::from_millis(800));
    let baseline = h.snapshot().pixels.clone();
    let proxy_x = row_rect.x + row_rect.w - 37.0;
    h.move_to((proxy_x, row_center_y));
    h.frame();
    h.advance(Duration::from_millis(400));
    let proxy_changed = changed_pixels(&baseline, &h.snapshot().pixels);
    assert!(
        proxy_changed > 100,
        "悬停代理图标应显示对应浮窗，变化像素={proxy_changed}"
    );
}

fn changed_pixels(before: &[u32], after: &[u32]) -> usize {
    assert_eq!(before.len(), after.len());
    before
        .iter()
        .zip(after.iter())
        .filter(|(left, right)| left != right)
        .count()
}
