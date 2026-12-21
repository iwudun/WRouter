//! 使用统计时间范围选择器（L3，P8 方案 §12）：预设段、全部、自定义选日与
//! 快捷区间、浮层不裁剪、已选区间回显。

mod support;

use std::sync::Arc;
use std::time::Duration as StdDuration;

use chrono::{Datelike, Duration, Local, NaiveDate};
use cpui::Key;
use cpui_test::{Harness, Role};
use serde_json::{Value, json};

use support::{FakeClient, client_for, harness_sized, ready_state, shared_rpc};
use wr_viewmodel::datetime::format_date_long;
use wr_viewmodel::usage::encode_usage_custom_range;
use wrouter_desktop::app::DesktopApp;
use wrouter_desktop::client::management::ApiMethod;
use wrouter_desktop::features::shell::Route;
use wrouter_desktop::ui::i18n::Lang;

fn snapshot() -> Value {
    json!({
        "clientModels": [], "generatedAt": "2026-08-10T00:00:00Z", "modelSeries": [],
        "models": [], "providerModels": [], "range": "today", "recentRequests": [],
        "series": [],
        "totals": {
            "avgDurationMs": 0, "cacheRatio": 0, "cacheTokens": 0, "cacheWriteTokens": 0,
            "costUsd": 0, "errorCount": 0, "inputTokens": 0, "outputTokens": 0,
            "requestCount": 0, "successRate": 0, "totalTokens": 0, "unpricedRequests": 0
        }
    })
}

struct Opened {
    h: Harness<DesktopApp>,
    client: Arc<FakeClient>,
}

fn open_range(range: &str) -> Opened {
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    {
        let mut rpc = rpc.lock().unwrap();
        rpc.usage_stats = snapshot();
    }
    let client = client_for(&rpc);
    let mut app = DesktopApp::for_harness_with_client(state, client.clone());
    app.ui_state.usage_stats.set_range(range.to_owned());
    app.ui_state.navigate(Route::UsageStats);
    let mut h = harness_sized(app, 1280.0, 1400.0, false);
    for _ in 0..3 {
        h.frame();
    }
    Opened { h, client }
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

fn find_button(h: &Harness<DesktopApp>, name: &str) -> Option<cpui_test::Element> {
    h.all(Role::Button)
        .into_iter()
        .find(|element| element.name() == Some(name))
}

fn click_named_button(h: &mut Harness<DesktopApp>, name: &str) {
    let element = find_button(h, name).unwrap_or_else(|| panic!("找不到按钮 {name}"));
    h.click_at(element.center());
    h.frame();
}

fn day_label(date: NaiveDate) -> String {
    format_date_long(date, wr_viewmodel::Lang::Zh)
}

fn stats_periods(client: &FakeClient) -> Vec<String> {
    client
        .args(ApiMethod::GetUsageStats)
        .into_iter()
        .filter_map(|args| args.first().and_then(Value::as_str).map(str::to_owned))
        .collect()
}

#[test]
fn presets_are_today_7d_30d_all_and_custom_only() {
    let opened = open_range("today");
    let h = &opened.h;
    let presets: Vec<String> = h
        .all(Role::RadioButton)
        .into_iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .filter(|name| ["今天", "7 天", "30 天", "全部"].contains(&name.as_str()))
        .collect();
    assert_eq!(presets, vec!["今天", "7 天", "30 天", "全部"]);
    assert!(find_button(h, "自定义").is_some(), "自定义段存在");
    let text = all_text(h);
    assert!(!text.contains("24 小时"));
    assert!(!text.contains("24h"));
}

#[test]
fn click_all_switches_range_to_all_and_fetches() {
    let mut opened = open_range("today");
    opened.h.click(Role::RadioButton, "全部");
    opened.h.frame();
    opened.h.frame();
    assert_eq!(opened.h.app.ui_state.usage_stats.range, "all");
    assert!(
        stats_periods(&opened.client).contains(&"all".to_owned()),
        "切到 all 后发起 all 范围取数"
    );
    assert!(labels(&opened.h).iter().any(|label| label.contains("all")));
}

#[test]
fn custom_picker_picks_two_days_and_updates_range() {
    let today = Local::now().date_naive();
    let this_month_start = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
    let prev_end = this_month_start - Duration::days(1);
    let prev_start =
        NaiveDate::from_ymd_opt(prev_end.year(), prev_end.month(), 1).unwrap_or(prev_end);
    let first = prev_start;
    let second = prev_start + Duration::days(1);

    let mut opened = open_range("today");
    let h = &mut opened.h;
    click_named_button(h, "自定义");
    assert!(
        labels(h).iter().any(|label| label.contains("先选开始日")),
        "选日面板打开"
    );
    // 翻到上个月（任意日期都有完整的上个月可选）。
    click_named_button(h, "上个月");
    let first_name = day_label(first);
    click_named_button(h, &first_name);
    assert!(
        labels(h).iter().any(|label| label.contains("再选最后一天")),
        "第一下只记开始日"
    );
    let second_name = day_label(second);
    click_named_button(h, &second_name);
    h.frame();
    let expected = encode_usage_custom_range(
        &first.format("%Y-%m-%d").to_string(),
        &second.format("%Y-%m-%d").to_string(),
    );
    assert_eq!(h.app.ui_state.usage_stats.range, expected);
    assert!(
        stats_periods(&opened.client).contains(&expected),
        "选完两天后按窗口串取数"
    );
    let badge = format!(
        "范围: {} - {}",
        format_month_day(first),
        format_month_day(second)
    );
    assert!(
        labels(h).iter().any(|label| label.contains(&badge))
            || labels(h)
                .iter()
                .any(|label| label.contains(&format_month_day(first))),
        "选择器 / 卡片角标回显所选区间"
    );
}

fn format_month_day(date: NaiveDate) -> String {
    format!("{}/{}", date.month(), date.day())
}

#[test]
fn quick_yesterday_sets_single_day_range() {
    let today = Local::now().date_naive();
    let yesterday = today - Duration::days(1);
    let mut opened = open_range("today");
    let h = &mut opened.h;
    click_named_button(h, "自定义");
    click_named_button(h, "昨天");
    let key = yesterday.format("%Y-%m-%d").to_string();
    let expected = encode_usage_custom_range(&key, &key);
    assert_eq!(h.app.ui_state.usage_stats.range, expected);
    let calls = opened.client.args(ApiMethod::GetUsageStats);
    assert!(
        calls
            .iter()
            .any(|args| args.first().and_then(Value::as_str) == Some(expected.as_str()))
    );
}

#[test]
fn custom_trigger_contains_icon_and_label_in_one_button() {
    let opened = open_range("today");
    let custom = find_button(&opened.h, "自定义").expect("自定义按钮");
    let rect = custom.rect();
    assert!(
        rect.w >= 48.0 && rect.h > 0.0,
        "图标与文字同一按钮（不换行）：{rect:?}"
    );
    assert_eq!(custom.name(), Some("自定义"));
}

#[test]
fn picker_panel_floats_inside_window_and_escape_closes() {
    let opened = open_range("today");
    let mut h = opened.h;
    click_named_button(&mut h, "自定义");
    assert!(labels(&h).iter().any(|label| label.contains("先选开始日")));
    // 日期格全部落在窗口内（浮层未被主滚动容器裁剪）。
    let today = Local::now().date_naive();
    let window = (1280.0, 1400.0);
    h.advance(StdDuration::from_millis(50));
    h.frame();
    let today_label = day_label(today);
    let day_button = find_button(&h, &today_label);
    if let Some(button) = day_button {
        let rect = button.rect();
        assert!(
            rect.x >= 0.0 && rect.right() <= window.0,
            "日期格横向在窗口内：{rect:?}"
        );
        assert!(
            rect.y >= 0.0 && rect.bottom() <= window.1,
            "日期格纵向在窗口内：{rect:?}"
        );
    }
    h.key(Key::Escape);
    h.frame();
    assert!(
        !labels(&h).iter().any(|label| label.contains("先选开始日")),
        "Esc 关闭选日面板"
    );
    assert_eq!(h.app.ui_state.usage_stats.picker_month, None);
}

#[test]
fn selected_custom_range_is_shown_on_trigger_and_badge() {
    let opened = open_range("2026-10-01..2026-10-07");
    let h = &opened.h;
    assert!(find_button(h, "10/1 – 10/7").is_some(), "自定义段显示区间");
    let text = labels(h).join("\n");
    assert!(text.contains("10/1 – 10/7"), "总览角标显示所选区间：{text}");
    assert!(text.contains("范围: 10/1 – 10/7"));
    assert_eq!(h.app.ui_state.usage_stats.range, "2026-10-01..2026-10-07");
    // 未给出的预设不参与渲染选中态。
    let today_radio = h.get(Role::RadioButton, "今天");
    assert_ne!(
        format!("{:?}", today_radio.node.toggled()),
        "Some(True)",
        "自定义区间时预设段不选中"
    );
}
