//! P5 路由密钥页（L3，移植 `api-keys.test.tsx` 30 项 + 缺陷回归 L11/U1/U2）：
//! 列表 9 列结构、有效状态与筛选、用量与额度列、空态与行操作、
//! 新建 / 编辑 / 创建成功弹窗、复制反馈与额度就地校验。

mod support;

use std::sync::{Arc, Mutex};

use cpui::Shortcut;
use cpui_test::{Harness, Role};
use serde_json::{Value, json};
use wr_viewmodel::config::normalize_config;
use wr_viewmodel::datetime::{format_date_with_optional_year, format_timestamp_parts};
use wr_viewmodel::dto::{ApiKeyConfig, AppConfig};

use support::{FakeClient, client_for, harness, ready_state, shared_rpc};
use wrouter_desktop::app::{AppState, DesktopApp};
use wrouter_desktop::client::error::ManagementError;
use wrouter_desktop::client::management::ApiMethod;
use wrouter_desktop::features::api_keys::ApiKeyStatusFilter;
use wrouter_desktop::features::config::ConfigKernel;
use wrouter_desktop::features::shell::Route;
use wrouter_desktop::ui::i18n::Lang;

fn state_with(mutate: impl FnOnce(&mut AppConfig), lang: Lang) -> AppState {
    let mut state = ready_state(lang);
    let mut config = support::sample_config();
    mutate(&mut config);
    state.config = ConfigKernel::ready(normalize_config(config));
    state
}

fn key_json(options: Value) -> Value {
    let id = options
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("k1")
        .to_owned();
    let mut base = json!({
        "createdAt": "2026-12-02T12:00:00.000Z",
        "enabled": true,
        "id": id,
        "key": format!("sk-{id}-secret-value-0000"),
        "name": "ZCode"
    });
    if let (Some(target), Some(overrides)) = (base.as_object_mut(), options.as_object()) {
        for (key, value) in overrides {
            if !value.is_null() {
                target.insert(key.clone(), value.clone());
            }
        }
    }
    base
}

fn key_config(value: Value) -> ApiKeyConfig {
    serde_json::from_value(value).expect("样本密钥可反序列化")
}

fn open_app(app: DesktopApp) -> Harness<DesktopApp> {
    let mut h = harness(app);
    h.app.ui_state.navigate(Route::ApiKeys);
    h.frame();
    h.frame();
    h
}

fn open(state: AppState) -> Harness<DesktopApp> {
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.app.ui_state.navigate(Route::ApiKeys);
    h.frame();
    h.frame();
    h
}

fn open_with_rpc(state: AppState, rpc: &Arc<Mutex<support::FakeRpc>>) -> Harness<DesktopApp> {
    let client = client_for(rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.app.ui_state.navigate(Route::ApiKeys);
    h.frame();
    h.frame();
    h
}

fn fill(h: &mut Harness<DesktopApp>, name: &str, value: &str) {
    h.click(Role::TextInput, name);
    h.shortcut(Shortcut::command('a'));
    h.type_text(value);
}

fn click_first_named(h: &mut Harness<DesktopApp>, name: &str) {
    let element = h
        .all(Role::Button)
        .into_iter()
        .find(|element| element.name() == Some(name))
        .unwrap_or_else(|| panic!("找不到按钮 {name}"));
    h.click_at(element.center());
}

fn click_last_named(h: &mut Harness<DesktopApp>, name: &str) {
    let element = h
        .all(Role::Button)
        .into_iter()
        .rev()
        .find(|element| element.name() == Some(name))
        .unwrap_or_else(|| panic!("找不到按钮 {name}"));
    h.click_at(element.center());
}

fn label_count(h: &Harness<DesktopApp>, text: &str) -> usize {
    support::labels(h)
        .iter()
        .filter(|label| *label == text)
        .count()
}

fn any_label_contains(h: &Harness<DesktopApp>, needle: &str) -> bool {
    support::labels(h)
        .iter()
        .any(|label| label.contains(needle))
}

fn open_add_dialog(h: &mut Harness<DesktopApp>) {
    click_first_named(h, "Add");
    assert!(
        h.find(Role::Dialog, "Add Routing Key").is_some(),
        "新建路由密钥弹窗应打开"
    );
}

// ---------------------------------------------------------------------------
// ApiKeysView 列表结构（6 项）
// ---------------------------------------------------------------------------

#[test]
fn list_renders_nine_column_headers_without_legacy_columns() {
    let state = state_with(
        |config| {
            config.api_keys = vec![key_config(key_json(json!({
                "id": "k1",
                "key": "sk-plain-secret-value-0001",
                "name": "ZCode"
            })))];
        },
        Lang::En,
    );
    let h = open(state);
    for header in [
        "Key name",
        "Routing key",
        "Status",
        "Calls",
        "Token",
        "Cost",
        "Last used",
        "Created",
    ] {
        assert!(
            support::has_label(&h, header),
            "缺少表头 {header}，labels={:?}",
            support::labels(&h)
        );
    }
    for removed in [
        "Gateway endpoint",
        "Secret",
        "Quota",
        "Models",
        "Unlimited",
        "All models",
    ] {
        assert!(!support::has_label(&h, removed), "{removed} 不应出现");
    }
    assert!(support::has_label(&h, "ZCode"), "名称列");
    assert!(
        support::has_label(&h, "sk-pla******0001"),
        "掩码列，labels={:?}",
        support::labels(&h)
    );
}

#[test]
fn reveal_toggles_plaintext_and_copy_writes_clipboard_with_feedback() {
    let state = state_with(
        |config| {
            config.api_keys = vec![key_config(key_json(json!({
                "id": "k1",
                "key": "sk-plain-secret-value-0001",
                "name": "ZCode"
            })))];
        },
        Lang::En,
    );
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let records = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = records.clone();
    let mut app = DesktopApp::for_harness_with_client(state, client);
    app.ui_state.set_clipboard(move |text| {
        sink.lock().unwrap().push(text.to_owned());
        true
    });
    let mut h = open_app(app);

    h.click(Role::Button, "Show routing key");
    assert!(
        support::has_label(&h, "sk-plain-secret-value-0001"),
        "显示明文，labels={:?}",
        support::labels(&h)
    );
    assert!(h.find(Role::Button, "Hide routing key").is_some());
    h.click(Role::Button, "Hide routing key");
    assert!(!support::has_label(&h, "sk-plain-secret-value-0001"));
    assert!(support::has_label(&h, "sk-pla******0001"));

    h.click(Role::Button, "Copy routing key");
    h.frame();
    assert_eq!(
        records.lock().unwrap().as_slice(),
        ["sk-plain-secret-value-0001"]
    );
    assert!(
        h.find(Role::Button, "Copied").is_some(),
        "复制成功进入已复制反馈"
    );
    let statuses: Vec<String> = h
        .all(Role::Status)
        .iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .collect();
    assert!(
        statuses
            .iter()
            .any(|text| text.contains("Copied routing key")),
        "复制成功提示，statuses={statuses:?}"
    );
}

#[test]
fn masked_key_sits_next_to_copy_and_reveal_buttons() {
    let state = state_with(
        |config| {
            config.api_keys = vec![key_config(key_json(json!({
                "id": "k1",
                "key": "sk-plain-secret-value-0001",
                "name": "ZCode"
            })))];
        },
        Lang::En,
    );
    let h = open(state);
    let masked = h.get(Role::Label, "sk-pla******0001");
    let copy = h.get(Role::Button, "Copy routing key");
    let reveal = h.get(Role::Button, "Show routing key");
    let masked_rect = masked.rect();
    let copy_rect = copy.rect();
    let reveal_rect = reveal.rect();
    assert!(
        (copy_rect.x - (masked_rect.x + masked_rect.w)).abs() < 80.0,
        "复制按钮应紧邻密钥值（masked={masked_rect:?} copy={copy_rect:?}）"
    );
    assert!(
        (reveal_rect.x - (copy_rect.x + copy_rect.w)).abs() < 60.0,
        "显示按钮紧随复制按钮"
    );
}

#[test]
fn created_and_last_used_show_absolute_timestamps() {
    let created_iso = "2026-12-02T12:34:00Z";
    let last_used_iso = "2026-12-03T09:05:00Z";
    let state = state_with(
        |config| {
            config.api_keys = vec![key_config(key_json(json!({
                "id": "k1",
                "name": "ZCode",
                "createdAt": created_iso
            })))];
        },
        Lang::En,
    );
    let rpc = shared_rpc(&state);
    rpc.lock().unwrap().last_used = json!({ "k1": last_used_iso });
    let h = open_with_rpc(state, &rpc);

    let (created_date, created_time, _) =
        format_timestamp_parts(created_iso, wr_viewmodel::Lang::En).unwrap();
    let (used_date, used_time, _) =
        format_timestamp_parts(last_used_iso, wr_viewmodel::Lang::En).unwrap();
    assert!(support::has_label(&h, &created_date), "创建日期");
    assert!(support::has_label(&h, &created_time), "创建时间");
    assert!(support::has_label(&h, &used_date), "最后使用日期");
    assert!(support::has_label(&h, &used_time), "最后使用时间");
    assert!(!any_label_contains(&h, "ago"), "不显示相对时间");
}

#[test]
fn model_limit_badge_appears_only_when_models_restricted() {
    let state = state_with(
        |config| {
            config.api_keys = vec![
                key_config(key_json(json!({"id": "k1", "name": "Open"}))),
                key_config(key_json(json!({
                    "id": "k2",
                    "name": "Locked",
                    "models": ["prov/m1", "prov/m2"]
                }))),
            ];
        },
        Lang::En,
    );
    let h = open(state);
    assert!(
        support::has_label(&h, "2 models"),
        "设了模型限制才显示计数标记，labels={:?}",
        support::labels(&h)
    );
    assert!(!support::has_label(&h, "All models"));
}

#[test]
fn refresh_button_refetches_usage_and_last_used() {
    let state = state_with(
        |config| config.api_keys = vec![key_config(key_json(json!({"id": "k1", "name": "ZCode"})))],
        Lang::En,
    );
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client.clone()));
    h.app.ui_state.navigate(Route::ApiKeys);
    h.frame();
    h.frame();
    assert_eq!(
        client.count(ApiMethod::GetApiKeyQuotaUsage),
        1,
        "进入页面自动拉取"
    );
    assert_eq!(client.count(ApiMethod::GetApiKeyLastUsed), 1);

    h.click(Role::Button, "Refresh usage");
    h.frame();
    assert_eq!(
        client.count(ApiMethod::GetApiKeyQuotaUsage),
        2,
        "刷新按钮重拉"
    );
    assert_eq!(client.count(ApiMethod::GetApiKeyLastUsed), 2);

    h.app.ui_state.api_keys.usage_loading = true;
    h.frame();
    assert!(
        h.get(Role::Button, "Refresh usage").node.is_disabled(),
        "用量刷新在途时禁用按钮，避免连点作废在途回包"
    );
}

// ---------------------------------------------------------------------------
// ApiKeysView 有效状态与筛选（4 项）
// ---------------------------------------------------------------------------

fn four_keys() -> Vec<ApiKeyConfig> {
    vec![
        key_config(key_json(json!({"id": "k-on", "name": "On Key"}))),
        key_config(key_json(
            json!({"id": "k-off", "name": "Off Key", "enabled": false}),
        )),
        key_config(key_json(json!({
            "id": "k-old",
            "name": "Old Key",
            "expiresAt": "2000-01-01T00:00:00.000Z"
        }))),
        key_config(key_json(json!({
            "id": "k-dry",
            "name": "Dry Key",
            "limits": {"maxCost": 1, "maxCostCurrency": "USD", "quotaWindowMs": 86_400_000}
        }))),
    ]
}

fn four_keys_state() -> AppState {
    state_with(|config| config.api_keys = four_keys(), Lang::En)
}

fn dry_usage(rpc: &Arc<Mutex<support::FakeRpc>>) {
    rpc.lock().unwrap().quota_usage = json!({
        "k-dry": { "costUsd": 1, "windowMs": 86_400_000 }
    });
}

#[test]
fn effective_status_is_mutually_exclusive_and_counts_sum_to_total() {
    let state = four_keys_state();
    let rpc = shared_rpc(&state);
    dry_usage(&rpc);
    let h = open_with_rpc(state, &rpc);
    assert!(
        support::has_label(&h, "Quota exhausted"),
        "额度用尽的密钥显示额度用尽，labels={:?}",
        support::labels(&h)
    );
    assert_eq!(label_count(&h, "Enabled"), 1, "过期密钥不再显示启用");
    assert_eq!(label_count(&h, "Expired"), 1);
    assert_eq!(label_count(&h, "Disabled"), 1);
    assert_eq!(label_count(&h, "Quota exhausted"), 1);
    let count_of = |name: &str| {
        h.get(Role::RadioButton, name)
            .node
            .description()
            .map(str::to_owned)
    };
    assert_eq!(count_of("All"), Some("4".to_owned()));
    assert_eq!(count_of("Enabled"), Some("1".to_owned()));
    assert_eq!(count_of("Disabled"), Some("1".to_owned()));
    assert_eq!(count_of("Expired"), Some("1".to_owned()));
    assert_eq!(count_of("Quota exhausted"), Some("1".to_owned()));
}

#[test]
fn expiry_subline_only_shows_for_keys_with_expiration() {
    let state = state_with(
        |config| {
            config.api_keys = vec![
                key_config(key_json(json!({"id": "k-on", "name": "On Key"}))),
                key_config(key_json(json!({
                    "id": "k-old",
                    "name": "Old Key",
                    "expiresAt": "2000-01-01T00:00:00.000Z"
                }))),
            ];
        },
        Lang::En,
    );
    let h = open(state);
    let expiry_lines = support::labels(&h)
        .into_iter()
        .filter(|label| label.starts_with("Expires "))
        .count();
    assert_eq!(expiry_lines, 1, "只有设了过期时间的密钥有副行");
    let expected =
        format_date_with_optional_year("2000-01-01T00:00:00.000Z", wr_viewmodel::Lang::En)
            .expect("日期可格式化");
    assert!(
        support::has_label(&h, &format!("Expires {expected}")),
        "过期日副行，labels={:?}",
        support::labels(&h)
    );
}

#[test]
fn status_filter_chip_keeps_only_matching_keys() {
    let state = four_keys_state();
    let rpc = shared_rpc(&state);
    dry_usage(&rpc);
    let mut h = open_with_rpc(state, &rpc);
    h.click(Role::RadioButton, "Quota exhausted");
    h.frame();
    assert!(support::has_label(&h, "Dry Key"));
    assert!(!support::has_label(&h, "On Key"), "被筛掉的密钥不显示");
    assert!(!support::has_label(&h, "Off Key"));
}

#[test]
fn no_match_offers_clear_filters_and_restores_list() {
    let state = state_with(
        |config| {
            config.api_keys = vec![
                key_config(key_json(json!({"id": "k-on", "name": "On Key"}))),
                key_config(key_json(
                    json!({"id": "k-off", "name": "Off Key", "enabled": false}),
                )),
            ];
        },
        Lang::En,
    );
    let mut h = open(state);
    h.click(Role::RadioButton, "Disabled");
    h.frame();
    assert!(support::has_label(&h, "Off Key"));
    fill(&mut h, "Search routing keys", "zzz");
    assert!(
        support::has_label(&h, "No matching routing keys"),
        "无结果态，labels={:?}",
        support::labels(&h)
    );
    h.click(Role::Button, "Clear filters");
    h.frame();
    assert!(!support::has_label(&h, "No matching routing keys"));
    assert!(support::has_label(&h, "On Key"));
    assert_eq!(
        h.app.ui_state.api_keys.status_filter,
        ApiKeyStatusFilter::All
    );
    assert_eq!(h.app.ui_state.api_keys.query, "");
}

// ---------------------------------------------------------------------------
// ApiKeysView 用量与额度列（5 项）
// ---------------------------------------------------------------------------

#[test]
fn unlimited_keys_show_cumulative_usage() {
    let state = state_with(
        |config| config.api_keys = vec![key_config(key_json(json!({"id": "k1", "name": "ZCode"})))],
        Lang::En,
    );
    let rpc = shared_rpc(&state);
    rpc.lock().unwrap().quota_usage = json!({
        "k1": { "totals": { "costUsd": 1.7083, "requestCount": 2768, "totalTokens": 5_200_000 } }
    });
    let h = open_with_rpc(state, &rpc);
    assert!(
        support::has_label(&h, "2.8K"),
        "调用次数 compact，labels={:?}",
        support::labels(&h)
    );
    assert!(support::has_label(&h, "5.2M"), "Token 累计");
    assert!(support::has_label(&h, "¥12.30"), "成本累计按展示币种换算");
    assert!(
        !support::has_label(&h, "All time"),
        "没设额度不显示窗口标签"
    );
}

#[test]
fn missing_totals_render_placeholder_dashes() {
    let state = state_with(
        |config| config.api_keys = vec![key_config(key_json(json!({"id": "k1", "name": "ZCode"})))],
        Lang::En,
    );
    let h = open(state);
    assert_eq!(label_count(&h, "—"), 3, "调用 / Token / 成本三列占位");
}

#[test]
fn cost_quota_shows_used_limit_window_and_token_total() {
    let state = state_with(
        |config| {
            config.api_keys = vec![key_config(key_json(json!({
                "id": "k1",
                "name": "ZCode",
                "limits": {"maxCost": 17, "maxCostCurrency": "CNY", "quotaLifetime": true}
            })))];
        },
        Lang::En,
    );
    let rpc = shared_rpc(&state);
    rpc.lock().unwrap().quota_usage = json!({
        "k1": {
            "costUsd": 0.4444,
            "lifetime": true,
            "totals": { "costUsd": 0.4444, "requestCount": 6, "totalTokens": 9000 }
        }
    });
    let h = open_with_rpc(state, &rpc);
    assert!(
        support::has_label(&h, "¥3.20"),
        "已用金额，labels={:?}",
        support::labels(&h)
    );
    assert!(any_label_contains(&h, "/ ¥17.00"), "限额与已用同行");
    assert!(support::has_label(&h, "All time"), "窗口标签");
    assert!(support::has_label(&h, "9K"), "Token 没设额度仍显示累计用量");
}

#[test]
fn exhausted_quota_marks_status_and_red_amount() {
    let state = state_with(
        |config| {
            config.api_keys = vec![key_config(key_json(json!({
                "id": "k1",
                "name": "ZCode",
                "limits": {"maxCost": 1, "maxCostCurrency": "USD", "quotaWindowMs": 86_400_000}
            })))];
        },
        Lang::En,
    );
    let rpc = shared_rpc(&state);
    rpc.lock().unwrap().quota_usage = json!({
        "k1": { "costUsd": 1.25, "windowMs": 86_400_000 }
    });
    let h = open_with_rpc(state, &rpc);
    assert!(support::has_label(&h, "Quota exhausted"), "额度用尽状态");
    assert!(support::has_label(&h, "$1.25"), "已用金额");
    assert!(support::has_label(&h, "per day"), "窗口标签");
}

#[test]
fn invalid_timestamp_renders_dash_placeholder() {
    let state = state_with(
        |config| {
            config.api_keys = vec![key_config(key_json(json!({
                "id": "k1",
                "name": "ZCode",
                "createdAt": "not-a-date"
            })))];
        },
        Lang::En,
    );
    let h = open(state);
    assert!(label_count(&h, "-") > 0, "无效时间显示占位符");
}

// ---------------------------------------------------------------------------
// ApiKeysView 空状态与行操作（3 项）
// ---------------------------------------------------------------------------

#[test]
fn empty_list_states_consequence_and_opens_create_dialog() {
    let state = state_with(|config| config.api_keys = Vec::new(), Lang::En);
    let mut h = open(state);
    assert!(support::has_label(&h, "No routing keys configured"));
    assert!(support::has_label(
        &h,
        "Without a routing key, the gateway rejects every client request (401)."
    ));
    h.click(Role::Button, "Create a routing key");
    h.frame();
    assert!(h.find(Role::Dialog, "Add Routing Key").is_some());
}

#[test]
fn row_actions_toggle_edit_and_delete_with_confirmation() {
    let state = state_with(
        |config| {
            config.api_keys = vec![key_config(key_json(
                json!({"id": "key_a", "name": "ZCode"}),
            ))]
        },
        Lang::En,
    );
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client.clone()));
    h.app.ui_state.navigate(Route::ApiKeys);
    h.frame();
    h.frame();

    // 启停：直接触发保存（乐观应用）。
    h.click(Role::Button, "Disable routing key");
    h.frame();
    assert_eq!(client.count(ApiMethod::SaveApiKeys), 1);
    let saved = h.app.state.config.saved().unwrap();
    assert_eq!(saved.api_keys[0].enabled, Some(false), "禁用已落库");
    assert!(h.find(Role::Button, "Enable routing key").is_some());

    // 编辑：打开编辑弹窗。
    h.click(Role::Button, "Edit routing key");
    h.frame();
    assert!(h.find(Role::Dialog, "Edit Routing Key").is_some());
    click_last_named(&mut h, "Cancel");
    h.frame();
    assert!(h.find(Role::Dialog, "Edit Routing Key").is_none());

    // 删除：先二次确认，再删除。
    h.click(Role::Button, "Remove routing key");
    h.frame();
    assert!(h.find(Role::Dialog, "Delete Routing Key").is_some());
    h.click(Role::Button, "Delete");
    h.frame();
    assert_eq!(client.count(ApiMethod::SaveApiKeys), 2);
    let config = h.app.state.config.saved().unwrap();
    assert!(config.api_keys.is_empty(), "删除已落库");
    assert!(support::has_label(&h, "No routing keys configured"));
}

#[test]
fn save_error_shows_inside_list_card() {
    let state = state_with(
        |config| {
            config.api_keys = vec![key_config(key_json(
                json!({"id": "key_a", "name": "ZCode"}),
            ))]
        },
        Lang::En,
    );
    let rpc = shared_rpc(&state);
    let fallback = rpc.clone();
    let client = FakeClient::new(move |method, args| {
        if method == ApiMethod::SaveApiKeys {
            return Err(ManagementError::Rejected {
                method,
                reason: "save failed".to_owned(),
            });
        }
        fallback
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .handle(method, args)
    });
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.app.ui_state.navigate(Route::ApiKeys);
    h.frame();
    h.frame();
    h.click(Role::Button, "Disable routing key");
    h.frame();
    assert!(
        support::has_label(&h, "save failed"),
        "保存错误就地展示在列表卡内，labels={:?}",
        support::labels(&h)
    );
    let keys = &h.app.state.config.draft().unwrap().api_keys;
    assert!(
        keys[0].enabled != Some(false),
        "失败回滚：草稿里的密钥仍启用"
    );
    assert!(h.find(Role::Button, "Disable routing key").is_some());
}

// ---------------------------------------------------------------------------
// AddApiKeyDialog（8 项）
// ---------------------------------------------------------------------------

#[test]
fn add_dialog_has_no_switch_or_rate_limits_and_hints_are_tooltips_only() {
    let state = state_with(|config| config.api_keys = Vec::new(), Lang::En);
    let mut h = open(state);
    open_add_dialog(&mut h);
    assert!(h.all(Role::Switch).is_empty(), "没有启用 / 无限额度开关");
    for title in ["Basic info", "Expiration", "Quota settings"] {
        assert!(
            support::has_label(&h, title),
            "缺少章节 {title}，labels={:?}",
            support::labels(&h)
        );
    }
    assert!(
        h.find(Role::Button, "Model restrictions").is_some(),
        "模型限制折叠标题"
    );
    for removed in [
        "Add limit",
        "No limits configured",
        "Rate limits",
        "Enabled",
        "Unlimited quota",
    ] {
        assert!(!support::has_label(&h, removed), "{removed} 不应出现");
    }
    assert!(
        !support::has_label(&h, "Leave empty to allow all models"),
        "说明文字不直接渲染成正文"
    );
    assert!(
        h.find(Role::Button, "Leave empty to allow all models")
            .is_some(),
        "说明只作为问号浮窗内容"
    );
    assert!(
        h.find(
            Role::Button,
            "Presets count from creation. The key stops working at the expiry time."
        )
        .is_some()
    );
}

#[test]
fn empty_quota_fields_mean_unlimited_with_placeholder() {
    let state = state_with(|config| config.api_keys = Vec::new(), Lang::En);
    let mut h = open(state);
    open_add_dialog(&mut h);
    let token = h.get(Role::TextInput, "Token quota");
    let cost = h.get(Role::TextInput, "Cost quota");
    assert_eq!(token.node.value(), Some(""));
    assert_eq!(cost.node.value(), Some(""));
    fill(&mut h, "Name", "ZCode");
    assert!(
        h.app.ui_state.api_keys.can_submit_add(),
        "名称填了、额度留空即可提交"
    );
    let add = h
        .all(Role::Button)
        .into_iter()
        .rev()
        .find(|button| button.name() == Some("Add"))
        .expect("弹窗提交按钮");
    assert!(!add.node.is_disabled(), "留空额度不禁用提交");
}

#[test]
fn quota_fields_and_window_select_are_present_in_dialog() {
    let state = state_with(|config| config.api_keys = Vec::new(), Lang::En);
    let mut h = open(state);
    open_add_dialog(&mut h);
    assert!(h.find(Role::ComboBox, "Statistics window").is_some());
    assert!(h.find(Role::TextInput, "Cost quota").is_some());
    assert!(h.find(Role::TextInput, "Token quota").is_some());
}

#[test]
fn quota_controls_fill_dialog_width_and_currency_tab_lives_in_cost_header() {
    let state = state_with(|config| config.api_keys = Vec::new(), Lang::En);
    let mut h = open(state);
    open_add_dialog(&mut h);

    let name = h.get(Role::TextInput, "Name");
    let window = h.get(Role::ComboBox, "Statistics window");
    let cost = h.get(Role::TextInput, "Cost quota");
    let token = h.get(Role::TextInput, "Token quota");

    // 三列等宽铺满弹窗内容宽度（与顶部「Name」输入框同宽），列间距只留紧凑间隙。
    let widths = [window.rect().w, cost.rect().w, token.rect().w];
    assert!(
        (widths[0] - widths[1]).abs() <= 1.5 && (widths[1] - widths[2]).abs() <= 1.5,
        "三列应等宽: {widths:?}"
    );
    let span = token.rect().x + token.rect().w - window.rect().x;
    assert!(
        (span - name.rect().w).abs() <= 2.0,
        "额度三列应铺满弹窗输入区: span={span}, name={}",
        name.rect().w
    );
    let first_gap = cost.rect().x - (window.rect().x + window.rect().w);
    let second_gap = token.rect().x - (cost.rect().x + cost.rect().w);
    assert!(
        (0.0..=12.5).contains(&first_gap) && (0.0..=12.5).contains(&second_gap),
        "列间距不应留大空隙: first={first_gap}, second={second_gap}"
    );

    // 币种 TAB 在「费用限制」标题行内、输入框上方；高度接近标题行（明显小于输入框）。
    let label = h.get(Role::Label, "Cost quota");
    let cny = h.get(Role::RadioButton, "CNY");
    let usd = h.get(Role::RadioButton, "USD");
    assert!(
        (cny.center().1 - label.center().1).abs() <= 1.5
            && (usd.center().1 - label.center().1).abs() <= 1.5,
        "币种 TAB 应与标题同行: label={:?}, cny={:?}, usd={:?}",
        label.rect(),
        cny.rect(),
        usd.rect()
    );
    assert!(
        cny.rect().y + cny.rect().h <= cost.rect().y + 1.0,
        "币种 TAB 应在费用输入框上方: tab={:?}, input={:?}",
        cny.rect(),
        cost.rect()
    );
    assert!(
        cny.rect().h < cost.rect().h / 2.0 + 2.0,
        "TAB 应明显小于输入框高度: tab={}, input={}",
        cny.rect().h,
        cost.rect().h
    );
    let tab_gap = cny.rect().x - (label.rect().x + label.rect().w);
    assert!(
        (4.0..=16.0).contains(&tab_gap),
        "币种 TAB 应紧邻标题右侧: gap={tab_gap}, label={:?}, cny={:?}",
        label.rect(),
        cny.rect()
    );
}

#[test]
fn confirm_dialog_close_x_cancels_delete() {
    let state = state_with(
        |config| {
            config.api_keys = vec![key_config(key_json(json!({
                "id": "k1",
                "name": "ZCode"
            })))];
        },
        Lang::En,
    );
    let mut h = open(state);
    h.click(Role::Button, "Remove routing key");
    h.frame();
    assert!(h.find(Role::Dialog, "Delete Routing Key").is_some());
    let dialog = h.get(Role::Dialog, "Delete Routing Key");
    let close = h.get(Role::Button, "Close dialog");
    let (dr, cr) = (dialog.rect(), close.rect());
    let right_gap = (dr.x + dr.w) - (cr.x + cr.w);
    let top_gap = cr.y - dr.y;
    assert!(
        (0.0..=28.0).contains(&right_gap) && (0.0..=28.0).contains(&top_gap),
        "确认弹窗关闭叉号应位于右上角: dialog={dr:?}, close={cr:?}"
    );
    h.click(Role::Button, "Close dialog");
    h.frame();
    assert!(h.find(Role::Dialog, "Delete Routing Key").is_none());
    assert!(
        h.app.ui_state.api_keys.delete_target.is_none(),
        "关闭后清理待删除状态"
    );
    assert_eq!(
        h.app.state.config.saved().unwrap().api_keys.len(),
        1,
        "关闭叉号等同取消，不删除密钥"
    );
}

#[test]
fn dialog_close_x_button_sits_top_right_and_closes() {
    let state = state_with(|config| config.api_keys = Vec::new(), Lang::En);
    let mut h = open(state);
    open_add_dialog(&mut h);
    let dialog = h.get(Role::Dialog, "Add Routing Key");
    let close = h.get(Role::Button, "Close dialog");
    let (dr, cr) = (dialog.rect(), close.rect());
    let heading = h.get(Role::Heading, "Add Routing Key");
    assert!(
        (close.center().1 - heading.center().1).abs() <= 2.0,
        "关闭叉号应与弹窗标题垂直居中: heading={:?}, close={cr:?}",
        heading.rect()
    );
    let right_gap = (dr.x + dr.w) - (cr.x + cr.w);
    let top_gap = cr.y - dr.y;
    assert!(
        (0.0..=28.0).contains(&right_gap) && (0.0..=28.0).contains(&top_gap),
        "关闭叉号应位于弹窗右上角: dialog={dr:?}, close={cr:?}"
    );
    assert!(
        cr.x > dr.x + dr.w / 2.0 && cr.y < dr.y + dr.h / 2.0,
        "关闭叉号应在右上区域: dialog={dr:?}, close={cr:?}"
    );
    h.click(Role::Button, "Close dialog");
    h.frame();
    assert!(h.find(Role::Dialog, "Add Routing Key").is_none());
    assert!(!h.app.ui_state.api_keys.add_open, "关闭后草稿状态应重置");
}

#[test]
fn cost_currency_switch_converts_entered_amount_by_rate() {
    let state = state_with(|config| config.api_keys = Vec::new(), Lang::En);
    let mut h = open(state);
    open_add_dialog(&mut h);
    fill(&mut h, "Cost quota", "7.2");
    assert_eq!(h.app.ui_state.api_keys.add_draft.quota_cost, "7.2");
    h.click(Role::RadioButton, "USD");
    h.frame();
    assert_eq!(
        h.app.ui_state.api_keys.add_draft.quota_cost_currency,
        wr_viewmodel::format::DisplayCurrency::Usd
    );
    assert_eq!(
        h.get(Role::TextInput, "Cost quota").node.value(),
        Some("1"),
        "7.2 CNY ÷ 7.2 = 1 USD"
    );
}

#[test]
fn expiration_presets_are_segmented_and_custom_reveals_datetime_input() {
    let state = state_with(|config| config.api_keys = Vec::new(), Lang::En);
    let mut h = open(state);
    open_add_dialog(&mut h);
    let never = h.get(Role::RadioButton, "Never");
    assert!(
        format!("{:?}", never.node.toggled()).contains("True"),
        "默认永不"
    );
    h.click(Role::RadioButton, "30 days");
    h.frame();
    assert_eq!(
        h.app.ui_state.api_keys.add_draft.expiration_preset,
        wr_viewmodel::api_keys::ApiKeyExpirationPreset::Days30
    );
    assert!(h.find(Role::TextInput, "Expires at").is_none());
    h.click(Role::RadioButton, "Custom");
    h.frame();
    assert!(h.find(Role::TextInput, "Expires at").is_some());
}

#[test]
fn model_restrictions_collapsed_by_default_and_lists_models_when_open() {
    let state = state_with(|config| config.api_keys = Vec::new(), Lang::En);
    let mut h = open(state);
    open_add_dialog(&mut h);
    assert!(
        h.find(Role::CheckBox, "Provider A/model-a").is_none(),
        "默认收起"
    );
    h.click(Role::Button, "Model restrictions");
    h.frame();
    assert!(h.find(Role::CheckBox, "Provider A/model-a").is_some());
    assert!(h.find(Role::CheckBox, "Provider B/model-b").is_some());
    assert!(
        h.find(Role::TextInput, "Search models").is_none(),
        "模型少时不出现搜索框"
    );
}

#[test]
fn model_restrictions_search_appears_when_more_than_eight_models() {
    let state = state_with(
        |config| {
            config.api_keys = Vec::new();
            config.providers[0].models = Some((0..9).map(|index| format!("m{index}")).collect());
        },
        Lang::En,
    );
    let mut h = open(state);
    open_add_dialog(&mut h);
    h.click(Role::Button, "Model restrictions");
    h.frame();
    assert!(h.find(Role::TextInput, "Search models").is_some());
    fill(&mut h, "Search models", "m8");
    assert!(h.find(Role::CheckBox, "Provider A/m8").is_some());
    assert!(h.find(Role::CheckBox, "Provider A/m7").is_none());
}

#[test]
fn submit_disabled_when_name_missing_or_quota_invalid() {
    let state = state_with(|config| config.api_keys = Vec::new(), Lang::En);
    let mut h = open(state);
    open_add_dialog(&mut h);
    assert!(dialog_add_disabled(&h), "名称缺失禁用提交");
    fill(&mut h, "Name", "ZCode");
    assert!(!dialog_add_disabled(&h));
    fill(&mut h, "Token quota", "0");
    assert!(dialog_add_disabled(&h), "额度非法禁用提交");
    fill(&mut h, "Token quota", "100");
    assert!(!dialog_add_disabled(&h));
}

fn dialog_add_disabled(h: &Harness<DesktopApp>) -> bool {
    h.all(Role::Button)
        .into_iter()
        .rev()
        .find(|button| button.name() == Some("Add"))
        .expect("弹窗提交按钮")
        .node
        .is_disabled()
}

// ---------------------------------------------------------------------------
// EditApiKeyDialog（3 项）
// ---------------------------------------------------------------------------

#[test]
fn edit_dialog_infers_thirty_day_preset_from_creation_time() {
    let state = state_with(
        |config| {
            config.api_keys = vec![key_config(json!({
                "createdAt": "2026-11-05T10:00:00.000Z",
                "expiresAt": "2026-12-05T10:00:00.000Z",
                "id": "key_1",
                "key": "sk-test",
                "models": ["prov/m1", "prov/m2"],
                "name": "ZCode"
            }))];
        },
        Lang::En,
    );
    let mut h = open(state);
    h.click(Role::Button, "Edit routing key");
    h.frame();
    assert!(h.find(Role::Dialog, "Edit Routing Key").is_some());
    let thirty = h.get(Role::RadioButton, "30 days");
    assert!(
        format!("{:?}", thirty.node.toggled()).contains("True"),
        "按创建时间推断回 30 天档位，而不是自定义"
    );
    let custom = h.get(Role::RadioButton, "Custom");
    assert!(format!("{:?}", custom.node.toggled()).contains("False"));
}

#[test]
fn edit_dialog_expands_model_restrictions_when_configured() {
    let state = state_with(
        |config| {
            config.api_keys = vec![key_config(json!({
                "createdAt": "2026-11-05T10:00:00.000Z",
                "expiresAt": "2026-12-05T10:00:00.000Z",
                "id": "key_1",
                "key": "sk-test",
                "models": ["Provider A/model-a", "Provider B/model-b"],
                "name": "ZCode"
            }))];
        },
        Lang::En,
    );
    let mut h = open(state);
    h.click(Role::Button, "Edit routing key");
    h.frame();
    assert!(support::has_label(&h, "2 models"), "已选数量摘要");
    let checked_a = h.get(Role::CheckBox, "Provider A/model-a");
    assert!(
        format!("{:?}", checked_a.node.toggled()).contains("True"),
        "已选模型保持勾选"
    );
    assert!(h.find(Role::CheckBox, "Provider B/model-b").is_some());
}

#[test]
fn edit_dialog_keeps_orphaned_models_visible_with_notice() {
    let state = state_with(
        |config| {
            config.api_keys = vec![key_config(json!({
                "createdAt": "2026-11-05T10:00:00.000Z",
                "expiresAt": "2026-12-05T10:00:00.000Z",
                "id": "key_1",
                "key": "sk-test",
                "models": ["prov/renamed"],
                "name": "ZCode"
            }))];
        },
        Lang::En,
    );
    let mut h = open(state);
    h.click(Role::Button, "Edit routing key");
    h.frame();
    let orphan = h
        .all(Role::CheckBox)
        .into_iter()
        .find(|element| {
            element
                .name()
                .is_some_and(|name| name.contains("prov/renamed"))
        })
        .expect("已不存在的已选模型保留在列表中");
    assert!(
        orphan.name().unwrap().contains("No longer exists"),
        "标出已不存在，names={:?}",
        orphan.name()
    );
    assert!(format!("{:?}", orphan.node.toggled()).contains("True"));
}

// ---------------------------------------------------------------------------
// ApiKeyCreatedDialog（1 项）
// ---------------------------------------------------------------------------

#[test]
fn created_dialog_title_once_copy_matches_reality_and_shows_key() {
    let state = state_with(|config| config.api_keys = Vec::new(), Lang::En);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.app.ui_state.navigate(Route::ApiKeys);
    h.frame();
    h.frame();
    open_add_dialog(&mut h);
    fill(&mut h, "Name", "ZCode");
    click_last_named(&mut h, "Add");
    h.frame();
    assert_eq!(
        h.all(Role::Dialog)
            .iter()
            .filter(|dialog| dialog.name() == Some("Routing key created"))
            .count(),
        1,
        "标题只出现一次，dialogs={:?}",
        h.all(Role::Dialog)
            .iter()
            .filter_map(|dialog| dialog.name())
            .collect::<Vec<_>>()
    );
    assert!(h.find(Role::Dialog, "Routing key created").is_some());
    assert!(support::has_label(
        &h,
        "You can view or copy this key anytime from the list."
    ));
    assert!(!any_label_contains(&h, "may not be shown again"));
    let saved_keys = &h.app.state.config.saved().unwrap().api_keys;
    let created = saved_keys[0].key.clone().unwrap_or_default();
    assert!(support::has_label(&h, &created), "弹窗展示新密钥明文");
}

// ---------------------------------------------------------------------------
// 缺陷回归：L11 / U1 / U2
// ---------------------------------------------------------------------------

#[test]
fn l11_generated_keys_use_rust_random_source_with_expected_shape() {
    let state = state_with(|config| config.api_keys = Vec::new(), Lang::En);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.app.ui_state.navigate(Route::ApiKeys);
    h.frame();
    h.frame();

    let mut generated = Vec::new();
    for name in ["First", "Second"] {
        open_add_dialog(&mut h);
        fill(&mut h, "Name", name);
        click_last_named(&mut h, "Add");
        h.frame();
        // 关闭创建成功弹窗。
        click_last_named(&mut h, "Done");
        h.frame();
        let key = h
            .app
            .state
            .config
            .saved()
            .unwrap()
            .api_keys
            .last()
            .and_then(|item| item.key.clone())
            .unwrap_or_default();
        generated.push(key);
    }
    for key in &generated {
        let rest = key.strip_prefix("sk-").expect("sk- 前缀");
        assert_eq!(rest.len(), 32, "24 字节 base64url 无填充 = 32 字符");
        assert!(
            rest.chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_'),
            "base64url 字符集"
        );
    }
    assert_ne!(generated[0], generated[1], "每次生成不同密钥");
}

#[test]
fn u1_copy_failure_reports_toast_instead_of_copied_state() {
    let state = state_with(
        |config| config.api_keys = vec![key_config(key_json(json!({"id": "k1", "name": "ZCode"})))],
        Lang::En,
    );
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut app = DesktopApp::for_harness_with_client(state, client);
    app.ui_state.set_clipboard(|_| false);
    let mut h = open_app(app);
    h.click(Role::Button, "Copy routing key");
    h.frame();
    assert!(
        h.find(Role::Button, "Copied").is_none(),
        "复制失败不得显示已复制"
    );
    assert!(h.find(Role::Button, "Copy routing key").is_some());
    let statuses: Vec<String> = h
        .all(Role::Status)
        .iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .collect();
    assert!(
        statuses.iter().any(|text| text.contains("Copy failed")),
        "失败如实提示，statuses={statuses:?}"
    );
}

#[test]
fn u2_zero_or_negative_quota_shows_inline_error_and_never_silently_unlimited() {
    let state = state_with(|config| config.api_keys = Vec::new(), Lang::En);
    let mut h = open(state);
    open_add_dialog(&mut h);
    fill(&mut h, "Name", "ZCode");
    fill(&mut h, "Token quota", "0");
    assert!(
        support::has_label(&h, "Enter a whole number greater than 0."),
        "Token 额度 0 就地提示，labels={:?}",
        support::labels(&h)
    );
    fill(&mut h, "Token quota", "-5");
    assert!(support::has_label(
        &h,
        "Enter a whole number greater than 0."
    ));
    fill(&mut h, "Token quota", "");
    fill(&mut h, "Cost quota", "-1");
    assert!(
        support::has_label(&h, "Enter a number greater than 0."),
        "金额额度负数就地提示，labels={:?}",
        support::labels(&h)
    );
    fill(&mut h, "Cost quota", "12.5");
    assert!(!support::has_label(&h, "Enter a number greater than 0."));
    fill(&mut h, "Token quota", "100");
    click_last_named(&mut h, "Add");
    h.frame();
    let saved = h.app.state.config.saved().unwrap();
    let limits = saved.api_keys[0]
        .limits
        .as_ref()
        .expect("合法额度应落库（不再静默当作不限）");
    assert_eq!(limits.max_tokens, Some(100));
    assert_eq!(limits.max_cost, Some(12.5));
}

// ---------------------------------------------------------------------------
// 请求来源设置（20261226_01）
// ---------------------------------------------------------------------------

#[test]
fn source_scope_defaults_all_and_restricted_list_badge() {
    let state = state_with(
        |config| {
            config.api_keys = vec![
                key_config(key_json(json!({"id": "k_open", "name": "Open"}))),
                key_config(key_json(json!({
                    "id": "k_local",
                    "name": "LocalOnly",
                    "allowedSource": "local"
                }))),
            ];
        },
        Lang::En,
    );
    let mut h = open(state);
    assert_eq!(
        label_count(&h, "Local only"),
        1,
        "仅受限密钥显示「仅本地」徽章，labels={:?}",
        support::labels(&h)
    );
    assert_eq!(label_count(&h, "External only"), 0);

    // 新建弹窗：默认全部；切到「仅本地」后提交落盘 allowedSource。
    open_add_dialog(&mut h);
    assert_eq!(h.app.ui_state.api_keys.add_draft.allowed_source, None);
    h.click(Role::RadioButton, "Local only");
    h.frame();
    assert_eq!(
        h.app.ui_state.api_keys.add_draft.allowed_source,
        Some(wr_viewmodel::RequestSource::Local)
    );
    fill(&mut h, "Name", "Restricted");
    click_last_named(&mut h, "Add");
    h.frame();
    let saved = &h.app.state.config.saved().unwrap().api_keys;
    let created = saved
        .iter()
        .find(|key| key.name.as_deref() == Some("Restricted"))
        .expect("新密钥应已保存");
    assert_eq!(created.allowed_source.as_deref(), Some("local"));
    // 关闭创建成功弹窗后回看列表徽章。
    click_last_named(&mut h, "Done");
    h.frame();
    assert_eq!(
        label_count(&h, "Local only"),
        2,
        "新建受限密钥后列表多一个徽章，labels={:?}",
        support::labels(&h)
    );
}

#[test]
fn allowed_ips_input_validates_and_saves_with_key() {
    let state = state_with(|_| {}, Lang::En);
    let mut h = open(state);
    open_add_dialog(&mut h);
    fill(&mut h, "Name", "IpRestricted");
    fill(&mut h, "Allowed IPs", "not-an-ip");
    h.frame();
    assert!(
        any_label_contains(&h, "Enter valid IPs or CIDRs"),
        "非法 IP 应就地提示，labels={:?}",
        support::labels(&h)
    );
    h.click(Role::TextInput, "Allowed IPs");
    h.shortcut(Shortcut::command('a'));
    h.type_text("10.118.0.0/16, 192.168.1.7");
    h.frame();
    click_last_named(&mut h, "Add");
    h.frame();
    let saved = &h.app.state.config.saved().unwrap().api_keys;
    let created = saved
        .iter()
        .find(|key| key.name.as_deref() == Some("IpRestricted"))
        .expect("新密钥应已保存");
    assert_eq!(
        created.allowed_ips,
        Some(vec!["10.118.0.0/16".to_owned(), "192.168.1.7".to_owned()])
    );
    click_last_named(&mut h, "Done");
    h.frame();
    assert_eq!(label_count(&h, "2 IP"), 1, "列表应显示 IP 白名单徽章");
}

#[test]
fn edit_dialog_prefills_source_scope_and_clearing_removes_allowed_source() {
    let state = state_with(
        |config| {
            config.api_keys = vec![key_config(key_json(json!({
                "id": "k1",
                "name": "ExternalOnly",
                "allowedSource": "external"
            })))];
        },
        Lang::En,
    );
    let mut h = open(state);
    assert_eq!(label_count(&h, "External only"), 1);

    h.click(Role::Button, "Edit routing key");
    h.frame();
    let external = h.get(Role::RadioButton, "External only");
    assert!(
        format!("{:?}", external.node.toggled()).contains("True"),
        "编辑弹窗应回填仅外部"
    );
    // 弹窗「全部」与页面状态筛选的「All」重名：取树中靠后的弹窗项。
    let all = h
        .all(Role::RadioButton)
        .into_iter()
        .rev()
        .find(|element| element.name() == Some("All"))
        .expect("弹窗内「全部」选项");
    h.click_at(all.center());
    h.frame();
    assert_eq!(h.app.ui_state.api_keys.edit_draft.allowed_source, None);
    click_last_named(&mut h, "Save");
    h.frame();
    let saved = &h.app.state.config.saved().unwrap().api_keys;
    assert_eq!(
        saved[0].allowed_source, None,
        "改回全部后不写 allowedSource"
    );
    assert_eq!(label_count(&h, "External only"), 0, "列表徽章消失");
}
