//! 使用统计域状态机单测（P8 L2）：双快照世代与失败保留、派生缓存、
//! 筛选变更计划、失效筛选校正、排行维度回落、选日面板与当日弹窗。

use chrono::NaiveDate;
use serde_json::{Value, json};
use wr_viewmodel::dto::usage::UsageStatsSnapshot;
use wr_viewmodel::usage_view::{RankingDimension, RankingMetric, TrendMetric};

use super::*;

fn snapshot(value: Value) -> UsageStatsSnapshot {
    serde_json::from_value(value).unwrap()
}

fn rich_stats(range: &str) -> UsageStatsSnapshot {
    snapshot(json!({
        "clientModels": [
            {"client": "Claude Code", "label": "Claude Code / p/model-a", "model": "model-a", "key": "a",
             "requestCount": 6, "errorCount": 1, "inputTokens": 600, "totalTokens": 900, "costUsd": 0.02,
             "cacheTokens": 200, "cacheRatio": 0.33, "successRate": 0.83, "unpricedRequests": 0},
            {"client": "curl", "label": "curl / p/model-b", "model": "model-b", "key": "b",
             "requestCount": 2, "errorCount": 0, "inputTokens": 200, "totalTokens": 300, "costUsd": 0.01,
             "cacheTokens": 0, "cacheRatio": 0.0, "successRate": 1.0, "unpricedRequests": 0}
        ],
        "modelSeries": [
            {"model": "model-a", "points": [
                {"bucket": "2026-12-20", "label": "12/20", "requestCount": 3, "totalTokens": 450},
                {"bucket": "2026-12-21", "label": "12/21", "requestCount": 5, "totalTokens": 750}
            ]},
            {"model": "model-b", "points": [
                {"bucket": "2026-12-20", "label": "12/20", "requestCount": 1, "totalTokens": 150}
            ]}
        ],
        "models": [
            {"label": "model-a", "key": "model-a", "requestCount": 8, "totalTokens": 1200, "costUsd": 0.03,
             "cacheRatio": 0.25, "cacheTokens": 200, "inputTokens": 800, "avgDecodeTps": 40,
             "p50FirstByteMs": 100, "p95FirstByteMs": 300, "successRate": 0.875, "unpricedRequests": 0},
            {"label": "model-b", "key": "model-b", "requestCount": 2, "totalTokens": 300, "costUsd": 0.01,
             "cacheRatio": 0.0, "cacheTokens": 0, "inputTokens": 200, "avgDecodeTps": 60,
             "p50FirstByteMs": 70, "p95FirstByteMs": 120, "successRate": 1.0, "unpricedRequests": 1}
        ],
        "providerModels": [],
        "range": range,
        "recentRequests": [],
        "series": [
            {"bucket": "2026-12-20", "label": "12/20", "requestCount": 4, "errorCount": 0,
             "inputTokens": 400, "outputTokens": 200, "totalTokens": 600, "costUsd": 0.015,
             "avgDurationMs": 112, "cacheRatio": 0.0, "cacheTokens": 0, "cacheWriteTokens": 0,
             "successRate": 1.0}
        ],
        "totals": {
            "avgDurationMs": 119, "cacheRatio": 0.2, "cacheTokens": 200, "cacheWriteTokens": 50,
            "costUsd": 0.04, "errorCount": 1, "inputTokens": 1000, "outputTokens": 500,
            "requestCount": 10, "successRate": 0.9, "totalTokens": 1500, "unpricedRequests": 2
        }
    }))
}

#[test]
fn new_state_derives_nothing_from_empty_snapshots() {
    let state = UsageStatsUiState::new();
    assert_eq!(state.range, "today");
    assert!(state.client_rows.is_empty());
    assert!(state.trend_tokens.models.is_empty());
    assert!(state.model_options.is_empty());
    assert_eq!(state.ranking_dimension, RankingDimension::Models);
    assert_eq!(state.ranking_metric, RankingMetric::Tokens);
    assert_eq!(state.metric, TrendMetric::Tokens);
}

#[test]
fn apply_stats_populates_derived_cache_and_discards_stale() {
    let mut state = UsageStatsUiState::new();
    let first = state.begin_stats_fetch();
    let second = state.begin_stats_fetch();
    assert!(
        !state.apply_stats(first, Ok(rich_stats("7d"))),
        "过期世代丢弃"
    );
    assert!(state.stats_loading);
    assert!(state.apply_stats(second, Ok(rich_stats("7d"))));
    assert!(!state.stats_loading);
    assert_eq!(state.client_rows.len(), 2);
    assert_eq!(state.trend_tokens.models.len(), 2);
    assert_eq!(state.trend_tokens.rows.len(), 2);
    assert_eq!(state.trend_tokens.rows[0].values, vec![450.0, 150.0]);
    assert_eq!(state.trend_requests.rows[1].values, vec![5.0, 0.0]);
}

#[test]
fn apply_stats_failure_keeps_previous_snapshot_and_cache() {
    let mut state = UsageStatsUiState::new();
    let seq = state.begin_stats_fetch();
    state.apply_stats(seq, Ok(rich_stats("7d")));
    let seq = state.begin_stats_fetch();
    assert!(state.apply_stats(seq, Err("boom".to_owned())));
    assert_eq!(state.stats_error.as_deref(), Some("boom"));
    assert_eq!(state.stats.totals.request_count, 10, "失败保留旧快照");
    assert_eq!(state.client_rows.len(), 2, "派生缓存保留");
    assert!(!state.stats_loading);
}

#[test]
fn apply_activity_populates_filter_options() {
    let mut state = UsageStatsUiState::new();
    let seq = state.begin_activity_fetch();
    assert!(state.apply_activity(seq, Ok(rich_stats("30d"))));
    assert_eq!(state.model_options, vec!["model-a", "model-b"]);
    assert_eq!(state.client_options, vec!["Claude Code", "curl"]);
}

#[test]
fn filter_changes_return_expected_fetch_plans() {
    let mut state = UsageStatsUiState::new();
    assert_eq!(state.set_range("7d".to_owned()), FetchPlan::stats());
    assert_eq!(state.set_range("7d".to_owned()), FetchPlan::NONE);
    assert_eq!(state.set_credential("key_1".to_owned()), FetchPlan::both());
    assert_eq!(state.set_model("model-a".to_owned()), FetchPlan::stats());
    assert_eq!(state.set_client("curl".to_owned()), FetchPlan::stats());
    assert_eq!(state.set_model("model-a".to_owned()), FetchPlan::NONE);
}

#[test]
fn request_args_include_proxy_only_for_today() {
    let mut state = UsageStatsUiState::new();
    assert_eq!(
        state.stats_request_args(),
        vec![json!("today"), json!({"includeProxy": true})]
    );
    state.set_range("7d".to_owned());
    state.set_credential("key_1".to_owned());
    state.set_model("model-a".to_owned());
    state.set_client("curl".to_owned());
    assert_eq!(
        state.stats_request_args(),
        vec![
            json!("7d"),
            json!({"credential": "key_1", "model": "model-a", "client": "curl"})
        ]
    );
    assert_eq!(
        state.activity_request_args(),
        vec![json!("30d"), json!({"credential": "key_1"})],
        "活跃度固定 30 天且只随密钥筛选"
    );
}

#[test]
fn reconcile_clears_missing_credential_and_stale_model_or_client() {
    let mut state = UsageStatsUiState::new();
    let seq = state.begin_activity_fetch();
    state.apply_activity(seq, Ok(rich_stats("30d")));
    state.set_credential("gone".to_owned());
    state.set_model("stale-model".to_owned());
    state.set_client("stale-client".to_owned());
    let plan = state.reconcile_filters(&["key_1".to_owned()]);
    assert_eq!(plan, FetchPlan::both());
    assert!(state.credential.is_empty());
    assert!(state.model.is_empty());
    assert!(state.client.is_empty());

    // 选项为空时不清空（加载间隙不误清）。
    let mut fresh = UsageStatsUiState::new();
    fresh.set_model("keep".to_owned());
    fresh.set_client("keep-client".to_owned());
    let plan = fresh.reconcile_filters(&[]);
    assert_eq!(plan, FetchPlan::NONE);
    assert_eq!(fresh.model, "keep");
    assert_eq!(fresh.client, "keep-client");
}

#[test]
fn ranking_dimension_clients_falls_back_to_tokens() {
    let mut state = UsageStatsUiState::new();
    state.set_ranking_metric(RankingMetric::Decode);
    state.set_ranking_dimension(RankingDimension::Clients);
    assert_eq!(state.ranking_metric, RankingMetric::Tokens);
    // 客户端维度下性能指标不可选。
    state.set_ranking_metric(RankingMetric::FirstByte);
    assert_eq!(state.ranking_metric, RankingMetric::Tokens);
    state.set_ranking_dimension(RankingDimension::Models);
    state.set_ranking_metric(RankingMetric::FirstByte);
    assert_eq!(state.ranking_metric, RankingMetric::FirstByte);
}

#[test]
fn picker_month_anchor_and_day_picking() {
    let today = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
    let mut state = UsageStatsUiState::new();
    state.set_range("2026-10-01..2026-10-07".to_owned());
    assert_eq!(state.picker_open_month(today), (2026, 10));
    state.picker_shift_month(-2);
    assert_eq!(state.picker_open_month(today), (2026, 8));
    state.picker_shift_month(5);
    assert_eq!(state.picker_open_month(today), (2027, 1));
    state.picker_close();
    assert_eq!(
        state.picker_open_month(today),
        (2026, 10),
        "关闭后重开按当前范围锚定"
    );

    // 先点 10-05 再点 10-01 → 自动按先后排序为 10-01..10-05。
    assert_eq!(state.pick_day("2026-10-05"), None);
    assert_eq!(state.picker_pending_start.as_deref(), Some("2026-10-05"));
    assert_eq!(
        state.pick_day("2026-10-01"),
        Some("2026-10-01..2026-10-05".to_owned())
    );
    assert_eq!(state.picker_pending_start, None);

    // 没有自定义范围时锚定 today 所在月。
    let mut plain = UsageStatsUiState::new();
    assert_eq!(plain.picker_open_month(today), (2026, 12));
}

#[test]
fn day_dialog_opens_and_closes() {
    let mut state = UsageStatsUiState::new();
    state.open_day_dialog("2026-12-20".to_owned());
    assert_eq!(state.day_dialog.as_deref(), Some("2026-12-20"));
    state.close_day_dialog();
    assert_eq!(state.day_dialog, None);
}

#[test]
fn fetch_plan_merge_is_logical_or() {
    let plan = FetchPlan::stats().merge(FetchPlan::activity());
    assert_eq!(plan, FetchPlan::both());
    assert!(plan.any());
    assert!(!FetchPlan::NONE.any());
}
