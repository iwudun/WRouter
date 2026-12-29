//! 调用日志页（L3，P8 方案 §12）：列结构、行投影、状态筛选片、展开详情与
//! 尝试表、在途计时、分页、搜索防抖、复制、去定价跳转与 S7 可见性门控。

#![recursion_limit = "512"]

mod support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpui_test::{Harness, Role};
use serde_json::{Value, json};
use wr_viewmodel::datetime::format_datetime_seconds;

use support::{FakeClient, client_for, harness, harness_sized, ready_state, shared_rpc};
use wrouter_desktop::app::{AppState, DesktopApp};
use wrouter_desktop::client::management::ApiMethod;
use wrouter_desktop::features::prefs::UnitPreference;
use wrouter_desktop::features::shell::Route;
use wrouter_desktop::ui::i18n::Lang;

fn ok_entry() -> Value {
    json!({
        "apiKeyId": "key_1",
        "apiKeyName": "Key One",
        "baseModel": "m1",
        "cacheReadTokens": 1205,
        "cacheWriteTokens": 5,
        "conversionChain": "OpenAI Compatible → OpenAI Responses",
        "costSource": "model",
        "costUsd": 0.001,
        "createdAt": "2026-08-15T15:42:23Z",
        "durationMs": 1200,
        "endReason": "completed",
        "endpointPath": "/v1/chat/completions",
        "firstByteMs": 137,
        "id": 2,
        "inputTokens": 4816,
        "isStream": true,
        "method": "POST",
        "modelLabel": "Provider One/m1",
        "ok": true,
        "outputTokens": 2661,
        "path": "/v1/chat/completions",
        "protocol": "openai",
        "provider": "p1",
        "providerName": "Provider One",
        "providerAttempts": ["p1"],
        "reasoningTokens": 120,
        "reasoningEffort": "high",
        "status": "completed",
        "requestId": "req_e7a7cdce",
        "requestedModel": "p1/m1",
        "retryAttempts": [
            {"attempt": 1, "delayMs": 30000, "durationMs": 120.5, "error": "rate limited", "final": false, "provider": "p1", "model": "m1", "statusCode": 429, "waitSource": "retry-after"},
            {"attempt": 2, "delayMs": 0, "durationMs": 1080, "final": true, "provider": "p1", "model": "m1", "statusCode": 200, "upstreamRequest": {"model": "m1"}, "upstreamResponse": "{\"ok\":true}"}
        ],
        "statusCode": 200,
        "totalTokens": 7487,
        "decodeTps": 2503.29,
        "outputTps": 1234.56
    })
}

fn rejected_entry() -> Value {
    json!({
        "baseModel": "m9",
        "cacheReadTokens": 0,
        "cacheWriteTokens": 0,
        "createdAt": "2026-08-15T15:39:51Z",
        "durationMs": 3,
        "endReason": "auth_failed",
        "endpointPath": "/v1/chat/completions",
        "error": "Unauthorized",
        "id": 1,
        "inputTokens": 0,
        "isStream": false,
        "method": "POST",
        "modelLabel": "m9",
        "ok": false,
        "outputTokens": 0,
        "path": "/v1/chat/completions",
        "protocol": "openai",
        "providerAttempts": [],
        "reasoningTokens": 0,
        "status": "failed",
        "requestId": "req_bcf07fe7",
        "retryAttempts": [],
        "statusCode": 401,
        "totalTokens": 0
    })
}

fn page_with(items: Vec<Value>, extra: Value) -> Value {
    let mut page = json!({
        "generatedAt": "2026-08-16T00:00:00Z",
        "items": items,
        "options": {
            "credentials": [{"id": "key_1", "name": "Key One"}],
            "models": ["Provider One/m1", "m9"]
        },
        "page": 1,
        "pageSize": 25,
        "statusCounts": {"all": 2, "canceled": 0, "completed": 1, "failed": 1, "pending": 0, "processing": 0},
        "total": 2,
        "totalRows": 2,
        "totalPages": 1,
        "windowSize": 2000
    });
    if let (Some(target), Some(overrides)) = (page.as_object_mut(), extra.as_object()) {
        for (key, value) in overrides {
            target.insert(key.clone(), value.clone());
        }
    }
    page
}

fn open_full_page(
    page: Value,
    lang: Lang,
    mutate: impl FnOnce(&mut AppState),
) -> (Harness<DesktopApp>, Arc<FakeClient>) {
    let mut state = ready_state(lang);
    mutate(&mut state);
    let rpc = shared_rpc(&state);
    rpc.lock().unwrap().call_logs = page;
    let client = client_for(&rpc);
    let mut app = DesktopApp::for_harness_with_client(state, client.clone());
    app.ui_state.navigate(Route::CallLogs);
    let mut h = harness(app);
    h.frame();
    h.frame();
    (h, client)
}

fn open_page(page: Value, lang: Lang) -> (Harness<DesktopApp>, Arc<FakeClient>) {
    open_full_page(page, lang, |_| {})
}

/// 1600 宽窗口：内容宽度足以放下 1310 的宽表（展开区的右侧按钮无需横向滚动
/// 即可点击，与旧 1280 布局测试可用多列一致）。
fn open_wide(page: Value, lang: Lang) -> (Harness<DesktopApp>, Arc<FakeClient>) {
    let state = ready_state(lang);
    let rpc = shared_rpc(&state);
    rpc.lock().unwrap().call_logs = page;
    let client = client_for(&rpc);
    let mut app = DesktopApp::for_harness_with_client(state, client.clone());
    app.ui_state.navigate(Route::CallLogs);
    let mut h = harness_sized(app, 1600.0, 1200.0, false);
    h.frame();
    h.frame();
    (h, client)
}

fn labels(h: &Harness<DesktopApp>) -> Vec<String> {
    h.all(Role::Label)
        .into_iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .collect()
}

fn all_text(h: &Harness<DesktopApp>) -> String {
    let mut names = labels(h);
    for role in [Role::Button, Role::RadioButton] {
        for element in h.all(role) {
            if let Some(name) = element.name() {
                names.push(name.to_owned());
            }
        }
    }
    names.join("\n")
}

fn has_label(h: &Harness<DesktopApp>, needle: &str) -> bool {
    labels(h).iter().any(|label| label.contains(needle))
}

fn click_button(h: &mut Harness<DesktopApp>, name: &str) {
    let element = h
        .all(Role::Button)
        .into_iter()
        .find(|element| element.name() == Some(name))
        .unwrap_or_else(|| {
            let all: Vec<String> = h
                .all(Role::Button)
                .iter()
                .filter_map(|element| element.name().map(str::to_owned))
                .collect();
            panic!("找不到按钮 {name}，现有={all:?}");
        });
    h.click_at(element.center());
}

fn expand_row(h: &mut Harness<DesktopApp>, request_id: &str) {
    let name = format!("展开 {request_id}");
    click_button(h, &name);
    h.frame();
}

fn choose_option(h: &mut Harness<DesktopApp>, combo: &str, option: &str) {
    h.click(Role::ComboBox, combo);
    h.click(Role::ListBoxOption, option);
    h.frame();
}

// ---------------------------------------------------------------------------
// 列结构 / 行投影
// ---------------------------------------------------------------------------

#[test]
fn headers_follow_layout_contract() {
    let (h, _) = open_page(
        page_with(vec![ok_entry(), rejected_entry()], json!({})),
        Lang::Zh,
    );
    let text = labels(&h).join("\n");
    assert!(text.contains("时间"));
    assert!(text.contains("请求 ID"));
    assert!(text.contains("模型"));
    assert!(text.contains("密钥"));
    assert!(text.contains("状态"));
    assert!(text.contains("用量"));
    assert!(text.contains("缓存率"));
    assert!(text.contains("费用"));
    assert!(text.contains("首字/总耗时"));
    assert!(text.contains("解码/输出速度"));
    assert!(text.contains("(tok/s)"), "单位固定在表头");
    assert!(!text.contains("用量/缓存"));
    assert!(!text.contains("缓存读/写"));
    assert!(!text.contains("请求方式"));
}

#[test]
fn row_projection_shows_model_status_usage_cost_duration_speed() {
    let (h, _) = open_page(
        page_with(vec![ok_entry(), rejected_entry()], json!({})),
        Lang::Zh,
    );
    let all = labels(&h);
    let text = all.join("\n");
    assert!(text.contains("Provider One/m1"));
    assert!(text.contains("Key One"));
    assert!(text.contains("已完成"));
    assert!(text.contains("失败"));
    assert!(
        !all.iter().any(|label| label == "401"),
        "HTTP 码只进悬停提示"
    );
    assert!(text.contains("流式"));
    assert!(text.contains("非流式"));
    assert!(text.contains("高"), "思考强度 high → 高");
    assert!(text.contains("输入 4,816 · 缓存读 1,205"));
    assert!(text.contains("输出 2,661 · 思考 120 · 缓存写 5"));
    assert!(text.contains("25.02%"));
    assert!(text.contains("¥0.007200"));
    assert!(text.contains("137ms / 1.2s"));
    assert!(text.contains("2503 / 1235"));
    assert!(!text.contains("tokens/s"));
    assert!(text.contains("m9"));
    assert!(text.contains("req_bcf07fe7"));
    // 时间列按本地时间 YYYY-MM-DD HH:mm:ss 展示。
    let expected = format_datetime_seconds("2026-08-15T15:42:23Z");
    assert!(
        all.iter().any(|label| label == &expected),
        "时间列={expected}"
    );
}

#[test]
fn token_numbers_follow_number_unit_preference() {
    let (h, _) = open_full_page(page_with(vec![ok_entry()], json!({})), Lang::Zh, |state| {
        state.prefs.number_units = UnitPreference::En
    });
    let text = labels(&h).join("\n");
    assert!(text.contains("输入 4.8K · 缓存读 1.2K"));
    assert!(text.contains("输出 2.7K · 思考 120 · 缓存写 5"));
    // 数量单位切到 en 后，大数字用 K/M。
    assert!(!text.contains("4,816"));
}

#[test]
fn cost_column_distinguishes_amounts_free_unpriced_and_missing() {
    let items = vec![
        json!({"id": 11, "requestId": "req_priced", "costUnpriced": false, "costUsd": 0.001, "status": "completed", "ok": true, "createdAt": "2026-08-15T15:42:23Z"}),
        json!({"id": 12, "requestId": "req_free", "costUnpriced": false, "costUsd": 0.0, "status": "completed", "ok": true, "createdAt": "2026-08-15T15:42:23Z"}),
        json!({"id": 13, "requestId": "req_unpriced", "costUnpriced": true, "status": "completed", "ok": true, "createdAt": "2026-08-15T15:42:23Z"}),
        json!({"id": 14, "requestId": "req_missing", "status": "completed", "ok": true, "createdAt": "2026-08-15T15:42:23Z"}),
    ];
    let (h, _) = open_page(page_with(items, json!({})), Lang::Zh);
    let all = labels(&h);
    assert!(all.iter().any(|label| label == "¥0.007200"));
    assert!(all.iter().any(|label| label == "¥0.00"));
    assert!(all.iter().any(|label| label == "未定价"));
    assert!(all.iter().any(|label| label == "-"));
}

#[test]
fn unpriced_detail_offers_pricing_jump_to_provider_model_form() {
    let item = json!({
        "id": 15,
        "requestId": "req_unpriced_detail",
        "baseModel": "model-a",
        "modelLabel": "Provider A/model-a",
        "provider": "provider-1",
        "providerName": "Provider A",
        "costSource": "none",
        "costUnpriced": true,
        "status": "completed",
        "ok": true,
        "createdAt": "2026-08-15T15:42:23Z",
        "inputTokens": 10,
        "outputTokens": 5,
        "totalTokens": 15
    });
    let (mut h, _) = open_wide(page_with(vec![item], json!({})), Lang::Zh);
    expand_row(&mut h, "req_unpriced_detail");
    assert!(has_label(&h, "未配置模型价格"));
    click_button(&mut h, "去定价");
    h.frame();
    h.frame();
    assert_eq!(h.app.route(), &Route::Providers);
    assert!(
        h.find(Role::Dialog, "编辑模型").is_some(),
        "应打开该供应商该模型的编辑弹窗"
    );
}

#[test]
fn anthropic_cache_rate_formula_and_cap() {
    let anthropic = json!({
        "id": 3,
        "requestId": "req_anth",
        "protocol": "anthropic",
        "modelLabel": "Provider One/c1",
        "baseModel": "c1",
        "isStream": false,
        "inputTokens": 21000,
        "outputTokens": 4400,
        "reasoningTokens": 2600,
        "cacheReadTokens": 32000,
        "cacheWriteTokens": 8192,
        "totalTokens": 47600,
        "status": "completed",
        "ok": true,
        "createdAt": "2026-08-15T15:42:23Z"
    });
    let (h, _) = open_page(page_with(vec![anthropic], json!({})), Lang::Zh);
    let all = labels(&h);
    let text = all.join("\n");
    assert!(text.contains("52.29%"));
    assert!(text.contains("输入 2.1万 · 缓存读 3.2万"));
    assert!(text.contains("输出 4,400 · 思考 2,600 · 缓存写 8,192"));

    // 分段和读为 0、只读缓存：分母补齐三段后不超过 100%。
    let capped = json!({
        "id": 4,
        "requestId": "req_cap",
        "protocol": "anthropic_messages",
        "inputTokens": 0,
        "cacheReadTokens": 100,
        "cacheWriteTokens": 0,
        "status": "completed",
        "ok": true,
        "createdAt": "2026-08-15T15:42:23Z"
    });
    let (h, _) = open_page(page_with(vec![capped], json!({})), Lang::Zh);
    let text = labels(&h).join("\n");
    assert!(text.contains("100.00%"));
    assert!(!text.contains("101"), "Anthropic 行缓存率不得超过 100%");
}

#[test]
fn duration_minutes_and_exact_tokens_in_expanded_details() {
    let long = json!({
        "id": 5,
        "requestId": "req_long",
        "modelLabel": "Provider One/m1",
        "baseModel": "m1",
        "durationMs": 72400,
        "firstByteMs": 2350,
        "inputTokens": 123456,
        "outputTokens": 7890,
        "reasoningTokens": 1234,
        "cacheReadTokens": 500,
        "cacheWriteTokens": 60,
        "totalTokens": 132580,
        "isStream": true,
        "status": "completed",
        "ok": true,
        "createdAt": "2026-08-15T15:42:23Z"
    });
    let (mut h, _) = open_page(page_with(vec![long], json!({})), Lang::Zh);
    let text = labels(&h).join("\n");
    assert!(text.contains("2.4s / 1m12s"), "≥1min 用分+秒：{text}");
    assert!(!text.contains("1.2m"));
    expand_row(&mut h, "req_long");
    let all = labels(&h);
    let text = all.join("\n");
    assert!(text.contains("请求与路由"));
    assert!(text.contains("耗时与速度"));
    assert!(text.contains("Token 用量"));
    assert!(text.contains("费用与结果"));
    assert!(text.contains("123,456"));
    assert!(text.contains("132,580"));
    assert!(text.contains("7,890"));
}

#[test]
fn unknown_status_falls_back_by_ok() {
    let weird = json!({
        "id": 6,
        "requestId": "req_weird",
        "status": "weird_new_state",
        "ok": true,
        "createdAt": "2026-08-15T15:42:23Z"
    });
    let (h, _) = open_page(page_with(vec![weird], json!({})), Lang::Zh);
    assert!(has_label(&h, "已完成"), "未知状态按 ok 兜底显示");
}

// ---------------------------------------------------------------------------
// 交互：复制、筛选、分页、搜索防抖
// ---------------------------------------------------------------------------

#[test]
fn copy_model_button_copies_and_does_not_expand_row() {
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    rpc.lock().unwrap().call_logs = page_with(vec![ok_entry(), rejected_entry()], json!({}));
    let client = client_for(&rpc);
    let records: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = records.clone();
    let mut app = DesktopApp::for_harness_with_client(state, client);
    app.ui_state.set_clipboard(move |text| {
        sink.lock().unwrap().push(text.to_owned());
        true
    });
    app.ui_state.navigate(Route::CallLogs);
    let mut h = harness(app);
    h.frame();
    h.frame();
    click_button(&mut h, "复制模型名称");
    h.frame();
    assert_eq!(records.lock().unwrap().as_slice(), &["Provider One/m1"]);
    assert!(!has_label(&h, "请求与路由"), "复制不触发行展开");
}

#[test]
fn clicking_row_body_toggles_expanded() {
    let (mut h, _) = open_page(page_with(vec![ok_entry()], json!({})), Lang::Zh);
    let time_text = format_datetime_seconds("2026-08-15T15:42:23Z");
    let time = h.find(Role::Label, &time_text).expect("行时间文本");
    h.click_at(time.center());
    h.frame();
    assert!(has_label(&h, "请求与路由"), "点击行内容应展开详情");
    let time = h.find(Role::Label, &time_text).expect("行时间文本");
    h.click_at(time.center());
    h.frame();
    assert!(!has_label(&h, "请求与路由"), "再次点击行内容应收起详情");
}

#[test]
fn row_cells_center_align_and_model_copy_sits_next_to_name() {
    let (h, _) = open_page(page_with(vec![ok_entry()], json!({})), Lang::Zh);
    let header_time = h.find(Role::Label, "时间").expect("表头时间");
    let row_time_text = format_datetime_seconds("2026-08-15T15:42:23Z");
    let row_time = h.find(Role::Label, &row_time_text).expect("行时间");
    assert!(
        (header_time.center().0 - row_time.center().0).abs() < 3.0,
        "时间列内容应与表头居中对齐: header={:?} row={:?}",
        header_time.center(),
        row_time.center()
    );
    let header_model = h.find(Role::Label, "模型").expect("表头模型");
    let model = h.find(Role::Label, "Provider One/m1").expect("模型名");
    let copy = h
        .all(Role::Button)
        .into_iter()
        .find(|element| element.name() == Some("复制模型名称"))
        .expect("复制模型按钮");
    let gap = copy.rect().x - (model.rect().x + model.rect().w);
    assert!(
        (0.0..=12.0).contains(&gap),
        "复制按钮应紧挨模型名称: model={:?} copy={:?}",
        model.rect(),
        copy.rect()
    );
    let group_center = (model.rect().x + copy.rect().x + copy.rect().w) / 2.0;
    assert!(
        (header_model.center().0 - group_center).abs() < 6.0,
        "模型列内容应与表头居中对齐: header={:?} model={:?} copy={:?}",
        header_model.center(),
        model.rect(),
        copy.rect()
    );
}

#[test]
fn expanded_sections_share_one_row() {
    let (mut h, _) = open_wide(page_with(vec![ok_entry()], json!({})), Lang::Zh);
    expand_row(&mut h, "req_e7a7cdce");
    let section = |name: &str| {
        h.all(Role::Label)
            .into_iter()
            .find(|element| element.name() == Some(name))
            .unwrap_or_else(|| panic!("找不到分区标题 {name}"))
    };
    let request = section("请求与路由");
    let timing = section("耗时与速度");
    let tokens = section("Token 用量");
    let cost = section("费用与结果");
    for (previous, next, label) in [
        (&request, &timing, "耗时与速度"),
        (&timing, &tokens, "Token 用量"),
        (&tokens, &cost, "费用与结果"),
    ] {
        assert!(
            (next.rect().y - request.rect().y).abs() < 4.0,
            "{label} 应与「请求与路由」同一行: first={:?} next={:?}",
            request.rect(),
            next.rect()
        );
        assert!(
            next.rect().x >= previous.rect().x + 200.0,
            "{label} 应排在上一分区右侧: prev={:?} next={:?}",
            previous.rect(),
            next.rect()
        );
    }
    assert!(
        cost.rect().x > request.rect().x + 800.0,
        "四个分区应横向铺开同一行: request={:?} cost={:?}",
        request.rect(),
        cost.rect()
    );
}

#[test]
fn status_select_replaces_tabs_and_fetches_filtered_page() {
    let (mut h, client) = open_page(
        page_with(vec![ok_entry(), rejected_entry()], json!({})),
        Lang::Zh,
    );
    let before = client.args(ApiMethod::GetCallLogs).len();
    assert!(
        h.find(Role::ComboBox, "筛选调用日志状态").is_some(),
        "状态筛选改为下拉框"
    );
    assert!(
        h.all(Role::RadioButton).is_empty(),
        "原状态 TAB（分段控件）已移除"
    );
    assert_eq!(
        h.get(Role::ComboBox, "筛选调用日志状态").node.value(),
        Some("全部状态 (2)"),
        "全部选项文案为「全部状态」"
    );
    choose_option(&mut h, "筛选调用日志状态", "失败 (1)");
    h.frame();
    let calls = client.args(ApiMethod::GetCallLogs);
    assert!(calls.len() > before);
    assert_eq!(calls.last().unwrap()[0]["status"], json!("failed"));
    assert_eq!(calls.last().unwrap()[0]["page"], json!(1));
    assert_eq!(
        h.get(Role::ComboBox, "筛选调用日志状态").node.value(),
        Some("失败 (1)")
    );
}

#[test]
fn source_and_stream_selects_fetch_with_new_filter_params() {
    let (mut h, client) = open_page(
        page_with(vec![ok_entry(), rejected_entry()], json!({})),
        Lang::Zh,
    );
    choose_option(&mut h, "筛选调用日志来源", "外部");
    h.frame();
    let calls = client.args(ApiMethod::GetCallLogs);
    let last = calls.last().unwrap()[0].clone();
    assert_eq!(last["source"], json!("external"));
    assert_eq!(last["page"], json!(1));

    choose_option(&mut h, "筛选调用日志请求方式", "流式");
    h.frame();
    let calls = client.args(ApiMethod::GetCallLogs);
    let last = calls.last().unwrap()[0].clone();
    assert_eq!(last["stream"], json!(true));
    assert_eq!(last["source"], json!("external"));
    assert_eq!(
        h.get(Role::ComboBox, "筛选调用日志请求方式").node.value(),
        Some("流式")
    );

    choose_option(&mut h, "筛选调用日志请求方式", "非流式");
    h.frame();
    assert_eq!(
        client.args(ApiMethod::GetCallLogs).last().unwrap()[0]["stream"],
        json!(false)
    );

    choose_option(&mut h, "筛选调用日志请求方式", "全部方式");
    h.frame();
    let last = client.args(ApiMethod::GetCallLogs).last().unwrap()[0].clone();
    assert!(
        last.get("stream").is_none(),
        "全部方式不写 stream 键: {last:?}"
    );

    choose_option(&mut h, "筛选调用日志来源", "全部来源");
    h.frame();
    let last = client.args(ApiMethod::GetCallLogs).last().unwrap()[0].clone();
    assert!(
        last.get("source").is_none(),
        "全部来源不写 source 键: {last:?}"
    );
}

#[test]
fn credential_select_sends_id_and_keeps_stale_synthetic_option() {
    let (mut h, client) = open_page(page_with(vec![ok_entry()], json!({})), Lang::Zh);
    choose_option(&mut h, "筛选调用日志密钥", "Key One");
    h.frame();
    let calls = client.args(ApiMethod::GetCallLogs);
    assert_eq!(calls.last().unwrap()[0]["credential"], json!("key_1"));

    // 已选密钥不在当前窗口：保留合成选项，不静默回退为全部密钥。
    let (mut h, _) = open_page(page_with(vec![ok_entry()], json!({})), Lang::Zh);
    h.app.ui_state.call_logs.filter.credential = Some("key_stale".to_owned());
    h.frame();
    let combo = h.get(Role::ComboBox, "筛选调用日志密钥");
    assert_eq!(
        combo.node.value(),
        Some("key_stale"),
        "已选密钥 id 保留显示"
    );
}

#[test]
fn model_filter_popup_width_adapts_to_long_options() {
    let long_model =
        "Provider One/very-long-model-name-that-is-wider-than-the-trigger-2026-preview";
    let page = page_with(
        vec![ok_entry()],
        json!({
            "options": {
                "credentials": [{"id": "key_1", "name": "Key One"}],
                "models": [long_model]
            }
        }),
    );
    let (mut h, _) = open_page(page, Lang::Zh);
    let combo_rect = h.get(Role::ComboBox, "筛选调用日志模型").rect();
    h.click(Role::ComboBox, "筛选调用日志模型");
    h.frame();
    let option_rect = h.get(Role::ListBoxOption, long_model).rect();
    assert!(
        option_rect.w > combo_rect.w,
        "弹层宽度应随最长选项撑开：option={option_rect:?} trigger={combo_rect:?}"
    );
    assert!(
        option_rect.w >= 300.0,
        "长模型名不应被触发框 168px 截断：option={option_rect:?}"
    );
    h.click(Role::ListBoxOption, long_model);
    h.frame();
    assert_eq!(
        h.app.ui_state.call_logs.filter.model.as_deref(),
        Some(long_model),
        "长选项可正常选中"
    );
}

#[test]
fn pagination_bar_shows_range_and_disables_edges() {
    let page = page_with(
        vec![ok_entry(), rejected_entry()],
        json!({"page": 1, "pageSize": 25, "total": 2, "totalPages": 1}),
    );
    let (mut h, client) = open_page(page, Lang::Zh);
    let text = labels(&h).join("\n");
    assert!(text.contains("1-2 / 2"));
    assert!(text.contains("1 / 1"));
    let prev = h.get(Role::Button, "上一页");
    let next = h.get(Role::Button, "下一页");
    assert!(prev.node.is_disabled());
    assert!(next.node.is_disabled());
    let before = client.count(ApiMethod::GetCallLogs);
    h.click_at(next.center());
    h.frame();
    assert_eq!(
        client.count(ApiMethod::GetCallLogs),
        before,
        "末页下一页不重取"
    );
}

#[test]
fn next_page_and_page_size_change_request_new_page() {
    let page = page_with(
        vec![ok_entry()],
        json!({"page": 1, "pageSize": 25, "total": 60, "totalPages": 3}),
    );
    let (mut h, client) = open_page(page, Lang::Zh);
    click_button(&mut h, "下一页");
    h.frame();
    let calls = client.args(ApiMethod::GetCallLogs);
    assert_eq!(calls.last().unwrap()[0]["page"], json!(2));

    choose_option(&mut h, "调用日志每页条数", "50");
    let calls = client.args(ApiMethod::GetCallLogs);
    let last = calls.last().unwrap()[0].clone();
    assert_eq!(last["pageSize"], json!(50));
    assert_eq!(last["page"], json!(1), "改页大小回到第 1 页");
}

#[test]
fn search_input_debounces_300ms_before_fetch() {
    let (mut h, client) = open_page(page_with(vec![ok_entry()], json!({})), Lang::Zh);
    let before = client.count(ApiMethod::GetCallLogs);
    h.click(Role::TextInput, "搜索调用日志");
    h.type_text("req_e7");
    h.frame();
    assert_eq!(
        client.count(ApiMethod::GetCallLogs),
        before,
        "输入时不发 RPC"
    );
    h.advance(Duration::from_millis(299));
    assert_eq!(client.count(ApiMethod::GetCallLogs), before);
    h.advance(Duration::from_millis(20));
    let calls = client.args(ApiMethod::GetCallLogs);
    assert!(calls.len() > before, "300ms 后提交搜索");
    assert_eq!(calls.last().unwrap()[0]["query"], json!("req_e7"));
}

#[test]
fn refresh_button_fetches_again() {
    let (mut h, client) = open_page(page_with(vec![ok_entry()], json!({})), Lang::Zh);
    let before = client.count(ApiMethod::GetCallLogs);
    click_button(&mut h, "刷新调用日志");
    h.frame();
    assert!(client.count(ApiMethod::GetCallLogs) > before);
}

#[test]
fn window_truncated_hint_shows_when_total_rows_exceed_window() {
    let page = page_with(
        vec![ok_entry()],
        json!({"total": 1, "totalRows": 5000, "windowSize": 2000}),
    );
    let (h, _) = open_page(page, Lang::Zh);
    assert!(has_label(&h, "仅显示最近 2000 条记录"));
}

#[test]
fn empty_state_shows_no_call_logs() {
    let page = page_with(
        vec![],
        json!({"total": 0, "totalRows": 0, "statusCounts": {"all": 0, "canceled": 0, "completed": 0, "failed": 0, "pending": 0, "processing": 0}}),
    );
    let (h, _) = open_page(page, Lang::Zh);
    assert!(has_label(&h, "暂无调用日志"));
}

// ---------------------------------------------------------------------------
// 展开详情 / 尝试表
// ---------------------------------------------------------------------------

#[test]
fn expanded_row_shows_request_info_tokens_and_attempts() {
    let (mut h, _) = open_wide(
        page_with(vec![ok_entry(), rejected_entry()], json!({})),
        Lang::Zh,
    );
    expand_row(&mut h, "req_e7a7cdce");
    let text = all_text(&h);
    assert!(text.contains("请求与路由"));
    assert!(text.contains("请求端点"));
    assert!(text.contains("/v1/chat/completions"));
    assert!(text.contains("转换链路"));
    assert!(text.contains("OpenAI Compatible → OpenAI Responses"));
    assert!(text.contains("结束原因"));
    assert!(text.contains("completed"));
    assert!(text.contains("p1/m1"));
    assert!(text.contains("Provider One"));
    assert!(text.contains("7,487"));
    assert!(text.contains("成本"));
    assert!(text.contains("思考"));
    assert!(text.contains("思考强度"));
    assert!(text.contains("high"));
    assert!(text.contains("请求尝试"));
    assert!(text.contains("类型"));
    assert!(text.contains("原始请求"));
    assert!(text.contains("重试请求"));
    assert!(text.contains("请求与响应"));
    assert!(text.contains("查看详情"));
    assert!(text.contains("未捕获"));
    assert!(text.contains("错误信息"));
    assert!(text.contains("HTTP 429"));
    assert!(text.contains("rate limited"));
    assert!(text.contains("30s"));
    assert!(text.contains("121ms"));
    assert!(text.contains("HTTP 200"));
    assert!(text.contains("请求模型"));
    assert!(!text.contains("尝试供应商"));

    // 失败行（无真实 attempt）：合成一行承载错误信息。
    expand_row(&mut h, "req_bcf07fe7");
    let text = all_text(&h);
    assert!(text.contains("Unauthorized"));
    assert!(text.contains("auth_failed"));
    assert!(text.contains("未路由"));
    assert!(text.contains("HTTP 401"));
    assert!(text.contains("查看详情"));
}

#[test]
fn expanded_row_does_not_fetch_detail_and_view_details_navigates() {
    let (mut h, client) = open_wide(
        page_with(vec![ok_entry(), rejected_entry()], json!({})),
        Lang::Zh,
    );
    expand_row(&mut h, "req_e7a7cdce");
    assert_eq!(
        client.count(ApiMethod::GetRequestLogDetail),
        0,
        "展开不读正文"
    );
    let element = h
        .all(Role::Button)
        .into_iter()
        .find(|element| element.name() == Some("查看详情"))
        .expect("尝试表有查看详情按钮");
    h.click_at(element.center());
    h.frame();
    assert_eq!(
        h.app.route(),
        &Route::CallLogDetail {
            request_id: "req_e7a7cdce".to_owned()
        }
    );
}

#[test]
fn expanded_row_view_details_is_visible_in_default_window() {
    let (mut h, _client) = open_page(page_with(vec![ok_entry()], json!({})), Lang::Zh);
    expand_row(&mut h, "req_e7a7cdce");
    let element = h
        .all(Role::Button)
        .into_iter()
        .find(|element| element.name() == Some("查看详情"))
        .expect("尝试表有查看详情按钮");
    let rect = element.rect();
    assert!(
        rect.x >= 0.0 && rect.x + rect.w <= 1280.0,
        "默认 1280 窗口下查看详情应直接可见: rect={rect:?}"
    );
}

#[test]
fn in_flight_row_shows_processing_and_does_not_request_body() {
    let live = json!({
        "id": -1,
        "requestId": "req_live",
        "status": "processing",
        "ok": false,
        "statusCode": 0,
        "createdAt": "2026-08-15T15:42:23Z",
        "durationMs": 420,
        "modelLabel": "Provider One/m1",
        "baseModel": "m1",
        "provider": "p1",
        "inputTokens": 0,
        "outputTokens": 0,
        "totalTokens": 0,
        "cacheReadTokens": 0,
        "cacheWriteTokens": 0,
        "retryAttempts": []
    });
    let (mut h, client) = open_wide(page_with(vec![live], json!({})), Lang::Zh);
    let text = labels(&h).join("\n");
    assert!(text.contains("处理中"));
    assert!(text.contains("缓存读 -"));
    assert!(!text.contains("缓存写 -"), "缓存写为 0 时整段省略");
    expand_row(&mut h, "req_live");
    let text = all_text(&h);
    assert!(text.contains("请求尝试"));
    assert!(text.contains("原始请求"));
    assert!(text.contains("处理中"));
    assert!(!text.contains("查看请求/响应详情"));
    assert_eq!(client.count(ApiMethod::GetRequestLogDetail), 0);
}

#[test]
fn in_flight_clock_base_is_configurable_and_ticks() {
    let created_epoch: i64 = 1_797_811_200_000;
    let created = "2026-12-21T00:00:00+00:00";
    let ticking = json!({
        "id": -9,
        "requestId": "req_tick",
        "status": "processing",
        "ok": false,
        "createdAt": created,
        "durationMs": 4000,
        "firstByteMs": 800,
        "retryAttempts": []
    });
    let frozen = json!({
        "id": -10,
        "requestId": "req_frozen",
        "status": "processing",
        "ok": false,
        "createdAt": created,
        "durationMs": 3000,
        "firstByteMs": 800,
        "answerEndMs": 3000,
        "retryAttempts": []
    });
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    rpc.lock().unwrap().call_logs = page_with(vec![ticking, frozen], json!({}));
    let client = client_for(&rpc);
    let mut app = DesktopApp::for_harness_with_client(state, client);
    app.ui_state.call_logs.clock_base_ms = Some(created_epoch + 4000);
    app.ui_state.navigate(Route::CallLogs);
    let mut h = harness(app);
    h.frame();
    h.frame();
    let text = labels(&h).join("\n");
    assert!(text.contains("800ms / 4.0s"), "首帧按 created 插值：{text}");
    assert!(text.contains("800ms / 3.0s"), "answerEndMs 冻结在 3.0s");
    h.advance(Duration::from_secs(1));
    let text = labels(&h).join("\n");
    assert!(text.contains("800ms / 5.0s"), "在途行每秒插值：{text}");
    assert!(text.contains("800ms / 3.0s"), "冻结行不再跳动");
}

// ---------------------------------------------------------------------------
// S7：不可见视图只标脏、不取数
// ---------------------------------------------------------------------------

#[test]
fn hidden_call_logs_view_marks_dirty_without_fetch_and_catches_up() {
    let (mut h, client) = open_page(page_with(vec![ok_entry()], json!({})), Lang::Zh);
    let before = client.count(ApiMethod::GetCallLogs);
    h.app.ui_state.navigate(Route::Quickstart);
    h.frame();
    // 隐藏期间收到 log-appended 失效：不重取，只标脏。
    h.app.fetch_dirty(vec![&["callLogs"], &["usage"]]);
    assert_eq!(client.count(ApiMethod::GetCallLogs), before);
    assert!(h.app.state.invalidator.is_stale(&["callLogs"]));
    assert!(h.app.state.invalidator.is_stale(&["usage"]));
    // 回到可见：发起一次重取并清除脏标记。
    h.app.ui_state.navigate(Route::CallLogs);
    h.frame();
    assert!(client.count(ApiMethod::GetCallLogs) > before);
    assert!(!h.app.state.invalidator.is_stale(&["callLogs"]));
    // 可见时失效立即重取。
    let visible_before = client.count(ApiMethod::GetCallLogs);
    h.app.fetch_dirty(vec![&["callLogs"]]);
    assert!(client.count(ApiMethod::GetCallLogs) > visible_before);
}

#[test]
fn refresh_button_keeps_spinner_minimum_then_finishes() {
    let (mut h, client) = open_page(page_with(vec![ok_entry()], json!({})), Lang::Zh);
    let before = client.count(ApiMethod::GetCallLogs);
    click_button(&mut h, "刷新调用日志");
    h.frame();
    assert_eq!(client.count(ApiMethod::GetCallLogs), before + 1);
    assert!(
        h.get(Role::Button, "刷新调用日志").node.is_disabled(),
        "最短旋转期间按钮禁用"
    );
    click_button(&mut h, "刷新调用日志");
    h.frame();
    assert_eq!(
        client.count(ApiMethod::GetCallLogs),
        before + 1,
        "旋转期间点击不重复发请求"
    );
    h.advance(Duration::from_millis(500));
    h.frame();
    assert!(
        !h.get(Role::Button, "刷新调用日志").node.is_disabled(),
        "最短旋转结束后恢复可用（短暂对勾反馈）"
    );
}

// ---------------------------------------------------------------------------
// 请求来源徽章（20261226_01）
// ---------------------------------------------------------------------------

#[test]
fn request_source_badge_renders_below_request_id_and_in_details() {
    let mut local = ok_entry();
    local["id"] = json!(101);
    local["requestId"] = json!("req_local_1");
    local["requestSource"] = json!("local");
    let mut external = ok_entry();
    external["id"] = json!(102);
    external["requestId"] = json!("req_lan_1");
    external["requestSource"] = json!("external");
    external["callerIp"] = json!("192.168.1.50");
    let mut legacy = ok_entry();
    legacy["id"] = json!(103);
    legacy["requestId"] = json!("req_old_1");
    legacy.as_object_mut().unwrap().remove("requestSource");

    let (mut h, _) = open_wide(
        page_with(vec![local, external, legacy], json!({})),
        Lang::Zh,
    );
    let all = labels(&h);
    assert_eq!(
        all.iter().filter(|label| *label == "本地").count(),
        1,
        "只有带 local 来源的行显示本地徽章: {all:?}"
    );
    assert_eq!(
        all.iter().filter(|label| *label == "外部").count(),
        1,
        "只有带 external 来源的行显示外部徽章: {all:?}"
    );

    // 徽章在请求 ID 下方第二行，并与列头居中对齐。
    let id_text = h.find(Role::Label, "req_local_1").expect("请求 ID");
    let badge = h.find(Role::Label, "本地").expect("本地徽章");
    assert!(
        badge.rect().y > id_text.rect().y + 6.0,
        "徽章应在请求 ID 下方: id={:?} badge={:?}",
        id_text.rect(),
        badge.rect()
    );
    let header = h.find(Role::Label, "请求 ID").expect("表头");
    assert!(
        (header.center().0 - badge.center().0).abs() < 10.0,
        "徽章应与列头居中对齐: header={:?} badge={:?}",
        header.center(),
        badge.rect()
    );

    // 展开详情显示「请求来源」行。
    expand_row(&mut h, "req_local_1");
    let detail = labels(&h).join("\n");
    assert!(
        detail.contains("请求来源"),
        "展开详情应显示请求来源行: {detail}"
    );
}
