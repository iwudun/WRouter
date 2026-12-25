//! 日志详情页（L3，P9 方案 §13）：请求 / 响应 / 尝试三标签页、会话查看器、
//! 正文查看器（过滤 / 全屏 / 复制 / 另存）、尝试卡捕获与转换诊断、U7 加载更多、
//! cURL 重放（L2）、流事件弹窗、终态摘要与返回导航。

#![recursion_limit = "512"]

mod support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpui::{Key, Shortcut};
use cpui_test::{Harness, Role};
use serde_json::{Value, json};

use support::{FakeClient, client_for, harness_sized, ready_state, shared_rpc};
use wrouter_desktop::app::{DesktopApp, ExportDialogResult};
use wrouter_desktop::client::management::ApiMethod;
use wrouter_desktop::features::call_log_detail::{RequestBodyMode, ResponseBodyMode};
use wrouter_desktop::features::shell::Route;
use wrouter_desktop::ui::i18n::Lang;

fn entry_json(overrides: Value) -> Value {
    let mut base = json!({
        "apiKeyId": "key_1",
        "apiKeyName": "Key One",
        "baseModel": "gpt-4.1",
        "cacheReadTokens": 0,
        "cacheWriteTokens": 0,
        "createdAt": "2026-08-15T15:42:23Z",
        "durationMs": 1200,
        "endpointPath": "/v1/chat/completions",
        "firstByteMs": 137,
        "id": 7,
        "inputTokens": 4816,
        "isStream": true,
        "method": "POST",
        "modelLabel": "Provider One/gpt-4.1",
        "ok": true,
        "outputTokens": 2661,
        "path": "/v1/chat/completions",
        "protocol": "openai",
        "provider": "p1",
        "providerName": "Provider One",
        "providerAttempts": ["p1"],
        "reasoningTokens": 120,
        "status": "completed",
        "requestId": "req_e7a7cdce",
        "requestedModel": "p1/gpt-4.1",
        "retryAttempts": [],
        "statusCode": 200,
        "totalTokens": 7487
    });
    if let (Some(target), Some(source)) = (base.as_object_mut(), overrides.as_object()) {
        for (key, value) in source {
            target.insert(key.clone(), value.clone());
        }
    }
    base
}

fn page_json(items: Vec<Value>) -> Value {
    json!({
        "generatedAt": "2026-08-16T00:00:00Z",
        "items": items,
        "options": {"credentials": [], "models": []},
        "page": 1,
        "pageSize": 25,
        "statusCounts": {"all": 1, "canceled": 0, "completed": 1, "failed": 0, "pending": 0, "processing": 0},
        "total": 1,
        "totalRows": 1,
        "totalPages": 1,
        "windowSize": 2000
    })
}

/// 打开日志详情页（1600×1600 视口避免滚动裁剪点击）。
fn open_detail(
    detail: Option<Value>,
    trace: Value,
    entry: Value,
    lang: Lang,
) -> (Harness<DesktopApp>, Arc<FakeClient>) {
    open_detail_sized(detail, trace, entry, lang, 1600.0, 1600.0)
}

fn open_detail_sized(
    detail: Option<Value>,
    trace: Value,
    entry: Value,
    lang: Lang,
    width: f32,
    height: f32,
) -> (Harness<DesktopApp>, Arc<FakeClient>) {
    let state = ready_state(lang);
    let rpc = shared_rpc(&state);
    {
        let mut rpc = rpc.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        rpc.request_log_detail = detail;
        rpc.request_log_trace = trace;
        rpc.call_logs = page_json(vec![entry.clone()]);
    }
    let client = client_for(&rpc);
    let mut app = DesktopApp::for_harness_with_client(state, client.clone());
    app.ui_state.call_logs.page =
        serde_json::from_value(page_json(vec![entry.clone()])).expect("call log page fixture");
    let request_id = entry
        .get("requestId")
        .and_then(Value::as_str)
        .unwrap_or("req_e7a7cdce")
        .to_owned();
    app.ui_state.navigate(Route::CallLogDetail { request_id });
    let mut h = harness_sized(app, width, height, false);
    frames(&mut h, 4);
    (h, client)
}

fn frames(h: &mut Harness<DesktopApp>, count: usize) {
    for _ in 0..count {
        h.frame();
    }
}

fn all_text(h: &Harness<DesktopApp>) -> String {
    let mut names = Vec::new();
    for role in [
        Role::Label,
        Role::Button,
        Role::RadioButton,
        Role::CheckBox,
        Role::Link,
        Role::ComboBox,
        Role::Dialog,
        Role::Alert,
        Role::TextInput,
        Role::Tab,
        Role::ListItem,
    ] {
        for element in h.all(role) {
            if let Some(name) = element.name() {
                names.push(name.to_owned());
            }
            if let Some(value) = element.node.value() {
                names.push(value.to_owned());
            }
        }
    }
    names.join("\n")
}

fn has_text(h: &Harness<DesktopApp>, needle: &str) -> bool {
    all_text(h).contains(needle)
}

fn click_button(h: &mut Harness<DesktopApp>, name: &str) {
    let element = h
        .all(Role::Button)
        .into_iter()
        .find(|element| element.name() == Some(name))
        .unwrap_or_else(|| panic!("找不到按钮「{name}」；现有按钮={:?}", button_names(h)));
    h.click_at(element.center());
}

fn button_names(h: &Harness<DesktopApp>) -> Vec<String> {
    h.all(Role::Button)
        .into_iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .collect()
}

/// 点击某个名称的控件（依次在按钮 / 单选 / 链接 / 页签里找）。
fn click_named(h: &mut Harness<DesktopApp>, name: &str) {
    for role in [
        Role::Button,
        Role::RadioButton,
        Role::Link,
        Role::Tab,
        Role::ListItem,
    ] {
        if let Some(element) = h
            .all(role)
            .into_iter()
            .find(|element| element.name() == Some(name))
        {
            h.click_at(element.center());
            return;
        }
    }
    panic!("找不到控件「{name}」；现有按钮={:?}", button_names(h));
}

fn click_button_containing(h: &mut Harness<DesktopApp>, needle: &str, nth: usize) -> bool {
    let matches: Vec<_> = h
        .all(Role::Button)
        .into_iter()
        .filter(|element| element.name().is_some_and(|name| name.contains(needle)))
        .collect();
    if let Some(element) = matches.get(nth) {
        h.click_at(element.center());
        true
    } else {
        false
    }
}

fn type_into(h: &mut Harness<DesktopApp>, input_name: &str, text: &str) {
    h.click(Role::TextInput, input_name);
    h.shortcut(Shortcut::command('a'));
    if !text.is_empty() {
        h.type_text(text);
    } else {
        h.key(Key::Backspace);
    }
    h.frame();
}

fn clear_input(h: &mut Harness<DesktopApp>, input_name: &str) {
    type_into(h, input_name, "");
}

fn choose_option(h: &mut Harness<DesktopApp>, combo: &str, option: &str) {
    h.click(Role::ComboBox, combo);
    h.click(Role::ListBoxOption, option);
    h.frame();
}

fn record_clipboard(h: &mut Harness<DesktopApp>) -> Arc<Mutex<Vec<String>>> {
    let records = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = records.clone();
    h.app.ui_state.set_clipboard(move |text| {
        sink.lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(text.to_owned());
        true
    });
    records
}

fn open_response_tab(h: &mut Harness<DesktopApp>) {
    click_named(h, "响应");
    frames(h, 3);
}

fn open_attempts_tab(h: &mut Harness<DesktopApp>) {
    click_named(h, "请求尝试");
    frames(h, 3);
}

// ---------------------------------------------------------------------------
// 请求 / 响应正文与预览（对应旧 call-log-detail 9 项）
// ---------------------------------------------------------------------------

#[test]
fn request_tab_shows_conversation_preview_with_json_modes_and_response_preview() {
    let detail = json!({
        "request_body_text": "{\"messages\":[{\"role\":\"user\",\"content\":\"hello\"}]}",
        "request_body_size_bytes": 49,
        "request_body_truncated": false,
        "response_body_text": "{\"choices\":[{\"message\":{\"content\":\"world\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":3,\"total_tokens\":8}}",
        "response_body_size_bytes": 47,
        "response_body_truncated": false,
        "response_headers": {"content-type": "application/json"}
    });
    let (mut h, _) = open_detail(
        Some(detail),
        json!({"items": [], "nextOffset": null, "total": 0}),
        entry_json(json!({})),
        Lang::Zh,
    );
    assert!(
        h.app.ui_state.call_log_detail.request_mode == RequestBodyMode::Conversation,
        "对话正文默认对话阅览"
    );
    let text = all_text(&h);
    assert!(text.contains("hello"), "对话消息正文应可见: {text}");
    assert!(text.contains("对话阅览"), "应提供对话阅览模式");
    assert!(text.contains("JSON 原文"), "应提供 JSON 原文模式");
    assert!(!text.contains("world"), "响应正文不应出现在请求标签页");
    assert!(!text.contains("会话"), "旧版错误字样不出现");

    open_response_tab(&mut h);
    assert!(h.app.ui_state.call_log_detail.response_mode == ResponseBodyMode::Preview);
    let text = all_text(&h);
    assert!(text.contains("world"), "响应预览显示内容: {text}");
    assert!(text.contains("已完成"), "响应摘要显示终态");
    assert!(text.contains("stop"), "响应摘要显示结束原因");

    // 响应头折叠块默认收起，展开后可见 Content-Type 行（展示名为逐段首字母大写）。
    h.click(Role::Button, "展开");
    h.frame();
    assert!(has_text(&h, "Content-Type"), "{}", all_text(&h));
    assert!(has_text(&h, "application/json"));
}

#[test]
fn conversation_viewer_searches_filters_expands_long_content_and_shows_raw_json() {
    let long = "long message ".repeat(80);
    let detail = json!({
        "request_body_text": json!({"messages": [
            {"role": "user", "content": "find this"},
            {"role": "assistant", "content": long}
        ]}).to_string(),
        "response_body_text": "{}"
    });
    let (mut h, _) = open_detail(
        Some(detail),
        json!({"items": [], "nextOffset": null, "total": 0}),
        entry_json(json!({})),
        Lang::Zh,
    );
    assert!(has_text(&h, "find this"));

    // 角色筛选：只看 assistant 后 user 消息不可见。
    choose_option(&mut h, "角色筛选", "assistant");
    assert!(!has_text(&h, "find this"), "角色筛选隐藏 user 消息");
    choose_option(&mut h, "角色筛选", "全部角色");
    assert!(has_text(&h, "find this"));

    // 搜索不中 → 无匹配消息；搜中 → 显示。
    type_into(&mut h, "搜索消息", "not present");
    assert!(has_text(&h, "无匹配消息"), "无匹配消息空态");
    type_into(&mut h, "搜索消息", "find this");
    assert!(has_text(&h, "find this"));

    // 清空搜索恢复全部消息；长文本折叠（1000 字符阈值）有展开按钮。
    clear_input(&mut h, "搜索消息");
    h.frame();
    assert!(
        button_names(&h)
            .iter()
            .any(|name| name.contains("展开全部（")),
        "长内容应有展开按钮: {:?}",
        button_names(&h)
    );
    click_button(&mut h, "展开全部");
    h.frame();
    assert!(
        !button_names(&h)
            .iter()
            .any(|name| name.contains("展开全部（")),
        "全部展开后不显示单块展开按钮"
    );

    // 查看原始 JSON（单开手风琴）。
    let raw_buttons: Vec<_> = h
        .all(Role::Button)
        .into_iter()
        .filter(|element| element.name() == Some("查看原始 JSON"))
        .collect();
    assert!(!raw_buttons.is_empty());
    h.click_at(raw_buttons[0].center());
    h.frame();
    assert!(has_text(&h, "\"role\": \"user\""), "原始 JSON 显示消息结构");
}

#[test]
fn missing_record_shows_not_found_state() {
    let (h, client) = open_detail(
        None,
        json!({"items": [], "nextOffset": null, "total": 0}),
        entry_json(json!({})),
        Lang::Zh,
    );
    assert!(has_text(&h, "未找到请求记录"), "无记录显示空态");
    assert_eq!(client.count(ApiMethod::GetRequestLogDetail), 1);
}

#[test]
fn attempts_tab_loads_captured_wire_events_lazily() {
    let trace = json!({
        "items": [{"createdAt": "2026-08-15T15:42:23Z", "kind": "sse_event", "payload": {"ordinal": 0}}],
        "nextOffset": null,
        "total": 1
    });
    let detail = json!({"request_body_text": "{}"});
    let (mut h, client) = open_detail(Some(detail), trace, entry_json(json!({})), Lang::Zh);
    assert_eq!(
        client.count(ApiMethod::GetRequestLogTrace),
        0,
        "请求标签页不请求流事件"
    );
    open_attempts_tab(&mut h);
    assert_eq!(
        client.count(ApiMethod::GetRequestLogTrace),
        1,
        "尝试标签页懒加载流事件"
    );
    let args = client.args(ApiMethod::GetRequestLogTrace);
    assert_eq!(args[0][0]["offset"], json!(0));
    assert_eq!(args[0][0]["limit"], json!(100));
    assert!(has_text(&h, "sse_event"), "轨迹条目展示 kind");
}

#[test]
fn in_flight_request_does_not_fetch_detail_or_trace() {
    let entry = entry_json(json!({"status": "processing", "ok": false, "statusCode": 0}));
    let (h, client) = open_detail(
        Some(json!({})),
        json!({"items": [], "nextOffset": null, "total": 0}),
        entry,
        Lang::Zh,
    );
    assert!(has_text(&h, "请求进行中"), "在途显示进行中提示");
    assert_eq!(
        client.count(ApiMethod::GetRequestLogDetail),
        0,
        "在途不请求详情"
    );
    assert_eq!(client.count(ApiMethod::GetRequestLogTrace), 0);
}

#[test]
fn response_tab_shows_terminal_usage_and_drops_protocol_badge() {
    let detail = json!({
        "request_body_text": json!({"messages": [{"role": "user", "content": "hi"}]}).to_string(),
        "response_body_text": json!({
            "choices": [{"message": {"content": "world"}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 5, "completion_tokens": 3, "total_tokens": 8}
        }).to_string()
    });
    let (mut h, _) = open_detail(
        Some(detail),
        json!({"items": [], "nextOffset": null, "total": 0}),
        entry_json(json!({})),
        Lang::Zh,
    );
    open_response_tab(&mut h);
    let text = all_text(&h);
    assert!(text.contains("world"));
    assert!(text.contains("已完成"));
    assert!(
        text.contains("结束原因: stop"),
        "finish_reason 展示: {text}"
    );
    assert!(text.contains("输入 5"), "usage 输入: {text}");
    assert!(text.contains("输出 3"), "usage 输出: {text}");
    assert!(text.contains("总计 8"), "usage 总计: {text}");
    assert!(!text.contains("OpenAI Chat"), "工具栏不重复协议徽章");
}

#[test]
fn incomplete_response_never_reports_complete_terminal() {
    let detail = json!({
        "request_body_text": "{}",
        "response_body_text": json!({
            "object": "response",
            "status": "incomplete",
            "incomplete_details": {"reason": "max_output_tokens"},
            "output": []
        }).to_string()
    });
    let (mut h, _) = open_detail(
        Some(detail),
        json!({"items": [], "nextOffset": null, "total": 0}),
        entry_json(json!({})),
        Lang::Zh,
    );
    open_response_tab(&mut h);
    assert_eq!(
        h.app
            .ui_state
            .call_log_detail
            .derived
            .summary
            .terminal
            .as_str(),
        "incomplete",
        "终态不伪造完成"
    );
    let text = all_text(&h);
    assert!(text.contains("不完整"), "显示不完整徽标: {text}");
    assert!(
        text.contains("不完整原因: max_output_tokens"),
        "显示不完整原因"
    );
}

// ---------------------------------------------------------------------------
// 尝试卡
// ---------------------------------------------------------------------------

fn captured_entry() -> Value {
    entry_json(json!({
        "retryAttempts": [{
            "attempt": 1,
            "attemptId": "prov-test#1",
            "delayMs": 0,
            "durationMs": 12,
            "final": true,
            "provider": "prov-test",
            "model": "m1",
            "statusCode": 200,
            "upstreamRequest": "{\"model\":\"m\"}",
            "upstreamRequestHeaders": {"content-type": "application/json", "authorization": "***"},
            "upstreamResponse": "data: {\"choices\":[]}",
            "upstreamResponseSize": 21,
            "upstreamHeaders": {"content-type": "text/event-stream"},
            "conversion": {
                "strategy": "semantic",
                "diagnostics": [{"code": "dropped_field", "path": "store", "detail": "no equivalent"}]
            }
        }]
    }))
}

#[test]
fn attempts_tab_renders_captured_request_response_and_conversion_diagnostics() {
    let detail = json!({"request_body_text": "{}"});
    let (mut h, _) = open_detail(
        Some(detail),
        json!({"items": [], "nextOffset": null, "total": 0}),
        captured_entry(),
        Lang::Zh,
    );
    open_attempts_tab(&mut h);
    let text = all_text(&h);
    assert!(text.contains("prov-test#1"), "尝试 ID: {text}");
    assert!(text.contains("cURL 重放"));
    assert!(text.contains("上游请求"));
    assert!(text.contains("上游响应"));
    assert!(
        text.contains("语义") || text.contains("semantic"),
        "转换策略徽标"
    );

    // 展开上游请求卡：请求头 + 请求正文 JSON 树（认证键打码）。
    click_named(&mut h, "上游请求");
    h.frame();
    let text = all_text(&h);
    assert!(text.contains("请求头"), "请求卡分栏请求头");
    assert!(text.contains("请求正文"), "请求卡分栏请求正文");
    assert!(text.contains("application/json"), "请求头值: {text}");
    assert!(text.contains("***"), "认证头已脱敏");
    assert!(text.contains("content-type"));

    // 展开上游响应卡：响应头 + 响应正文（SSE 文本聚合为树）。
    click_named(&mut h, "上游响应");
    h.frame();
    let text = all_text(&h);
    assert!(text.contains("响应头"));
    assert!(text.contains("响应正文"));
    assert!(text.contains("text/event-stream"));
    assert!(text.contains("content-type"));

    // 转换诊断折叠块。
    assert!(has_text(&h, "转换诊断"));
    click_button_containing(&mut h, "转换诊断", 0);
    h.frame();
    assert!(has_text(&h, "dropped_field"));
    assert!(has_text(&h, "no equivalent"));
}

#[test]
fn uncaptured_attempt_data_is_marked_unavailable_not_empty() {
    let entry = entry_json(json!({
        "retryAttempts": [{
            "attempt": 1,
            "delayMs": 0,
            "durationMs": 9,
            "final": true,
            "provider": "prov-test",
            "statusCode": 200
        }]
    }));
    let (mut h, _) = open_detail(
        Some(json!({"request_body_text": "{}"})),
        json!({"items": [], "nextOffset": null, "total": 0}),
        entry,
        Lang::Zh,
    );
    open_attempts_tab(&mut h);
    assert!(has_text(&h, "未捕获上游请求"));
    assert!(has_text(&h, "未捕获上游响应"));
    assert!(
        h.find(Role::Button, "上游请求").is_none(),
        "未捕获时不渲染上游请求卡"
    );
    assert!(!has_text(&h, "上游响应头"));
}

// ---------------------------------------------------------------------------
// cURL 重放（L2）
// ---------------------------------------------------------------------------

#[test]
fn curl_dialog_targets_gateway_endpoint_using_log_protocol_and_copies_variants() {
    let entry = entry_json(json!({
        "protocol": "openai_responses",
        "endpointPath": "/v1/responses",
        "path": "/v1/responses"
    }));
    let detail = json!({
        "request_body_text": "{\"model\":\"gpt-4.1\",\"input\":\"hello\",\"stream\":true}",
        "request_headers": {"content-type": "application/json", "authorization": "Bearer sk-test"}
    });
    let (mut h, _) = open_detail(
        Some(detail),
        json!({"items": [], "nextOffset": null, "total": 0}),
        entry,
        Lang::Zh,
    );
    let records = record_clipboard(&mut h);
    click_button(&mut h, "cURL 重放");
    h.frame();
    assert!(h.app.ui_state.call_log_detail.curl_dialog.is_some());
    let text = all_text(&h);
    assert!(
        text.contains("curl 'http://127.0.0.1:3460/v1/responses'"),
        "cURL 指向网关展示端点与 Responses 路径（不猜成 embeddings）: {text}"
    );
    assert!(!text.contains("3462"), "不能指向管理端口");
    assert!(!text.contains("embeddings"), "Responses 不落到 embeddings");
    assert!(
        text.contains("-H 'content-type: application/json'"),
        "{text}"
    );
    assert!(
        text.contains("Bearer sk-test"),
        "保留脱敏后的认证头: {text}"
    );

    // 复制原样（含 stream 字段）；再复制非流式变体（去掉 stream）。
    let copy_buttons: Vec<_> = h
        .all(Role::Button)
        .into_iter()
        .filter(|element| element.name() == Some("复制"))
        .collect();
    assert!(!copy_buttons.is_empty());
    h.click_at(copy_buttons.last().expect("弹窗内复制按钮").center());
    h.frame();
    h.click(Role::Button, "复制非流式变体");
    h.frame();
    let recorded = records
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    assert!(recorded.len() >= 2, "两次复制都写入剪贴板: {recorded:?}");
    assert!(
        recorded[0].contains("\"stream\":true"),
        "原样复制保留 stream: {}",
        recorded[0]
    );
    assert!(
        !recorded[1].contains("\"stream\""),
        "非流式变体去掉 stream: {}",
        recorded[1]
    );
    assert!(
        recorded[1].contains("http://127.0.0.1:3460/v1/responses"),
        "{}",
        recorded[1]
    );
}

// ---------------------------------------------------------------------------
// 正文查看器：过滤（L3）、全屏、复制、另存
// ---------------------------------------------------------------------------

#[test]
fn request_body_json_panel_filters_highlights_fullscreen_copies_and_saves() {
    let raw_body = "alpha\nbeta needle\ngamma needle";
    let detail = json!({"request_body_text": raw_body, "request_body_size_bytes": raw_body.len()});
    let (mut h, _) = open_detail(
        Some(detail),
        json!({"items": [], "nextOffset": null, "total": 0}),
        entry_json(json!({})),
        Lang::Zh,
    );
    // 非 JSON 正文回退 JSON 原文模式，并立即显示全文。
    assert_eq!(
        h.app.ui_state.call_log_detail.request_mode,
        RequestBodyMode::Json
    );
    assert!(has_text(&h, "alpha"), "全文初始可见: {}", all_text(&h));

    // 过滤：输入后 120ms 防抖，命中行高亮只显示匹配行（L3：非 JSON 正文也能筛出）。
    type_into(&mut h, "筛选 请求正文 JSON", "needle");
    assert!(has_text(&h, "alpha"), "防抖期内仍显示旧结果");
    h.advance(Duration::from_millis(130));
    h.frame();
    assert!(has_text(&h, "beta needle"), "命中行可见: {}", all_text(&h));
    assert!(has_text(&h, "gamma needle"));
    assert!(!has_text(&h, "alpha"), "未命中行被过滤");

    // 空查询不污染缓存（L3）：清空后回到全文，再搜仍能命中。
    clear_input(&mut h, "筛选 请求正文 JSON");
    frames(&mut h, 2);
    assert!(has_text(&h, "alpha"), "清空查询回到全文");
    type_into(&mut h, "筛选 请求正文 JSON", "alpha");
    h.advance(Duration::from_millis(130));
    h.frame();
    assert!(has_text(&h, "alpha"), "再次过滤命中");
    assert!(!has_text(&h, "beta needle"));
    clear_input(&mut h, "筛选 请求正文 JSON");
    frames(&mut h, 2);

    // 全屏查看器：打开 / Esc 关闭。
    let fullscreen_button = h
        .all(Role::Button)
        .into_iter()
        .find(|element| element.name() == Some("全屏查看 JSON"))
        .expect("全屏按钮");
    h.click_at(fullscreen_button.center());
    h.frame();
    assert!(
        h.app
            .ui_state
            .call_log_detail
            .request_body_panel
            .fullscreen_open
    );
    assert!(
        h.all(Role::Button)
            .iter()
            .any(|element| element.name() == Some("关闭全屏 JSON 查看器")),
        "全屏查看器有可访问的关闭按钮"
    );
    h.key(Key::Escape);
    h.frame();
    assert!(
        !h.app
            .ui_state
            .call_log_detail
            .request_body_panel
            .fullscreen_open,
        "Esc 关闭全屏"
    );

    // 整块复制（导出面板展示文本）。
    let records = record_clipboard(&mut h);
    assert!(
        click_button_containing(&mut h, "复制 请求正文", 0),
        "面板应有整块复制按钮: {:?}",
        button_names(&h)
    );
    h.frame();
    {
        let recorded = records
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0], "alpha\nbeta needle\ngamma needle");
    }

    // 另存：导出原始捕获文本（弹保存对话框；测试注入写入路径）。
    click_button(&mut h, "下载");
    h.frame();
    let (name, content) = h.app.pending_save.clone().expect("另存内容已就绪");
    assert!(name.starts_with("request-body-"), "文件名: {name}");
    assert!(name.ends_with(".json"));
    assert_eq!(content, raw_body, "另存导出原始捕获文本（不做再序列化）");
    let dir = std::env::temp_dir().join(format!("wrouter-detail-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("body.json");
    h.app
        .complete_save_dialog(ExportDialogResult::Chosen(Some(path.clone())));
    assert_eq!(std::fs::read_to_string(&path).expect("另存写入"), raw_body);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// 尝试卡 JSON 树 U7 加载更多
// ---------------------------------------------------------------------------

#[test]
fn attempt_json_tree_more_children_button_is_clickable() {
    let big: Vec<Value> = (0..90).map(Value::from).collect();
    let upstream = json!({"arr": big}).to_string();
    let entry = entry_json(json!({
        "retryAttempts": [{
            "attempt": 1,
            "delayMs": 0,
            "durationMs": 5,
            "final": true,
            "provider": "p",
            "statusCode": 200,
            "upstreamResponse": upstream
        }]
    }));
    let (mut h, _) = open_detail(
        Some(json!({"request_body_text": "{}"})),
        json!({"items": [], "nextOffset": null, "total": 0}),
        entry,
        Lang::Zh,
    );
    open_attempts_tab(&mut h);
    click_named(&mut h, "上游响应");
    h.frame();
    // 根展开后 arr 折叠 → 点「展开」显示首批 80 条与可点的 "... +10"。
    h.click(Role::Button, "展开");
    h.frame();
    assert!(
        button_names(&h).iter().any(|name| name == "... +10"),
        "U7：末尾提供可点的加载更多: {:?}",
        button_names(&h)
    );
    assert_eq!(
        h.app.ui_state.call_log_detail.attempt_cards[0]
            .response_body_tree
            .shown_batches_for("arr"),
        1
    );
    // 树内容超过容器高度（80 行）：在树区域内向下滚动使「加载更多」进入视口。
    let tree_point = h
        .all(Role::Label)
        .into_iter()
        .find(|element| {
            element
                .node
                .value()
                .is_some_and(|value| value.contains("\"arr\""))
        })
        .map(|element| element.center())
        .expect("树内 arr 行");
    for _ in 0..4 {
        h.scroll_at(tree_point, 0.0, 500.0);
        h.frame();
    }
    click_button(&mut h, "... +10");
    h.frame();
    assert_eq!(
        h.app.ui_state.call_log_detail.attempt_cards[0]
            .response_body_tree
            .shown_batches_for("arr"),
        2,
        "点击加载更多续载下一批"
    );
    assert!(
        !button_names(&h).iter().any(|name| name == "... +10"),
        "全部加载后不再显示更多按钮"
    );
}

// ---------------------------------------------------------------------------
// 响应流（Markdown / reasoning / 工具卡）与会话多模态（L7）
// ---------------------------------------------------------------------------

#[test]
fn response_flow_renders_markdown_reasoning_fold_and_tool_cards() {
    let response = json!({
        "choices": [{
            "message": {
                "content": "**bold** 内容与表格\n\n| 列一 | 列二 |\n| --- | --- |\n| A1 | B2 |",
                "reasoning_content": "thinking step",
                "refusal": "我不能回答",
                "tool_calls": [{
                    "id": "call_1",
                    "type": "function",
                    "function": {"name": "lookup_order", "arguments": "{\"order_id\": 42}"}
                }]
            },
            "finish_reason": "stop"
        }]
    });
    let detail = json!({"request_body_text": "{}", "response_body_text": response.to_string()});
    let (mut h, _) = open_detail(
        Some(detail),
        json!({"items": [], "nextOffset": null, "total": 0}),
        entry_json(json!({})),
        Lang::Zh,
    );
    open_response_tab(&mut h);
    let text = all_text(&h);
    assert!(
        text.contains("bold 内容与表格"),
        "Markdown 加粗渲染: {text}"
    );
    assert!(
        text.contains("A1") && text.contains("B2"),
        "Markdown 表格渲染: {text}"
    );
    assert!(text.contains("我不能回答"), "refusal 红块文本");
    assert!(text.contains("lookup_order"), "工具调用卡片名称");
    assert!(text.contains("工具调用"));
    assert!(text.contains("未识别协议,按原文解析"), "未知协议标注");

    // reasoning 折叠块默认收起，点击展开显示思考内容。
    assert!(!text.contains("thinking step"), "reasoning 默认折叠");
    click_button_containing(&mut h, "REASONING", 0);
    h.frame();
    assert!(has_text(&h, "thinking step"), "展开后显示思考内容");
}

#[test]
fn openai_multimodal_request_keeps_tool_calls_in_conversation_view() {
    let request = json!({
        "messages": [
            {"role": "user", "content": [
                {"type": "text", "text": "看这张图"},
                {"type": "image_url", "image_url": {"url": "https://example.com/a.png"}}
            ]},
            {"role": "assistant", "content": null, "tool_calls": [
                {"id": "call_1", "type": "function", "function": {"name": "lookup_order", "arguments": "{\"id\":1}"}}
            ]},
            {"role": "tool", "tool_call_id": "call_1", "name": "lookup_order", "content": "result ok"}
        ],
        "tools": [{
            "type": "function",
            "function": {"name": "lookup_order", "description": "查订单", "parameters": {"type": "object", "properties": {"id": {"type": "integer"}}, "required": ["id"]}}
        }]
    });
    let (mut h, _) = open_detail(
        Some(json!({"request_body_text": request.to_string()})),
        json!({"items": [], "nextOffset": null, "total": 0}),
        entry_json(json!({})),
        Lang::Zh,
    );
    let detail_state = &h.app.ui_state.call_log_detail;
    assert_eq!(
        detail_state.derived.request_preview.protocol.as_str(),
        "openai_chat",
        "L7：多模态首块 text 不误判为 Anthropic"
    );
    let messages = detail_state
        .derived
        .request_preview
        .messages
        .as_ref()
        .expect("messages");
    assert_eq!(
        messages[1].tool_calls.as_ref().map(Vec::len),
        Some(1),
        "L7：OpenAI tool_calls 在会话视图不丢"
    );
    let text = all_text(&h);
    assert!(text.contains("看这张图"), "{text}");
    assert!(text.contains("[image]"), "多模态图片打标");
    assert!(text.contains("lookup_order"), "工具调用名称");
    assert!(text.contains("result ok"), "工具结果");
    assert!(text.contains("查订单"), "工具声明");
    assert!(text.contains("内容目录"));

    // 会话目录 / 统计格跳转：点击「工具声明」统计格 → 跳到工具声明区。
    let stats_tool = h
        .all(Role::Label)
        .into_iter()
        .find(|element| element.name() == Some("工具声明"))
        .expect("统计格工具声明标签");
    h.click_at(stats_tool.center());
    h.frame();
    assert_eq!(
        h.app
            .ui_state
            .call_log_detail
            .conversation
            .last_jump
            .as_deref(),
        Some("tools"),
        "点击统计格跳转到工具声明"
    );

    // 查看原始 JSON 切换（单开）。
    let raw_buttons: Vec<_> = h
        .all(Role::Button)
        .into_iter()
        .filter(|element| element.name() == Some("查看原始 JSON"))
        .collect();
    h.click_at(raw_buttons[0].center());
    h.frame();
    assert!(has_text(&h, "Raw JSON — message #0"));
    assert!(has_text(&h, "\"role\": \"user\""));
}

// ---------------------------------------------------------------------------
// 流事件查看器弹窗
// ---------------------------------------------------------------------------

#[test]
fn trace_dialog_paginates_copies_and_exports_all_events() {
    let items: Vec<Value> = (0..25)
        .map(|i| json!({"createdAt": "2026-08-15T15:42:23Z", "kind": "sse_event", "payload": {"ordinal": i}}))
        .collect();
    let trace = json!({"items": items, "nextOffset": null, "total": 25});
    let (mut h, _) = open_detail(
        Some(json!({"request_body_text": "{}"})),
        trace,
        entry_json(json!({})),
        Lang::Zh,
    );
    let records = record_clipboard(&mut h);
    open_response_tab(&mut h);
    assert!(has_text(&h, "流事件 (25)"), "响应工具栏流事件按钮带数量");
    click_named(&mut h, "流事件 (25)");
    h.frame();
    assert!(h.app.ui_state.call_log_detail.trace_dialog.is_some());
    let text = all_text(&h);
    assert!(text.contains("流事件 (25 条事件)"), "弹窗标题: {text}");
    assert!(text.contains("显示 1-20 / 25"), "分页统计: {text}");

    // 下一页 → 21-25；每页 10 → 1-10；末页 → 21-25。
    h.click(Role::Button, "下一页");
    h.frame();
    assert!(has_text(&h, "显示 21-25 / 25"));
    choose_option(&mut h, "每页", "10");
    assert!(
        has_text(&h, "显示 1-10 / 25"),
        "改每页条数回到第 1 页: {}",
        all_text(&h)
    );
    h.click(Role::Button, "末页");
    h.frame();
    assert!(has_text(&h, "显示 21-25 / 25"));

    // 全量复制。
    let copy_buttons: Vec<_> = h
        .all(Role::Button)
        .into_iter()
        .filter(|element| element.name() == Some("复制"))
        .collect();
    assert!(!copy_buttons.is_empty());
    h.click_at(copy_buttons[0].center());
    h.frame();
    {
        let recorded = records
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert!(!recorded.is_empty(), "全量复制写入剪贴板");
        assert!(
            recorded[0].contains("\"ordinal\": 24"),
            "全量含末条事件: {}",
            recorded[0]
        );
        assert!(recorded[0].contains("\"kind\": \"sse_event\""));
    }

    // 导出全部（另存原始文本）。
    let download_buttons: Vec<_> = h
        .all(Role::Button)
        .into_iter()
        .filter(|element| element.name() == Some("下载"))
        .collect();
    assert!(!download_buttons.is_empty());
    h.click_at(download_buttons.last().expect("弹窗下载按钮").center());
    h.frame();
    let (name, content) = h.app.pending_save.clone().expect("导出内容就绪");
    assert!(name.starts_with("trace-events-"), "文件名: {name}");
    let parsed: Value = serde_json::from_str(&content).expect("导出是 JSON");
    assert_eq!(parsed.as_array().map(Vec::len), Some(25));
    assert_eq!(parsed[24]["ordinal"], 24);
}

// ---------------------------------------------------------------------------
// 返回与在途/错误状态
// ---------------------------------------------------------------------------

#[test]
fn back_button_returns_to_call_logs() {
    let detail = json!({"request_body_text": "{}"});
    let (mut h, _) = open_detail(
        Some(detail),
        json!({"items": [], "nextOffset": null, "total": 0}),
        entry_json(json!({})),
        Lang::Zh,
    );
    click_button(&mut h, "返回调用日志");
    frames(&mut h, 2);
    assert_eq!(h.app.ui_state.route, Route::CallLogs);
}

#[test]
fn detail_rpc_failure_shows_error_card() {
    // 用自定义客户端让 getRequestLogDetail 失败。
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    {
        let mut rpc = rpc.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        rpc.request_log_detail = Some(json!({"request_body_text": "{}"}));
        rpc.call_logs = page_json(vec![entry_json(json!({}))]);
    }
    let fallback = rpc.clone();
    let client = support::FakeClient::new(move |method, args| {
        if method == ApiMethod::GetRequestLogDetail {
            return Err(wrouter_desktop::client::error::ManagementError::Rejected {
                method,
                reason: "boom detail".to_owned(),
            });
        }
        fallback
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .handle(method, args)
    });
    let mut app = DesktopApp::for_harness_with_client(state, client);
    app.ui_state.call_logs.page =
        serde_json::from_value(page_json(vec![entry_json(json!({}))])).unwrap();
    app.ui_state.navigate(Route::CallLogDetail {
        request_id: "req_e7a7cdce".to_owned(),
    });
    let mut h = harness_sized(app, 1600.0, 1200.0, false);
    frames(&mut h, 4);
    assert!(
        has_text(&h, "boom detail"),
        "详情失败展示原因: {}",
        all_text(&h)
    );
    assert_eq!(
        h.app.ui_state.call_log_detail.detail_error.as_deref(),
        Some("boom detail")
    );
}

#[test]
fn sidebar_call_logs_link_returns_to_list_from_detail() {
    let (mut h, _) = open_detail(
        Some(json!({"request_body_text": "{}"})),
        json!({"items": [], "nextOffset": null, "total": 0}),
        entry_json(json!({})),
        Lang::Zh,
    );
    click_named(&mut h, "调用日志");
    frames(&mut h, 2);
    assert_eq!(h.app.ui_state.route, Route::CallLogs);
}

#[test]
fn detail_error_retry_refetches_detail() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    {
        let mut rpc = rpc.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        rpc.request_log_detail = Some(json!({"request_body_text": "{}"}));
        rpc.call_logs = page_json(vec![entry_json(json!({}))]);
    }
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let fallback = rpc.clone();
    let client = support::FakeClient::new(move |method, args| {
        if method == ApiMethod::GetRequestLogDetail {
            counter.fetch_add(1, Ordering::SeqCst);
            return Err(wrouter_desktop::client::error::ManagementError::Rejected {
                method,
                reason: "boom detail".to_owned(),
            });
        }
        fallback
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .handle(method, args)
    });
    let mut app = DesktopApp::for_harness_with_client(state, client);
    app.ui_state.call_logs.page =
        serde_json::from_value(page_json(vec![entry_json(json!({}))])).unwrap();
    app.ui_state.navigate(Route::CallLogDetail {
        request_id: "req_e7a7cdce".to_owned(),
    });
    let mut h = harness_sized(app, 1600.0, 1200.0, false);
    frames(&mut h, 4);
    assert!(has_text(&h, "boom detail"));
    let before = calls.load(Ordering::SeqCst);
    click_named(&mut h, "重试");
    frames(&mut h, 2);
    assert_eq!(
        calls.load(Ordering::SeqCst),
        before + 1,
        "失败卡片的重新取数按钮会重发详情请求"
    );
}

#[test]
fn leaving_detail_releases_cache_and_reentering_refetches() {
    let (mut h, client) = open_detail(
        Some(json!({
            "request_body_text": "{\"messages\":[]}",
            "response_body_text": "{\"choices\":[{\"message\":{\"content\":\"hello\"}}]}"
        })),
        json!({"items": [], "nextOffset": null, "total": 0}),
        entry_json(json!({})),
        Lang::Zh,
    );
    let before = client.count(ApiMethod::GetRequestLogDetail);
    assert!(h.app.ui_state.call_log_detail.detail.is_some());
    assert!(
        h.app
            .ui_state
            .call_log_detail
            .derived
            .request_body
            .is_some()
    );

    click_named(&mut h, "返回调用日志");
    frames(&mut h, 2);
    let state = &h.app.ui_state.call_log_detail;
    assert!(state.detail.is_none(), "离开详情释放详情数据");
    assert!(state.derived.request_body.is_none(), "离开详情释放派生缓存");
    assert!(state.trace_items.is_empty());
    assert!(state.bound_request_id.is_none());

    h.app.ui_state.navigate(Route::CallLogDetail {
        request_id: "req_e7a7cdce".to_owned(),
    });
    frames(&mut h, 4);
    assert!(
        client.count(ApiMethod::GetRequestLogDetail) > before,
        "重新进入详情按需重新取数"
    );
    assert!(h.app.ui_state.call_log_detail.detail.is_some());
    assert!(
        h.app
            .ui_state
            .call_log_detail
            .derived
            .request_body
            .is_some()
    );
}

#[test]
fn reopening_detail_resets_tab_and_panel_state() {
    let (mut h, _) = open_detail(
        Some(json!({
            "request_body_text": "{}",
            "response_body_text": "{}"
        })),
        json!({"items": [], "nextOffset": null, "total": 0}),
        entry_json(json!({})),
        Lang::Zh,
    );
    open_response_tab(&mut h);
    assert_eq!(
        h.app.ui_state.call_log_detail.active_tab,
        wrouter_desktop::features::call_log_detail::DetailTab::Response
    );
    h.app.ui_state.call_log_detail.response_body_panel.query = "stale".to_owned();
    click_named(&mut h, "返回调用日志");
    frames(&mut h, 2);
    h.app.ui_state.navigate(Route::CallLogDetail {
        request_id: "req_e7a7cdce".to_owned(),
    });
    frames(&mut h, 4);
    let state = &h.app.ui_state.call_log_detail;
    assert_eq!(
        state.active_tab,
        wrouter_desktop::features::call_log_detail::DetailTab::Request,
        "重新进入回到请求标签页"
    );
    assert!(
        state.response_body_panel.query.is_empty(),
        "重新进入清掉上次的正文筛选词"
    );
}

#[test]
fn trace_dialog_page_input_commits_on_blur() {
    let items: Vec<Value> = (0..25)
        .map(|i| json!({"createdAt": "2026-08-15T15:42:23Z", "kind": "sse_event", "payload": {"ordinal": i}}))
        .collect();
    let (mut h, _) = open_detail(
        Some(json!({"request_body_text": "{}"})),
        json!({"items": items, "nextOffset": null, "total": 25}),
        entry_json(json!({})),
        Lang::Zh,
    );
    open_response_tab(&mut h);
    click_named(&mut h, "流事件 (25)");
    h.frame();
    type_into(&mut h, "页码", "2");
    h.key(Key::Tab);
    h.frame();
    assert!(
        has_text(&h, "显示 21-25 / 25"),
        "页码输入后失焦即提交，text={}",
        all_text(&h)
    );
}

#[test]
fn conversation_view_keeps_refusal_part_visible() {
    let request = json!({
        "messages": [{
            "role": "assistant",
            "content": [
                {"type": "text", "text": "前置说明"},
                {"type": "refusal", "refusal": "拒绝原因"}
            ]
        }]
    });
    let detail = json!({"request_body_text": request.to_string()});
    let (h, _) = open_detail(
        Some(detail),
        json!({"items": [], "nextOffset": null, "total": 0}),
        entry_json(json!({})),
        Lang::Zh,
    );
    let text = all_text(&h);
    assert!(text.contains("前置说明"));
    assert!(
        text.contains("拒绝原因"),
        "refusal 片段不应被静默隐藏，text={text}"
    );
}
