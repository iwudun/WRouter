//! P6 视觉基线（方案 §10.4）：供应商页（亮 / 暗 / 紧凑 / 空态）与端点相关
//! 弹窗（模型范围、检测结果、删除确认）。基线图用 `CPUI_UPDATE_SNAPSHOTS=1` 录制。

mod support;

use cpui_test::Harness;
use serde_json::json;
use wr_viewmodel::config::normalize_config;
use wr_viewmodel::dto::providers::{
    GatewayProviderEndpointDetectionResult, ProviderEndpointProtocol as Wire,
};

use support::{client_for, harness_sized, ready_state, shared_rpc};
use wrouter_desktop::app::{AppState, DesktopApp};
use wrouter_desktop::features::config::ConfigKernel;
use wrouter_desktop::features::shell::Route;
use wrouter_desktop::ui::i18n::Lang;

fn providers_state() -> AppState {
    let mut state = ready_state(Lang::Zh);
    let mut config = support::sample_config();
    config.api_keys = Vec::new();
    config.providers = serde_json::from_value(json!([
        {
            "id": "p1",
            "name": "Primary",
            "type": "openai_chat_completions",
            "api_base_url": "https://api.openai.test/v1",
            "models": ["gpt-4o", "gpt-4o-mini"],
            "enabled": true,
            "accounts": [{"id": "a1", "api_key": "sk-account", "enabled": true}],
            "modelWires": {
                "gpt-4o": "gemini_generate_content",
                "gpt-4o-mini": "gemini_generate_content"
            },
            "endpoints": {
                "gemini_generate_content": {"api_base_url": "https://gemini.test/v1beta", "models": ["gpt-4o", "gpt-4o-mini"], "urlMode": "base"},
                "openai_decisions": {"api_base_url": "https://decisions.test/v1", "models": ["gpt-4o"], "urlMode": "base"}
            }
        },
        {
            "id": "p2",
            "name": "Secondary",
            "type": "gemini_interactions",
            "protocol": "gemini",
            "api_base_url": "https://gemini.test/v1/interactions?alt=sse",
            "urlMode": "full",
            "models": ["claude-3"],
            "enabled": false
        },
        {
            "id": "p3",
            "name": "Staging",
            "type": "openai_chat_completions",
            "models": [],
            "enabled": true
        }
    ]))
    .expect("样本供应商可反序列化");
    state.config = ConfigKernel::ready(normalize_config(config));
    state
}

fn providers_open(
    dark: bool,
    width: f32,
    height: f32,
    mutate: impl FnOnce(&mut AppState),
) -> Harness<DesktopApp> {
    let mut state = providers_state();
    mutate(&mut state);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut app = DesktopApp::for_harness_with_client(state, client);
    app.ui_state.navigate(Route::Providers);
    let mut h = harness_sized(app, width, height, dark);
    h.frame();
    h.frame();
    h
}

#[test]
fn providers_page_snapshots() {
    providers_open(false, 1280.0, 820.0, |_| {}).assert_snapshot("p6-providers-light-zh");
    providers_open(true, 1280.0, 820.0, |_| {}).assert_snapshot("p6-providers-dark-zh");
    providers_open(false, 700.0, 1000.0, |_| {}).assert_snapshot("p6-providers-compact-zh");
    providers_open(false, 1280.0, 820.0, |state| {
        let config = state.config.draft().cloned().unwrap_or_default();
        let mut empty = config;
        empty.providers.clear();
        state.config = ConfigKernel::ready(normalize_config(empty));
    })
    .assert_snapshot("p6-providers-empty-zh");
}

#[test]
fn endpoint_dialog_snapshots() {
    // 模型范围弹窗（取消勾选一个模型后显示冲突提示）。
    let state = providers_state();
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut app = DesktopApp::for_harness_with_client(state, client);
    app.ui_state.navigate(Route::Providers);
    let mut h = harness_sized(app, 1280.0, 820.0, false);
    h.frame();
    h.frame();
    {
        let DesktopApp {
            state, ui_state, ..
        } = &mut h.app;
        let draft = state.config.draft().cloned().expect("草稿存在");
        let provider = draft
            .providers
            .iter()
            .find(|provider| provider.id.as_deref() == Some("p1"))
            .cloned()
            .expect("Primary 存在");
        ui_state
            .providers
            .open_model_scope("p1", Wire::GeminiGenerateContent, &provider);
        ui_state.providers.toggle_scope_model("gpt-4o", false);
    }
    h.frame();
    h.assert_snapshot("p6-endpoint-model-scope-dialog-zh");

    // 检测结果弹窗。
    let state = providers_state();
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut app = DesktopApp::for_harness_with_client(state, client);
    app.ui_state.navigate(Route::Providers);
    let mut h = harness_sized(app, 1280.0, 820.0, false);
    h.frame();
    h.frame();
    {
        let DesktopApp { ui_state, .. } = &mut h.app;
        ui_state.providers.detections = vec![
            GatewayProviderEndpointDetectionResult {
                base_url: "https://api.openai.test/v1".to_owned(),
                detected_at: Some(1766000000000.0),
                duration_ms: Some(120.0),
                endpoint: Some("https://api.openai.test/v1/chat/completions".to_owned()),
                message: Some("ok".to_owned()),
                model: Some("gpt-4o".to_owned()),
                ok: true,
                status: Some(200),
                url_mode: Some("base".to_owned()),
                wire: "openai_chat_completions".to_owned(),
                ..Default::default()
            },
            GatewayProviderEndpointDetectionResult {
                base_url: "https://api.openai.test/v1".to_owned(),
                detected_at: Some(1766000010000.0),
                duration_ms: Some(80.0),
                endpoint: Some("https://api.openai.test/v1/responses".to_owned()),
                message: Some("HTTP 404".to_owned()),
                model: Some("gpt-4o".to_owned()),
                ok: false,
                status: Some(404),
                url_mode: Some("base".to_owned()),
                wire: "openai_responses".to_owned(),
                ..Default::default()
            },
        ];
        ui_state.providers.detection_dialog_open = true;
    }
    h.frame();
    h.assert_snapshot("p6-detection-results-dialog-zh");

    // 删除确认弹窗。
    let state = providers_state();
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut app = DesktopApp::for_harness_with_client(state, client);
    app.ui_state.navigate(Route::Providers);
    let mut h = harness_sized(app, 1280.0, 820.0, false);
    h.frame();
    h.frame();
    h.app.ui_state.providers.request_delete("p2");
    h.frame();
    h.assert_snapshot("p6-delete-provider-dialog-zh");
}
