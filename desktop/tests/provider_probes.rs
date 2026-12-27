//! P7 探测（L3）：连通性检测（模型原地多选、结果弹窗按可用 / 不可用分组、
//! 警告翻译、S6 异常不当空报告、入口禁用条件）与端点测速（「管理与测速」弹窗：
//! 地址校验、延迟排序、最快标记、自动选中、应用地址与代理覆盖载荷）。

mod support;

use std::sync::Arc;

use cpui::Shortcut;
use cpui_test::{Harness, Role};
use serde_json::{Value, json};
use wr_viewmodel::config::normalize_config;
use wr_viewmodel::dto::providers::GatewayProviderConfig;

use support::{FakeClient, client_for, harness_sized, ready_state, shared_rpc};
use wrouter_desktop::app::{AppState, DesktopApp};
use wrouter_desktop::client::error::ManagementError;
use wrouter_desktop::client::management::{ApiMethod, ManagementApi};
use wrouter_desktop::features::config::ConfigKernel;
use wrouter_desktop::features::shell::Route;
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

fn state_with(provider: GatewayProviderConfig, lang: Lang) -> AppState {
    let mut state = ready_state(lang);
    let mut config = support::sample_config();
    config.api_keys = Vec::new();
    config.providers = vec![provider];
    config.proxy.presets = Some(
        serde_json::from_value(json!([
            {"id": "clash", "name": "Clash", "password": "", "port": 7890, "server": "127.0.0.1", "username": ""}
        ]))
        .expect("预设可反序列化"),
    );
    state.config = ConfigKernel::ready(normalize_config(config));
    state
}

fn open(provider: GatewayProviderConfig, lang: Lang) -> Harness<DesktopApp> {
    let state = state_with(provider, lang);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    open_with_client(state, client)
}

fn open_with_client(state: AppState, client: Arc<FakeClient>) -> Harness<DesktopApp> {
    let mut h = harness_sized(
        DesktopApp::for_harness_with_client(state, client),
        1280.0,
        1500.0,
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

fn click_last(h: &mut Harness<DesktopApp>, role: Role, name: &str) {
    let element = h
        .all(role)
        .into_iter()
        .rev()
        .find(|element| element.name() == Some(name))
        .unwrap_or_else(|| panic!("找不到 {role:?} {name}"));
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

fn report_json() -> Value {
    json!({
        "failed": [
            {
                "message": "HTTP 404",
                "model": "model-b",
                "protocols": [{
                    "endpoint": "https://host.test/v1/chat/completions",
                    "message": "HTTP 404",
                    "protocol": "openai_chat_completions",
                    "status": 404,
                    "supported": false
                }],
                "supported": false
            }
        ],
        "passed": [
            {
                "message": "HTTP 200",
                "model": "model-a",
                "protocols": [{
                    "endpoint": "https://host.test/v1/chat/completions",
                    "message": "HTTP 200",
                    "protocol": "openai_chat_completions",
                    "status": 200,
                    "supported": true,
                    "usage": {"completion_tokens": 1, "prompt_tokens": 3},
                    "durationMs": 520,
                    "proxy": "direct",
                    "warning": "Upstream echoed model 'alias-a' instead of requested 'model-a'."
                }],
                "supported": true
            }
        ],
        "results": [
            {
                "message": "HTTP 200",
                "model": "model-a",
                "protocols": [{
                    "endpoint": "https://host.test/v1/chat/completions",
                    "message": "HTTP 200",
                    "protocol": "openai_chat_completions",
                    "status": 200,
                    "supported": true,
                    "usage": {"completion_tokens": 1, "prompt_tokens": 3},
                    "durationMs": 520,
                    "proxy": "direct",
                    "warning": "Upstream echoed model 'alias-a' instead of requested 'model-a'."
                }],
                "supported": true
            },
            {
                "message": "HTTP 404",
                "model": "model-b",
                "protocols": [{
                    "endpoint": "https://host.test/v1/chat/completions",
                    "message": "HTTP 404",
                    "protocol": "openai_chat_completions",
                    "status": 404,
                    "supported": false
                }],
                "supported": false
            }
        ]
    })
}

// ---------------------------------------------------------------------------
// 连通性检测（connectivity 2 项 + 交互）
// ---------------------------------------------------------------------------

#[test]
fn connectivity_results_dialog_groups_models_and_shows_warning() {
    let state = state_with(
        make_provider(json!({
            "models": ["model-a", "model-b"],
            "proxy": {"mode": "preset", "presetId": "clash"},
            "clientFingerprint": {"mode": "preset", "presetId": "zcode"}
        })),
        Lang::En,
    );
    let rpc = shared_rpc(&state);
    rpc.lock().unwrap().connectivity_report = report_json();
    let client = client_for(&rpc);
    let mut h = open_with_client(state, client.clone());

    click_named(&mut h, Role::Button, "Check Availability");
    h.frame();
    // 检测态工具栏。
    assert!(h.find(Role::Button, "Select all").is_some());
    assert!(h.find(Role::Button, "Clear all").is_some());
    assert!(h.find(Role::Button, "Start check").is_some());
    assert!(h.find(Role::Button, "Cancel").is_some());
    // 默认全不选：先全选再开始检测。
    assert!(h.get(Role::Button, "Start check").node.is_disabled());
    click_named(&mut h, Role::Button, "Select all");
    h.frame();
    click_named(&mut h, Role::Button, "Start check");
    h.frame();
    h.frame();

    // 载荷携带当前主协议、显式代理覆盖与客户端指纹。
    let calls = client.args(ApiMethod::CheckProviderConnectivity);
    let payload = calls.last().expect("检测请求")[0].clone();
    assert_eq!(payload.get("apiKey"), Some(&json!("sk-account")));
    assert_eq!(payload.get("forceRefresh"), Some(&json!(true)));
    assert_eq!(payload.get("models"), Some(&json!(["model-a", "model-b"])));
    assert_eq!(
        payload.get("protocols"),
        Some(&json!(["openai_chat_completions"]))
    );
    assert_eq!(
        payload.get("proxy"),
        Some(&json!({"mode": "preset", "presetId": "clash"}))
    );
    assert_eq!(
        payload.get("clientFingerprint"),
        Some(&json!({"mode": "preset", "presetId": "zcode"}))
    );
    let candidates = payload.get("candidates").and_then(Value::as_array).unwrap();
    assert_eq!(candidates.len(), 1);
    assert_eq!(
        candidates[0].get("baseUrl"),
        Some(&json!("https://host.test/v1"))
    );

    // 结果弹窗：按可用 / 不可用分组；警告翻译为两段且不推翻可用判定。
    assert!(h.find(Role::Dialog, "Check results").is_some());
    let labels = support::labels(&h);
    let joined = labels.join("\n");
    for expected in [
        "Available models",
        "Unavailable models",
        "1 Available",
        "1 Unavailable",
        "model-a",
        "model-b",
        "Upstream echoed model alias-a",
        "instead of requested model-a",
        "520ms",
        "↑3 ↓1 Tokens",
        "Proxy source: direct",
    ] {
        assert!(joined.contains(expected), "缺 {expected}: {joined}");
    }
    // 关闭弹窗；模型行徽标记录保留（可用 / 不可用）。
    click_last(&mut h, Role::Button, "Close");
    h.frame();
    h.frame();
    assert!(h.find(Role::Dialog, "Check results").is_none());
    assert!(has_text(&h, "Available"));
    assert!(has_text(&h, "Unavailable"));
}

#[test]
fn connectivity_error_dialog_does_not_report_zero_available() {
    let state = state_with(make_provider(json!({})), Lang::En);
    let rpc = shared_rpc(&state);
    let base = client_for(&rpc);
    let inner = base.clone();
    let client = FakeClient::new(move |method, args| {
        if method == ApiMethod::CheckProviderConnectivity {
            return Err(ManagementError::Rejected {
                method,
                reason: "probe exploded".to_owned(),
            });
        }
        inner.call(method, args.to_vec())
    });
    let mut h = open_with_client(state, client);
    click_named(&mut h, Role::Button, "Check Availability");
    h.frame();
    click_named(&mut h, Role::Button, "Select all");
    h.frame();
    click_named(&mut h, Role::Button, "Start check");
    h.frame();
    h.frame();
    assert!(h.find(Role::Dialog, "Check results").is_some());
    assert!(has_text(&h, "probe exploded"));
    // S6：异常显示为错误，而不是「0 可用 0 不可用」的空报告。
    assert!(!has_text(&h, "0 Available"));
    assert!(!has_text(&h, "Available models"));
}

#[test]
fn check_mode_toolbar_select_clear_and_cancel() {
    let mut h = open(make_provider(json!({"models": ["m1", "m2"]})), Lang::En);
    click_named(&mut h, Role::Button, "Check Availability");
    h.frame();
    // 进入检测态默认全不选：Start check 与 Clear all 均禁用。
    assert!(h.get(Role::Button, "Start check").node.is_disabled());
    assert!(h.get(Role::Button, "Clear all").node.is_disabled());
    click_named(&mut h, Role::Button, "Select all");
    h.frame();
    assert!(!h.get(Role::Button, "Start check").node.is_disabled());
    assert!(!h.get(Role::Button, "Clear all").node.is_disabled());
    click_named(&mut h, Role::Button, "Clear all");
    h.frame();
    assert!(h.get(Role::Button, "Start check").node.is_disabled());
    // 取消回到普通工具栏。
    click_named(&mut h, Role::Button, "Cancel");
    h.frame();
    assert!(h.find(Role::Button, "Add model").is_some());
    assert!(h.find(Role::Button, "Fetch models").is_some());
    assert!(h.find(Role::Button, "Start check").is_none());
}

#[test]
fn check_availability_requires_key_base_and_models() {
    // 无可用密钥（全部停用）。
    let h = open(
        make_provider(json!({
            "accounts": [{"id": "a1", "api_key": "sk-account", "enabled": false, "label": "Key 1"}]
        })),
        Lang::En,
    );
    assert!(h.get(Role::Button, "Check Availability").node.is_disabled());

    // 空 Base URL。
    let h = open(make_provider(json!({"api_base_url": ""})), Lang::En);
    assert!(h.get(Role::Button, "Check Availability").node.is_disabled());

    // 无模型。
    let h = open(make_provider(json!({"models": []})), Lang::En);
    assert!(h.get(Role::Button, "Check Availability").node.is_disabled());

    // 条件齐备时可点。
    let h = open(make_provider(json!({})), Lang::En);
    assert!(!h.get(Role::Button, "Check Availability").node.is_disabled());
}

// ---------------------------------------------------------------------------
// 端点测速
// ---------------------------------------------------------------------------

#[test]
fn speed_test_dialog_add_validate_run_and_apply() {
    let state = state_with(
        make_provider(json!({
            "proxy": {"mode": "preset", "presetId": "clash"}
        })),
        Lang::En,
    );
    let rpc = shared_rpc(&state);
    rpc.lock().unwrap().speed_results = json!([
        {"url": "https://host.test/v1", "latency": 420.0, "status": 204},
        {"url": "https://alt.test/v1", "latency": 120.0, "status": 204}
    ]);
    let client = client_for(&rpc);
    let mut h = open_with_client(state, client.clone());

    click_named(&mut h, Role::Button, "Manage & speed test");
    h.frame();
    assert!(h.find(Role::Dialog, "Manage & speed test").is_some());
    assert!(has_text(&h, "1 Endpoints"));
    // 输入非法地址 → 就地提示，不新增条目。
    fill_input(&mut h, "Add endpoint to compare", "not a url");
    click_named(&mut h, Role::Button, "Add");
    h.frame();
    assert!(has_text(&h, "Enter a valid URL"));
    // 仅 http / https。
    fill_input(&mut h, "Add endpoint to compare", "ftp://host.test/x");
    click_named(&mut h, Role::Button, "Add");
    h.frame();
    assert!(has_text(&h, "Only http and https URLs are supported."));
    // 合法地址添加（去尾斜杠）；重复提示。
    fill_input(&mut h, "Add endpoint to compare", " https://alt.test/v1/ ");
    click_named(&mut h, Role::Button, "Add");
    h.frame();
    assert!(has_text(&h, "2 Endpoints"));
    fill_input(&mut h, "Add endpoint to compare", "https://alt.test/v1");
    click_named(&mut h, Role::Button, "Add");
    h.frame();
    assert!(has_text(&h, "URL already added"));
    // 发起测速：显式带 10s 超时与该供应商的代理覆盖。
    click_named(&mut h, Role::Button, "Speed test");
    h.frame();
    h.frame();
    let calls = client.args(ApiMethod::TestApiEndpoints);
    let payload = calls.last().expect("测速请求")[0].clone();
    assert_eq!(payload.get("timeoutSecs"), Some(&json!(10)));
    assert_eq!(
        payload.get("urls"),
        Some(&json!(["https://host.test/v1", "https://alt.test/v1"]))
    );
    assert_eq!(
        payload.get("proxy"),
        Some(&json!({"mode": "preset", "presetId": "clash"}))
    );
    // 结果展示：延迟毫秒、最快标记；按延迟升序（120ms 在前）。
    let labels = support::labels(&h);
    let joined = labels.join("\n");
    assert!(joined.contains("120ms"), "{joined}");
    assert!(joined.contains("420ms"), "{joined}");
    assert!(joined.contains("Fastest"));
    // 选中对比地址并应用为主端点地址。
    click_named(&mut h, Role::Button, "Use this URL https://alt.test/v1");
    h.frame();
    click_named(&mut h, Role::Button, "Use this URL");
    h.frame();
    h.frame();
    assert_eq!(
        saved_provider(&h).api_base_url.as_deref(),
        Some("https://alt.test/v1")
    );
    assert!(h.find(Role::Dialog, "Manage & speed test").is_none());
}

#[test]
fn speed_test_auto_select_failure_and_empty_states() {
    // 自动选中最快 + 删除条目。
    let state = state_with(make_provider(json!({})), Lang::En);
    let rpc = shared_rpc(&state);
    rpc.lock().unwrap().speed_results = json!([
        {"url": "https://host.test/v1", "latency": 300.0, "status": 204},
        {"url": "https://alt.test/v1", "latency": 80.0, "status": 204}
    ]);
    let client = client_for(&rpc);
    let mut h = open_with_client(state, client);
    click_named(&mut h, Role::Button, "Manage & speed test");
    h.frame();
    fill_input(&mut h, "Add endpoint to compare", "https://alt.test/v1");
    click_named(&mut h, Role::Button, "Add");
    h.frame();
    click_named(&mut h, Role::CheckBox, "Auto-select fastest");
    h.frame();
    click_named(&mut h, Role::Button, "Speed test");
    h.frame();
    h.frame();
    // 自动选中最快地址（alt.test）。
    click_named(&mut h, Role::Button, "Use this URL");
    h.frame();
    h.frame();
    assert_eq!(
        saved_provider(&h).api_base_url.as_deref(),
        Some("https://alt.test/v1")
    );

    // 测速 RPC 异常 → 弹窗内就地错误，保留条目。
    let state = state_with(make_provider(json!({})), Lang::En);
    let rpc = shared_rpc(&state);
    let base = client_for(&rpc);
    let inner = base.clone();
    let client = FakeClient::new(move |method, args| {
        if method == ApiMethod::TestApiEndpoints {
            return Err(ManagementError::Rejected {
                method,
                reason: "speed failed".to_owned(),
            });
        }
        inner.call(method, args.to_vec())
    });
    let mut h = open_with_client(state, client);
    click_named(&mut h, Role::Button, "Manage & speed test");
    h.frame();
    click_named(&mut h, Role::Button, "Speed test");
    h.frame();
    h.frame();
    assert!(has_text(&h, "speed failed"));
    assert!(h.find(Role::Dialog, "Manage & speed test").is_some());
    // 删除唯一条目 → 空态，且 Speed test 按钮禁用。
    click_named(&mut h, Role::Button, "Remove https://host.test/v1");
    h.frame();
    assert!(has_text(&h, "No endpoints yet"));
    assert!(h.get(Role::Button, "Speed test").node.is_disabled());
    // 关闭弹窗。
    click_last(&mut h, Role::Button, "Close");
    h.frame();
    h.frame();
    assert!(h.find(Role::Dialog, "Manage & speed test").is_none());
}

#[test]
fn check_mode_whole_card_click_toggles_model_selection() {
    let mut h = open(make_provider(json!({"models": ["m1", "m2"]})), Lang::En);
    click_named(&mut h, Role::Button, "Check Availability");
    h.frame();
    assert!(
        !h.app.ui_state.providers.detail.is_check_selected("m1"),
        "进入检测态默认全不选"
    );
    click_named(&mut h, Role::Label, "Alpha/m1");
    h.frame();
    assert!(
        h.app.ui_state.providers.detail.is_check_selected("m1"),
        "点击模型卡片整行即可勾选"
    );
    click_named(&mut h, Role::Label, "Alpha/m1");
    h.frame();
    assert!(
        !h.app.ui_state.providers.detail.is_check_selected("m1"),
        "再次点击模型卡片整行即可取消勾选"
    );
}

/// 检测 / 测速进行中（真实运行时由后台 RPC 回包前保持 busy；同步假客户端同一帧
/// 即落地，故直接置 busy 态）：按钮文案切进行时并禁用，不再停留在「开始」。
#[test]
fn busy_probe_buttons_switch_to_progress_labels() {
    let mut h = open(make_provider(json!({"models": ["m1", "m2"]})), Lang::En);

    // 模型列表「开始检测」→「检测中」。
    click_named(&mut h, Role::Button, "Check Availability");
    h.frame();
    assert!(h.find(Role::Button, "Start check").is_some());
    h.app.ui_state.providers.detail.check_busy = true;
    h.frame();
    assert!(h.find(Role::Button, "Start check").is_none());
    assert!(
        h.get(Role::Button, "Detecting").node.is_disabled(),
        "检测中忽略重复点击"
    );
    h.app.ui_state.providers.detail.check_busy = false;
    h.frame();
    assert!(h.find(Role::Button, "Start check").is_some());
    assert!(h.find(Role::Button, "Detecting").is_none());

    // 端点「检测聊天协议」→「检测中」。
    h.app.ui_state.providers.detecting = true;
    h.frame();
    assert!(h.find(Role::Button, "Detect chat protocols").is_none());
    assert!(
        h.get(Role::Button, "Detecting").node.is_disabled(),
        "检测中忽略重复点击"
    );
    h.app.ui_state.providers.detecting = false;
    h.frame();
    assert!(h.find(Role::Button, "Detect chat protocols").is_some());

    // 「管理与测速」→「测速中」。
    click_named(&mut h, Role::Button, "Manage & speed test");
    h.frame();
    h.app
        .ui_state
        .providers
        .detail
        .speed_test
        .as_mut()
        .unwrap()
        .testing = true;
    h.frame();
    assert!(h.find(Role::Button, "Speed test").is_none());
    assert!(
        h.get(Role::Button, "Testing speed").node.is_disabled(),
        "测速中忽略重复点击"
    );
}
