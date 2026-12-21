//! 流式 SSE 载荷聚合（移植 `pages/home/shared/logs/stream-aggregate.ts`）。
//!
//! 忠实移植四协议聚合（OpenAI chat / OpenAI Responses / Anthropic / Gemini）、
//! 工具调用重映射、usage 合并与未知载荷回落。JS 对象键的插入顺序对输出
//! JSON 键序有影响，这里统一按 TS 赋值顺序插入 `serde_json::Map`（保留插入序）。

use std::collections::HashMap;

use serde_json::{Map, Value};

use crate::common::string_value;

use super::format::js_number_string;
use super::partial_json::parse_log_json;

mod anthropic;
mod common;
mod gemini;
mod openai_chat;
mod openai_responses;

use anthropic::*;
use common::*;
use gemini::*;
use openai_chat::*;
use openai_responses::*;

type Record = Map<String, Value>;

const OPENAI_DELTA_TEXT_FIELDS: [&str; 8] = [
    "content",
    "output_text",
    "reasoning",
    "reasoning_content",
    "reasoning_text",
    "refusal",
    "text",
    "thinking",
];

/// `aggregateLogStreamPayloads`：聚合 SSE 载荷，并保留原始 `streamed_data`。
pub fn aggregate_log_stream_payloads(payloads: &[Value]) -> Record {
    let normalized_payloads = flatten_stream_payloads(payloads);
    let mut result = aggregate_known_stream_payloads(&normalized_payloads).unwrap_or_default();
    result.insert("streamed_data".to_owned(), Value::Array(payloads.to_vec()));
    result
}

/// `aggregateParsedStreamJson`：对已解析的 JSON 做一次流聚合（幂等安全：
/// 已聚合/非流式对象不再二次聚合）。
pub fn aggregate_parsed_stream_json(value: &Value) -> Value {
    if let Value::Array(items) = value {
        if let Some(aggregated) = aggregate_known_stream_payloads(&flatten_stream_payloads(items)) {
            let mut result = aggregated;
            result.insert("streamed_data".to_owned(), value.clone());
            return Value::Object(result);
        }
        return value.clone();
    }

    let Some(record) = value.as_object() else {
        return value.clone();
    };
    let Some(streamed_data) = record
        .get("streamed_data")
        .filter(|item| item.is_array())
        .cloned()
    else {
        return value.clone();
    };
    let streamed_items = streamed_data.as_array().map(Vec::as_slice).unwrap_or(&[]);
    let Some(aggregated) =
        aggregate_known_stream_payloads(&flatten_stream_payloads(streamed_items))
    else {
        return value.clone();
    };

    let mut result = aggregated;
    for (key, item) in record {
        if key == "streamed_data" {
            continue;
        }
        result.insert(key.clone(), item.clone());
    }
    result.insert("streamed_data".to_owned(), streamed_data);
    Value::Object(result)
}

fn aggregate_known_stream_payloads(payloads: &[Value]) -> Option<Record> {
    aggregate_openai_stream_payloads(payloads)
        .or_else(|| aggregate_openai_responses_stream_payloads(payloads))
        .or_else(|| aggregate_anthropic_stream_payloads(payloads))
        .or_else(|| aggregate_gemini_stream_payloads(payloads))
}

fn flatten_stream_payloads(payloads: &[Value]) -> Vec<Value> {
    let mut flattened = Vec::new();
    for payload in payloads {
        if let Value::Array(items) = payload {
            flattened.extend(flatten_stream_payloads(items));
        } else {
            flattened.push(payload.clone());
        }
    }
    flattened
}
