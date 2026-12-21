use super::service::{LogBodyRequest, LogBodyResponse};
use super::state::{PanelAction, TreeRow};
use super::view::highlight_segments;
use super::*;
use serde_json::{Value, json};
use wr_viewmodel::dto::logs::RequestLogBody;

fn body_from(text: &str) -> Arc<RequestLogBody> {
    Arc::new(RequestLogBody {
        encoding: "utf8".to_owned(),
        size_bytes: text.encode_utf16().count() as i64,
        text: text.to_owned(),
        ..Default::default()
    })
}

fn sync_panel(panel: &mut LogBodyPanelState, service: &mut LogBodyService, text: &str) {
    let body = body_from(text);
    let key = log_body_cache_key(Some(body.as_ref()));
    panel.sync(service, Some(key), Some(&body), Duration::ZERO);
}

fn noop_props() -> LogBodyProps<'static> {
    LogBodyProps {
        lang: Lang::Zh,
        number_locale: NumberUnitLocale::ZhCn,
        title: "请求正文",
        subtitle: None,
        subtitle_error: false,
        hide_toolbar_search: false,
    }
}

#[test]
fn service_worker_parses_off_thread_and_drains_via_queue() {
    // 512KB 正文：请求调用立即返回（不阻塞主线程），结果稍后由队列取回。
    let items: Vec<Value> = (0..4500)
        .map(|i| json!({"i": i, "text": "填充文本 abcdef".repeat(6)}))
        .collect();
    let text = json!({"messages": items}).to_string();
    assert!(text.len() > 512 * 1024, "样本应超过 512KB: {}", text.len());
    let body = body_from(&text);
    let key = log_body_cache_key(Some(body.as_ref()));
    let mut service = LogBodyService::with_worker();
    let started = std::time::Instant::now();
    service.request(LogBodyRequest::Format {
        key: key.clone(),
        body: Box::new((*body).clone()),
    });
    assert!(
        started.elapsed() < Duration::from_millis(50),
        "请求入队不应阻塞主线程: {:?}",
        started.elapsed()
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let mut formatted = None;
    while std::time::Instant::now() < deadline && formatted.is_none() {
        for response in service.drain() {
            if let LogBodyResponse::Formatted { key: got, meta } = response
                && got == key
            {
                formatted = Some(meta);
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let meta = formatted.expect("后台解析应回传结果");
    assert!(meta.root.is_some());
    // 大文档（>160K 字符）不自动全展开。
    assert!(!meta.initial_expanded);
}

#[test]
fn tree_builds_lazy_children_and_load_more_and_long_string_override() {
    let items: Vec<Value> = (0..200).map(|i| json!(i)).collect();
    let long = "x".repeat(300);
    let text = json!({"items": items, "long": long}).to_string();
    let mut service = LogBodyService::sync();
    let mut panel = LogBodyPanelState::new();
    sync_panel(&mut panel, &mut service, &text);
    // 小文档自动展开（≤400 条目）：根 + items 容器全部展开；items 首批 80 + More。
    assert!(panel.is_ready());
    assert!(panel.show_json_tree());
    let rows = panel.rows.clone();
    assert!(
        rows.iter()
            .any(|row| matches!(row, TreeRow::More { remaining: 120, .. })),
        "首批 80 条后应有加载更多"
    );
    // 初始 rows 由 sync 内部 rebuild 生成，状态同步。
    assert!(panel.visible_expanded() >= 2);
    // 长字符串截断 + 展开（经后台 StringAt）。
    let string_row = rows
        .iter()
        .find_map(|row| match row {
            TreeRow::Primitive {
                path, primitive, ..
            } if path == "$/long" => Some(primitive.clone()),
            _ => None,
        })
        .expect("long 字段行");
    assert!(string_row.truncated);
    panel.apply_actions(
        &mut service,
        panel.key.clone().as_deref(),
        &[PanelAction::ToggleString("$/long".to_owned())],
    );
    panel.sync(&mut service, panel.key.clone(), None, Duration::ZERO);
    let override_value = panel.string_overrides.get("$/long").expect("完整字符串");
    assert!(!override_value.truncated);
    assert!(override_value.display.len() > 300);
    // 加载更多：200 条 → 二批 160 + 三批 200 后不再有 More。
    panel.apply_actions(
        &mut service,
        panel.key.clone().as_deref(),
        &[PanelAction::MoreChildren("$/items".to_owned())],
    );
    // 同步模式下请求已入队，用内部 drain 推进。
    let _ = panel.drain(&mut service);
    panel.apply_actions(
        &mut service,
        panel.key.clone().as_deref(),
        &[PanelAction::MoreChildren("$/items".to_owned())],
    );
    let _ = panel.drain(&mut service);
    panel.rows_dirty = true;
    panel.rebuild_rows_if_dirty();
    assert!(
        !panel
            .rows
            .iter()
            .any(|row| matches!(row, TreeRow::More { .. })),
        "全部加载后不再显示加载更多"
    );
    // 全部折叠：只剩根容器行（折叠态）。
    panel.apply_actions(
        &mut service,
        panel.key.clone().as_deref(),
        &[PanelAction::CollapseAll],
    );
    panel.rows_dirty = true;
    panel.rebuild_rows_if_dirty();
    assert_eq!(panel.row_count(), 1);
}

#[test]
fn non_json_body_filter_applies_debounce_and_l3_empty_query_does_not_pollute_cache() {
    let text = "alpha\nbeta needle\ngamma needle";
    let mut service = LogBodyService::sync();
    let mut panel = LogBodyPanelState::new();
    sync_panel(&mut panel, &mut service, text);
    // 非 JSON：树模式关闭，空查询立即得到全文（L3 修复的关键前置）。
    assert!(!panel.show_json_tree());
    let initial = panel.filter_result.clone().expect("过滤结果");
    assert!(initial.matched);
    assert_eq!(initial.lines.len(), 3);
    // 输入查询：防抖 120ms 内不发请求。
    panel.query = "needle".to_owned();
    panel.filter_applied = None;
    panel.filter_result = None;
    panel.sync(
        &mut service,
        panel.key.clone(),
        None,
        Duration::from_millis(10),
    );
    assert!(panel.filter_result.is_none(), "防抖未到不触发过滤");
    assert!(panel.filter_deadline.is_some());
    panel.sync(
        &mut service,
        panel.key.clone(),
        None,
        Duration::from_millis(200),
    );
    let filtered = panel.filter_result.clone().expect("防抖后过滤结果");
    assert!(filtered.matched);
    assert_eq!(filtered.lines, vec!["beta needle", "gamma needle"]);
    // 清空查询回到全文行，再搜仍能命中（L3）。
    panel.query.clear();
    panel.sync(
        &mut service,
        panel.key.clone(),
        None,
        Duration::from_millis(210),
    );
    assert_eq!(panel.filter_result.as_ref().unwrap().lines.len(), 3);
    panel.query = "alpha".to_owned();
    panel.sync(
        &mut service,
        panel.key.clone(),
        None,
        Duration::from_millis(400),
    );
    assert!(
        panel.filter_deadline.is_some(),
        "非空查询重新进入 120ms 防抖"
    );
    panel.sync(
        &mut service,
        panel.key.clone(),
        None,
        Duration::from_millis(600),
    );
    let alpha = panel.filter_result.clone().expect("再次过滤");
    assert_eq!(alpha.lines, vec!["alpha"]);
    // 无匹配行。
    panel.query = "nothing-here".to_owned();
    panel.sync(
        &mut service,
        panel.key.clone(),
        None,
        Duration::from_millis(700),
    );
    panel.sync(
        &mut service,
        panel.key.clone(),
        None,
        Duration::from_millis(900),
    );
    assert!(!panel.filter_result.as_ref().unwrap().matched);
}

#[test]
fn prefer_text_body_reveals_full_content_and_still_filters() {
    let text = json!({"a": "needle value", "b": 1}).to_string();
    let mut service = LogBodyService::sync();
    let mut panel = LogBodyPanelState::new();
    sync_panel(&mut panel, &mut service, &text);
    assert!(panel.show_json_tree());
    panel.apply_actions(
        &mut service,
        panel.key.clone().as_deref(),
        &[PanelAction::TogglePreferText],
    );
    panel.sync(&mut service, panel.key.clone(), None, Duration::ZERO);
    assert!(!panel.show_json_tree());
    let full = panel.filter_result.clone().expect("全文过滤结果");
    assert!(full.matched);
    assert!(
        full.lines
            .iter()
            .any(|line| line.contains("\"needle value\""))
    );
    // 「查看完整内容」之后仍可筛出结果（L3）。
    panel.query = "needle".to_owned();
    panel.sync(
        &mut service,
        panel.key.clone(),
        None,
        Duration::from_millis(10),
    );
    panel.sync(
        &mut service,
        panel.key.clone(),
        None,
        Duration::from_millis(500),
    );
    let hit = panel.filter_result.clone().expect("过滤结果");
    assert!(hit.matched, "全文模式下应能筛出 needle");
    assert!(hit.lines.iter().any(|line| line.contains("needle")));
}

#[test]
fn highlight_segments_marks_case_insensitive_matches() {
    let segments = highlight_segments("Hello NEEDLE world needle", "needle");
    assert_eq!(
        segments,
        vec![
            ("Hello ", false),
            ("NEEDLE", true),
            (" world ", false),
            ("needle", true)
        ]
    );
    assert_eq!(
        highlight_segments("no match", "xyz"),
        vec![("no match", false)]
    );
}

#[test]
fn props_placeholder_compiles() {
    let _ = noop_props();
}
