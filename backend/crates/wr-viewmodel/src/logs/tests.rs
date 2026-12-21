//! 日志域测试：移植 `frontend/tests/shared/requestBodyPreview.test.ts` 全部
//! 向量，并补齐流聚合（原无直接测试）、L3/L7 缺陷回归与正文查看器向量。

use serde_json::{Value, json};

use crate::dto::logs::{RequestLogBody, RequestLogTraceItem};
use crate::equality::deep_equal;

use super::*;

fn body(text: &str) -> RequestLogBody {
    body_with(text, |_| {})
}

fn body_with(text: &str, configure: impl FnOnce(&mut RequestLogBody)) -> RequestLogBody {
    let mut result = RequestLogBody {
        encoding: "utf8".to_owned(),
        size_bytes: text.encode_utf16().count() as i64,
        text: text.to_owned(),
        truncated: false,
        ..Default::default()
    };
    configure(&mut result);
    result
}

fn body_json(value: &Value) -> RequestLogBody {
    body(&value.to_string())
}

fn detect(value: Value) -> WireProtocol {
    detect_protocol(value.as_object().expect("测试对象必须是 JSON 对象"))
}

fn trace_item(kind: &str, payload: Value) -> RequestLogTraceItem {
    serde_json::from_value(json!({ "kind": kind, "payload": payload }))
        .expect("trace 测试样本必须是合法 DTO")
}

fn assert_json_eq(actual: &Value, expected: &Value) {
    assert!(
        deep_equal(actual, expected),
        "JSON 不等:\n actual   = {actual}\n expected = {expected}"
    );
}

// ---------------------------------------------------------------------------
// request/response body previews（requestBodyPreview.test.ts 移植）
// ---------------------------------------------------------------------------

#[test]
fn formats_openai_conversation_messages_without_changing_raw_json_path() {
    let parsed = request_body_preview(&body_json(&json!({
        "model": "m",
        "messages": [
            { "role": "system", "content": "rules" },
            { "role": "user", "content": [{ "type": "text", "text": "hello" }] }
        ]
    })));
    assert_eq!(parsed.format, "conversation");
    assert_eq!(parsed.protocol, "openai_chat");
    assert!(parsed.text.contains("system\nrules"));
    assert!(parsed.text.contains("user\nhello"));
}

#[test]
fn accepts_gemini_contents_parts_and_anthropic_style_messages() {
    let gemini = request_body_preview(&body(
        r#"{"contents":[{"role":"user","parts":[{"text":"hi"}]}]}"#,
    ));
    assert!(gemini.text.contains("user\nhi"));
    assert_eq!(gemini.protocol, "gemini");
    let first = &gemini.messages.as_ref().unwrap()[0];
    assert_eq!(first.role, "user");
    assert_eq!(first.content, "hi");
    assert_eq!(
        response_body_preview(&body(r#"{"content":[{"type":"text","text":"answer"}]}"#)).text,
        "answer"
    );
    assert_eq!(
        response_body_preview(&body(
            r#"{"candidates":[{"content":{"parts":[{"text":"gemini"}]}}]}"#
        ))
        .text,
        "gemini"
    );
}

#[test]
fn separates_response_reasoning_content_and_tool_calls_into_readable_sections() {
    let preview = response_body_preview(&body_json(&json!({
        "choices": [{
            "message": {
                "reasoning_content": "thinking",
                "content": "answer",
                "tool_calls": [{ "function": { "name": "lookup", "arguments": "{\"q\":1}" } }]
            }
        }]
    })));
    let sections = preview.sections.as_ref().unwrap();
    let mapped: Vec<(&str, Option<&str>, &str)> = sections
        .iter()
        .map(|section| {
            (
                section.kind.as_str(),
                section.name.as_deref(),
                section.text.as_str(),
            )
        })
        .collect();
    assert_eq!(
        mapped,
        vec![
            ("reasoning", None, "thinking"),
            ("content", None, "answer"),
            ("tool", Some("lookup"), r#"{"q":1}"#),
        ]
    );
}

#[test]
fn aggregates_sse_and_extracts_openai_response_content() {
    let stream = body(
        r#"data: {"choices":[{"delta":{"content":"hello "}}]}
data: {"choices":[{"delta":{"content":"world"}}]}
data: [DONE]"#,
    );
    assert_eq!(response_body_preview(&stream).text, "hello world");
}

#[test]
fn parses_upstreams_that_pack_sse_events_onto_a_single_line_without_separators() {
    // 部分上游（如 agnes）事件间无换行：按行解析整行失败，须回落括号平衡扫描。
    let packed = concat!(
        r#"data: {"choices":[{"delta":{"reasoning_content":"thin"}}]}"#,
        r#"data: {"choices":[{"delta":{"content":"hello"}}]}"#,
        r#"data: {"choices":[{"delta":{},"finish_reason":"stop"}]}"#,
        "data: [DONE]"
    );
    assert_eq!(parse_log_stream_payloads(packed).len(), 3);
    let preview = response_body_preview(&body(packed));
    assert_eq!(preview.format, "response");
    let sections = preview.sections.as_ref().unwrap();
    let mapped: Vec<(&str, &str)> = sections
        .iter()
        .map(|section| (section.kind.as_str(), section.text.as_str()))
        .collect();
    assert_eq!(mapped, vec![("reasoning", "thin"), ("content", "hello")]);
    let view = format_log_body_view(Some(&body(packed)));
    let expected = json!({
        "choices": [{
            "index": 0,
            "delta": { "content": "hello", "reasoning_content": "thin" },
            "finish_reason": "stop"
        }],
        "streamed_data": parse_log_stream_payloads(packed),
    });
    assert_json_eq(view.json.as_ref().unwrap(), &expected);
    assert_eq!(
        response_summary(Some(&body(packed)), &[]).terminal,
        "complete"
    );
}

#[test]
fn skips_non_json_data_payloads_instead_of_producing_garbage_entries() {
    let parsed = parse_log_stream_payloads("data: not json\ndata: {\"a\":1}");
    assert_json_eq(&Value::Array(parsed), &json!([{ "a": 1 }]));
    assert!(parse_log_stream_payloads("event: ping\ndata: {broken").is_empty());
}

#[test]
fn preserves_unknown_invalid_unparseable_and_base64_bodies_as_raw_text() {
    let unknown = r#"{"metadata":{"value":1}}"#;
    let preview = request_body_preview(&body(unknown));
    assert_eq!(preview.format, "raw");
    assert!(!preview.parsed);
    assert_eq!(preview.protocol, "unknown");
    assert_eq!(preview.text, unknown);
    assert!(preview.messages.is_none());
    assert!(preview.params.is_none());
    assert!(preview.sections.is_none());
    assert!(preview.tools.is_none());
    // 完全不可解析（空 messages，部分恢复也无消息）→ raw。
    assert_eq!(
        request_body_preview(&body(r#"{"messages": ["#)).format,
        "raw"
    );
    assert_eq!(
        request_body_preview(&body_with(r#"{"messages":[]}"#, |body| body.encoding =
            "base64".to_owned()))
        .format,
        "raw"
    );
}

// ---------------------------------------------------------------------------
// protocol detection (D5)
// ---------------------------------------------------------------------------

#[test]
fn distinguishes_the_four_conversation_dialects_by_exclusive_fields() {
    assert_eq!(detect(json!({ "contents": [] })), "gemini");
    assert_eq!(detect(json!({ "usageMetadata": {} })), "gemini");
    assert_eq!(
        detect(json!({ "object": "response", "output": [] })),
        "openai_responses"
    );
    assert_eq!(
        detect(json!({ "type": "response.output_text.delta", "delta": "x" })),
        "openai_responses"
    );
    assert_eq!(
        detect(json!({ "type": "message", "content": [{ "type": "text", "text": "x" }] })),
        "anthropic"
    );
    assert_eq!(
        detect(json!({ "system": "rules", "messages": [] })),
        "anthropic"
    );
    assert_eq!(
        detect(json!({ "messages": [{ "role": "user", "content": "hi" }] })),
        "openai_chat"
    );
}

#[test]
fn recognizes_embeddings_and_leaves_genuinely_unknown_bodies_alone() {
    assert_eq!(
        detect(json!({ "input": "hello", "model": "m" })),
        "embeddings"
    );
    assert_eq!(
        detect(json!({ "data": [{ "embedding": [0.1] }] })),
        "embeddings"
    );
    assert_eq!(detect(json!({ "metadata": { "value": 1 } })), "unknown");
}

#[test]
fn does_not_claim_anthropic_for_openai_chat_messages_with_array_content() {
    // content 数组但 block 类型不属于 anthropic 独占集合 → 仍是 chat。
    assert_eq!(
        detect(json!({
            "messages": [{ "role": "user", "content": [{ "type": "input_text", "text": "x" }] }]
        })),
        "openai_chat"
    );
}

// ---------------------------------------------------------------------------
// protocol-specific request parsing (D6)
// ---------------------------------------------------------------------------

#[test]
fn links_anthropic_tool_use_and_tool_result_across_messages() {
    let preview = request_body_preview(&body_json(&json!({
        "system": "be brief",
        "messages": [
            { "role": "assistant", "content": [{ "type": "tool_use", "id": "toolu_1", "name": "get_weather", "input": { "loc": "SF" } }] },
            { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "toolu_1", "content": "sunny", "is_error": false }] }
        ]
    })));
    assert_eq!(preview.protocol, "anthropic");
    let messages = preview.messages.as_ref().unwrap();
    assert_eq!(messages[0].role, "system");
    assert_eq!(messages[0].content, "be brief");
    assert_eq!(
        messages[1].tool_calls,
        Some(vec![ParsedToolCall {
            arguments: "{\n  \"loc\": \"SF\"\n}".to_owned(),
            id: Some("toolu_1".to_owned()),
            name: "get_weather".to_owned(),
        }])
    );
    assert_eq!(
        messages[2].tool_results,
        Some(vec![ParsedToolResult {
            call_id: Some("toolu_1".to_owned()),
            content: "sunny".to_owned(),
            is_error: false,
            name: None,
        }])
    );
}

#[test]
fn links_gemini_function_call_and_function_response_and_maps_model_to_assistant() {
    let preview = request_body_preview(&body_json(&json!({
        "systemInstruction": { "parts": [{ "text": "sys" }] },
        "contents": [
            { "role": "model", "parts": [{ "functionCall": { "name": "lookup", "args": { "q": 1 } } }] },
            { "role": "user", "parts": [{ "functionResponse": { "name": "lookup", "response": { "ok": true } } }] }
        ]
    })));
    assert_eq!(preview.protocol, "gemini");
    let messages = preview.messages.as_ref().unwrap();
    assert_eq!(messages[0].role, "system");
    assert_eq!(messages[0].content, "sys");
    assert_eq!(messages[1].role, "assistant");
    assert_eq!(messages[1].tool_calls.as_ref().unwrap()[0].name, "lookup");
    assert_eq!(
        messages[2].tool_results.as_ref().unwrap()[0]
            .name
            .as_deref(),
        Some("lookup")
    );
}

#[test]
fn keeps_responses_item_ids_and_function_call_linkage() {
    let preview = request_body_preview(&body_json(&json!({
        "instructions": "sys",
        "input": [
            { "type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "lookup", "arguments": "{\"q\":1}" },
            { "type": "function_call_output", "id": "fco_1", "call_id": "call_1", "output": "done" }
        ]
    })));
    assert_eq!(preview.protocol, "openai_responses");
    let messages = preview.messages.as_ref().unwrap();
    assert_eq!(messages[0].role, "system");
    assert_eq!(messages[0].content, "sys");
    assert_eq!(messages[1].item_id.as_deref(), Some("fc_1"));
    assert_eq!(messages[1].role, "assistant");
    assert_eq!(
        messages[1].tool_calls.as_ref().unwrap()[0].id.as_deref(),
        Some("call_1")
    );
    assert_eq!(messages[1].tool_calls.as_ref().unwrap()[0].name, "lookup");
    assert_eq!(messages[2].item_id.as_deref(), Some("fco_1"));
    assert_eq!(messages[2].role, "tool");
    assert_eq!(messages[2].tool_call_id.as_deref(), Some("call_1"));
}

#[test]
fn keeps_openai_chat_tool_call_id_linkage() {
    let preview = request_body_preview(&body_json(&json!({
        "messages": [
            { "role": "assistant", "content": "", "tool_calls": [{ "id": "call_9", "function": { "name": "lookup", "arguments": "{\"q\":1}" } }] },
            { "role": "tool", "tool_call_id": "call_9", "name": "lookup", "content": "ok" }
        ]
    })));
    let messages = preview.messages.as_ref().unwrap();
    assert_eq!(
        messages[0].tool_calls.as_ref().unwrap()[0].id.as_deref(),
        Some("call_9")
    );
    assert_eq!(messages[0].tool_calls.as_ref().unwrap()[0].name, "lookup");
    assert_eq!(messages[1].role, "tool");
    assert_eq!(messages[1].tool_call_id.as_deref(), Some("call_9"));
    let result = &messages[1].tool_results.as_ref().unwrap()[0];
    assert_eq!(result.call_id.as_deref(), Some("call_9"));
    assert_eq!(result.name.as_deref(), Some("lookup"));
}

// ---------------------------------------------------------------------------
// response terminal state and usage (D7)
// ---------------------------------------------------------------------------

#[test]
fn reports_complete_and_usage_from_a_chat_response() {
    let summary = response_summary(
        Some(&body_json(&json!({
            "choices": [{ "message": { "content": "hi" }, "finish_reason": "stop" }],
            "usage": { "prompt_tokens": 5, "completion_tokens": 2, "total_tokens": 7 }
        }))),
        &[],
    );
    assert_eq!(summary.terminal, "complete");
    assert_eq!(summary.finish_reason.as_deref(), Some("stop"));
    let usage = summary.usage.as_ref().unwrap();
    assert_eq!(usage.input, Some(5.0));
    assert_eq!(usage.output, Some(2.0));
    assert_eq!(usage.total, Some(7.0));
    assert_eq!(usage.reasoning, None);
    assert_eq!(usage.cache_read, None);
    assert_eq!(usage.cache_write, None);
}

#[test]
fn reads_responses_incomplete_details_as_incomplete_never_complete() {
    let summary = response_summary(
        Some(&body_json(&json!({
            "object": "response",
            "status": "incomplete",
            "incomplete_details": { "reason": "max_output_tokens" },
            "output": []
        }))),
        &[],
    );
    assert_eq!(summary.terminal, "incomplete");
    assert_eq!(
        summary.incomplete_reason.as_deref(),
        Some("max_output_tokens")
    );
}

#[test]
fn reads_anthropic_usage_and_stop_reason() {
    let summary = response_summary(
        Some(&body_json(&json!({
            "type": "message",
            "content": [{ "type": "text", "text": "hi" }],
            "stop_reason": "end_turn",
            "usage": { "input_tokens": 4, "output_tokens": 3, "cache_read_input_tokens": 1 }
        }))),
        &[],
    );
    assert_eq!(summary.terminal, "complete");
    assert_eq!(summary.finish_reason.as_deref(), Some("end_turn"));
    let usage = summary.usage.as_ref().unwrap();
    assert_eq!(usage.input, Some(4.0));
    assert_eq!(usage.output, Some(3.0));
    assert_eq!(usage.cache_read, Some(1.0));
    // TS 键表无 total 数值键 → 保持 None（不采纳 normalize_usage 的补算）。
    assert_eq!(usage.total, None);
    assert_eq!(usage.reasoning, None);
    assert_eq!(usage.cache_write, None);
}

#[test]
fn marks_gemini_non_stop_finish_as_incomplete() {
    let summary = response_summary(
        Some(&body_json(&json!({
            "candidates": [{ "content": { "parts": [{ "text": "x" }] }, "finishReason": "SAFETY" }]
        }))),
        &[],
    );
    assert_eq!(summary.terminal, "incomplete");
    assert_eq!(summary.finish_reason.as_deref(), Some("SAFETY"));
}

#[test]
fn derives_terminal_state_from_captured_trace_when_body_is_raw_sse() {
    let items = vec![
        trace_item(
            "sse_event",
            json!({ "choices": [{ "delta": { "content": "x" }, "finish_reason": null }] }),
        ),
        trace_item(
            "sse_event",
            json!({ "choices": [{ "delta": {}, "finish_reason": "stop" }] }),
        ),
        trace_item(
            "sse_event",
            json!({ "usage": { "prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2 } }),
        ),
    ];
    let summary = response_summary(Some(&body("data: {}\n\n")), &items);
    assert_eq!(summary.terminal, "complete");
    assert_eq!(summary.finish_reason.as_deref(), Some("stop"));
    let usage = summary.usage.as_ref().unwrap();
    assert_eq!(usage.input, Some(1.0));
    assert_eq!(usage.output, Some(1.0));
}

#[test]
fn reports_unknown_terminal_when_neither_body_nor_trace_proves_completion() {
    let summary = response_summary(
        Some(&body(
            "data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n",
        )),
        &[],
    );
    assert_eq!(summary.terminal, "unknown");
    assert!(summary.usage.is_none());
}

#[test]
fn never_fabricates_zero_usage_for_an_uncaptured_body() {
    assert!(response_summary(None, &[]).usage.is_none());
    assert!(
        response_summary(Some(&body("not json at all")), &[])
            .usage
            .is_none()
    );
}

// ---------------------------------------------------------------------------
// partial JSON recovery
// ---------------------------------------------------------------------------

#[test]
fn partial_json_recovers_tree_from_json_truncated_mid_string_dropping_unfinished_entry() {
    assert_json_eq(
        &parse_partial_json("{\"a\":1,\"b\":\"trunc").unwrap(),
        &json!({ "a": 1 }),
    );
}

#[test]
fn partial_json_keeps_scalars_whose_token_ends_exactly_at_the_cut() {
    // 数字/字面量没有闭合定界符，eof 处无法区分「完结」与「被截断」，
    // 按已解析前缀保留（字符串有闭合引号可判，中途截断则丢弃）。
    assert_json_eq(&parse_partial_json("[1,2,3").unwrap(), &json!([1, 2, 3]));
    assert_json_eq(
        &parse_partial_json("{\"outer\":[{\"x\":1},{\"y\":2").unwrap(),
        &json!({ "outer": [{ "x": 1 }, { "y": 2 }] }),
    );
    assert_json_eq(
        &parse_partial_json("{\"a\":{\"b\":{\"c\":1").unwrap(),
        &json!({ "a": { "b": { "c": 1 } } }),
    );
}

#[test]
fn partial_json_drops_tokens_cut_mid_token() {
    assert_json_eq(
        &parse_partial_json("{\"a\":1,\"ke").unwrap(),
        &json!({ "a": 1 }),
    );
    assert_json_eq(&parse_partial_json("[true, fals").unwrap(), &json!([true]));
    assert_json_eq(
        &parse_partial_json("{\"a\":1,\"b\":1e").unwrap(),
        &json!({ "a": 1 }),
    );
}

#[test]
fn partial_json_decodes_escapes_exactly_like_json_parse() {
    let input = "{\"a\":\"line1\nline2\",\"b\":\"中\",\"c\":\"q\\\"uote\"}".to_owned();
    assert_json_eq(
        &parse_partial_json(&input).unwrap(),
        &json!({ "a": "line1\nline2", "b": "中", "c": "q\"uote" }),
    );
    // `\uXXXX` 转义与代理对。
    assert_json_eq(
        &parse_partial_json(r#"{"u":"\u4e2d","emoji":"\ud83d\ude00"}"#).unwrap(),
        &json!({ "u": "中", "emoji": "😀" }),
    );
}

#[test]
fn partial_json_accepts_complete_json_identically_to_json_parse() {
    assert_json_eq(
        &parse_partial_json("{\"a\":[1,{\"b\":null}],\"c\":true}").unwrap(),
        &json!({ "a": [1, { "b": null }], "c": true }),
    );
    assert_json_eq(&parse_partial_json("[]").unwrap(), &json!([]));
}

#[test]
fn partial_json_refuses_non_json_and_malformed_text() {
    assert!(parse_partial_json("not json at all").is_none());
    assert!(parse_partial_json("<html>error page</html>").is_none());
    assert!(parse_partial_json("{\"a\":1} trailing").is_none());
    assert!(parse_partial_json("{,}").is_none());
    assert!(parse_partial_json("[1,]").is_none());
}

#[test]
fn partial_json_feeds_recovered_tree_into_format_log_body_view_and_preview() {
    let truncated = body_with(
        "{\"model\":\"m\",\"messages\":[{\"role\":\"user\",\"content\":\"hi\"},{\"role\":\"user\",\"content\":\"cut",
        |body| {
            body.size_bytes = 4096;
            body.truncated = true;
        },
    );
    let view = format_log_body_view(Some(&truncated));
    // 尾消息的 content 键被截断丢弃，但消息本体（仅 role）保留 —— 表示会话
    // 在此继续、文本被截，比整条丢弃更有信息量。
    assert_json_eq(
        view.json.as_ref().unwrap(),
        &json!({
            "model": "m",
            "messages": [{ "role": "user", "content": "hi" }, { "role": "user" }]
        }),
    );
    assert!(view.text.contains("\"model\": \"m\""));
    let preview = request_body_preview(&truncated);
    assert_eq!(preview.format, "conversation");
    assert_eq!(preview.messages.as_ref().unwrap().len(), 2);
}

#[test]
fn keeps_previews_available_for_large_and_truncated_bodies() {
    // 200KB 正文：此前被 128KB 帽整条拒掉，预览按钮消失。
    let big = body_json(&json!({
        "model": "m",
        "messages": [{ "role": "user", "content": "x".repeat(200 * 1024) }]
    }));
    assert!(big.text.len() > 128 * 1024);
    assert_eq!(request_body_preview(&big).format, "conversation");
    // 2MB 以上仍回退 raw，防超大正文拖垮主线程。
    let huge = body_json(&json!({
        "model": "m",
        "messages": [{ "role": "user", "content": "x".repeat(3 * 1024 * 1024) }]
    }));
    assert_eq!(request_body_preview(&huge).format, "raw");
}

#[test]
fn parses_standard_multi_line_sse_captures() {
    let sse = concat!(
        "data: {\"choices\":[{\"delta\":{\"content\":\"He\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"llo\"}}]}\n\n",
        "data: [DONE]\n\n"
    );
    assert_eq!(parse_log_stream_payloads(sse).len(), 2);
    assert_eq!(response_body_preview(&body(sse)).text, "Hello");
}

// ---------------------------------------------------------------------------
// 流聚合向量（原 stream-aggregate 无直接测试）
// ---------------------------------------------------------------------------

#[test]
fn stream_aggregate_openai_chat_deltas_tool_calls_and_usage() {
    let payloads = vec![
        json!({
            "id": "chatcmpl-1",
            "object": "chat.completion.chunk",
            "created": 1700,
            "model": "gpt-4o",
            "choices": [{ "index": 0, "delta": { "role": "assistant", "content": "Hel" } }]
        }),
        json!({ "choices": [{ "index": 0, "delta": { "content": "lo" } }] }),
        json!({
            "choices": [{
                "index": 0,
                "delta": {
                    "reasoning_content": "think",
                    "tool_calls": [{
                        "index": 0,
                        "id": "call_1",
                        "type": "function",
                        "function": { "name": "lookup", "arguments": "{\"q\":" }
                    }]
                }
            }]
        }),
        json!({
            "choices": [{
                "index": 0,
                "delta": {
                    "tool_calls": [{ "index": 0, "function": { "arguments": "1}" } }]
                }
            }]
        }),
        json!({
            "choices": [{ "index": 0, "delta": {}, "finish_reason": "tool_calls" }],
            "usage": { "prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15 }
        }),
    ];
    let aggregated = aggregate_log_stream_payloads(&payloads);
    let expected = json!({
        "id": "chatcmpl-1",
        "object": "chat.completion",
        "created": 1700,
        "model": "gpt-4o",
        "choices": [{
            "index": 0,
            "delta": {
                "role": "assistant",
                "content": "Hello",
                "reasoning_content": "think",
                "tool_calls": [{
                    "index": 0,
                    "id": "call_1",
                    "type": "function",
                    "function": { "name": "lookup", "arguments": "{\"q\":1}" }
                }]
            },
            "finish_reason": "tool_calls"
        }],
        "usage": { "prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15 },
        "streamed_data": payloads
    });
    assert_json_eq(&Value::Object(aggregated), &expected);
}

#[test]
fn stream_aggregate_openai_legacy_function_call_is_merged() {
    let payloads = vec![
        json!({
            "choices": [{ "index": 0, "delta": { "function_call": { "name": "lookup", "arguments": "{\"q\":" } } }]
        }),
        json!({
            "choices": [{ "index": 0, "delta": { "function_call": { "arguments": "1}" } } }]
        }),
    ];
    let aggregated = aggregate_log_stream_payloads(&payloads);
    let expected = json!({
        "choices": [{
            "index": 0,
            "delta": {
                "function_call": { "name": "lookup", "arguments": "{\"q\":1}" }
            }
        }],
        "streamed_data": payloads
    });
    assert_json_eq(&Value::Object(aggregated), &expected);
}

#[test]
fn stream_aggregate_openai_responses_output_text_and_function_call() {
    let payloads = vec![
        json!({
            "type": "response.created",
            "response": { "id": "resp_1", "object": "response", "model": "gpt-5" }
        }),
        json!({
            "type": "response.output_item.added",
            "output_index": 0,
            "item": { "id": "msg_1", "type": "message", "role": "assistant", "status": "in_progress", "content": [] }
        }),
        json!({
            "type": "response.content_part.added",
            "output_index": 0,
            "content_index": 0,
            "part": { "type": "output_text", "text": "" }
        }),
        json!({
            "type": "response.output_text.delta",
            "output_index": 0,
            "content_index": 0,
            "delta": "Hel"
        }),
        json!({
            "type": "response.output_text.delta",
            "output_index": 0,
            "content_index": 0,
            "delta": "lo"
        }),
        json!({
            "type": "response.output_text.done",
            "output_index": 0,
            "content_index": 0,
            "text": "Hello"
        }),
        json!({
            "type": "response.output_item.added",
            "output_index": 1,
            "item": {
                "id": "fc_1",
                "type": "function_call",
                "call_id": "call_1",
                "name": "lookup",
                "arguments": ""
            }
        }),
        json!({
            "type": "response.function_call_arguments.delta",
            "output_index": 1,
            "delta": "{\"q\":"
        }),
        json!({
            "type": "response.function_call_arguments.delta",
            "output_index": 1,
            "delta": "1}"
        }),
        json!({
            "type": "response.function_call_arguments.done",
            "output_index": 1,
            "arguments": "{\"q\":1}"
        }),
        json!({
            "type": "response.completed",
            "response": {
                "status": "completed",
                "usage": { "input_tokens": 10, "output_tokens": 4, "total_tokens": 14 }
            }
        }),
    ];
    let aggregated = aggregate_log_stream_payloads(&payloads);
    let expected = json!({
        "id": "resp_1",
        "object": "response",
        "model": "gpt-5",
        "status": "completed",
        "usage": { "input_tokens": 10, "output_tokens": 4, "total_tokens": 14 },
        "output": [
            {
                "id": "msg_1",
                "type": "message",
                "status": "in_progress",
                "role": "assistant",
                "content": [{ "type": "output_text", "text": "Hello" }]
            },
            {
                "id": "fc_1",
                "type": "function_call",
                "call_id": "call_1",
                "name": "lookup",
                "arguments": "{\"q\":1}"
            }
        ],
        "output_text": "Hello",
        "streamed_data": payloads
    });
    assert_json_eq(&Value::Object(aggregated), &expected);
}

#[test]
fn stream_aggregate_openai_responses_reasoning_summary_and_refusal_parts() {
    let payloads = vec![
        json!({ "type": "response.created", "response": { "id": "resp_2" } }),
        json!({
            "type": "response.reasoning_summary_text.delta",
            "output_index": 0,
            "content_index": 0,
            "delta": "think"
        }),
        json!({
            "type": "response.reasoning_summary_text.done",
            "output_index": 0,
            "content_index": 0,
            "text": "think"
        }),
        json!({
            "type": "response.refusal.delta",
            "output_index": 0,
            "content_index": 1,
            "delta": "no"
        }),
        json!({
            "type": "response.refusal.done",
            "output_index": 0,
            "content_index": 1,
            "refusal": "no"
        }),
        json!({
            "type": "response.output_item.done",
            "output_index": 0,
            "item": { "id": "rs_1", "type": "reasoning" }
        }),
    ];
    let aggregated = aggregate_log_stream_payloads(&payloads);
    let expected = json!({
        "id": "resp_2",
        "object": "response",
        "output": [{
            "id": "rs_1",
            "type": "reasoning",
            "content": [
                { "type": "summary_text", "text": "think" },
                { "type": "refusal", "refusal": "no" }
            ]
        }],
        "streamed_data": payloads
    });
    assert_json_eq(&Value::Object(aggregated), &expected);
}

#[test]
fn stream_aggregate_anthropic_blocks_deltas_and_usage() {
    let payloads = vec![
        json!({
            "type": "message_start",
            "message": {
                "id": "msg_1",
                "type": "message",
                "role": "assistant",
                "model": "claude",
                "content": [],
                "usage": { "input_tokens": 5, "output_tokens": 0 }
            }
        }),
        json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } }),
        json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": "Hi" } }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({
            "type": "content_block_start",
            "index": 1,
            "content_block": { "type": "tool_use", "id": "toolu_1", "name": "lookup", "input": {} }
        }),
        json!({
            "type": "content_block_delta",
            "index": 1,
            "delta": { "type": "input_json_delta", "partial_json": "{\"q\":" }
        }),
        json!({
            "type": "content_block_delta",
            "index": 1,
            "delta": { "type": "input_json_delta", "partial_json": "1}" }
        }),
        json!({
            "type": "content_block_start",
            "index": 2,
            "content_block": { "type": "thinking", "thinking": "" }
        }),
        json!({
            "type": "content_block_delta",
            "index": 2,
            "delta": { "type": "thinking_delta", "thinking": "hmm" }
        }),
        json!({
            "type": "content_block_delta",
            "index": 2,
            "delta": { "type": "signature_delta", "signature": "sig" }
        }),
        json!({
            "type": "message_delta",
            "delta": { "stop_reason": "tool_use" },
            "usage": { "output_tokens": 7 }
        }),
    ];
    let aggregated = aggregate_log_stream_payloads(&payloads);
    let expected = json!({
        "id": "msg_1",
        "type": "message",
        "role": "assistant",
        "model": "claude",
        "content": [
            { "type": "text", "text": "Hi" },
            { "type": "tool_use", "id": "toolu_1", "name": "lookup", "input": { "q": 1 } },
            { "type": "thinking", "thinking": "hmm", "signature": "sig" }
        ],
        "usage": { "input_tokens": 5, "output_tokens": 7 },
        "stop_reason": "tool_use",
        "streamed_data": payloads
    });
    assert_json_eq(&Value::Object(aggregated), &expected);
}

#[test]
fn stream_aggregate_gemini_text_and_function_call_parts() {
    let payloads = vec![
        json!({
            "candidates": [{ "content": { "role": "model", "parts": [{ "text": "Hel" }] } }],
            "modelVersion": "gemini-2",
            "responseId": "r1"
        }),
        json!({
            "candidates": [{ "index": 0, "content": { "role": "model", "parts": [{ "text": "lo" }] } }]
        }),
        json!({
            "candidates": [{
                "index": 0,
                "content": {
                    "parts": [{ "functionCall": { "name": "lookup", "args": { "q": 1 } } }]
                },
                "finishReason": "STOP"
            }],
            "usageMetadata": { "promptTokenCount": 3, "candidatesTokenCount": 2, "totalTokenCount": 5 }
        }),
    ];
    let aggregated = aggregate_log_stream_payloads(&payloads);
    let expected = json!({
        "candidates": [{
            "content": {
                "parts": [{
                    "functionCall": { "name": "lookup", "args": { "q": 1 } },
                    "text": "Hello"
                }],
                "role": "model"
            },
            "index": 0,
            "finishReason": "STOP"
        }],
        "usageMetadata": { "promptTokenCount": 3, "candidatesTokenCount": 2, "totalTokenCount": 5 },
        "modelVersion": "gemini-2",
        "responseId": "r1",
        "streamed_data": payloads
    });
    assert_json_eq(&Value::Object(aggregated), &expected);
}

#[test]
fn stream_aggregate_remaps_tool_calls_from_index_to_id_and_merges_later_deltas() {
    let payloads = vec![
        json!({
            "choices": [{
                "index": 0,
                "delta": { "tool_calls": [{ "index": 0, "function": { "name": "lookup", "arguments": "{\"q\":" } }] }
            }]
        }),
        json!({
            "choices": [{
                "index": 0,
                "delta": {
                    "tool_calls": [{
                        "index": 0,
                        "id": "call_1",
                        "type": "function",
                        "function": { "arguments": "1}" }
                    }]
                }
            }]
        }),
        json!({
            "choices": [{
                "index": 0,
                "delta": {
                    "tool_calls": [{ "index": 0, "function": { "arguments": "" } }]
                }
            }]
        }),
    ];
    let aggregated = aggregate_log_stream_payloads(&payloads);
    let expected = json!({
        "choices": [{
            "index": 0,
            "delta": {
                "tool_calls": [{
                    "index": 0,
                    "id": "call_1",
                    "type": "function",
                    "function": { "name": "lookup", "arguments": "{\"q\":1}" }
                }]
            }
        }],
        "streamed_data": payloads
    });
    assert_json_eq(&Value::Object(aggregated), &expected);
}

#[test]
fn stream_aggregate_falls_back_for_unknown_payloads() {
    let payloads = vec![json!({ "hello": "world" }), json!({ "foo": 1 })];
    let aggregated = aggregate_log_stream_payloads(&payloads);
    assert_eq!(aggregated.len(), 1);
    assert_eq!(
        aggregated.get("streamed_data"),
        Some(&Value::Array(payloads))
    );

    // 嵌套数组被展平参与聚合判断，但 streamed_data 保留原始结构。
    let nested = vec![json!([{ "hello": 1 }])];
    let aggregated = aggregate_log_stream_payloads(&nested);
    assert_eq!(aggregated.len(), 1);
    assert_eq!(aggregated.get("streamed_data"), Some(&Value::Array(nested)));

    // 未知载荷与已知协议混排时只跳过未知载荷。
    let mixed = vec![
        json!({ "hello": "world" }),
        json!({ "choices": [{ "index": 0, "delta": { "content": "hi" } }] }),
    ];
    let aggregated = aggregate_log_stream_payloads(&mixed);
    let expected = json!({
        "choices": [{ "index": 0, "delta": { "content": "hi" } }],
        "streamed_data": mixed
    });
    assert_json_eq(&Value::Object(aggregated), &expected);
}

#[test]
fn stream_aggregate_parsed_stream_json_does_not_reaggregate_complete_json() {
    // 完整非流式 JSON 原样返回。
    let complete = json!({
        "choices": [{ "message": { "content": "hi" }, "finish_reason": "stop" }]
    });
    assert_json_eq(&aggregate_parsed_stream_json(&complete), &complete);

    // 载荷数组：聚合后附带 streamed_data。
    let chunks = json!([
        { "choices": [{ "index": 0, "delta": { "content": "Hel" } }] },
        { "choices": [{ "index": 0, "delta": { "content": "lo" } }] }
    ]);
    let aggregated = aggregate_parsed_stream_json(&chunks);
    let expected = json!({
        "choices": [{ "index": 0, "delta": { "content": "Hello" } }],
        "streamed_data": chunks
    });
    assert_json_eq(&aggregated, &expected);
    // 幂等：已聚合对象再跑一次不变。
    assert_json_eq(&aggregate_parsed_stream_json(&aggregated), &expected);

    // 含 streamed_data 的对象：保留其它键并覆盖为最新聚合结果。
    let wrapped = json!({
        "streamed_data": [
            { "choices": [{ "index": 0, "delta": { "content": "hi" } }] },
            { "choices": [{ "index": 0, "delta": {}, "finish_reason": "stop" }] }
        ],
        "note": "keep"
    });
    let aggregated = aggregate_parsed_stream_json(&wrapped);
    let streamed = wrapped.get("streamed_data").unwrap().clone();
    let expected = json!({
        "choices": [{
            "index": 0,
            "delta": { "content": "hi" },
            "finish_reason": "stop"
        }],
        "note": "keep",
        "streamed_data": streamed
    });
    assert_json_eq(&aggregated, &expected);

    // 未知载荷数组/对象不包装、不改写。
    let unknown_array = json!([{ "hello": 1 }]);
    assert_json_eq(
        &aggregate_parsed_stream_json(&unknown_array),
        &unknown_array,
    );
    let unknown_wrapped = json!({ "streamed_data": [{ "hello": 1 }], "note": "keep" });
    assert_json_eq(
        &aggregate_parsed_stream_json(&unknown_wrapped),
        &unknown_wrapped,
    );
}

// ---------------------------------------------------------------------------
// L7 回归：多模态请求协议识别与 tool_calls 保留
// ---------------------------------------------------------------------------

#[test]
fn l7_openai_multimodal_request_with_leading_text_block_is_chat() {
    let root = json!({
        "model": "gpt-4o",
        "messages": [{
            "role": "user",
            "content": [
                { "type": "text", "text": "describe this" },
                { "type": "image_url", "image_url": { "url": "data:image/png;base64,xx" } }
            ]
        }]
    });
    assert_eq!(detect(root.clone()), "openai_chat");
    let preview = request_body_preview(&body_json(&root));
    assert_eq!(preview.format, "conversation");
    assert_eq!(preview.protocol, "openai_chat");
    let message = &preview.messages.as_ref().unwrap()[0];
    assert_eq!(message.content_parts.as_ref().unwrap().len(), 2);
}

#[test]
fn l7_openai_block_and_message_features_are_chat() {
    // Responses 风格的 input_text / input_image 块属于 OpenAI 特征。
    assert_eq!(
        detect(json!({
            "messages": [{
                "role": "user",
                "content": [
                    { "type": "text", "text": "x" },
                    { "type": "input_image", "image_url": "https://example.com/a.png" }
                ]
            }]
        })),
        "openai_chat"
    );
    assert_eq!(
        detect(json!({
            "messages": [{
                "role": "user",
                "content": [{ "type": "input_text", "text": "x" }]
            }]
        })),
        "openai_chat"
    );
    // 纯 text 块数组两种协议共用，按默认对话处理为 openai_chat（不是 anthropic）。
    assert_eq!(
        detect(json!({
            "messages": [{ "role": "user", "content": [{ "type": "text", "text": "hi" }] }]
        })),
        "openai_chat"
    );
    // 多模态首块 text + 后续 image_url 不再误判为 anthropic。
    assert_eq!(
        detect(json!({
            "messages": [{
                "role": "user",
                "content": [
                    { "type": "text", "text": "hi" },
                    { "type": "image_url", "image_url": { "url": "https://example.com/a.png" } }
                ]
            }]
        })),
        "openai_chat"
    );
}

#[test]
fn l7_openai_tool_calls_survive_in_conversation_view() {
    let preview = request_body_preview(&body_json(&json!({
        "messages": [
            {
                "role": "assistant",
                "content": [{ "type": "text", "text": "calling" }],
                "tool_calls": [{
                    "id": "call_1",
                    "function": { "name": "lookup", "arguments": "{\"q\":1}" }
                }]
            },
            {
                "role": "tool",
                "tool_call_id": "call_1",
                "name": "lookup",
                "content": "ok"
            }
        ]
    })));
    assert_eq!(preview.protocol, "openai_chat");
    let messages = preview.messages.as_ref().unwrap();
    let call = &messages[0].tool_calls.as_ref().unwrap()[0];
    assert_eq!(call.id.as_deref(), Some("call_1"));
    assert_eq!(call.name, "lookup");
    assert_eq!(call.arguments, "{\"q\":1}");
    assert_eq!(messages[1].tool_call_id.as_deref(), Some("call_1"));
}

#[test]
fn l7_anthropic_exclusive_blocks_still_detect_anthropic_without_openai_features() {
    // tool_use + tool_result（无 OpenAI 特征）。
    assert_eq!(
        detect(json!({
            "messages": [
                { "role": "assistant", "content": [{ "type": "tool_use", "id": "toolu_1", "name": "f", "input": {} }] },
                { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "toolu_1", "content": "ok" }] }
            ]
        })),
        "anthropic"
    );
    // thinking 块。
    assert_eq!(
        detect(json!({
            "messages": [{
                "role": "assistant",
                "content": [{ "type": "thinking", "thinking": "hidden" }, { "type": "text", "text": "answer" }]
            }]
        })),
        "anthropic"
    );
    // anthropic image block（与 OpenAI image_url 区分）。
    assert_eq!(
        detect(json!({
            "messages": [{
                "role": "user",
                "content": [{ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "xx" } }]
            }]
        })),
        "anthropic"
    );
}

#[test]
fn l2_responses_input_array_or_object_is_not_embeddings() {
    // 纯 input 字符串仍是 embeddings（D5 向量）。
    assert_eq!(
        detect(json!({ "input": "hello", "model": "m" })),
        "embeddings"
    );
    // embeddings 合法输入：字符串/数组字符串。
    assert_eq!(
        detect(json!({ "input": ["hello", "world"], "model": "m" })),
        "embeddings"
    );
    // Responses 的 input 对象数组（消息项）不能被判成 embeddings。
    assert_eq!(
        detect(json!({ "input": [{ "role": "user", "content": "hi" }] })),
        "openai_responses"
    );
    assert_eq!(
        detect(json!({ "input": { "text": "hi" } })),
        "openai_responses"
    );
    // 且 Responses 对话解析可用。
    let preview = request_body_preview(&body(r#"{"input":[{"role":"user","content":"hi"}]}"#));
    assert_eq!(preview.format, "conversation");
    assert_eq!(preview.protocol, "openai_responses");
    let message = &preview.messages.as_ref().unwrap()[0];
    assert_eq!(message.role, "user");
    assert_eq!(message.content, "hi");
}

// ---------------------------------------------------------------------------
// L3 回归：全文筛选缓存污染与过滤语义
// ---------------------------------------------------------------------------

#[test]
fn l3_filter_cache_empty_query_does_not_poison_later_queries() {
    let text = "Alpha\nbeta\nALPHA two";
    let mut cache = LogBodyCache::new(4);
    let view = cache.format("k", Some(&body(text)));
    assert_eq!(view.text, text);

    // 先空查询：全量返回且不写空 lower_lines。
    let all = cache.filter("k", "   ");
    assert!(all.matched);
    assert_eq!(all.lines, vec!["Alpha", "beta", "ALPHA two"]);
    assert_eq!(all.total_matched, 3);
    assert!(!all.capped);

    // 再非空查询：必须命中（修复前 lowerLines=[] 恒无匹配）。
    let hits = cache.filter("k", "alpha");
    assert!(hits.matched);
    assert_eq!(hits.lines, vec!["Alpha", "ALPHA two"]);
    assert_eq!(hits.total_matched, 2);
    assert!(!hits.capped);

    // 再空查询：仍全量。
    let all_again = cache.filter("k", "");
    assert!(all_again.matched);
    assert_eq!(all_again.lines.len(), 3);

    // 大小写不敏感 + 复用同一缓存多次不同查询。
    let upper = cache.filter("k", "ALPHA");
    assert_eq!(upper.lines, vec!["Alpha", "ALPHA two"]);
    let beta = cache.filter("k", "BETA");
    assert_eq!(beta.lines, vec!["beta"]);
    assert_eq!(beta.total_matched, 1);
    let miss = cache.filter("k", "zzz");
    assert!(!miss.matched);
    assert!(miss.lines.is_empty());
    assert_eq!(miss.total_matched, 0);
}

#[test]
fn l3_filter_cache_with_standalone_cache_and_non_json_text() {
    let text = "line one\nline TWO\nline three";
    let mut cache = LogBodyFilterCache::default();
    let all = filter_log_body_lines(text, "", Some(&mut cache));
    assert!(all.matched);
    assert_eq!(all.lines.len(), 3);
    // L3：空查询不写入空 lower_lines。
    assert!(cache.lower_lines.is_none());
    let hits = filter_log_body_lines(text, "two", Some(&mut cache));
    assert!(hits.matched);
    assert_eq!(hits.lines, vec!["line TWO"]);
    assert_eq!(cache.lower_lines.as_ref().unwrap().len(), 3);

    // 无缓存路径同样工作。
    let direct = filter_log_body_lines(text, "LINE", None);
    assert_eq!(direct.total_matched, 3);
    assert!(!direct.capped);
}

#[test]
fn l3_filter_caps_at_2000_lines_and_marks_capped() {
    let text = (0..2050)
        .map(|index| format!("needle {index}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut cache = LogBodyCache::new(2);
    cache.format("big", Some(&body(&text)));

    let empty = cache.filter("big", "");
    assert!(empty.matched);
    assert_eq!(empty.lines.len(), LOG_BODY_FILTER_LINE_CAP);
    assert_eq!(empty.total_matched, 2050);
    assert!(empty.capped);

    let hits = cache.filter("big", "needle");
    assert!(hits.matched);
    assert_eq!(hits.lines.len(), LOG_BODY_FILTER_LINE_CAP);
    assert_eq!(hits.total_matched, LOG_BODY_FILTER_LINE_CAP);
    assert!(hits.capped);

    // 过滤结果仍可复用于后续查询。
    let later = cache.filter("big", "needle 2049");
    assert_eq!(later.lines, vec!["needle 2049"]);
    assert_eq!(later.total_matched, 1);
    assert!(!later.capped);
}

#[test]
fn l3_filter_json_body_lines_after_full_content_view() {
    // 「查看完整内容」后走非 JSON/原文文本筛选也能命中。
    let body =
        body_json(&json!({ "model": "m", "messages": [{ "role": "user", "content": "hi" }] }));
    let mut cache = LogBodyCache::new(2);
    cache.format("json", Some(&body));
    let empty = cache.filter("json", "");
    assert!(empty.matched);
    let hits = cache.filter("json", "\"model\"");
    assert!(hits.matched);
    assert!(hits.lines.iter().any(|line| line.contains("\"model\"")));
}

// ---------------------------------------------------------------------------
// body_core：路径寻址、节点描述、展开、字符串读取与 LRU 缓存
// ---------------------------------------------------------------------------

#[test]
fn json_child_path_matches_encode_uri_component_semantics() {
    assert_eq!(json_child_path("$", "a/b"), "$/a%2Fb");
    assert_eq!(json_child_path("$", "a b"), "$/a%20b");
    assert_eq!(json_child_path("$", "中文"), "$/%E4%B8%AD%E6%96%87");
    assert_eq!(json_child_path("$", "%"), "$/%25");
    assert_eq!(json_child_path("$", "-_.!~*'()"), "$/-_.!~*'()");
    assert_eq!(json_child_path("$", "a+b&=?#"), "$/a%2Bb%26%3D%3F%23");
    assert_eq!(json_child_path("$/a%20b", "c"), "$/a%20b/c");
}

#[test]
fn children_batch_resolves_encoded_paths_and_limits_entries() {
    let value = json!({
        "a/b": { "x y": "v", "中文": 3 },
        "list": [10, 20, 30]
    });
    let root_batch = children_batch_at(&value, "$", 80);
    assert_eq!(root_batch.total, 2);
    assert!(!root_batch.has_more);
    assert_eq!(root_batch.entries[0].key, "a/b");
    assert_eq!(root_batch.entries[0].path, "$/a%2Fb");
    assert_eq!(root_batch.entries[0].kind, "key");
    assert!(root_batch.entries[0].container.is_some());

    // 编码路径能被反解回原键。
    let slash_path = json_child_path("$", "a/b");
    let nested = children_batch_at(&value, &slash_path, 80);
    assert_eq!(nested.total, 2);
    assert_eq!(nested.entries[0].key, "x y");
    assert_eq!(nested.entries[0].path, format!("{slash_path}/x%20y"));
    assert_eq!(
        string_at(&value, &json_child_path(&slash_path, "中文")).display,
        "3"
    );
    assert_eq!(
        string_at(&value, &json_child_path(&slash_path, "x y")).display,
        "\"v\""
    );

    // 数组索引路径与 limit 截断。
    let list_batch = children_batch_at(&value, "$/list", 2);
    assert_eq!(list_batch.total, 3);
    assert!(list_batch.has_more);
    assert_eq!(list_batch.entries.len(), 2);
    assert_eq!(list_batch.entries[0].kind, "index");
    assert_eq!(list_batch.entries[0].path, "$/list/0");
    // 非容器/缺失路径返回空批次。
    assert_eq!(children_batch_at(&value, "$/missing", 80).total, 0);
    assert_eq!(children_batch_at(&value, "$/list/0", 80).total, 0);
}

#[test]
fn describe_value_summaries_and_primitive_truncation() {
    let array = describe_value(&json!([1, 2, 3]));
    let container = array.container.unwrap();
    assert!(container.array);
    assert_eq!(container.count, 3);
    assert_eq!(container.summary, "Array(3)");
    assert!(array.primitive.is_none());

    let object = describe_value(&json!({ "a": 1, "b": 2 }));
    let container = object.container.unwrap();
    assert!(!container.array);
    assert_eq!(container.count, 2);
    assert_eq!(container.summary, "Object(2)");

    // 超过 80 个条目显示 Object(80+)。
    let mut large = serde_json::Map::new();
    for index in 0..81 {
        large.insert(index.to_string(), json!(index));
    }
    let large_desc = describe_value(&Value::Object(large));
    let container = large_desc.container.unwrap();
    assert_eq!(container.count, 81);
    assert_eq!(container.summary, "Object(80+)");

    let string_desc = describe_value(&json!("hi"));
    let primitive = string_desc.primitive.unwrap();
    assert_eq!(primitive.kind, "string");
    assert_eq!(primitive.display, "\"hi\"");
    assert!(!primitive.truncated);
    assert_eq!(primitive.full_length, 4);

    let long = "a".repeat(250);
    let long_desc = describe_value(&json!(long));
    let primitive = long_desc.primitive.unwrap();
    assert!(primitive.truncated);
    assert_eq!(primitive.display.len(), LOG_BODY_LONG_STRING_LIMIT);
    assert_eq!(primitive.full_length, 252);

    assert_eq!(describe_value(&json!(1)).primitive.unwrap().kind, "number");
    assert_eq!(
        describe_value(&json!(1.5)).primitive.unwrap().display,
        "1.5"
    );
    assert_eq!(describe_value(&json!(2.0)).primitive.unwrap().display, "2");
    assert_eq!(
        describe_value(&json!(true)).primitive.unwrap().kind,
        "boolean"
    );
    assert_eq!(describe_value(&json!(null)).primitive.unwrap().kind, "null");
}

#[test]
fn string_at_truncates_over_one_mebibyte_and_handles_non_strings() {
    let long = "a".repeat(LOG_BODY_FULL_STRING_CAP + 8);
    let value = json!({ "long": long, "n": 12, "b": false, "obj": {} });
    let result = string_at(&value, "$/long");
    assert!(result.truncated);
    assert!(result.display.ends_with('…'));
    // display 为截断后的 JSON 串（含开头引号）+ 省略号。
    assert_eq!(result.display.chars().count(), LOG_BODY_FULL_STRING_CAP + 1);
    assert!(!string_at(&value, "$/n").truncated);
    assert_eq!(string_at(&value, "$/n").display, "12");
    assert_eq!(string_at(&value, "$/b").display, "false");
    assert_eq!(string_at(&value, "$/missing").display, "undefined");
    assert_eq!(string_at(&value, "$/obj").display, "[object Object]");
}

#[test]
fn expand_all_paths_walks_containers_depth_first_with_cap() {
    let value = json!({
        "a": { "b": [1, 2] },
        "c": [ { "d": 3 } ]
    });
    let expanded = expand_all_paths(&value, 80, LOG_BODY_EXPAND_ALL_CONTAINER_CAP);
    // 栈式 DFS：根 → 最后入栈的子容器先展开。
    assert_eq!(expanded.container_paths[0], "$");
    assert!(expanded.container_paths.contains(&"$/a".to_owned()));
    assert!(expanded.container_paths.contains(&"$/a/b".to_owned()));
    assert!(expanded.container_paths.contains(&"$/c".to_owned()));
    assert!(expanded.container_paths.contains(&"$/c/0".to_owned()));
    assert_eq!(expanded.container_paths.len(), 5);
    assert_eq!(expanded.batches.get("$").unwrap().total, 2);
    assert_eq!(expanded.batches.get("$/a/b").unwrap().total, 2);

    let capped = expand_all_paths(&value, 80, 2);
    assert_eq!(capped.container_paths.len(), 2);
    assert_eq!(capped.container_paths[0], "$");

    // 非容器输入：空结果。
    let none = expand_all_paths(&json!("plain"), 80, 2000);
    assert!(none.container_paths.is_empty());
    assert!(none.batches.is_empty());
}

#[test]
fn create_log_body_view_computes_initial_expansion() {
    let small = create_log_body_view(Some(&body_json(&json!({
        "model": "m",
        "messages": [{ "role": "user", "content": "hi" }]
    }))));
    assert!(small.initial_expanded);
    assert!(small.root.is_some());
    assert!(small.json.is_some());

    // 条目数超过 400 → 不自动展开。
    let big_entries: Vec<Value> = (0..401).map(|index| json!(index)).collect();
    let big = create_log_body_view(Some(&body_json(&Value::Array(big_entries))));
    assert!(!big.initial_expanded);
    assert_eq!(big.root.unwrap().container.unwrap().summary, "Array(401)");

    let plain = create_log_body_view(Some(&body("just plain text")));
    assert!(!plain.initial_expanded);
    assert!(plain.root.is_none());
    assert!(plain.json.is_none());

    let empty = create_log_body_view(None);
    assert!(!empty.initial_expanded);
    assert_eq!(empty.text, "No body");
}

#[test]
fn log_body_cache_is_lru_and_forget_clears_entry() {
    let mut cache = LogBodyCache::new(2);
    cache.format("a", Some(&body_json(&json!({ "name": "a" }))));
    cache.format("b", Some(&body_json(&json!({ "name": "b" }))));
    // 访问 a 提升为最近使用，随后 c 应淘汰 b。
    let view_a = cache.format("a", Some(&body_json(&json!({ "name": "ignored" }))));
    assert_eq!(view_a.json.as_ref().unwrap()["name"], "a");
    cache.format("c", Some(&body_json(&json!({ "name": "c" }))));

    assert_eq!(cache.children("b", "$").total, 0);
    assert_eq!(cache.children("a", "$").total, 1);
    assert_eq!(cache.children("c", "$").total, 1);
    assert!(cache.string_at("missing", "$/name").display.is_empty());
    assert!(cache.expand_all("missing").container_paths.is_empty());
    assert!(!cache.filter("missing", "x").matched);

    cache.forget("a");
    assert_eq!(cache.children("a", "$").total, 0);
}

#[test]
fn log_body_cache_children_limit_supports_load_more_batches() {
    // U7：已展开 k 批后按 (k + 1) * 80 累计取子项，供「加载更多」续载。
    let items: Vec<Value> = (0..200).map(|i| json!(i)).collect();
    let mut cache = LogBodyCache::new(2);
    cache.format("k", Some(&body_json(&json!({ "items": items }))));
    let first = cache.children("k", "$/items");
    assert_eq!(first.entries.len(), LOG_BODY_CHILD_ENTRY_LIMIT);
    assert!(first.has_more);
    assert_eq!(first.total, 200);
    let second = cache.children_limit("k", "$/items", LOG_BODY_CHILD_ENTRY_LIMIT * 2);
    assert_eq!(second.entries.len(), 160);
    assert!(second.has_more);
    let third = cache.children_limit("k", "$/items", LOG_BODY_CHILD_ENTRY_LIMIT * 3);
    assert_eq!(third.entries.len(), 200);
    assert!(!third.has_more);
    assert_eq!(third.entries[199].key, "199");
}
