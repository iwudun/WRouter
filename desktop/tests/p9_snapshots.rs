//! P9 视觉基线（方案 §13.3）：日志详情页（亮 / 暗 / 紧凑）、请求 JSON 原文树、
//! 响应内容预览、尝试卡与转换诊断、cURL 重放弹窗、流事件弹窗。基线图用
//! `CPUI_UPDATE_SNAPSHOTS=1` 录制；夹具只用固定本地时间，跨时区稳定。

#![recursion_limit = "512"]

mod support;

use cpui_test::{Harness, Role};
use serde_json::{Value, json};

use support::{client_for, harness_sized, ready_state, shared_rpc};
use wr_viewmodel::datetime::local_datetime_iso;
use wrouter_desktop::app::DesktopApp;
use wrouter_desktop::features::shell::Route;
use wrouter_desktop::ui::i18n::Lang;

fn entry_json() -> Value {
    let created = local_datetime_iso(2026, 8, 15, 15, 42).expect("合法本地时间");
    // 尝试卡的 `startedAt` 按原样展示（不经本地时区格式化），用固定 UTC 串保证跨时区像素一致。
    let first_started = "2026-08-15T15:42:00Z".to_owned();
    let second_started = "2026-08-15T15:42:00Z".to_owned();
    json!({
        "apiKeyId": "key_1",
        "apiKeyName": "Key One",
        "baseModel": "gpt-4.1",
        "cacheReadTokens": 1205,
        "cacheWriteTokens": 5,
        "conversionChain": "OpenAI Chat → OpenAI Responses",
        "costSource": "model",
        "costUsd": 0.0123,
        "createdAt": created,
        "durationMs": 1200.0,
        "decodeSource": "answer_flow",
        "decodeTps": 2503.29,
        "endReason": "completed",
        "endpointPath": "/v1/chat/completions",
        "firstAnswerByteMs": 210.0,
        "firstByteMs": 137.0,
        "flowMs": 1080.0,
        "id": 7,
        "inputTokens": 4816,
        "isStream": true,
        "method": "POST",
        "modelLabel": "Provider One/gpt-4.1",
        "ok": true,
        "outputTokens": 2661,
        "outputTps": 1234.56,
        "path": "/v1/chat/completions",
        "protocol": "openai",
        "provider": "p1",
        "providerName": "Provider One",
        "providerAttempts": ["p1"],
        "queuedMs": 3.0,
        "reasoningDecodeMs": 180.0,
        "reasoningEffort": "high",
        "reasoningTokens": 120,
        "requestId": "req_e7a7cdce",
        "requestedModel": "Provider One/gpt-4.1",
        "retriedMs": 1000.0,
        "retryAttempts": [
            {
                "attempt": 1,
                "attemptId": "p1#1",
                "account": "acct-1",
                "delayMs": 1000.0,
                "durationMs": 120.5,
                "error": "429 rate limited: retry after 1s",
                "final": false,
                "model": "gpt-4.1",
                "provider": "p1",
                "startedAt": first_started,
                "statusCode": 429,
                "waitSource": "retry-after"
            },
            {
                "attempt": 2,
                "attemptId": "p1#2",
                "account": "acct-1",
                "delayMs": 0.0,
                "durationMs": 1080.0,
                "final": true,
                "model": "gpt-4.1",
                "provider": "p1",
                "startedAt": second_started,
                "statusCode": 200,
                "upstreamHeaders": {
                    "content-type": "text/event-stream",
                    "x-request-id": "up_req_01"
                },
                "upstreamRequest": json!({
                    "model": "gpt-4.1",
                    "stream": true,
                    "messages": [
                        {"role": "system", "content": "You are a careful assistant."},
                        {"role": "user", "content": "请帮我查一下订单 #42 的状态"}
                    ]
                }).to_string(),
                "upstreamRequestHeaders": {
                    "authorization": "Bearer ***",
                    "content-type": "application/json"
                },
                "upstreamResponse": "data: {\"choices\":[{\"delta\":{\"content\":\"订单 #42 已发货\"}}]}\n\ndata: [DONE]",
                "upstreamResponseSize": 96,
                "conversion": {
                    "strategy": "semantic",
                    "diagnostics": [
                        {"code": "dropped_field", "path": "store", "detail": "no equivalent"},
                        {"code": "renamed_field", "path": "max_tokens -> max_output_tokens", "detail": "mapped by schema"}
                    ]
                }
            }
        ],
        "answerEndMs": 1130.0,
        "answerFlowMs": 920.0,
        "sentMs": 12.0,
        "status": "completed",
        "statusCode": 200,
        "streamTailMs": 24.0,
        "totalTokens": 7487
    })
}

fn request_body_json() -> String {
    json!({
        "model": "Provider One/gpt-4.1",
        "stream": true,
        "temperature": 0.2,
        "max_tokens": 1024,
        "messages": [
            {"role": "system", "content": "You are a careful assistant."},
            {"role": "user", "content": [
                {"type": "text", "text": "请帮我查一下订单 #42 的状态"},
                {"type": "image_url", "image_url": {"url": "https://example.com/order.png"}}
            ]},
            {"role": "assistant", "content": null, "tool_calls": [
                {
                    "id": "call_1",
                    "type": "function",
                    "function": {"name": "lookup_order", "arguments": "{\"order_id\":42}"}
                }
            ]},
            {"role": "tool", "tool_call_id": "call_1", "name": "lookup_order", "content": "{\"status\":\"shipped\"}"}
        ],
        "tools": [
            {
                "type": "function",
                "function": {
                    "name": "lookup_order",
                    "description": "查询订单状态",
                    "parameters": {
                        "type": "object",
                        "properties": {"order_id": {"type": "integer"}},
                        "required": ["order_id"]
                    }
                }
            }
        ]
    })
    .to_string()
}

fn response_body_json() -> String {
    json!({
        "id": "chatcmpl-1",
        "object": "chat.completion",
        "model": "gpt-4.1",
        "choices": [{
            "index": 0,
            "finish_reason": "stop",
            "message": {
                "role": "assistant",
                "reasoning_content": "先确认订单号 #42 的物流状态，再给出摘要。",
                "content": "## 订单状态\n\n订单 **#42** 当前状态为 `shipped`（已发货）。\n\n要点：\n\n1. 承运商：顺丰\n2. 预计送达：明天下午\n\n| 字段 | 值 |\n| --- | --- |\n| 订单号 | 42 |\n| 状态 | shipped |\n\n```json\n{\"order_id\": 42, \"status\": \"shipped\"}\n```\n\n详见 [订单详情](https://example.com/orders/42)。",
                "tool_calls": [{
                    "id": "call_1",
                    "type": "function",
                    "function": {"name": "lookup_order", "arguments": "{\"order_id\": 42}"}
                }]
            }
        }],
        "usage": {
            "prompt_tokens": 4816,
            "completion_tokens": 2661,
            "total_tokens": 7487,
            "completion_tokens_details": {"reasoning_tokens": 120},
            "prompt_tokens_details": {"cached_tokens": 1205}
        }
    })
    .to_string()
}

fn detail_json(request: String, response: String) -> Value {
    let request_size = request.len() as i64;
    let response_size = response.len() as i64;
    json!({
        "request_body_text": request,
        "request_body_size_bytes": request_size,
        "request_body_truncated": false,
        "request_headers": {
            "authorization": "Bearer sk-***",
            "content-type": "application/json",
            "x-client-version": "0.2.6"
        },
        "response_body_text": response,
        "response_body_size_bytes": response_size,
        "response_body_truncated": false,
        "response_headers": {
            "content-type": "application/json",
            "x-request-id": "up_req_01"
        }
    })
}

fn trace_json() -> Value {
    let created = local_datetime_iso(2026, 8, 15, 15, 42).expect("合法本地时间");
    let items: Vec<Value> = (0..25)
        .map(|i| {
            json!({
                "createdAt": created,
                "kind": if i % 5 == 4 { "response" } else { "sse_event" },
                "payload": {
                    "ordinal": i,
                    "delta": if i % 5 == 4 { Value::Null } else { json!(format!("token-{i}")) }
                }
            })
        })
        .collect();
    json!({"items": items, "nextOffset": null, "total": 25})
}

fn open_detail_sized(dark: bool, width: f32, height: f32) -> Harness<DesktopApp> {
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    let entry = entry_json();
    let detail = detail_json(request_body_json(), response_body_json());
    {
        let mut rpc = rpc.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        rpc.request_log_detail = Some(detail);
        rpc.request_log_trace = trace_json();
        rpc.call_logs = json!({
            "generatedAt": "2026-08-16T00:00:00Z",
            "items": [entry.clone()],
            "options": {"credentials": [{"id": "key_1", "name": "Key One"}], "models": ["Provider One/gpt-4.1"]},
            "page": 1,
            "pageSize": 25,
            "statusCounts": {"all": 1, "canceled": 0, "completed": 1, "failed": 0, "pending": 0, "processing": 0},
            "total": 1,
            "totalRows": 1,
            "totalPages": 1,
            "windowSize": 2000
        });
    }
    let client = client_for(&rpc);
    let mut app = DesktopApp::for_harness_with_client(state, client);
    app.ui_state.call_logs.page = serde_json::from_value(json!({
        "generatedAt": "2026-08-16T00:00:00Z",
        "items": [entry],
        "options": {"credentials": [{"id": "key_1", "name": "Key One"}], "models": ["Provider One/gpt-4.1"]},
        "page": 1,
        "pageSize": 25,
        "statusCounts": {"all": 1, "canceled": 0, "completed": 1, "failed": 0, "pending": 0, "processing": 0},
        "total": 1,
        "totalRows": 1,
        "totalPages": 1,
        "windowSize": 2000
    }))
    .expect("调用日志分页夹具");
    app.ui_state.navigate(Route::CallLogDetail {
        request_id: "req_e7a7cdce".to_owned(),
    });
    let mut h = harness_sized(app, width, height, dark);
    for _ in 0..4 {
        h.frame();
    }
    h
}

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
            h.frame();
            return;
        }
    }
    let names: Vec<String> = h
        .all(Role::Button)
        .into_iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .collect();
    panic!("找不到控件「{name}」；现有按钮={names:?}");
}

#[test]
fn detail_request_page_snapshots() {
    open_detail_sized(false, 1280.0, 1180.0).assert_snapshot("p9-detail-request-light-zh");
    open_detail_sized(true, 1280.0, 1180.0).assert_snapshot("p9-detail-request-dark-zh");
    open_detail_sized(false, 700.0, 1600.0).assert_snapshot("p9-detail-request-compact-zh");
}

#[test]
fn detail_request_json_tree_snapshot() {
    let mut h = open_detail_sized(false, 1440.0, 1100.0);
    click_named(&mut h, "JSON 原文");
    h.frame();
    h.assert_snapshot("p9-detail-request-json-zh");
}

#[test]
fn detail_response_preview_snapshots() {
    let mut h = open_detail_sized(false, 1280.0, 1300.0);
    click_named(&mut h, "响应");
    h.frame();
    h.assert_snapshot("p9-detail-response-light-zh");

    let mut h = open_detail_sized(true, 1280.0, 1300.0);
    click_named(&mut h, "响应");
    h.frame();
    h.assert_snapshot("p9-detail-response-dark-zh");
}

#[test]
fn detail_attempts_snapshot() {
    let mut h = open_detail_sized(false, 1440.0, 1500.0);
    click_named(&mut h, "请求尝试");
    h.frame();
    h.assert_snapshot("p9-detail-attempts-zh");
}

#[test]
fn detail_attempts_expanded_snapshot() {
    let mut h = open_detail_sized(false, 1440.0, 1600.0);
    click_named(&mut h, "请求尝试");
    h.frame();
    click_named(&mut h, "上游请求");
    click_named(&mut h, "上游响应");
    click_named(&mut h, "转换诊断");
    h.frame();
    h.assert_snapshot("p9-detail-attempts-expanded-zh");
}

#[test]
fn detail_curl_dialog_snapshot() {
    let mut h = open_detail_sized(false, 1280.0, 900.0);
    click_named(&mut h, "cURL 重放");
    h.frame();
    h.assert_snapshot("p9-detail-curl-dialog-zh");
}

#[test]
fn detail_trace_dialog_snapshot() {
    let mut h = open_detail_sized(false, 1280.0, 1000.0);
    click_named(&mut h, "响应");
    h.frame();
    click_named(&mut h, "流事件 (25)");
    h.frame();
    h.assert_snapshot("p9-detail-trace-dialog-zh");
}
