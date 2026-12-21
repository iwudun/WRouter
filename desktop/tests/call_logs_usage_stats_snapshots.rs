//! P8 视觉基线（方案 §12.3）：调用日志页（亮 / 暗 / 紧凑 / 展开行与尝试表）
//! 与使用统计页（亮 / 暗 / 紧凑 / 当日明细弹窗 / 柱状趋势）。基线图用
//! `CPUI_UPDATE_SNAPSHOTS=1` 录制；夹具只含固定本地时间 / 固定日期，跨时区稳定。

#![recursion_limit = "512"]

mod support;

use cpui_test::{Harness, Role};
use serde_json::{Value, json};

use support::{client_for, harness_sized, ready_state, shared_rpc};
use wr_viewmodel::datetime::local_datetime_iso;
use wrouter_desktop::app::DesktopApp;
use wrouter_desktop::features::shell::Route;
use wrouter_desktop::features::usage_stats::UsageStatsUiState;
use wrouter_desktop::ui::i18n::Lang;

fn call_logs_page() -> Value {
    let created_ok = local_datetime_iso(2026, 8, 15, 15, 42).unwrap();
    let created_fail = local_datetime_iso(2026, 8, 15, 15, 39).unwrap();
    json!({
        "generatedAt": "2026-08-16T00:00:00Z",
        "items": [
            {
                "apiKeyId": "key_1",
                "apiKeyName": "Key One",
                "baseModel": "m1",
                "cacheReadTokens": 1205,
                "cacheWriteTokens": 5,
                "conversionChain": "OpenAI Compatible → OpenAI Responses",
                "costSource": "model",
                "costUsd": 0.001,
                "createdAt": created_ok,
                "durationMs": 1200,
                "endReason": "completed",
                "endpointPath": "/v1/chat/completions",
                "firstByteMs": 137,
                "id": 20,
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
            },
            {
                "baseModel": "m9",
                "cacheReadTokens": 0,
                "cacheWriteTokens": 0,
                "createdAt": created_fail,
                "durationMs": 3,
                "endReason": "auth_failed",
                "endpointPath": "/v1/chat/completions",
                "error": "Unauthorized",
                "id": 19,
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
            }
        ],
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
    })
}

fn open_call_logs(
    dark: bool,
    width: f32,
    height: f32,
    expand: Option<&str>,
) -> Harness<DesktopApp> {
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    rpc.lock().unwrap().call_logs = call_logs_page();
    let client = client_for(&rpc);
    let mut app = DesktopApp::for_harness_with_client(state, client);
    app.ui_state.navigate(Route::CallLogs);
    let mut h = harness_sized(app, width, height, dark);
    for _ in 0..3 {
        h.frame();
    }
    if let Some(request_id) = expand {
        let name = format!("展开 {request_id}");
        let element = h
            .all(Role::Button)
            .into_iter()
            .find(|element| element.name() == Some(name.as_str()))
            .expect("展开按钮");
        h.click_at(element.center());
        h.frame();
        h.frame();
    }
    h
}

fn usage_stats_snapshot() -> Value {
    json!({
        "clientModels": [
            {"caption": "Claude Code / provider-a/model-a", "client": "Claude Code",
             "key": "claude-cli/2.1.123 provider-a model-a", "label": "Claude Code / provider-a/model-a",
             "model": "model-a", "provider": "provider-a", "requestCount": 6, "errorCount": 1,
             "inputTokens": 600, "outputTokens": 300, "totalTokens": 900, "costUsd": 0.02,
             "avgDurationMs": 100, "cacheRatio": 0.3333, "cacheTokens": 200, "cacheWriteTokens": 50,
             "avgFirstByteMs": 10, "avgDecodeTps": 0, "successRate": 0.833, "maxShare": 1,
             "unpricedRequests": 0},
            {"caption": "Claude Code / provider-a/model-b", "client": "Claude Code",
             "key": "claude-cli/2.1.123 provider-a model-b", "label": "Claude Code / provider-a/model-b",
             "model": "model-b", "provider": "provider-a", "requestCount": 2, "errorCount": 0,
             "inputTokens": 100, "outputTokens": 0, "totalTokens": 100, "costUsd": 0.005,
             "avgDurationMs": 90, "cacheRatio": 0, "cacheTokens": 0, "cacheWriteTokens": 0,
             "avgFirstByteMs": 8, "avgDecodeTps": 0, "successRate": 1, "maxShare": 0.5,
             "unpricedRequests": 1},
            {"caption": "curl / provider-b/model-c", "client": "curl",
             "key": "curl/8.5.0 provider-b model-c", "label": "curl / provider-b/model-c",
             "model": "model-c", "provider": "provider-b", "requestCount": 4, "errorCount": 0,
             "inputTokens": 400, "outputTokens": 0, "totalTokens": 400, "costUsd": 0.001,
             "avgDurationMs": 70, "cacheRatio": 0, "cacheTokens": 0, "cacheWriteTokens": 0,
             "avgFirstByteMs": 5, "avgDecodeTps": 0, "successRate": 1, "maxShare": 0.4,
             "unpricedRequests": 0}
        ],
        "generatedAt": "2026-08-10T00:00:00Z",
        "modelSeries": [
            {"model": "model-a", "points": [
                {"bucket": "2026-08-08", "label": "08-08", "requestCount": 3, "errorCount": 0,
                 "inputTokens": 300, "outputTokens": 150, "totalTokens": 450, "costUsd": 0.01,
                 "avgDurationMs": 120, "cacheRatio": 0, "cacheTokens": 0, "cacheWriteTokens": 0,
                 "avgFirstByteMs": 0, "avgDecodeTps": 0, "successRate": 1},
                {"bucket": "2026-08-09", "label": "08-09", "requestCount": 5, "errorCount": 1,
                 "inputTokens": 500, "outputTokens": 250, "totalTokens": 750, "costUsd": 0.02,
                 "avgDurationMs": 130, "cacheRatio": 0, "cacheTokens": 0, "cacheWriteTokens": 0,
                 "avgFirstByteMs": 0, "avgDecodeTps": 0, "successRate": 0.8}
            ]},
            {"model": "model-b", "points": [
                {"bucket": "2026-08-08", "label": "08-08", "requestCount": 1, "errorCount": 0,
                 "inputTokens": 100, "outputTokens": 50, "totalTokens": 150, "costUsd": 0.005,
                 "avgDurationMs": 90, "cacheRatio": 0, "cacheTokens": 0, "cacheWriteTokens": 0,
                 "avgFirstByteMs": 0, "avgDecodeTps": 0, "successRate": 1},
                {"bucket": "2026-08-09", "label": "08-09", "requestCount": 1, "errorCount": 0,
                 "inputTokens": 100, "outputTokens": 50, "totalTokens": 150, "costUsd": 0.005,
                 "avgDurationMs": 95, "cacheRatio": 0, "cacheTokens": 0, "cacheWriteTokens": 0,
                 "avgFirstByteMs": 0, "avgDecodeTps": 0, "successRate": 1}
            ]},
            {"model": "model-c", "points": [
                {"bucket": "2026-08-08", "label": "08-08", "requestCount": 1, "errorCount": 0,
                 "inputTokens": 5000, "outputTokens": 0, "totalTokens": 5000, "costUsd": 0.001,
                 "avgDurationMs": 80, "cacheRatio": 0, "cacheTokens": 0, "cacheWriteTokens": 0,
                 "avgFirstByteMs": 0, "avgDecodeTps": 0, "successRate": 1}
            ]}
        ],
        "models": [
            {"caption": "model-a", "key": "model-a", "label": "model-a", "model": "model-a",
             "provider": "provider-1", "requestCount": 8, "errorCount": 1, "inputTokens": 800,
             "outputTokens": 400, "totalTokens": 1200, "costUsd": 0.03, "avgDurationMs": 125,
             "cacheRatio": 0.25, "cacheTokens": 200, "cacheWriteTokens": 50, "avgFirstByteMs": 120,
             "p50FirstByteMs": 100, "p95FirstByteMs": 300, "avgDecodeTps": 40, "p50DecodeTps": 35,
             "p95DecodeTps": 60, "successRate": 0.875, "maxShare": 1, "unpricedRequests": 0},
            {"caption": "model-b", "key": "model-b", "label": "model-b", "model": "model-b",
             "provider": "provider-1", "requestCount": 2, "errorCount": 0, "inputTokens": 200,
             "outputTokens": 100, "totalTokens": 300, "costUsd": 0.01, "avgDurationMs": 92,
             "cacheRatio": 0, "cacheTokens": 0, "cacheWriteTokens": 0, "avgFirstByteMs": 80,
             "p50FirstByteMs": 70, "p95FirstByteMs": 120, "avgDecodeTps": 60, "p50DecodeTps": 55,
             "p95DecodeTps": 80, "successRate": 1, "maxShare": 0.25, "unpricedRequests": 1},
            {"caption": "model-c", "key": "model-c", "label": "model-c", "model": "model-c",
             "provider": "provider-1", "requestCount": 1, "errorCount": 0, "inputTokens": 5000,
             "outputTokens": 0, "totalTokens": 5000, "costUsd": 0.001, "avgDurationMs": 80,
             "cacheRatio": 0, "cacheTokens": 0, "cacheWriteTokens": 0, "avgFirstByteMs": 0,
             "p50FirstByteMs": 0, "p95FirstByteMs": 0, "avgDecodeTps": 0, "p50DecodeTps": 0,
             "p95DecodeTps": 0, "successRate": 1, "maxShare": 1, "unpricedRequests": 1}
        ],
        "providerModels": [],
        "range": "7d",
        "recentRequests": [],
        "series": [
            {"bucket": "2026-08-08", "label": "08-08", "requestCount": 4, "errorCount": 0,
             "inputTokens": 400, "outputTokens": 200, "totalTokens": 600, "costUsd": 0.015,
             "avgDurationMs": 112, "cacheRatio": 0, "cacheTokens": 0, "cacheWriteTokens": 0,
             "avgFirstByteMs": 0, "avgDecodeTps": 0, "successRate": 1},
            {"bucket": "2026-08-09", "label": "08-09", "requestCount": 6, "errorCount": 1,
             "inputTokens": 600, "outputTokens": 300, "totalTokens": 900, "costUsd": 0.025,
             "avgDurationMs": 124, "cacheRatio": 0, "cacheTokens": 0, "cacheWriteTokens": 0,
             "avgFirstByteMs": 0, "avgDecodeTps": 0, "successRate": 0.833}
        ],
        "totals": {
            "avgDurationMs": 119, "cacheRatio": 0.2, "cacheTokens": 200, "cacheWriteTokens": 50,
            "costUsd": 0.04, "errorCount": 1, "inputTokens": 1000, "outputTokens": 500,
            "requestCount": 10, "avgFirstByteMs": 0, "avgDecodeTps": 0, "successRate": 0.9,
            "totalTokens": 1500, "unpricedRequests": 2
        }
    })
}

fn open_usage_stats(
    dark: bool,
    width: f32,
    height: f32,
    setup: impl FnOnce(&mut UsageStatsUiState),
) -> Harness<DesktopApp> {
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    {
        let mut rpc = rpc.lock().unwrap();
        let stats = usage_stats_snapshot();
        for period in ["today", "7d", "30d", "all"] {
            rpc.usage_stats_by_period
                .insert(period.to_owned(), stats.clone());
        }
        rpc.usage_stats = stats;
    }
    let client = client_for(&rpc);
    let mut app = DesktopApp::for_harness_with_client(state, client);
    app.ui_state.usage_stats.set_range("7d".to_owned());
    setup(&mut app.ui_state.usage_stats);
    app.ui_state.navigate(Route::UsageStats);
    let mut h = harness_sized(app, width, height, dark);
    for _ in 0..3 {
        h.frame();
    }
    h
}

#[test]
fn call_logs_page_snapshots() {
    open_call_logs(false, 1280.0, 820.0, None).assert_snapshot("p8-call-logs-light-zh");
    open_call_logs(true, 1280.0, 820.0, None).assert_snapshot("p8-call-logs-dark-zh");
    open_call_logs(false, 700.0, 900.0, None).assert_snapshot("p8-call-logs-compact-zh");
}

#[test]
fn call_logs_expanded_row_snapshot() {
    open_call_logs(false, 1600.0, 1000.0, Some("req_e7a7cdce"))
        .assert_snapshot("p8-call-logs-expanded-zh");
}

#[test]
fn usage_stats_page_snapshots() {
    open_usage_stats(false, 1280.0, 1250.0, |_| {}).assert_snapshot("p8-usage-stats-light-zh");
    open_usage_stats(true, 1280.0, 1250.0, |_| {}).assert_snapshot("p8-usage-stats-dark-zh");
    open_usage_stats(false, 700.0, 1650.0, |_| {}).assert_snapshot("p8-usage-stats-compact-zh");
}

#[test]
fn usage_stats_day_dialog_snapshot() {
    let mut h = open_usage_stats(false, 1280.0, 1250.0, |_| {});
    let cell = h
        .all(Role::Button)
        .into_iter()
        .find(|element| {
            element
                .name()
                .is_some_and(|name| name.starts_with("2026-08-08:"))
        })
        .expect("活跃度格子");
    h.click_at(cell.center());
    h.frame();
    h.assert_snapshot("p8-usage-stats-day-dialog-zh");
}

#[test]
fn usage_stats_trend_bar_snapshot() {
    let mut h = open_usage_stats(false, 1280.0, 1250.0, |stats| {
        stats.set_metric(wr_viewmodel::usage_view::TrendMetric::Requests);
        stats.set_chart_kind(wrouter_desktop::widgets::charts::ChartKind::Bar);
    });
    h.frame();
    h.assert_snapshot("p8-usage-stats-trend-bar-zh");
}
