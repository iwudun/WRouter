//! 调用日志域状态机单测（P8 L2）：筛选参数、搜索防抖、分页、世代、展开、
//! 在途计时时钟与失败保留旧页。

use std::time::Duration;

use serde_json::json;
use wr_viewmodel::RequestSource;
use wr_viewmodel::dto::logs::CallLogPage;

use super::*;

fn page(items: serde_json::Value) -> CallLogPage {
    serde_json::from_value(json!({
        "generatedAt": "2026-12-21T00:00:00Z",
        "items": items,
        "options": {
            "credentials": [{"id": "key_1", "name": "Key One"}],
            "models": ["P1/m1", "m2"]
        },
        "page": 1,
        "pageSize": 25,
        "statusCounts": {"all": 2, "canceled": 0, "completed": 1, "failed": 1, "pending": 0, "processing": 0},
        "total": 2,
        "totalRows": 2,
        "totalPages": 1,
        "windowSize": 2000
    }))
    .unwrap()
}

fn two_items() -> serde_json::Value {
    json!([
        {"id": 2, "requestId": "req_e7a7cdce", "status": "completed", "ok": true, "createdAt": "2026-12-21T00:00:00+00:00"},
        {"id": 1, "requestId": "req_bcf07fe7", "status": "failed", "ok": false, "createdAt": "2026-12-21T00:00:00+00:00"}
    ])
}

#[test]
fn default_filter_args_match_wire_shape() {
    let state = CallLogsUiState::new();
    assert_eq!(
        state.filter.args(),
        json!({"page": 1, "pageSize": 25, "status": "all"})
    );
    assert_eq!(state.page.page, 1);
    assert_eq!(state.page.page_size, 25);
}

#[test]
fn status_model_credential_filters_reset_page() {
    let mut state = CallLogsUiState::new();
    assert!(state.set_page(3));
    assert!(!state.set_page(3));

    assert!(state.set_status(CallLogStatusFilter::Failed));
    assert_eq!(state.filter.page, 1);
    assert!(!state.set_status(CallLogStatusFilter::Failed));
    assert_eq!(
        state.filter.args(),
        json!({"page": 1, "pageSize": 25, "status": "failed"})
    );

    assert!(state.set_model(Some("P1/m1".to_owned())));
    assert_eq!(state.filter.page, 1);
    assert!(!state.set_model(Some("P1/m1".to_owned())));
    assert_eq!(state.filter.model.as_deref(), Some("P1/m1"));

    assert!(state.set_credential(Some("key_1".to_owned())));
    assert!(!state.set_credential(Some("key_1".to_owned())));
    // 空串等价「全部」→ None。
    assert!(state.set_credential(Some(String::new())));
    assert_eq!(state.filter.credential, None);
    assert_eq!(
        state.filter.args(),
        json!({"page": 1, "pageSize": 25, "status": "failed", "model": "P1/m1"})
    );
}

#[test]
fn source_and_stream_filters_reset_page_and_serialize() {
    let mut state = CallLogsUiState::new();
    assert!(state.set_page(3));
    assert!(state.set_source(Some(RequestSource::Local)));
    assert_eq!(state.filter.page, 1);
    assert!(!state.set_source(Some(RequestSource::Local)));
    assert_eq!(state.filter.args()["source"], json!("local"));
    assert_eq!(
        state.filter.args().get("stream"),
        None,
        "未选请求方式不写键"
    );

    assert!(state.set_stream(Some(true)));
    assert_eq!(state.filter.page, 1);
    assert!(!state.set_stream(Some(true)));
    assert_eq!(state.filter.args()["stream"], json!(true));
    assert_eq!(state.filter.args()["source"], json!("local"));

    assert!(state.set_stream(Some(false)));
    assert_eq!(state.filter.args()["stream"], json!(false));
    assert!(state.set_stream(None));
    assert!(state.filter.args().get("stream").is_none());

    assert!(state.set_source(Some(RequestSource::External)));
    assert_eq!(state.filter.args()["source"], json!("external"));
    assert!(state.set_source(None));
    assert!(state.filter.args().get("source").is_none());
    assert!(!state.set_source(None));
}

#[test]
fn page_size_change_resets_page() {
    let mut state = CallLogsUiState::new();
    state.set_page(4);
    assert!(state.set_page_size(50));
    assert_eq!(state.filter.page, 1);
    assert_eq!(state.filter.page_size, 50);
    assert!(!state.set_page_size(50));
    assert!(!state.set_page_size(0), "非正页大小不接受");
    assert!(!state.set_page(0) || state.filter.page == 1);
}

#[test]
fn search_debounce_commits_after_300ms() {
    let mut state = CallLogsUiState::new();
    state.search_text = "req".to_owned();
    state.on_search_changed(Duration::from_millis(100));
    assert_eq!(state.search_deadline(), Some(Duration::from_millis(400)));
    assert!(!state.poll_search_debounce(Duration::from_millis(399)));
    assert_eq!(state.filter.query, "", "防抖未到期不提交");
    assert!(state.poll_search_debounce(Duration::from_millis(400)));
    assert_eq!(state.filter.query, "req");
    assert_eq!(state.search_deadline(), None);
    // 同一个词不会重复触发。
    assert!(!state.poll_search_debounce(Duration::from_millis(500)));
}

#[test]
fn search_commit_resets_page_and_skips_unchanged_text() {
    let mut state = CallLogsUiState::new();
    state.set_page(5);
    state.search_text = "x".to_owned();
    state.on_search_changed(Duration::ZERO);
    assert!(state.poll_search_debounce(Duration::from_millis(300)));
    assert_eq!(state.filter.page, 1);

    state.search_text = "x".to_owned();
    state.on_search_changed(Duration::from_millis(300));
    assert!(!state.poll_search_debounce(Duration::from_millis(600)));
}

#[test]
fn apply_page_discards_stale_generation_and_clears_loading() {
    let mut state = CallLogsUiState::new();
    let first = state.begin_fetch(true);
    assert!(state.loading);
    assert!(state.manual_loading);
    let second = state.begin_fetch(false);
    assert!(
        !state.apply_page(first, Ok(page(two_items()))),
        "过期回包丢弃"
    );
    assert!(state.loading, "当前回包未到仍加载中");
    assert!(state.apply_page(second, Ok(page(two_items()))));
    assert!(!state.loading);
    assert!(!state.manual_loading);
    assert_eq!(state.page.items.len(), 2);
}

#[test]
fn failure_keeps_previous_page_and_records_error() {
    let mut state = CallLogsUiState::new();
    let seq = state.begin_fetch(false);
    assert!(state.apply_page(seq, Ok(page(two_items()))));
    let seq = state.begin_fetch(false);
    assert!(state.apply_page(seq, Err("boom".to_owned())));
    assert_eq!(state.error.as_deref(), Some("boom"));
    assert_eq!(state.page.items.len(), 2, "失败保留旧页数据");
    let seq = state.begin_fetch(false);
    assert!(state.apply_page(seq, Ok(page(two_items()))));
    assert_eq!(state.error, None);
}

#[test]
fn expanded_row_collapses_when_leaving_page() {
    let mut state = CallLogsUiState::new();
    state.toggle_expanded(2);
    assert_eq!(state.expanded_id, Some(2));
    let seq = state.begin_fetch(false);
    assert!(state.apply_page(seq, Ok(page(two_items()))));
    assert_eq!(state.expanded_id, Some(2), "行仍在当前页 → 保持展开");
    let seq = state.begin_fetch(false);
    let only_first = page(json!([two_items()[1].clone()]));
    assert!(state.apply_page(seq, Ok(only_first)));
    assert_eq!(state.expanded_id, None, "行离开当前页即收起");
}

#[test]
fn toggle_expanded_is_single_open_accordion() {
    let mut state = CallLogsUiState::new();
    state.toggle_expanded(1);
    assert_eq!(state.expanded_id, Some(1));
    state.toggle_expanded(2);
    assert_eq!(state.expanded_id, Some(2), "单开：切换目标");
    state.toggle_expanded(2);
    assert_eq!(state.expanded_id, None, "再点同一条收起");
}

#[test]
fn clock_advances_with_virtual_elapsed_from_injected_base() {
    let mut state = CallLogsUiState::new();
    state.clock_base_ms = Some(1_800_000_000_000);
    // 首帧锚定：之后完全由 elapsed 推进。
    assert_eq!(state.now_ms(Duration::from_millis(10)), 1_800_000_000_000);
    assert_eq!(
        state.now_ms(Duration::from_millis(1_010)),
        1_800_000_001_000
    );
    assert_eq!(
        state.now_ms(Duration::from_millis(2_510)),
        1_800_000_002_500
    );
}

#[test]
fn in_flight_rows_are_detected_for_ticker() {
    let mut state = CallLogsUiState::new();
    let seq = state.begin_fetch(false);
    state.apply_page(
        seq,
        Ok(page(json!([
            {"id": 1, "requestId": "req-live", "status": "processing", "ok": false, "createdAt": "2026-12-21T00:00:00+00:00"}
        ]))),
    );
    assert!(state.has_in_flight());
    let seq = state.begin_fetch(false);
    state.apply_page(seq, Ok(page(two_items())));
    assert!(!state.has_in_flight());
}

#[test]
fn status_counts_follow_response() {
    let mut state = CallLogsUiState::new();
    let seq = state.begin_fetch(false);
    state.apply_page(seq, Ok(page(two_items())));
    let counts = state.status_counts();
    assert_eq!(counts.all, 2);
    assert_eq!(CallLogStatusFilter::Failed.count(&counts), 1);
    assert_eq!(CallLogStatusFilter::Completed.count(&counts), 1);
    assert_eq!(CallLogStatusFilter::Pending.count(&counts), 0);
}

#[test]
fn items_clone_isolated_from_state_mutation() {
    let mut state = CallLogsUiState::new();
    let seq = state.begin_fetch(false);
    state.apply_page(seq, Ok(page(two_items())));
    let items = state.items();
    assert_eq!(items.len(), 2);
    state.toggle_expanded(2);
    assert_eq!(items.len(), 2);
}
