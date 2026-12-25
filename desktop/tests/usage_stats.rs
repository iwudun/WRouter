//! 使用统计页（L3，P8 方案 §12）：总览 2×2、活跃度热力图与当日弹窗、用量
//! 趋势、排行榜（7 指标 × 模型 / 客户端）、工具栏筛选与 S7 可见性门控。

#![recursion_limit = "512"]

mod support;

use std::sync::Arc;
use std::time::Duration;

use cpui_test::{Harness, Role};
use serde_json::{Value, json};
use wr_viewmodel::usage_view::{RankingDimension, RankingMetric, TrendMetric};

use support::{FakeClient, client_for, harness_sized, ready_state, shared_rpc};
use wrouter_desktop::app::DesktopApp;
use wrouter_desktop::client::management::ApiMethod;
use wrouter_desktop::features::shell::Route;
use wrouter_desktop::features::usage_stats::UsageStatsUiState;
use wrouter_desktop::ui::i18n::Lang;
use wrouter_desktop::widgets::charts::ChartKind;

fn rich_stats() -> Value {
    json!({
        "clientModels": [
            {
                "caption": "Claude Code / provider-a/model-a",
                "client": "Claude Code",
                "key": "claude-cli/2.1.123 provider-a model-a",
                "label": "Claude Code / provider-a/model-a",
                "model": "model-a",
                "provider": "provider-a",
                "requestCount": 6, "errorCount": 1, "inputTokens": 600, "outputTokens": 300,
                "totalTokens": 900, "costUsd": 0.02, "avgDurationMs": 100, "cacheRatio": 0.3333,
                "cacheTokens": 200, "cacheWriteTokens": 50, "avgFirstByteMs": 10, "avgDecodeTps": 0,
                "successRate": 0.833, "maxShare": 1, "unpricedRequests": 0
            },
            {
                "caption": "Claude Code / provider-a/model-b",
                "client": "Claude Code",
                "key": "claude-cli/2.1.123 provider-a model-b",
                "label": "Claude Code / provider-a/model-b",
                "model": "model-b",
                "provider": "provider-a",
                "requestCount": 2, "errorCount": 0, "inputTokens": 100, "outputTokens": 0,
                "totalTokens": 100, "costUsd": 0.005, "avgDurationMs": 90, "cacheRatio": 0,
                "cacheTokens": 0, "cacheWriteTokens": 0, "avgFirstByteMs": 8, "avgDecodeTps": 0,
                "successRate": 1, "maxShare": 0.5, "unpricedRequests": 1
            },
            {
                "caption": "curl / provider-b/model-c",
                "client": "curl",
                "key": "curl/8.5.0 provider-b model-c",
                "label": "curl / provider-b/model-c",
                "model": "model-c",
                "provider": "provider-b",
                "requestCount": 4, "errorCount": 0, "inputTokens": 400, "outputTokens": 0,
                "totalTokens": 400, "costUsd": 0.001, "avgDurationMs": 70, "cacheRatio": 0,
                "cacheTokens": 0, "cacheWriteTokens": 0, "avgFirstByteMs": 5, "avgDecodeTps": 0,
                "successRate": 1, "maxShare": 0.4, "unpricedRequests": 0
            }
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

fn empty_stats() -> Value {
    support::empty_usage_snapshot_json("7d")
}

struct Opened {
    h: Harness<DesktopApp>,
    client: Arc<FakeClient>,
}

fn open_stats(stats: Value, activity: Value, setup: impl FnOnce(&mut UsageStatsUiState)) -> Opened {
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    {
        let mut rpc = rpc.lock().unwrap();
        for period in ["today", "7d", "all"] {
            rpc.usage_stats_by_period
                .insert(period.to_owned(), stats.clone());
        }
        rpc.usage_stats_by_period.insert("30d".to_owned(), activity);
        rpc.usage_stats = stats;
    }
    let client = client_for(&rpc);
    let mut app = DesktopApp::for_harness_with_client(state, client.clone());
    app.ui_state.usage_stats.set_range("7d".to_owned());
    setup(&mut app.ui_state.usage_stats);
    app.ui_state.navigate(Route::UsageStats);
    let mut h = harness_sized(app, 1280.0, 1400.0, false);
    for _ in 0..3 {
        h.frame();
    }
    Opened { h, client }
}

fn open_default() -> Opened {
    open_stats(rich_stats(), rich_stats(), |_| {})
}

fn labels(h: &Harness<DesktopApp>) -> Vec<String> {
    h.all(Role::Label)
        .into_iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .collect()
}

fn all_text(h: &Harness<DesktopApp>) -> String {
    let mut names = labels(h);
    for role in [Role::Button, Role::RadioButton, Role::ComboBox] {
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

fn order_of(h: &Harness<DesktopApp>, names: &[&str]) -> Vec<String> {
    let labels = labels(h);
    let mut found: Vec<(usize, String)> = names
        .iter()
        .filter_map(|name| {
            labels
                .iter()
                .position(|label| label == name)
                .map(|pos| (pos, (*name).to_owned()))
        })
        .collect();
    found.sort_by_key(|(pos, _)| *pos);
    found.into_iter().map(|(_, name)| name).collect()
}

fn stats_calls(client: &FakeClient, period: &str) -> Vec<Vec<Value>> {
    client
        .args(ApiMethod::GetUsageStats)
        .into_iter()
        .filter(|args| args.first().and_then(Value::as_str) == Some(period))
        .collect()
}

// ---------------------------------------------------------------------------
// 总览 / 趋势 / 活跃度
// ---------------------------------------------------------------------------

#[test]
fn overview_is_2x2_with_token_requests_cost_cache() {
    let mut opened = open_default();
    let h = &opened.h;
    let text = labels(h).join("\n");
    assert_eq!(
        order_of(h, &["数据总览", "Token", "请求", "费用", "缓存命中率"]).len(),
        5
    );
    assert!(text.contains("输入 1,000 · 输出 500 · 缓存读 200 · 缓存写 50"));
    assert!(text.contains("1 失败") && text.contains("成功率 90%"));
    assert!(text.contains("¥0.29"), "费用按展示币种（CNY 7.2）：{text}");
    assert!(text.contains("已定价 8 · 未定价 2"));
    assert!(text.contains("20%"));
    assert!(text.contains("范围: 7d"));
    assert!(!text.contains("压缩节省"));
    assert!(!text.contains("总请求数"));
    assert!(!text.contains("解码速度"));
    // 2×2 顺序：上排 Token/请求，下排费用/缓存命中率。
    let overview_order = order_of(h, &["Token", "请求", "费用", "缓存命中率"]);
    assert_eq!(overview_order, vec!["Token", "请求", "费用", "缓存命中率"]);
    opened.h.frame();
}

#[test]
fn overview_omits_cross_model_latency_percentiles() {
    let mut stats = rich_stats();
    stats["totals"]["avgFirstByteMs"] = json!(120);
    stats["totals"]["avgDecodeTps"] = json!(48);
    stats["totals"]["p50FirstByteMs"] = json!(110);
    stats["totals"]["p95FirstByteMs"] = json!(2400);
    stats["totals"]["p50DecodeTps"] = json!(45);
    stats["totals"]["p95DecodeTps"] = json!(120);
    let opened = open_stats(stats, rich_stats(), |_| {});
    let text = labels(&opened.h).join("\n");
    assert!(!text.contains("首字延迟"));
    assert!(!text.contains("P50"));
    assert!(!text.contains("P95"));
    assert!(!text.contains("解码速度"));
}

#[test]
fn activity_card_has_grid_legend_and_hover_tooltip() {
    let mut opened = open_default();
    let h = &mut opened.h;
    let text = labels(h).join("\n");
    assert!(text.contains("活跃度"));
    assert!(text.contains("最近 30 天"));
    assert!(text.contains("少"));
    assert!(text.contains("更多"));
    let cell = h
        .all(Role::Button)
        .into_iter()
        .find(|element| {
            element
                .name()
                .is_some_and(|name| name.starts_with("2026-08-08:"))
        })
        .expect("8 月 8 日有活跃度格子");
    let cell_name = cell.name().unwrap().to_owned();
    assert!(cell_name.contains("600"), "aria 含当日 Token：{cell_name}");
    h.hover(Role::Button, &cell_name);
    h.frame();
    let hover_text = labels(h).join("\n");
    assert!(
        hover_text.contains("2026年8月8日 星期六"),
        "悬停浮层显示日期与星期：{hover_text}"
    );
    assert!(hover_text.contains("600"));
    assert!(hover_text.contains("请求"));
}

#[test]
fn activity_cell_click_opens_day_dialog_and_close_dismisses() {
    let mut opened = open_default();
    let h = &mut opened.h;
    let cell = h
        .all(Role::Button)
        .into_iter()
        .find(|element| {
            element
                .name()
                .is_some_and(|name| name.starts_with("2026-08-08:"))
        })
        .expect("8 月 8 日格子");
    h.click_at(cell.center());
    h.frame();
    assert!(h.find(Role::Dialog, "2026年8月8日 星期六").is_some());
    let text = labels(h).join("\n");
    assert!(text.contains("当日概览"));
    assert!(text.contains("成功请求"));
    assert!(text.contains("失败请求"));
    assert!(text.contains("成功率"));
    assert!(text.contains("总令牌"));
    assert!(text.contains("输入 Token"));
    assert!(text.contains("输出 Token"));
    assert!(text.contains("缓存 Token"));
    assert!(text.contains("缓存命中率"));
    assert!(text.contains("模型用量"));
    assert!(text.contains("model-a"));
    assert!(text.contains("model-b"));
    assert!(text.contains("450"));
    assert!(text.contains("150"));
    click_button(h, "关闭");
    h.frame();
    assert!(h.find(Role::Dialog, "2026年8月8日 星期六").is_none());
    assert_eq!(h.app.ui_state.usage_stats.day_dialog, None);
}

#[test]
fn trend_card_has_metric_and_kind_tabs_and_ranking_is_separate() {
    let mut opened = open_default();
    let h = &mut opened.h;
    let text = labels(h).join("\n");
    assert!(text.contains("用量趋势"));
    assert!(text.contains("排行榜"));
    assert!(text.contains("model-a"));
    assert!(text.contains("model-b"));
    assert!(text.contains("缓存命中率"));
    assert!(!text.contains("Token 消耗"));
    assert!(!text.contains("模型调用"));
    for label in ["面积图", "柱状图"] {
        assert!(
            h.find(Role::Button, label).is_some(),
            "图型切换按钮 {label} 存在"
        );
    }
    assert_eq!(h.app.ui_state.usage_stats.metric, TrendMetric::Tokens);
    h.click(Role::RadioButton, "请求");
    h.frame();
    assert_eq!(h.app.ui_state.usage_stats.metric, TrendMetric::Requests);
    h.click(Role::RadioButton, "Token");
    h.frame();
    assert_eq!(h.app.ui_state.usage_stats.metric, TrendMetric::Tokens);
    assert_eq!(h.app.ui_state.usage_stats.chart_kind, ChartKind::Area);
    click_button(h, "柱状图");
    h.frame();
    assert_eq!(h.app.ui_state.usage_stats.chart_kind, ChartKind::Bar);
    click_button(h, "面积图");
    h.frame();
    assert_eq!(h.app.ui_state.usage_stats.chart_kind, ChartKind::Area);
}

#[test]
fn trend_chart_hover_follows_pointer_without_click() {
    let mut opened = open_default();
    let h = &mut opened.h;
    let chart = h
        .all(Role::Image)
        .into_iter()
        .find(|element| element.name() == Some("用量趋势 Token"))
        .expect("趋势图无障碍节点");
    let rect = chart.rect();
    h.move_to((rect.x + rect.w * 0.5, rect.y + rect.h * 0.5));
    h.frame();
    assert!(
        h.app.ui_state.usage_stats.chart.hovered_column().is_some(),
        "鼠标移到图内即应命中数据点（无需点击）"
    );
    h.move_to((rect.x + rect.w + 80.0, rect.y));
    h.frame();
    assert_eq!(
        h.app.ui_state.usage_stats.chart.hovered_column(),
        None,
        "移出图表后不再显示数据点信息"
    );
}

#[test]
fn empty_snapshot_shows_empty_states() {
    let opened = open_stats(empty_stats(), empty_stats(), |_| {});
    let labels = labels(&opened.h);
    let empty_count = labels
        .iter()
        .filter(|label| label.contains("暂无可用量数据"))
        .count();
    assert!(empty_count >= 2, "活跃度与趋势空态：{labels:?}");
    assert_eq!(
        opened.h.app.ui_state.usage_stats.stats.totals.request_count,
        0
    );
}

// ---------------------------------------------------------------------------
// 排行榜
// ---------------------------------------------------------------------------

#[test]
fn ranking_switches_metric_and_sorts_tokens_vs_requests() {
    let mut opened = open_default();
    let h = &mut opened.h;
    assert_eq!(
        order_of(h, &["model-c", "model-a", "model-b"]),
        vec!["model-c", "model-a", "model-b"]
    );
    assert_eq!(
        h.app.ui_state.usage_stats.ranking_metric,
        RankingMetric::Tokens
    );
    click_button(h, "请求");
    h.frame();
    assert_eq!(
        h.app.ui_state.usage_stats.ranking_metric,
        RankingMetric::Requests
    );
    assert_eq!(
        order_of(h, &["model-c", "model-a", "model-b"]),
        vec!["model-a", "model-b", "model-c"]
    );
    assert!(has_label(h, "成功率"));
}

#[test]
fn ranking_lists_all_rows_in_scrollable_area() {
    let mut stats = rich_stats();
    let mut model_d = stats["models"][2].clone();
    model_d["key"] = json!("model-d");
    model_d["label"] = json!("model-d");
    model_d["model"] = json!("model-d");
    model_d["requestCount"] = json!(3);
    model_d["totalTokens"] = json!(6000);
    stats["models"].as_array_mut().unwrap().push(model_d);
    let opened = open_stats(stats, rich_stats(), |_| {});
    let text = all_text(&opened.h);
    for name in ["model-d", "model-c", "model-a", "model-b"] {
        assert!(text.contains(name), "列表保留全部条目（{name}）");
    }
    assert_eq!(
        order_of(&opened.h, &["model-d", "model-c", "model-a", "model-b"]),
        vec!["model-d", "model-c", "model-a", "model-b"]
    );
}

#[test]
fn ranking_six_metrics_sort_direction_and_formatting() {
    let mut opened = open_default();
    let h = &mut opened.h;
    let metric_tabs: Vec<String> = h
        .all(Role::Button)
        .iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .filter(|name| {
            ["Token", "请求", "费用", "首字", "解码", "缓存", "失败"].contains(&name.as_str())
        })
        .collect();
    for expected in ["Token", "请求", "费用", "首字", "解码", "缓存", "失败"] {
        assert!(
            metric_tabs.iter().any(|name| name == expected),
            "缺少指标页签 {expected}：{metric_tabs:?}"
        );
    }

    // 首字：延迟升序（快在前），耗时统一口径（无空格）。
    click_button(h, "首字");
    h.frame();
    assert_eq!(
        order_of(h, &["model-b", "model-a"]),
        vec!["model-b", "model-a"]
    );
    let text = labels(h).join("\n");
    assert!(text.contains("70ms"));
    assert!(text.contains("P95 120ms"));

    // 解码：速度降序。
    click_button(h, "解码");
    h.frame();
    assert_eq!(
        order_of(h, &["model-b", "model-a"]),
        vec!["model-b", "model-a"]
    );
    let text = labels(h).join("\n");
    assert!(text.contains("60 tok/s"));
    assert!(text.contains("P50 55 tok/s"));

    // 缓存：缓存率降序。
    click_button(h, "缓存");
    h.frame();
    assert_eq!(
        order_of(h, &["model-a", "model-b", "model-c"]),
        vec!["model-a", "model-b", "model-c"]
    );
    let text = labels(h).join("\n");
    assert!(text.contains("25%"));
    assert!(text.contains("0%"));
    assert!(text.contains("输入 800 · 缓存 200"));

    // 失败：只收有失败的行。
    click_button(h, "失败");
    h.frame();
    let text = labels(h).join("\n");
    assert!(text.contains("87.5%"));
    assert_eq!(
        order_of(h, &["model-a", "model-b", "model-c"]),
        vec!["model-a"],
        "失败榜排除无失败条目"
    );
}

#[test]
fn cost_ranking_excludes_unpriced_and_marks_lower_bound() {
    let mut opened = open_default();
    let h = &mut opened.h;
    click_button(h, "费用");
    h.frame();
    assert_eq!(
        order_of(h, &["model-a", "model-b", "model-c"]),
        vec!["model-a", "model-b"]
    );
    let text = labels(h).join("\n");
    assert!(text.contains("¥0.22"));
    assert!(text.contains("≥¥0.07"));
    assert!(text.contains("未定价 1"));
    assert!(!text.contains("model-c"));
}

#[test]
fn clients_dimension_merges_rows_and_switches_metrics() {
    let mut opened = open_default();
    let h = &mut opened.h;
    h.click(Role::RadioButton, "客户端");
    h.frame();
    assert_eq!(
        h.app.ui_state.usage_stats.ranking_dimension,
        RankingDimension::Clients
    );
    assert_eq!(
        order_of(h, &["Claude Code", "curl"]),
        vec!["Claude Code", "curl"]
    );
    let text = all_text(h);
    assert!(text.contains("1,000"));
    assert!(text.contains("28.6%"));
    assert!(text.contains("0%"));
    assert!(text.contains("缓存命中率"));
    // 名称 tooltip 含归并后的 model 列表。
    h.hover(Role::Label, "Claude Code");
    h.advance(Duration::from_millis(700));
    h.frame();
    let hover_text = labels(h).join("\n");
    assert!(
        hover_text.contains("provider-a/model-a") && hover_text.contains("provider-a/model-b"),
        "客户端行 tooltip 汇总模型：{hover_text}"
    );

    // 客户端维度：请求指标主数值 = 请求数。
    click_button(h, "请求");
    h.frame();
    assert_eq!(
        h.app.ui_state.usage_stats.ranking_metric,
        RankingMetric::Requests
    );
    assert!(has_label(h, "成功率"));
    let _ = opened.client.count(ApiMethod::GetUsageStats);
}

#[test]
fn clients_dimension_disables_perf_metrics_and_falls_back_to_tokens() {
    let mut opened = open_default();
    let h = &mut opened.h;
    click_button(h, "首字");
    h.frame();
    assert_eq!(
        h.app.ui_state.usage_stats.ranking_metric,
        RankingMetric::FirstByte
    );
    h.click(Role::RadioButton, "客户端");
    h.frame();
    assert_eq!(
        h.app.ui_state.usage_stats.ranking_dimension,
        RankingDimension::Clients
    );
    assert_eq!(
        h.app.ui_state.usage_stats.ranking_metric,
        RankingMetric::Tokens,
        "客户端维度从性能指标自动回退到 Token"
    );
    assert!(h.get(Role::Button, "首字").node.is_disabled());
    assert!(h.get(Role::Button, "解码").node.is_disabled());
    assert!(!h.get(Role::Button, "Token").node.is_disabled());
}

#[test]
fn empty_states_for_no_failures_and_all_unpriced() {
    let mut no_failures = rich_stats();
    for row in no_failures["models"].as_array_mut().unwrap() {
        row["errorCount"] = json!(0);
        row["successRate"] = json!(1.0);
    }
    let mut opened = open_stats(no_failures, rich_stats(), |_| {});
    click_button(&mut opened.h, "失败");
    opened.h.frame();
    assert!(has_label(&opened.h, "当前范围无失败请求"));

    let mut all_unpriced = rich_stats();
    for row in all_unpriced["models"].as_array_mut().unwrap() {
        row["unpricedRequests"] = row["requestCount"].clone();
    }
    let mut opened = open_stats(all_unpriced, rich_stats(), |_| {});
    click_button(&mut opened.h, "费用");
    opened.h.frame();
    assert!(has_label(&opened.h, "当前范围暂无可用费用数据"));
}

// ---------------------------------------------------------------------------
// 工具栏筛选 / tooltip / S7
// ---------------------------------------------------------------------------

#[test]
fn toolbar_model_filter_options_and_selection_send_label() {
    let mut opened = open_default();
    let h = &mut opened.h;
    h.click(Role::ComboBox, "模型");
    let options: Vec<String> = h
        .all(Role::ListBoxOption)
        .into_iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .collect();
    assert_eq!(options, vec!["全部模型", "model-a", "model-b", "model-c"]);
    h.click(Role::ListBoxOption, "model-a");
    h.frame();
    h.frame();
    let calls = stats_calls(&opened.client, "7d");
    let last = calls.last().expect("7d 统计请求");
    assert_eq!(last[1]["model"], json!("model-a"));
    assert_eq!(h.app.ui_state.usage_stats.model, "model-a");

    // 受控回显：预先带选中值时下拉显示该选项。
    let opened = open_stats(rich_stats(), rich_stats(), |stats| {
        stats.set_model("model-b".to_owned());
    });
    let combo = opened.h.get(Role::ComboBox, "模型");
    assert_eq!(combo.node.value(), Some("model-b"));
}

#[test]
fn toolbar_client_filter_options_dedup_and_send_client() {
    let mut opened = open_default();
    let h = &mut opened.h;
    h.click(Role::ComboBox, "客户端");
    let options: Vec<String> = h
        .all(Role::ListBoxOption)
        .into_iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .collect();
    assert_eq!(options, vec!["全部客户端", "Claude Code", "curl"]);
    h.click(Role::ListBoxOption, "curl");
    h.frame();
    h.frame();
    let calls = stats_calls(&opened.client, "7d");
    assert_eq!(calls.last().unwrap()[1]["client"], json!("curl"));
    assert_eq!(h.app.ui_state.usage_stats.client, "curl");

    let opened = open_stats(rich_stats(), rich_stats(), |stats| {
        stats.set_client("curl".to_owned());
    });
    assert_eq!(
        opened.h.get(Role::ComboBox, "客户端").node.value(),
        Some("curl")
    );
}

#[test]
fn cache_hit_rate_tooltip_explains_protocol_aware_denominator() {
    let mut opened = open_default();
    let h = &mut opened.h;
    h.hover(Role::Label, "缓存命中率");
    h.advance(Duration::from_millis(700));
    h.frame();
    let text = labels(h).join("\n");
    assert!(
        text.contains("缓存读取 Token ÷ 协议感知") || text.contains("Cached read tokens"),
        "tooltip 说明分母口径：{text}"
    );
}

#[test]
fn stale_credential_and_model_filters_are_reconciled() {
    let opened = open_stats(rich_stats(), rich_stats(), |stats| {
        stats.credential = "gone".to_owned();
        stats.set_model("ghost-model".to_owned());
    });
    let stats = &opened.h.app.ui_state.usage_stats;
    assert!(stats.credential.is_empty(), "已不存在的密钥筛选被清空");
    assert!(stats.model.is_empty(), "选项里消失的模型筛选被清空");
    let calls = stats_calls(&opened.client, "7d");
    let last = calls.last().expect("有 7d 统计请求");
    assert!(last[1].get("credential").is_none());
    assert!(last[1].get("model").is_none());
}

#[test]
fn leaving_usage_page_releases_snapshots_and_derived_caches() {
    let mut opened = open_default();
    let h = &mut opened.h;
    let before = opened.client.count(ApiMethod::GetUsageStats);
    assert!(h.app.ui_state.usage_stats.stats.totals.request_count > 0);
    assert!(!h.app.ui_state.usage_stats.client_rows.is_empty());
    assert!(!h.app.ui_state.usage_stats.model_options.is_empty());

    h.app.ui_state.navigate(Route::Quickstart);
    h.frame();
    let state = &h.app.ui_state.usage_stats;
    assert_eq!(
        state.stats.totals.request_count, 0,
        "离开统计页后释放范围快照"
    );
    assert_eq!(
        state.activity.totals.request_count, 0,
        "离开统计页后释放活跃度快照"
    );
    assert!(state.client_rows.is_empty(), "派生排行缓存清空");
    assert!(state.model_options.is_empty(), "派生选项缓存清空");
    assert_eq!(state.range, "7d", "筛选与范围选择保留");

    h.app.ui_state.navigate(Route::UsageStats);
    h.frame();
    h.frame();
    assert!(
        opened.client.count(ApiMethod::GetUsageStats) >= before + 2,
        "回到统计页按保留筛选重新取双快照"
    );
    assert!(h.app.ui_state.usage_stats.stats.totals.request_count > 0);
    assert!(!h.app.ui_state.usage_stats.client_rows.is_empty());
}

#[test]
fn hidden_usage_view_marks_dirty_without_fetch_and_catches_up() {
    let mut opened = open_default();
    let h = &mut opened.h;
    let before = opened.client.count(ApiMethod::GetUsageStats);
    h.app.ui_state.navigate(Route::Quickstart);
    h.frame();
    h.app.fetch_dirty(vec![&["usage"]]);
    assert_eq!(
        opened.client.count(ApiMethod::GetUsageStats),
        before,
        "隐藏视图不取数"
    );
    assert!(h.app.state.invalidator.is_stale(&["usage"]));
    h.app.ui_state.navigate(Route::UsageStats);
    h.frame();
    assert!(
        opened.client.count(ApiMethod::GetUsageStats) >= before + 2,
        "回到可见后补取双快照"
    );
    assert!(!h.app.state.invalidator.is_stale(&["usage"]));
    // 可见时 usage-updated 立即刷新双快照。
    let visible_before = opened.client.count(ApiMethod::GetUsageStats);
    h.app.fetch_dirty(vec![&["usage"]]);
    assert!(opened.client.count(ApiMethod::GetUsageStats) >= visible_before + 2);
}
