//! P7 视觉基线（方案 §11.4）：模型管理供应商详情（亮 / 暗 / 紧凑，含密钥池 /
//! 高级设置 / 模型列表）与模型表单、获取模型、连通性结果、测速、添加密钥、
//! 高级设置展开弹窗。基线图用 `CPUI_UPDATE_SNAPSHOTS=1` 录制。

mod support;

use cpui_test::Harness;
use serde_json::json;

use support::{client_for, harness_sized, ready_state, shared_rpc};
use wrouter_desktop::app::{AppState, DesktopApp};
use wrouter_desktop::features::shell::Route;
use wrouter_desktop::ui::i18n::Lang;

fn base_state(lang: Lang) -> AppState {
    let mut state = ready_state(lang);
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
            "credentialStrategy": "first",
            "pinnedAccountId": "a1",
            "accounts": [
                {"id": "a1", "api_key": "sk-account-main-0001", "enabled": true, "label": "密钥 1", "priority": 0, "weight": 1},
                {"id": "a2", "api_key": "", "enabled": true, "label": "密钥 2", "priority": 0, "weight": 1}
            ],
            "modelContextWindow": {"gpt-4o": 128000, "gpt-4o-mini": 128000},
            "modelMaxOutputTokens": {"gpt-4o": 16384},
            "modelInputTypes": {"gpt-4o": ["text", "image"]},
            "modelMetadata": {"gpt-4o": {"outputTypes": ["text"], "capabilities": ["toolCall", "streaming"]}},
            "modelPrices": {"gpt-4o": {"currency": "CNY", "inputPerMillion": 9, "outputPerMillion": 72}},
            "modelWires": {"gpt-4o": "gemini_generate_content"},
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
            "models": [],
            "enabled": false
        }
    ]))
    .expect("样本供应商可反序列化");
    config.proxy.presets = Some(
        serde_json::from_value(json!([
            {"id": "clash", "name": "Clash 本地", "password": "", "port": 7890, "server": "127.0.0.1", "username": ""},
            {"id": "corp", "name": "公司网关", "password": "secret", "port": 8080, "server": "gw.corp", "username": "u"}
        ]))
        .expect("预设可反序列化"),
    );
    state.config = wrouter_desktop::features::config::ConfigKernel::ready(
        wr_viewmodel::config::normalize_config(config),
    );
    state
}

fn open_page(
    dark: bool,
    width: f32,
    height: f32,
    rpc_setup: impl FnOnce(&mut support::FakeRpc),
) -> Harness<DesktopApp> {
    let state = base_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    rpc_setup(&mut rpc.lock().unwrap_or_else(|poisoned| poisoned.into_inner()));
    let client = client_for(&rpc);
    let mut app = DesktopApp::for_harness_with_client(state, client);
    app.ui_state.navigate(Route::Providers);
    let mut h = harness_sized(app, width, height, dark);
    h.frame();
    h.frame();
    h
}

fn click_named(h: &mut Harness<DesktopApp>, role: cpui_test::Role, name: &str) {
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
            panic!("找不到 {role:?} {name}，现有={names:?}");
        });
    h.click_at(element.center());
}

#[test]
fn provider_page_snapshots() {
    open_page(false, 1280.0, 860.0, |_| {}).assert_snapshot("p7-provider-light-zh");
    open_page(true, 1280.0, 860.0, |_| {}).assert_snapshot("p7-provider-dark-zh");
    open_page(false, 700.0, 1000.0, |_| {}).assert_snapshot("p7-provider-compact-zh");
}

#[test]
fn advanced_expanded_snapshot() {
    let mut h = open_page(false, 1280.0, 860.0, |_| {});
    click_named(&mut h, cpui_test::Role::Button, "高级设置");
    h.frame();
    h.assert_snapshot("p7-advanced-expanded-zh");
}

#[test]
fn model_form_dialog_snapshot() {
    let mut h = open_page(false, 1280.0, 860.0, |_| {});
    click_named(&mut h, cpui_test::Role::Button, "添加模型");
    h.frame();
    h.assert_snapshot("p7-model-form-dialog-zh");
}

#[test]
fn models_fetch_dialog_snapshot() {
    let mut h = open_page(false, 1280.0, 860.0, |rpc| {
        rpc.models_fetch = json!({
            "ok": true,
            "models": ["gpt-4o", "gpt-4o-mini", "gpt-4.1", "gpt-4.1-mini", "o4-mini"]
        });
    });
    click_named(&mut h, cpui_test::Role::Button, "获取模型");
    h.frame();
    h.frame();
    h.assert_snapshot("p7-models-fetch-dialog-zh");
}

#[test]
fn connectivity_dialog_snapshot() {
    let mut h = open_page(false, 1280.0, 860.0, |rpc| {
        rpc.connectivity_report = json!({
            "failed": [{
                "message": "HTTP 404",
                "model": "gpt-4o-mini",
                "protocols": [{
                    "endpoint": "https://api.openai.test/v1/chat/completions",
                    "message": "HTTP 404",
                    "protocol": "openai_chat_completions",
                    "status": 404,
                    "supported": false
                }],
                "supported": false
            }],
            "passed": [{
                "message": "HTTP 200",
                "model": "gpt-4o",
                "protocols": [{
                    "endpoint": "https://api.openai.test/v1/chat/completions",
                    "message": "HTTP 200",
                    "protocol": "openai_chat_completions",
                    "status": 200,
                    "supported": true,
                    "durationMs": 520,
                    "usage": {"completion_tokens": 1, "prompt_tokens": 3},
                    "proxy": "direct",
                    "warning": "Upstream echoed model 'gpt-4o-alias' instead of requested 'gpt-4o'."
                }],
                "supported": true
            }],
            "results": [{
                "message": "HTTP 200",
                "model": "gpt-4o",
                "protocols": [{
                    "endpoint": "https://api.openai.test/v1/chat/completions",
                    "message": "HTTP 200",
                    "protocol": "openai_chat_completions",
                    "status": 200,
                    "supported": true,
                    "durationMs": 520,
                    "usage": {"completion_tokens": 1, "prompt_tokens": 3},
                    "proxy": "direct",
                    "warning": "Upstream echoed model 'gpt-4o-alias' instead of requested 'gpt-4o'."
                }],
                "supported": true
            }, {
                "message": "HTTP 404",
                "model": "gpt-4o-mini",
                "protocols": [{
                    "endpoint": "https://api.openai.test/v1/chat/completions",
                    "message": "HTTP 404",
                    "protocol": "openai_chat_completions",
                    "status": 404,
                    "supported": false
                }],
                "supported": false
            }]
        });
    });
    click_named(&mut h, cpui_test::Role::Button, "检测可用性");
    h.frame();
    click_named(&mut h, cpui_test::Role::Button, "全选");
    h.frame();
    click_named(&mut h, cpui_test::Role::Button, "开始检测");
    h.frame();
    h.frame();
    h.assert_snapshot("p7-connectivity-dialog-zh");
}

#[test]
fn speed_test_dialog_snapshot() {
    let mut h = open_page(false, 1280.0, 860.0, |rpc| {
        rpc.speed_results = json!([
            {"url": "https://api.openai.test/v1", "latency": 420.0, "status": 204},
            {"url": "https://alt.openai.test/v1", "latency": 120.0, "status": 204}
        ]);
    });
    click_named(&mut h, cpui_test::Role::Button, "管理与测速");
    h.frame();
    // 添加一个对比地址后测速。
    let input = h
        .all(cpui_test::Role::TextInput)
        .into_iter()
        .find(|input| input.name() == Some("添加对比地址"))
        .expect("对比地址输入框");
    h.click_at(input.center());
    h.type_text("https://alt.openai.test/v1");
    h.frame();
    click_named(&mut h, cpui_test::Role::Button, "添加");
    h.frame();
    click_named(&mut h, cpui_test::Role::Button, "测速");
    h.frame();
    h.frame();
    h.assert_snapshot("p7-speed-test-dialog-zh");
}

#[test]
fn add_key_dialog_snapshot() {
    let mut h = open_page(false, 1280.0, 860.0, |_| {});
    click_named(&mut h, cpui_test::Role::Button, "添加密钥");
    h.frame();
    h.assert_snapshot("p7-add-key-dialog-zh");
}
