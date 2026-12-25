//! 日志详情域状态机测试（L2，无窗口）：目标复位与世代丢弃、取数门控、
//! 派生缓存（预览 / 摘要 / 尝试列表）与 trace 分页。

use serde_json::{Value, json};

use super::*;

fn entry(request_id: &str, status: &str, ok: bool) -> CallLogEntry {
    serde_json::from_value(json!({
        "id": 1,
        "requestId": request_id,
        "status": status,
        "ok": ok,
        "createdAt": "2026-08-15T15:42:23Z",
        "durationMs": 1000.0,
        "baseModel": "gpt-4o",
        "modelLabel": "P1/gpt-4o",
        "endpointPath": "/v1/chat/completions",
        "method": "POST",
        "path": "/v1/chat/completions",
        "protocol": "openai",
        "provider": "p1",
        "providerName": "Provider One",
        "statusCode": 200,
        "firstByteMs": 100.0,
        "isStream": true,
        "inputTokens": 5,
        "outputTokens": 3,
        "totalTokens": 8,
        "retryAttempts": []
    }))
    .unwrap()
}

fn detail_with(bodies: Value) -> RequestLogDetail {
    serde_json::from_value(bodies).unwrap()
}

#[test]
fn bind_request_resets_target_state_and_discards_stale_generations() {
    let mut state = CallLogDetailUiState::new();
    state.bind_request("req-1");
    let stale_detail = state.begin_detail_fetch();
    let stale_trace = state.begin_trace_fetch(false);
    state.active_tab = DetailTab::Attempts;
    state.request_headers_open = true;
    state.curl_dialog = Some("curl x".to_owned());

    // 切换目标：全部复位（弹窗关闭、标签回请求、世代前进）。
    state.bind_request("req-2");
    assert_eq!(state.bound_request_id.as_deref(), Some("req-2"));
    assert_eq!(state.active_tab, DetailTab::Request);
    assert!(!state.request_headers_open);
    assert!(state.curl_dialog.is_none());
    assert!(!state.detail_loading);

    // 旧目标在途回包（过期世代）被丢弃。
    let detail = detail_with(json!({"request_body_text": "{\"messages\":[]}"}));
    assert!(!state.apply_detail(stale_detail, Ok(Some(detail))));
    assert!(state.detail.is_none());
    assert!(!state.apply_trace(stale_trace, 0, Ok(RequestLogTracePage::default())));
    assert!(state.trace_items.is_empty());

    // 新目标的新世代正常落地。
    let fresh = state.begin_detail_fetch();
    assert_ne!(fresh, stale_detail);
    assert!(state.apply_detail(
        fresh,
        Ok(Some(detail_with(
            json!({"request_body_text": "{\"messages\":[]}"})
        )))
    ));
    assert!(state.detail.is_some());
    // 重复/过期应用无效。
    assert!(!state.apply_detail(stale_detail, Ok(Some(detail_with(json!({}))))));
}

#[test]
fn collect_fetch_actions_gates_in_flight_and_requests_trace_on_attempts_or_response() {
    let mut state = CallLogDetailUiState::new();
    state.bind_request("req-1");
    let mut outcome = CallLogDetailOutcome::default();
    let live = entry("req-1", "processing", false);
    state.collect_fetch_actions(Some(&live), &mut outcome);
    assert!(outcome.actions.is_empty(), "在途请求不取详情与轨迹");

    let done = entry("req-1", "completed", true);
    state.collect_fetch_actions(Some(&done), &mut outcome);
    assert_eq!(
        outcome.actions,
        vec![CallLogDetailAction::FetchDetail {
            request_id: "req-1".to_owned()
        }]
    );
    // 已请求过：不重复发起。
    state.collect_fetch_actions(Some(&done), &mut outcome);
    assert_eq!(outcome.actions.len(), 1);

    // 切到响应 tab：触发 trace 首屏（仅一次）。
    state.active_tab = DetailTab::Response;
    state.collect_fetch_actions(Some(&done), &mut outcome);
    assert_eq!(outcome.actions.len(), 2);
    assert_eq!(
        outcome.actions[1],
        CallLogDetailAction::FetchTrace {
            request_id: "req-1".to_owned(),
            offset: 0,
            limit: TRACE_PAGE_LIMIT
        }
    );
    state.collect_fetch_actions(Some(&done), &mut outcome);
    assert_eq!(outcome.actions.len(), 2);

    // 未找到记录（None）不发任何取数。
    let mut other = CallLogDetailUiState::new();
    other.bind_request("missing");
    let mut outcome = CallLogDetailOutcome::default();
    other.collect_fetch_actions(None, &mut outcome);
    assert!(outcome.actions.is_empty());
}

#[test]
fn detail_applies_modes_previews_summary_and_attempts() {
    let mut state = CallLogDetailUiState::new();
    state.bind_request("req-1");
    let seq = state.begin_detail_fetch();
    let detail = detail_with(json!({
        "request_body_text": "{\"messages\":[{\"role\":\"user\",\"content\":\"hello\"}]}",
        "request_body_size_bytes": 49,
        "request_body_truncated": false,
        "response_body_text": "{\"choices\":[{\"message\":{\"content\":\"world\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":3,\"total_tokens\":8}}",
        "response_headers": {"content-type": "application/json"},
        "response_body_truncated": false,
        "retryAttempts": [
            {"attempt": 1, "delayMs": 0.0, "durationMs": 12.0, "final": true, "provider": "p1", "statusCode": 200,
             "upstreamRequest": {"model": "m"}, "upstreamResponse": "data: {}"}
        ]
    }));
    assert!(state.apply_detail(seq, Ok(Some(detail))));
    let item = entry("req-1", "completed", true);
    state.sync_derived(Some(&item));

    // 请求正文可对话；响应正文可内容预览；模式随 detail 落地设置。
    assert_eq!(state.request_mode, RequestBodyMode::Conversation);
    assert_eq!(state.response_mode, ResponseBodyMode::Preview);
    assert_eq!(
        state.derived.request_preview.format,
        PreviewFormat::Conversation
    );
    assert_eq!(
        state.derived.response_preview.format,
        PreviewFormat::Response
    );
    assert_eq!(
        state
            .derived
            .response_body
            .as_ref()
            .unwrap()
            .content_type
            .as_deref(),
        Some("application/json")
    );
    // 响应摘要：完成 + finish_reason + usage（只来自实际捕获）。
    assert_eq!(state.derived.summary.terminal.as_str(), "complete");
    assert_eq!(state.derived.summary.finish_reason.as_deref(), Some("stop"));
    let usage = state.derived.summary.usage.as_ref().expect("usage");
    assert_eq!(usage.input, Some(5.0));
    assert_eq!(usage.output, Some(3.0));
    assert_eq!(usage.total, Some(8.0));
    // 响应流原文立即可用，但 Markdown 排版推迟到响应标签页实际展示时。
    let flow = &mut state.derived.flow;
    assert_eq!(flow.content, "world");
    assert!(
        flow.content_doc.is_none(),
        "默认请求标签页不解析响应 Markdown"
    );
    flow.ensure_docs();
    assert!(state.derived.flow.content_doc.is_some());
    state.select_tab(DetailTab::Response);
    state.select_tab(DetailTab::Attempts);
    assert!(
        state.derived.flow.content_doc.is_none(),
        "离开响应标签页后释放排版文档"
    );
    // 尝试列表来自详情 RPC。
    assert_eq!(state.derived.attempts.len(), 1);
    assert_eq!(state.attempt_cards.len(), 1);

    // 用户手动切 JSON 后，后续同版本派生（trace 增长）不再覆盖模式。
    state.request_mode = RequestBodyMode::Json;
    let trace_seq = state.begin_trace_fetch(false);
    assert!(
        state.apply_trace(
            trace_seq,
            0,
            Ok(serde_json::from_value::<RequestLogTracePage>(json!({
                "items": [{"kind": "sse_event", "payload": {"type": "message_stop"}}],
                "nextOffset": null,
                "total": 1
            }))
            .unwrap())
        )
    );
    state.sync_derived(Some(&item));
    assert_eq!(state.request_mode, RequestBodyMode::Json);
    assert_eq!(state.derived.summary.terminal.as_str(), "complete");
}

#[test]
fn on_leave_releases_detail_caches_and_discards_in_flight_replies() {
    let mut state = CallLogDetailUiState::new();
    state.bind_request("req-1");
    let detail_seq = state.begin_detail_fetch();
    assert!(state.apply_detail(
        detail_seq,
        Ok(Some(detail_with(json!({
            "request_body_text": "{\"messages\":[]}",
            "response_body_text": "{\"choices\":[{\"message\":{\"content\":\"world\"}}]}",
            "retryAttempts": [
                {"attempt": 1, "delayMs": 0.0, "durationMs": 12.0, "final": true, "provider": "p1", "statusCode": 200}
            ]
        }))))
    ));
    let trace_seq = state.begin_trace_fetch(false);
    assert!(
        state.apply_trace(
            trace_seq,
            0,
            Ok(serde_json::from_value::<RequestLogTracePage>(json!({
                "items": [{"kind": "sse_event", "payload": {}}],
                "nextOffset": null,
                "total": 1
            }))
            .unwrap())
        )
    );
    let item = entry("req-1", "completed", true);
    state.sync_derived(Some(&item));
    state.curl_dialog = Some("curl".to_owned());
    assert!(state.detail.is_some());
    assert!(!state.trace_items.is_empty());
    assert!(state.derived.key.is_some());
    assert!(!state.attempt_cards.is_empty());

    state.on_leave();
    assert!(state.bound_request_id.is_none());
    assert!(state.detail.is_none());
    assert!(state.trace_items.is_empty());
    assert!(state.derived.key.is_none());
    assert!(state.attempt_cards.is_empty());
    assert!(state.curl_dialog.is_none());
    // 离开前发出的在途回包因世代前进被丢弃，不会重新占据详情缓存。
    assert!(!state.apply_detail(detail_seq, Ok(Some(detail_with(json!({}))))));
    assert!(!state.apply_trace(trace_seq, 0, Ok(RequestLogTracePage::default())));
    assert!(state.detail.is_none());
    assert!(state.trace_items.is_empty());
}

#[test]
fn release_reclaimable_keeps_binding_and_refetches_detail() {
    let mut state = CallLogDetailUiState::new();
    state.bind_request("req-1");
    let detail_seq = state.begin_detail_fetch();
    assert!(state.apply_detail(
        detail_seq,
        Ok(Some(detail_with(json!({"request_body_text": "{}"}))))
    ));
    state.sync_derived(Some(&entry("req-1", "completed", true)));
    state.active_tab = DetailTab::Response;

    state.release_reclaimable();
    assert_eq!(state.bound_request_id.as_deref(), Some("req-1"));
    assert_eq!(state.active_tab, DetailTab::Response);
    assert!(state.detail.is_none());
    assert!(state.derived.key.is_none());
    assert!(!state.detail_requested);
    assert!(!state.trace_requested);
    // 旧回包被丢弃；下一帧按需重新发起详情与流事件取数。
    assert!(!state.apply_detail(detail_seq, Ok(Some(detail_with(json!({}))))));
    let item = entry("req-1", "completed", true);
    let mut outcome = CallLogDetailOutcome::default();
    state.collect_fetch_actions(Some(&item), &mut outcome);
    assert!(outcome.actions.iter().any(|action| matches!(
        action,
        CallLogDetailAction::FetchDetail { request_id } if request_id == "req-1"
    )));
    assert!(outcome.actions.iter().any(|action| matches!(
        action,
        CallLogDetailAction::FetchTrace { request_id, offset: 0, .. } if request_id == "req-1"
    )));
}

#[test]
fn large_response_preview_is_capped_without_dropping_raw_body() {
    let long = "markdown paragraph ".repeat(3000);
    let response = json!({
        "choices": [{"message": {"content": long}, "finish_reason": "stop"}]
    })
    .to_string();
    let mut state = CallLogDetailUiState::new();
    state.bind_request("req-large");
    let seq = state.begin_detail_fetch();
    assert!(state.apply_detail(
        seq,
        Ok(Some(detail_with(json!({
            "response_body_text": response,
            "response_headers": {"content-type": "application/json"}
        }))))
    ));
    state.sync_derived(Some(&entry("req-large", "completed", true)));
    assert!(state.derived.flow.truncated, "超长响应预览应标记截断");
    assert_eq!(
        state.derived.flow.content.chars().count(),
        MAX_FLOW_PREVIEW_CHARS
    );
    state.derived.flow.ensure_docs();
    assert!(state.derived.flow.content_doc.is_some());
    // 完整原文仍在 JSON 原文侧，不受预览截断影响。
    assert!(
        state
            .detail
            .as_ref()
            .and_then(|detail| detail.response_body_text.as_ref())
            .is_some_and(|text| text.len() > MAX_FLOW_PREVIEW_CHARS)
    );
}

#[test]
fn non_conversational_bodies_fall_back_to_json_mode_and_missing_body_shows_raw() {
    let mut state = CallLogDetailUiState::new();
    state.bind_request("req-2");
    let seq = state.begin_detail_fetch();
    state.apply_detail(
        seq,
        Ok(Some(detail_with(json!({
            "request_body_text": "plain text body",
            "response_body_text": "just text"
        })))),
    );
    let item = entry("req-2", "completed", true);
    state.sync_derived(Some(&item));
    assert_eq!(state.request_mode, RequestBodyMode::Json);
    assert_eq!(state.response_mode, ResponseBodyMode::Json);
    assert_eq!(state.derived.request_preview.format, PreviewFormat::Raw);
    assert!(state.derived.response_body.is_some());

    // 无正文（未捕获）：body 适配为 None，预览为 raw 空。
    let mut empty = CallLogDetailUiState::new();
    empty.bind_request("req-3");
    let seq = empty.begin_detail_fetch();
    empty.apply_detail(seq, Ok(Some(detail_with(json!({})))));
    empty.sync_derived(Some(&entry("req-3", "failed", false)));
    assert!(empty.derived.request_body.is_none());
    assert!(empty.derived.response_body.is_none());
    assert_eq!(empty.derived.request_preview.format, PreviewFormat::Raw);
    assert!(empty.derived.summary.usage.is_none());
}

#[test]
fn trace_pagination_appends_pages_and_tracks_next_offset() {
    let mut state = CallLogDetailUiState::new();
    state.bind_request("req-1");
    let first = state.begin_trace_fetch(false);
    let page1: RequestLogTracePage = serde_json::from_value(json!({
        "items": [
            {"kind": "sse_event", "payload": {"ordinal": 0}},
            {"kind": "sse_event", "payload": {"ordinal": 1}}
        ],
        "nextOffset": 2,
        "total": 3
    }))
    .unwrap();
    assert!(state.apply_trace(first, 0, Ok(page1)));
    assert_eq!(state.trace_items.len(), 2);
    assert!(state.trace_has_more);
    assert_eq!(state.trace_next_offset, Some(2));
    assert_eq!(state.trace_total, 3);
    assert!(!state.trace_loading);

    // 加载更多：按页追加，nextOffset=null 收尾。
    let more = state.begin_trace_fetch(true);
    assert!(state.trace_loading_more);
    let page2: RequestLogTracePage = serde_json::from_value(json!({
        "items": [{"kind": "sse_event", "payload": {"ordinal": 2}}],
        "nextOffset": null,
        "total": 3
    }))
    .unwrap();
    assert!(state.apply_trace(more, 2, Ok(page2)));
    assert_eq!(state.trace_items.len(), 3);
    assert!(!state.trace_has_more);
    assert_eq!(state.trace_next_offset, None);
    assert!(!state.trace_loading_more);

    // 失败保留已有条目并记录原因。
    let failed = state.begin_trace_fetch(true);
    assert!(state.apply_trace(failed, 3, Err("boom".to_owned())));
    assert_eq!(state.trace_items.len(), 3);
    assert_eq!(state.trace_error.as_deref(), Some("boom"));
    // 过期世代（旧 seq）丢弃。
    assert!(!state.apply_trace(first, 0, Ok(RequestLogTracePage::default())));
}

#[test]
fn select_tab_resets_conversation_and_attempt_list_change_resets_cards() {
    let mut state = CallLogDetailUiState::new();
    state.bind_request("req-1");
    state.conversation.settings.search = "needle".to_owned();
    state.conversation.raw_open = Some(0);
    state.select_tab(DetailTab::Response);
    assert_eq!(state.active_tab, DetailTab::Response);
    assert!(state.conversation.settings.search.is_empty());
    assert_eq!(state.conversation.raw_open, None);
    state.select_tab(DetailTab::Response);
    assert_eq!(state.active_tab, DetailTab::Response);

    // 合成尝试（无 attempt 但有 error）→ 一张卡；详情返回真实 attempt 后卡片重建。
    let mut failed = entry("req-1", "failed", false);
    failed.error = Some("Unauthorized".to_owned());
    failed.status_code = 401;
    state.sync_derived(Some(&failed));
    assert_eq!(state.derived.attempts.len(), 1);
    state.attempt_cards[0].show_request = true;

    let seq = state.begin_detail_fetch();
    state.apply_detail(
        seq,
        Ok(Some(detail_with(json!({
            "retryAttempts": [
                {"attempt": 1, "delayMs": 0.0, "final": false, "statusCode": 500},
                {"attempt": 2, "delayMs": 0.0, "final": true, "statusCode": 200}
            ]
        })))),
    );
    state.sync_derived(Some(&failed));
    assert_eq!(state.derived.attempts.len(), 2);
    assert_eq!(state.attempt_cards.len(), 2);
    assert!(
        !state.attempt_cards[0].show_request,
        "尝试列表变化后卡片状态复位"
    );
}
