//! P5 视觉基线（方案 §9.4）：路由密钥页（亮 / 暗 / 紧凑 / 空态）、
//! 新建密钥弹窗、创建成功弹窗、模型分组页（亮 / 暗 / 紧凑）与快捷添加弹窗。
//! 基线图用 `CPUI_UPDATE_SNAPSHOTS=1` 录制。

mod support;

use cpui_test::Harness;
use serde_json::{Value, json};
use wr_viewmodel::config::normalize_config;
use wr_viewmodel::dto::AppConfig;

use support::{client_for, harness_sized, ready_state, shared_rpc};
use wrouter_desktop::app::{AppState, DesktopApp};
use wrouter_desktop::features::api_keys::CreatedKey;
use wrouter_desktop::features::config::ConfigKernel;
use wrouter_desktop::features::shell::{ModelManagementTab, Route};
use wrouter_desktop::ui::i18n::Lang;

fn api_keys_state() -> AppState {
    let mut state = ready_state(Lang::Zh);
    let mut config = support::sample_config();
    // 用本地时间构造时间串：快照在任意时区的 runner 上显示同一组本地数字。
    let created_on =
        wr_viewmodel::datetime::local_datetime_iso(2026, 12, 2, 12, 0).expect("合法本地时间");
    let created_off =
        wr_viewmodel::datetime::local_datetime_iso(2026, 11, 18, 8, 30).expect("合法本地时间");
    let created_dry =
        wr_viewmodel::datetime::local_datetime_iso(2026, 12, 10, 9, 0).expect("合法本地时间");
    let keys: Value = json!([
        {
            "createdAt": created_on,
            "enabled": true,
            "id": "k-on",
            "key": "sk-online-secret-value-0001",
            "name": "ZCode",
            "models": ["Provider A/model-a"]
        },
        {
            "createdAt": created_off,
            "enabled": false,
            "id": "k-off",
            "key": "sk-ofline-secret-value-0002",
            "name": "Backup Key"
        },
        {
            "createdAt": created_dry,
            "id": "k-dry",
            "key": "sk-drying-secret-value-0003",
            "limits": {"maxCost": 17, "maxCostCurrency": "CNY", "quotaLifetime": true},
            "name": "Staging Key"
        }
    ]);
    config.api_keys = serde_json::from_value(keys).expect("样本密钥可反序列化");
    state.config = ConfigKernel::ready(normalize_config(config));
    state
}

fn model_groups_state() -> AppState {
    let mut state = ready_state(Lang::Zh);
    let mut config = support::sample_config();
    config.api_keys = Vec::new();
    config.providers = serde_json::from_value(json!([
        {"id": "p1", "name": "Primary", "models": ["gpt-4o", "m1"]},
        {"id": "p2", "name": "Secondary", "models": ["gpt-4o"]}
    ]))
    .expect("样本供应商可反序列化");
    config.model_groups = serde_json::from_value(json!([
        {
            "enabled": true,
            "id": "g1",
            "name": "smart-router",
            "strategy": "weighted",
            "targets": [
                {"model": "gpt-4o", "providerId": "p1", "priority": 0, "weight": 2},
                {"model": "gpt-4o", "providerId": "p2", "priority": 0, "weight": 1}
            ]
        },
        {
            "enabled": true,
            "id": "g2",
            "name": "fallback",
            "strategy": "first",
            "targets": [{"model": "m1", "providerId": "p1", "priority": 0}]
        }
    ]))
    .expect("样本分组可反序列化");
    state.config = ConfigKernel::ready(normalize_config(config));
    state
}

fn api_keys_open(
    dark: bool,
    width: f32,
    height: f32,
    mutate: impl FnOnce(&mut AppState),
) -> Harness<DesktopApp> {
    let mut state = api_keys_state();
    mutate(&mut state);
    let rpc = shared_rpc(&state);
    rpc.lock().unwrap().quota_usage = json!({
        "k-on": { "totals": { "costUsd": 1.7083, "requestCount": 2768, "totalTokens": 5_200_000 } },
        "k-dry": { "costUsd": 0.4444, "lifetime": true, "totals": { "costUsd": 0.4444, "requestCount": 6, "totalTokens": 9000 } }
    });
    rpc.lock().unwrap().last_used = json!({
        "k-on": wr_viewmodel::datetime::local_datetime_iso(2026, 12, 20, 19, 30)
            .expect("合法本地时间")
    });
    let client = client_for(&rpc);
    let mut app = DesktopApp::for_harness_with_client(state, client);
    app.ui_state.navigate(Route::ApiKeys);
    let mut h = harness_sized(app, width, height, dark);
    h.frame();
    h.frame();
    h
}

fn model_groups_open(
    dark: bool,
    width: f32,
    height: f32,
    mutate: impl FnOnce(&mut AppState),
) -> Harness<DesktopApp> {
    let mut state = model_groups_state();
    mutate(&mut state);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut app = DesktopApp::for_harness_with_client(state, client);
    app.ui_state.navigate(Route::Providers);
    app.ui_state.model_management_tab = ModelManagementTab::ModelGroups;
    let mut h = harness_sized(app, width, height, dark);
    h.frame();
    h.frame();
    h
}

#[test]
fn api_keys_page_snapshots() {
    api_keys_open(false, 1280.0, 820.0, |_| {}).assert_snapshot("p5-api-keys-light-zh");
    api_keys_open(true, 1280.0, 820.0, |_| {}).assert_snapshot("p5-api-keys-dark-zh");
    api_keys_open(false, 700.0, 900.0, |_| {}).assert_snapshot("p5-api-keys-compact-zh");
    api_keys_open(false, 1280.0, 820.0, |state| {
        let mut config = support::sample_config();
        config.api_keys = Vec::new();
        state.config = ConfigKernel::ready(normalize_config(config));
    })
    .assert_snapshot("p5-api-keys-empty-zh");
}

#[test]
fn api_key_dialog_snapshots() {
    let state = api_keys_state();
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut app = DesktopApp::for_harness_with_client(state, client);
    app.ui_state.navigate(Route::ApiKeys);
    app.ui_state.api_keys.open_add_dialog();
    let h = harness_sized(app, 1280.0, 820.0, false);
    h.assert_snapshot("p5-api-key-dialog-zh");

    let state = api_keys_state();
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut app = DesktopApp::for_harness_with_client(state, client);
    app.ui_state.navigate(Route::ApiKeys);
    app.ui_state.api_keys.created = Some(CreatedKey {
        name: "ZCode".to_owned(),
        value: "sk-fresh-created-key-value-00000001".to_owned(),
    });
    let h = harness_sized(app, 1280.0, 820.0, false);
    h.assert_snapshot("p5-api-key-created-zh");
}

#[test]
fn model_groups_page_snapshots() {
    model_groups_open(false, 1280.0, 820.0, |_| {}).assert_snapshot("p5-model-groups-light-zh");
    model_groups_open(true, 1280.0, 820.0, |_| {}).assert_snapshot("p5-model-groups-dark-zh");
    model_groups_open(false, 700.0, 1000.0, |_| {}).assert_snapshot("p5-model-groups-compact-zh");
}

#[test]
fn quick_add_dialog_snapshot() {
    let mut state = model_groups_state();
    state.config = ConfigKernel::ready(normalize_config({
        let mut config: AppConfig = state.config.draft().cloned().unwrap_or_default();
        config.model_groups.truncate(1);
        config
    }));
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut app = DesktopApp::for_harness_with_client(state, client);
    app.ui_state.navigate(Route::Providers);
    app.ui_state.model_management_tab = ModelManagementTab::ModelGroups;
    let mut h = harness_sized(app, 1280.0, 820.0, false);
    h.frame();
    h.frame();
    h.app.ui_state.model_groups.open_quick_add();
    h.app
        .ui_state
        .model_groups
        .pick_quick_model(&h.app.state.config.draft().unwrap().providers, "gpt-4o");
    h.app
        .ui_state
        .model_groups
        .toggle_quick_provider("p2", false);
    h.frame();
    h.assert_snapshot("p5-model-group-quick-add-zh");
}
