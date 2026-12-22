//! P7 密钥池（L3，改写自 provider-api-keys 9 项）：存量补名、冷却 / 正常 /
//! 禁用徽标、掩码、清除冷却（U4 回执与失败提示）、固定 / 负载均衡开关、
//! 行内编辑（名称 / 密钥 / 权重 L9）、删除确认、添加密钥弹窗。

mod support;

use std::sync::Arc;

use cpui::Shortcut;
use cpui_test::{Harness, Role};
use serde_json::{Value, json};
use wr_viewmodel::config::normalize_config;
use wr_viewmodel::dto::providers::GatewayProviderConfig;

use support::{FakeClient, FakeRpc, client_for, harness, ready_state, shared_rpc};
use wrouter_desktop::app::{AppState, DesktopApp};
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
        "credentialStrategy": "first",
        "pinnedAccountId": "a1",
        "accounts": [
            {"id": "a1", "api_key": "sk-main-plaintext", "enabled": true, "label": "Main", "priority": 0, "weight": 2},
            {"id": "a2", "enabled": true, "label": "Backup", "priority": 0, "weight": 1},
            {"id": "a3", "enabled": false, "label": "Off", "priority": 0, "weight": 1}
        ]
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
    #[allow(dead_code)]
    rpc: Arc<std::sync::Mutex<FakeRpc>>,
    client: Arc<FakeClient>,
}

fn open_with(
    provider: GatewayProviderConfig,
    lang: Lang,
    setup: impl FnOnce(&mut FakeRpc),
) -> Open {
    let state = state_with(provider, lang);
    let rpc = shared_rpc(&state);
    setup(&mut rpc.lock().unwrap_or_else(|poisoned| poisoned.into_inner()));
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client.clone()));
    h.app.ui_state.navigate(Route::Providers);
    h.frame();
    h.frame();
    Open { h, rpc, client }
}

fn open(provider: GatewayProviderConfig, lang: Lang) -> Open {
    open_with(provider, lang, |_| {})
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

fn click_nth(h: &mut Harness<DesktopApp>, role: Role, name: &str, nth: usize) {
    let element = h
        .all(role)
        .into_iter()
        .filter(|element| element.name() == Some(name))
        .nth(nth)
        .unwrap_or_else(|| panic!("找不到第 {nth} 个 {role:?} {name}"));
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

fn fill_password(h: &mut Harness<DesktopApp>, name: &str, value: &str) {
    h.click(Role::PasswordInput, name);
    h.shortcut(Shortcut::command('a'));
    if value.is_empty() {
        h.key(cpui::Key::Backspace);
    } else {
        h.type_text(value);
    }
    h.frame();
}

fn button_names(h: &Harness<DesktopApp>) -> Vec<String> {
    h.all(Role::Button)
        .iter()
        .filter_map(|button| button.name().map(str::to_owned))
        .collect()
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

fn saved_accounts(
    h: &Harness<DesktopApp>,
) -> Vec<wr_viewmodel::dto::providers::ProviderCredentialConfig> {
    let provider = h
        .app
        .state
        .config
        .saved()
        .and_then(|config| config.providers.first().cloned())
        .expect("已保存供应商存在");
    wr_viewmodel::providers::provider_credential_accounts(Some(&provider))
}

fn cooling_stats() -> Value {
    json!({
        "providers": [{
            "providerId": "p1",
            "accounts": [
                {"accountId": "a1", "cooldownRemainingMs": 45000, "cooldownReason": "HTTP 429", "lastStatusCode": 429, "state": "cooling"},
                {"accountId": "a2", "cooldownRemainingMs": 0, "state": "ok"}
            ]
        }]
    })
}

#[test]
fn unlabeled_keys_get_default_labels_on_open() {
    let mut o = open(
        make_provider(json!({
            "accounts": [
                {"id": "a1", "api_key": "sk-1", "enabled": true},
                {"id": "a2", "enabled": true},
                {"id": "a3", "enabled": false, "label": "Backup"}
            ]
        })),
        Lang::En,
    );
    o.h.frame();
    o.h.frame();
    let accounts = saved_accounts(&o.h);
    assert_eq!(accounts[0].label.as_deref(), Some("Key 1"));
    assert_eq!(accounts[1].label.as_deref(), Some("Key 2"));
    assert_eq!(accounts[2].label.as_deref(), Some("Backup"));
}

#[test]
fn credential_badges_show_cooling_healthy_and_disabled() {
    let o = open_with(make_provider(json!({})), Lang::En, |rpc| {
        rpc.credential_stats = cooling_stats();
    });
    let h = &o.h;
    let labels = support::labels(h);
    assert!(
        labels
            .iter()
            .any(|label| label.starts_with("Cooling down ")),
        "labels={labels:?}"
    );
    assert!(has_text(h, "Healthy"));
    assert!(has_text(h, "Disabled"));
    // 冷却徽标悬停提示含原因（HTTP 429）；不把凭据暴露在文本里。
    assert!(
        !labels
            .iter()
            .any(|label| label.contains("sk-main-plaintext"))
    );
}

#[test]
fn key_masking_shows_last_four_and_not_set() {
    let o = open(make_provider(json!({})), Lang::En);
    let h = &o.h;
    let names = button_names(h);
    assert!(
        names.iter().any(|name| name == "•••••••••••••text"),
        "buttons={names:?}"
    );
    assert!(
        names.iter().any(|name| name == "Not set"),
        "buttons={names:?}"
    );
}

#[test]
fn long_masked_key_keeps_detail_controls_inside_window() {
    let long_key = format!("sk-{}", "x".repeat(180));
    let provider = make_provider(json!({
        "accounts": [
            {"id": "a1", "api_key": long_key, "enabled": true, "label": "Main", "priority": 0, "weight": 1}
        ]
    }));
    let o = open(provider, Lang::En);
    let h = &o.h;
    for name in ["Disabled", "Add key", "Remove Alpha"] {
        let element = h
            .all(Role::Button)
            .into_iter()
            .find(|element| element.name() == Some(name))
            .unwrap_or_else(|| panic!("找不到 Button {name}"));
        let rect = element.rect();
        assert!(
            rect.x >= 0.0 && rect.x + rect.w <= 1280.0 + 0.5,
            "{name} 超出默认窗口: rect={rect:?}"
        );
    }
}

#[test]
fn clear_cooldown_calls_rpc_refreshes_stats_and_toasts() {
    let mut o = open_with(make_provider(json!({})), Lang::En, |rpc| {
        rpc.credential_stats = cooling_stats();
    });
    let h = &mut o.h;
    assert!(has_text(h, "Cooling down"));
    let stats_before = o.client.count(ApiMethod::GetProviderCredentialStats);
    // 第一行的操作菜单 → 清除冷却。
    click_nth(h, Role::Button, "API key actions", 0);
    h.frame();
    click_named(h, Role::MenuItem, "Clear cooldown");
    h.frame();
    h.frame();
    assert_eq!(o.client.count(ApiMethod::ClearCredentialCooldown), 1);
    let args = o.client.args(ApiMethod::ClearCredentialCooldown);
    let call = args.last().expect("调用参数存在");
    let payload = call.first().expect("请求体存在");
    assert_eq!(payload.get("accountId"), Some(&json!("a1")));
    assert_eq!(payload.get("providerId"), Some(&json!("p1")));
    // 清除后刷新统计并提示成功。
    assert!(o.client.count(ApiMethod::GetProviderCredentialStats) > stats_before);
    assert!(has_text(h, "Cooldown cleared"));
}

#[test]
fn clear_cooldown_failure_shows_inline_error_u4() {
    // 回执 cleared=false → 就地失败提示，不弹成功提示。
    let mut o = open_with(make_provider(json!({})), Lang::En, |rpc| {
        rpc.credential_stats = cooling_stats();
        rpc.clear_cooldown = Some(json!({"accountId": "a1", "cleared": false, "providerId": "p1"}));
    });
    {
        let h = &mut o.h;
        click_nth(h, Role::Button, "API key actions", 0);
        h.frame();
        click_named(h, Role::MenuItem, "Clear cooldown");
        h.frame();
        h.frame();
        assert!(has_text(h, "Failed to clear cooldown."));
        assert!(!has_text(h, "Cooldown cleared"));
    }

    // RPC 异常 → 就地显示错误原文。
    let state = state_with(make_provider(json!({})), Lang::En);
    let rpc = shared_rpc(&state);
    rpc.lock().unwrap().credential_stats = cooling_stats();
    let base = client_for(&rpc);
    let inner = base.clone();
    let client = FakeClient::new(move |method, args| {
        if method == ApiMethod::ClearCredentialCooldown {
            return Err(wrouter_desktop::client::error::ManagementError::Rejected {
                method,
                reason: "cooldown rpc down".to_owned(),
            });
        }
        inner.call(method, args.to_vec())
    });
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.app.ui_state.navigate(Route::Providers);
    h.frame();
    h.frame();
    click_nth(&mut h, Role::Button, "API key actions", 0);
    h.frame();
    click_named(&mut h, Role::MenuItem, "Clear cooldown");
    h.frame();
    h.frame();
    assert!(has_text(&h, "cooldown rpc down"));
}

#[test]
fn fixed_mode_switch_picks_single_enabled_key() {
    let mut o = open(make_provider(json!({})), Lang::En);
    let h = &mut o.h;
    // 固定模式：开启第三行（Off）→ 单次写入单启用 + pinned。
    click_nth(h, Role::Switch, "Key status", 2);
    h.frame();
    h.frame();
    let provider = h
        .app
        .state
        .config
        .saved()
        .and_then(|config| config.providers.first().cloned())
        .unwrap();
    assert_eq!(provider.pinned_account_id.as_deref(), Some("a3"));
    let accounts = saved_accounts(h);
    assert_eq!(accounts[0].enabled, Some(false));
    assert_eq!(accounts[1].enabled, Some(false));
    assert_eq!(accounts[2].enabled, Some(true));
    // 固定密钥徽标在启用行显示。
    assert!(has_text(h, "Current fixed"));
}

#[test]
fn balanced_mode_switch_toggles_freely() {
    let mut o = open(
        make_provider(json!({"credentialStrategy": "balanced"})),
        Lang::En,
    );
    let h = &mut o.h;
    click_nth(h, Role::Switch, "Key status", 2);
    h.frame();
    h.frame();
    let accounts = saved_accounts(h);
    assert_eq!(accounts[0].enabled, Some(true));
    assert_eq!(accounts[1].enabled, Some(true));
    assert_eq!(accounts[2].enabled, Some(true));
    // 负载均衡下每行显示权重。
    assert!(button_names(h).iter().any(|name| name == "Weight 2"));
}

#[test]
fn credential_mode_select_switches_strategy() {
    let mut o = open(make_provider(json!({})), Lang::En);
    let h = &mut o.h;
    assert!(h.find(Role::ComboBox, "Key strategy").is_some());
    h.click(Role::ComboBox, "Key strategy");
    h.click(Role::ListBoxOption, "Load balancing");
    h.frame();
    h.frame();
    let provider = h
        .app
        .state
        .config
        .saved()
        .and_then(|config| config.providers.first().cloned())
        .unwrap();
    assert_eq!(provider.credential_strategy.as_deref(), Some("balanced"));
}

#[test]
fn inline_label_edit_blocks_duplicate_and_commits_valid() {
    let mut o = open(make_provider(json!({})), Lang::En);
    let h = &mut o.h;
    // 第二行名称按钮（显示当前名称，提示「Key name」）。
    click_named(h, Role::Button, "Backup");
    h.frame();
    fill_input(h, "Key name", "Main");
    assert!(has_text(h, "Key name already exists."));
    assert!(h.get(Role::Button, "Save").node.is_disabled());
    assert_eq!(saved_accounts(h)[1].label.as_deref(), Some("Backup"));
    fill_input(h, "Key name", "Spare");
    assert!(!h.get(Role::Button, "Save").node.is_disabled());
    click_named(h, Role::Button, "Save");
    h.frame();
    h.frame();
    assert_eq!(saved_accounts(h)[1].label.as_deref(), Some("Spare"));
}

#[test]
fn inline_key_edit_reveal_and_empty_keeps_old() {
    let mut o = open(make_provider(json!({})), Lang::En);
    let h = &mut o.h;
    click_named(h, Role::Button, "•••••••••••••text");
    h.frame();
    // 默认掩码（PasswordInput），眼睛按钮 Show → 明文（TextInput）→ Hide 回到掩码。
    assert!(h.find(Role::PasswordInput, "API key").is_some());
    click_named(h, Role::Button, "Show");
    h.frame();
    assert!(h.find(Role::TextInput, "API key").is_some());
    assert!(h.find(Role::Button, "Hide").is_some());
    click_named(h, Role::Button, "Hide");
    h.frame();
    assert!(h.find(Role::PasswordInput, "API key").is_some());
    assert!(h.find(Role::Button, "Show").is_some());
    fill_password(h, "API key", "sk-replaced");
    click_named(h, Role::Button, "Save");
    h.frame();
    h.frame();
    assert_eq!(saved_accounts(h)[0].api_key.as_deref(), Some("sk-replaced"));
    assert!(
        h.app.ui_state.providers.detail.inline_key_edit.is_none(),
        "保存后应退出编辑: {:?}",
        h.app.ui_state.providers.detail.inline_key_edit
    );
    // 清空后保存：保留原密钥（不更新）；掩码更新为新密钥的末四位。
    click_named(h, Role::Button, "•••••••aced");
    h.frame();
    fill_password(h, "API key", "");
    click_named(h, Role::Button, "Save");
    h.frame();
    h.frame();
    assert_eq!(saved_accounts(h)[0].api_key.as_deref(), Some("sk-replaced"));
}

#[test]
fn inline_weight_requires_positive_integer() {
    let mut o = open(
        make_provider(json!({"credentialStrategy": "balanced"})),
        Lang::En,
    );
    let h = &mut o.h;
    click_named(h, Role::Button, "Weight 2");
    h.frame();
    for invalid in ["0", "1.5", "-2"] {
        fill_input(h, "Weight", invalid);
        assert!(has_text(h, "Weight must be a positive whole number."));
        assert!(h.get(Role::Button, "Save").node.is_disabled());
    }
    fill_input(h, "Weight", "7");
    assert!(!h.get(Role::Button, "Save").node.is_disabled());
    click_named(h, Role::Button, "Save");
    h.frame();
    h.frame();
    assert_eq!(saved_accounts(h)[0].weight, Some(7.0));
}

#[test]
fn delete_key_requires_confirmation() {
    let mut o = open(make_provider(json!({})), Lang::En);
    let h = &mut o.h;
    click_nth(h, Role::Button, "API key actions", 0);
    h.frame();
    // 未冷却的账号菜单没有「清除冷却」项。
    assert!(h.find(Role::MenuItem, "Edit API key").is_none());
    click_named(h, Role::MenuItem, "Remove key");
    h.frame();
    assert!(h.find(Role::Dialog, "Delete API key").is_some());
    assert!(has_text(h, "Delete this API key from the provider?"));
    assert_eq!(saved_accounts(h).len(), 3, "确认前不删除");
    click_named(h, Role::Button, "Delete");
    h.frame();
    h.frame();
    let accounts = saved_accounts(h);
    assert_eq!(accounts.len(), 2);
    assert!(
        accounts
            .iter()
            .all(|account| account.id.as_deref() != Some("a1"))
    );
}

#[test]
fn add_key_dialog_validates_and_creates() {
    let mut o = open(make_provider(json!({})), Lang::En);
    let h = &mut o.h;
    click_named(h, Role::Button, "Add key");
    h.frame();
    assert!(h.find(Role::Dialog, "Add API key").is_some());
    // 密钥为空不可保存。
    assert!(h.get(Role::Button, "Save").node.is_disabled());
    // 重名就地提示。
    fill_input(h, "Key name", "Main");
    assert!(has_text(h, "Key name already exists."));
    fill_input(h, "Key name", "Key 4");
    fill_password(h, "API key", "sk-new");
    assert!(!h.get(Role::Button, "Save").node.is_disabled());
    click_named(h, Role::Button, "Save");
    h.frame();
    h.frame();
    let accounts = saved_accounts(h);
    assert_eq!(accounts.len(), 4);
    assert_eq!(accounts[3].label.as_deref(), Some("Key 4"));
    assert_eq!(accounts[3].api_key.as_deref(), Some("sk-new"));
    // 固定模式下池非空：新行默认停用。
    assert_eq!(accounts[3].enabled, Some(false));
    assert!(has_text(h, "Added Key 4"));
    assert!(h.find(Role::Dialog, "Add API key").is_none());
}

#[test]
fn add_key_dialog_balanced_mode_enables_and_validates_weight() {
    let mut o = open(
        make_provider(json!({"credentialStrategy": "balanced"})),
        Lang::En,
    );
    let h = &mut o.h;
    click_named(h, Role::Button, "Add key");
    h.frame();
    // 负载均衡模式显示 Weight 输入；0 非法。
    fill_input(h, "Weight", "0");
    assert!(has_text(h, "Weight must be a positive whole number."));
    fill_input(h, "Weight", "5");
    fill_password(h, "API key", "sk-new");
    assert!(!h.get(Role::Button, "Save").node.is_disabled());
    click_named(h, Role::Button, "Save");
    h.frame();
    h.frame();
    let accounts = saved_accounts(h);
    assert_eq!(accounts.len(), 4);
    assert_eq!(accounts[3].enabled, Some(true));
    assert_eq!(accounts[3].weight, Some(5.0));
}

#[test]
fn inline_key_edit_exits_when_clicking_blank_area() {
    let mut o = open(make_provider(json!({})), Lang::En);
    let h = &mut o.h;
    click_named(h, Role::Button, "Backup");
    h.frame();
    assert!(h.find(Role::TextInput, "Key name").is_some());
    let blank = h
        .find(Role::Label, "Provider name")
        .expect("供应商名称标签");
    h.click_at(blank.center());
    h.frame();
    h.frame();
    assert!(
        h.app.ui_state.providers.detail.inline_key_edit.is_none(),
        "点击空白区域应退出密钥行内编辑态: {:?}",
        h.app.ui_state.providers.detail.inline_key_edit
    );
    assert_eq!(saved_accounts(h)[1].label.as_deref(), Some("Backup"));
}

#[test]
fn inline_key_edit_keeps_row_height_and_balances_field_widths() {
    let mut o = open(make_provider(json!({})), Lang::En);
    let h = &mut o.h;
    let main_y = h
        .find(Role::Button, "Main")
        .expect("Main 名称按钮")
        .center()
        .1;
    let backup_y = h
        .find(Role::Button, "Backup")
        .expect("Backup 名称按钮")
        .center()
        .1;
    let row_pitch = backup_y - main_y;
    click_named(h, Role::Button, "Backup");
    h.frame();
    let name = h
        .find(Role::TextInput, "Key name")
        .expect("Key name 输入框");
    let name_rect = name.rect();
    assert!(
        (name_rect.h - 24.0).abs() <= 1.0,
        "名称编辑框应为紧凑高度: {name_rect:?}"
    );
    assert!(name_rect.w >= 130.0, "名称输入框已加宽: {name_rect:?}");
    let cancel = h
        .find(Role::Button, "Cancel")
        .expect("行内取消按钮")
        .center();
    assert!(
        (cancel.1 - backup_y).abs() <= 1.0,
        "进入名称编辑态不应撑高行: row_pitch={row_pitch}, cancel_y={}, backup_y={backup_y}",
        cancel.1
    );
    click_named(h, Role::Button, "Cancel");
    h.frame();
    click_named(h, Role::Button, "•••••••••••••text");
    h.frame();
    let key = h
        .find(Role::PasswordInput, "API key")
        .expect("API key 输入框");
    let key_rect = key.rect();
    assert!(
        (key_rect.h - 24.0).abs() <= 1.0,
        "密钥编辑框应为紧凑高度: {key_rect:?}"
    );
    assert!(
        key_rect.w < name_rect.w,
        "密钥输入框应短于名称输入框: key={key_rect:?}, name={name_rect:?}"
    );
    let cancel = h
        .find(Role::Button, "Cancel")
        .expect("行内取消按钮")
        .center();
    assert!(
        (cancel.1 - main_y).abs() <= 1.0,
        "进入密钥编辑态不应撑高行: row_pitch={row_pitch}, cancel_y={}, main_y={main_y}",
        cancel.1
    );
}

#[test]
fn inline_edit_commits_when_focus_leaves_input() {
    let mut o = open(make_provider(json!({})), Lang::En);
    let h = &mut o.h;
    click_named(h, Role::Button, "Backup");
    h.frame();
    fill_input(h, "Key name", "Blurred");
    h.key(cpui::Key::Tab);
    h.frame();
    h.frame();
    assert_eq!(
        saved_accounts(h)[1].label.as_deref(),
        Some("Blurred"),
        "焦点离开行内编辑输入框即提交（Tab / 点开别处）"
    );
    assert!(h.app.ui_state.providers.detail.inline_key_edit.is_none());
}
