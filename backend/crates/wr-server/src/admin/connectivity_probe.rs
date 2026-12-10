//! 连通性探针引擎(方案 #14 R5.3;镜像 Python
//! `interfaces/http/handlers/connectivity_probe.py` 全文)。
//!
//! 两个 RPC 面共用本模块:
//! - [`check_connectivity`] ← `checkProviderConnectivity`:对每个
//!   (candidate × protocol × model) 发一次真实 `max_tokens=256` chat
//!   请求(与网关转发同款协议转换器),前 4 重判定门全过才判 supported;
//!   第 5 重(模型名回显)自 2026-12-01 起只产警告,不再判不可用;
//! - [`probe_candidates`] ← `probeProviderCandidates`:GET
//!   `/v1/models` 抽取模型列表,跨候选合并 capabilities 并选最优候选。
//!
//! HTTP 语义对齐 httpx:`Timeout(15.0, connect=10.0)` → reqwest 总超时
//! 15s + connect 10s;`trust_env=False` → 显式 no_proxy,再按
//! `resolve_proxy_decision` 的显式决策覆盖(custom/system)。
//!
//! 方案 20260906_01 §4.6:探针载荷可带 `proxy: {mode, presetId}` 表达
//! 供应商级覆盖(载荷无 providerId,草稿阶段也要能测);缺省回落全局默认。

use std::time::{Duration, Instant};

use futures_util::StreamExt;
use serde_json::{Map, Value, json};

use wr_domain::protocol as protocol_convert;
use wr_domain::provider::endpoint_wire;
use wr_domain::provider::{
    EndpointSource, Provider, ProviderProtocol, ProviderProxyOverride, SelectedEndpoint, UrlMode,
};
use wr_domain::python_semantics::{py_bool, py_str};
use wr_infra::proxy::{
    ProxyDecision, ProxyPreset, describe_proxy_source, resolve_proxy_decision_with_override,
};

/// 代理配置 map 上传递供应商级覆盖的保留键(见 [`with_payload_override`])。
/// 全局 `proxy` 段不会有这个键,故不与既有字段冲突。
const PROXY_OVERRIDE_KEY: &str = "providerProxyOverride";

/// 探针输出 token 上限(必须给推理模型留出可见输出预算;与 UI 文案一致)。
pub const PROBE_MAX_TOKENS: i64 = 256;

/// 探针提示词(请模型自证身份,使响应回显 `model` 字段有意义)。
pub const PROBE_PROMPT: &str = "Respond with the single word: ok";

/// 总超时(镜像 `httpx.Timeout(15.0, connect=10.0)` 的总时长)。
const PROBE_TOTAL_TIMEOUT: Duration = Duration::from_secs(15);
/// 连接超时。
const PROBE_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// 候选探测并发上限(镜像 `asyncio.Semaphore(6)`;`buffered` 保序)。
const PROBE_CONCURRENCY: usize = 6;
/// 决策端点共享同一凭据池,固定并发上限避免瞬时压力。
const DECISION_PROBE_CONCURRENCY: usize = 3;

/// 前端 API format → 网关存储的粗粒度 family。
fn frontend_protocol_family(frontend: &str) -> Option<&'static str> {
    match frontend {
        "openai_chat_completions" | "openai_chat" | "openai" | "openai_responses" => Some("openai"),
        "anthropic_messages" | "anthropic" => Some("anthropic"),
        "gemini_generate_content" | "gemini_interactions" | "gemini" => Some("gemini"),
        _ => None,
    }
}

/// 前端 API format → 协议转换器的 client protocol。
fn frontend_protocol_client(frontend: &str) -> Option<&'static str> {
    match frontend {
        "openai_chat_completions" | "openai_chat" | "openai" => Some("openai"),
        "openai_responses" => Some("openai_responses"),
        "anthropic_messages" | "anthropic" => Some("anthropic"),
        "gemini_generate_content" | "gemini" => Some("gemini"),
        "gemini_interactions" => Some("gemini_interactions"),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Python 迭代语义辅助(`x or []` 后直接 for 迭代)
// ---------------------------------------------------------------------------

/// 镜像 `for item in (payload.get(k) or [])`:falsy → 空表;可迭代 →
/// 元素序列(数组→元素、对象→键、字符串→字符);标量 truthy →
/// TypeError(镜像为 Err,调用方落 500)。
fn py_iter(value: Option<&Value>) -> Result<Vec<Value>, String> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    if !py_bool(value) {
        return Ok(Vec::new());
    }
    match value {
        Value::Array(items) => Ok(items.clone()),
        Value::Object(map) => Ok(map.keys().map(|k| Value::String(k.clone())).collect()),
        Value::String(s) => Ok(s.chars().map(|c| Value::String(c.to_string())).collect()),
        other => Err(format!("'{other}' object is not iterable")),
    }
}

/// `payload.get("apiKey") or payload.get("api_key") or ""` → str → strip。
fn pick_api_key(payload: &Map<String, Value>) -> String {
    for key in ["apiKey", "api_key"] {
        let value = payload.get(key);
        if let Some(value) = value
            && py_bool(value)
            && let Some(text) = py_str(value)
        {
            return text.trim().to_owned();
        }
    }
    String::new()
}

/// `[str(item) for item in seq if str(item).strip()]`。
fn str_list(items: Vec<Value>) -> Vec<String> {
    items
        .into_iter()
        .filter_map(|item| {
            py_str(&item)
                .map(|text| text.trim().to_owned())
                .filter(|t| !t.is_empty())
        })
        .collect()
}

// ---------------------------------------------------------------------------
// 端点后缀剥离(镜像 protocol_convert.strip_endpoint_suffix / probe_endpoint)
// ---------------------------------------------------------------------------

/// (suffix, replacement) — 最长者在前,`/v1/chat/completions` 优先于
/// `/chat/completions`;replacement 保留版本段避免重建 `/v1/models` 时重复。
const ENDPOINT_SUFFIX_STRIP_RULES: &[(&str, &str)] = &[
    ("/v1/chat/completions", "/v1"),
    ("/chat/completions", ""),
    ("/v1/responses", "/v1"),
    ("/responses", ""),
    ("/v1/messages", "/v1"),
    ("/messages", ""),
    ("/v1beta/interactions", "/v1beta"),
    ("/v1/interactions", "/v1"),
    ("/interactions", ""),
    ("/v1/embeddings", "/v1"),
    ("/embeddings", ""),
    ("/v1/models", "/v1"),
    ("/models", ""),
    ("/v1beta/models", "/v1beta"),
];

/// 剥掉 base_url 尾部的已知上游端点路径,便于重建 `/v1/models`
/// (DeepSeek 例:`https://api.deepseek.com/chat/completions` →
/// `https://api.deepseek.com`)。
pub fn strip_endpoint_suffix(base_url: &str) -> String {
    let base = base_url.trim_end_matches('/');
    for (suffix, replacement) in ENDPOINT_SUFFIX_STRIP_RULES {
        if base.len() >= suffix.len()
            && base[base.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
        {
            let stripped = format!("{}{}", &base[..base.len() - suffix.len()], replacement);
            return stripped.trim_end_matches('/').to_owned();
        }
    }
    base.to_owned()
}

/// `probe_endpoint`:strip 后 base 以 `/v1` 结尾 → `/models`,否则
/// `/v1/models`(REST `POST /api/v1/providers/probe` 用)。
pub fn probe_endpoint(provider: &Provider) -> String {
    let base = strip_endpoint_suffix(&provider.base_url);
    if base.ends_with("/v1") {
        format!("{base}/models")
    } else {
        format!("{base}/v1/models")
    }
}

// ---------------------------------------------------------------------------
// HTTP 客户端(探针专用:总超时 15s + connect 10s,无连接池缓存)
// ---------------------------------------------------------------------------

pub(crate) fn probe_client(proxy: &ProxyDecision) -> reqwest::Client {
    let mut builder = reqwest::Client::builder()
        .timeout(PROBE_TOTAL_TIMEOUT)
        .connect_timeout(PROBE_CONNECT_TIMEOUT)
        .redirect(reqwest::redirect::Policy::limited(20));
    builder = match proxy {
        ProxyDecision::Direct => builder.no_proxy(),
        ProxyDecision::Url(url) => match reqwest::Proxy::all(url) {
            Ok(proxy) => builder.proxy(proxy),
            Err(_) => builder.no_proxy(),
        },
    };
    builder.build().unwrap_or_else(|_| reqwest::Client::new())
}

/// 每任务解析代理决策(`resolve_proxy_kwargs_for_url` 的 Rust 镜像 +
/// 方案 20260906_01 的供应商级覆盖;proxy_config=None → Python 传
/// proxy_kwargs=None → trust_env=False 直连,与
/// resolve_proxy_decision(None-config) 的 Direct 同值)。
/// 探针与测速共用(见 [`with_payload_override`])。
pub(crate) fn probe_proxy_decision(
    proxy_config: Option<&Map<String, Value>>,
    url: &str,
) -> ProxyDecision {
    let provider_override = ProviderProxyOverride::from_value(
        proxy_config.and_then(|config| config.get(PROXY_OVERRIDE_KEY)),
    );
    resolve_proxy_decision_with_override(proxy_config, provider_override.as_ref(), url)
}

/// 探针用的代理来源标签(方案 §4.6:让用户确认「测的就是将来的走法」)。
pub(crate) fn probe_proxy_label(proxy_config: Option<&Map<String, Value>>, url: &str) -> String {
    let decision = probe_proxy_decision(proxy_config, url);
    describe_proxy_source(proxy_config, &decision)
}

/// 把探针载荷里的 `proxy` 覆盖并入代理配置(方案 §4.6 / 决策 #9)。
///
/// 探针载荷没有 providerId(草稿阶段——新增供应商尚未保存——也要能探测),
/// 所以供应商级代理只能由前端**显式随载荷传**;缺省时原样返回全局配置
/// (= 回落全局默认,向后兼容)。覆盖挂在 [`PROXY_OVERRIDE_KEY`] 保留键上,
/// 并发任务仍只需克隆一个 Arc。
pub(crate) fn with_payload_override(
    proxy_config: Option<&Map<String, Value>>,
    payload: &Map<String, Value>,
) -> Option<Map<String, Value>> {
    let Some(override_value) = payload.get("proxy").filter(|value| value.is_object()) else {
        return proxy_config.cloned();
    };
    let mut merged = proxy_config.cloned().unwrap_or_default();
    merged.insert(PROXY_OVERRIDE_KEY.to_owned(), override_value.clone());
    Some(merged)
}

fn duration_ms(started: Instant) -> f64 {
    (started.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0
}

// ---------------------------------------------------------------------------
// GET 模型列表探针(_probe_candidate)
// ---------------------------------------------------------------------------

/// GET 候选的模型列表端点;返回
/// `{"ok","status","duration_ms","models","message"}`(snake_case 原文)。
pub async fn probe_candidate(
    candidate: &Value,
    api_key: &str,
    proxy_config: Option<&Map<String, Value>>,
) -> Result<Value, String> {
    let Some(map) = candidate.as_object() else {
        // Python: candidate.get(...) → AttributeError → RPC 500。
        return Err("'candidate' object has no attribute 'get'".to_owned());
    };
    // 探针载荷契约使用 `baseUrl`(前端 fetchProviderModels 同键);这不是
    // 配置文件的 provider 记录,不套用 `api_base_url` 最新配置键。
    let base_raw = ["baseUrl", "base_url"]
        .iter()
        .find_map(|key| map.get(*key).filter(|v| py_bool(v)).and_then(py_str))
        .unwrap_or_default();
    let base_url = strip_endpoint_suffix(&base_raw);
    if base_url.is_empty() {
        return Ok(json!({
            "ok": false, "status": Value::Null, "duration_ms": 0.0,
            "models": [], "message": "No base URL.",
        }));
    }
    let mut urls_to_try: Vec<String> = Vec::new();
    if base_url.ends_with("/v1") {
        urls_to_try.push(format!("{base_url}/models"));
    } else {
        urls_to_try.push(format!("{base_url}/v1/models"));
        urls_to_try.push(format!("{base_url}/models"));
    }
    let mut headers = vec![("accept".to_owned(), "application/json".to_owned())];
    if !api_key.is_empty() {
        headers.push(("authorization".to_owned(), format!("Bearer {api_key}")));
    }

    let started = Instant::now();
    let client = probe_client(&probe_proxy_decision(proxy_config, &base_url));
    let mut models_found: Vec<Value> = Vec::new();
    let mut ok = false;
    // `status: int | None`:尚未收到任何响应时为 null。
    let mut status: Option<i64> = None;
    let mut message = "Endpoint unreachable.".to_owned();

    for url in urls_to_try {
        let request = client
            .get(&url)
            .header("accept", "application/json")
            .header("authorization", format!("Bearer {api_key}"));
        // Python:except (httpx.HTTPError, ValueError) → continue。
        let response = match request.send().await {
            Ok(response) => response,
            Err(_) => continue,
        };
        let code = i64::from(response.status().as_u16());
        status = Some(code);
        if code < 400 {
            ok = true;
            message = "Endpoint responded successfully.".to_owned();
            // resp.json() 失败(或 data 非 dict 的 .get AttributeError)在
            // Python 里被同一 except 捕获 → continue(ok/message 已置位)。
            let body_text = response.text().await.unwrap_or_default();
            let parsed: Result<Value, _> = serde_json::from_str(&body_text);
            let data = match parsed {
                Ok(data) => data,
                Err(_) => continue,
            };
            if let Some(items) = extract_model_items(&data) {
                models_found.extend(items);
                break;
            }
            // `data.get(...)` AttributeError(data 非对象)→ continue。
            continue;
        }
        message = format!("Endpoint returned HTTP {code}.");
    }
    Ok(json!({
        "ok": ok,
        "status": status.map(|s| json!(s)).unwrap_or(Value::Null),
        "duration_ms": duration_ms(started),
        "models": models_found,
        "message": message,
        // 20260906_01 §4.6:本次探测实际走的出口(凭据已掩码)。
        "proxy": probe_proxy_label(proxy_config, &base_url),
    }))
}

/// `items = data.get("data") or data.get("models") or []` 后的逐项抽取:
/// str 直收;dict 取 `id|model|name`(truthy 才收);Python `or` 链的
/// 穿透语义按 py_bool 处理。返回 None 表示 data 非 dict(镜像
/// AttributeError 路径)。
fn extract_model_items(data: &Value) -> Option<Vec<Value>> {
    let map = data.as_object()?;
    let items = ["data", "models"]
        .iter()
        .find_map(|key| map.get(*key).filter(|v| py_bool(v)).cloned());
    let items = items.unwrap_or(Value::Array(Vec::new()));
    match items {
        Value::Array(list) => {
            let mut found = Vec::new();
            for item in list {
                match &item {
                    Value::String(s) => found.push(Value::String(s.clone())),
                    Value::Object(_) => {
                        let m = ["id", "model", "name"]
                            .iter()
                            .find_map(|key| item.get(*key).filter(|v| py_bool(v)).and_then(py_str))
                            .unwrap_or_default();
                        if !m.is_empty() {
                            found.push(Value::String(m));
                        }
                    }
                    _ => {}
                }
            }
            Some(found)
        }
        // dict → 迭代键;str → 迭代字符(Python for 语义)。
        Value::Object(map) => Some(map.keys().map(|k| Value::String(k.clone())).collect()),
        Value::String(s) => Some(s.chars().map(|c| Value::String(c.to_string())).collect()),
        // 数值等不可迭代 → TypeError → except → continue(ok/message 已置位)。
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// 实探一次 chat(_probe_model_protocol)
// ---------------------------------------------------------------------------

/// `max_tokens=PROBE_MAX_TOKENS` 的最小请求体(client protocol 形态)。
///
/// Responses 显式带 `stream: false`:探针读的是非流式响应,而省略该字段
/// 时部分上游(agnes)会按流式处理并回 500 `bad_response_body`——
/// 「invalid character 'd' looking for beginning of value」(SSE 正文当
/// JSON 解析),使原生 Responses 供应商恒判不可用(2026-10-13 实测)。
fn probe_body(client_protocol: &str, model: &str) -> Value {
    if client_protocol == "openai_responses" {
        json!({
            "model": model,
            "input": PROBE_PROMPT,
            "max_output_tokens": PROBE_MAX_TOKENS,
            "stream": false,
        })
    } else if client_protocol == endpoint_wire::GEMINI_INTERACTIONS {
        // Interactions 最小探针必须显式关闭流式与存储，避免误触 SSE 或持久化。
        json!({
            "model": model,
            "input": PROBE_PROMPT,
            "stream": false,
            "store": false,
        })
    } else if client_protocol == "gemini" {
        // Gemini 原生非流式请求;流式由 URL action 区分,不在 body 写 stream。
        json!({
            "contents": [{"role": "user", "parts": [{"text": PROBE_PROMPT}]}],
            "generationConfig": {"maxOutputTokens": PROBE_MAX_TOKENS},
        })
    } else {
        json!({
            "model": model,
            "messages": [{"role": "user", "content": PROBE_PROMPT}],
            "max_tokens": PROBE_MAX_TOKENS,
        })
    }
}

/// 输出文本抽取(`_response_output_text`;三种响应形态)。
pub(crate) fn response_output_text(client_protocol: &str, data: &Value) -> String {
    let Some(map) = data.as_object() else {
        return String::new();
    };
    let first_text = |value: &Value| -> String {
        match value {
            Value::String(s) => s.trim().to_owned(),
            Value::Array(items) => {
                for item in items {
                    match item {
                        Value::Object(inner) => {
                            if let Some(text) = inner.get("text").and_then(Value::as_str)
                                && !text.trim().is_empty()
                            {
                                return text.trim().to_owned();
                            }
                        }
                        Value::String(s) if !s.trim().is_empty() => {
                            return s.trim().to_owned();
                        }
                        _ => {}
                    }
                }
                String::new()
            }
            _ => String::new(),
        }
    };
    if client_protocol == endpoint_wire::GEMINI_INTERACTIONS {
        // 原生 Interactions 可给聚合文本，也可只给 steps；思考文本同样证明
        // 模型已实际执行，但空白文本不算有效输出。
        if let Some(text) = map.get("output_text").and_then(Value::as_str)
            && !text.trim().is_empty()
        {
            return text.trim().to_owned();
        }
        for step in map
            .get("steps")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            for key in ["content", "text", "thought"] {
                let text = step.get(key).map(first_text).unwrap_or_default();
                if !text.is_empty() {
                    return text;
                }
            }
        }
        return String::new();
    }
    if client_protocol == "openai_responses" {
        if let Some(output) = map.get("output").and_then(Value::as_array) {
            for item in output {
                if let Some(inner) = item.as_object()
                    && let Some(content) = inner.get("content")
                {
                    let text = first_text(content);
                    if !text.is_empty() {
                        return text;
                    }
                }
            }
        }
        return String::new();
    }
    if client_protocol == "anthropic" {
        return map.get("content").map(first_text).unwrap_or_default();
    }
    if client_protocol == "gemini" {
        for candidate in map
            .get("candidates")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(parts) = candidate
                .get("content")
                .and_then(|content| content.get("parts"))
                .and_then(Value::as_array)
            {
                let text = parts
                    .iter()
                    .filter_map(|part| part.get("text").and_then(Value::as_str))
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                    .collect::<Vec<_>>()
                    .join("");
                if !text.is_empty() {
                    return text;
                }
            }
        }
        return String::new();
    }
    // OpenAI chat completions(及其它默认 OpenAI 形态)。
    if let Some(choices) = map.get("choices").and_then(Value::as_array) {
        for choice in choices {
            let Some(choice) = choice.as_object() else {
                continue;
            };
            if let Some(message) = choice.get("message").and_then(Value::as_object)
                && let Some(content) = message.get("content")
            {
                let text = first_text(content);
                if !text.is_empty() {
                    return text;
                }
            }
            let text = choice.get("text").map(first_text).unwrap_or_default();
            if !text.is_empty() {
                return text;
            }
        }
    }
    String::new()
}

/// Interactions 非流式成功必须同时满足 id、终态与输出形状；非 completed
/// 的合法状态（含 requires_action/requires_continuation）不能算探针成功。
fn interactions_response_error(data: &Value) -> Option<String> {
    let Some(map) = data.as_object() else {
        return Some("Upstream returned an invalid JSON response.".to_owned());
    };
    if map
        .get("id")
        .and_then(Value::as_str)
        .is_none_or(|id| id.trim().is_empty())
    {
        return Some("Upstream returned an invalid Interactions id.".to_owned());
    }
    let status = map
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or_default();
    match status {
        "completed" => {}
        "queued"
        | "in_progress"
        | "requires_action"
        | "requires_continuation"
        | "cancelled"
        | "incomplete"
        | "failed"
        | "budget_exceeded" => {
            return Some(format!(
                "Upstream Interactions status is '{status}', not 'completed'."
            ));
        }
        _ => {
            return Some(format!(
                "Upstream returned an unknown Interactions status '{status}'."
            ));
        }
    }
    None
}

/// `_response_has_error`:OpenAI `{"error": {...}}` 或裸 `{"error": "..."}`。
fn response_has_error(data: &Value) -> bool {
    data.as_object()
        .and_then(|map| map.get("error"))
        .is_some_and(|err| err.is_object() || err.is_string())
}

/// `_response_has_usage`:usage 为 dict 且 total_tokens>0,或各协议计数任一 >0。
fn response_has_usage(data: &Value) -> bool {
    let Some(usage) = data
        .as_object()
        .and_then(|m| {
            m.get("usage")
                .filter(|value| value.is_object())
                .or_else(|| m.get("usageMetadata").filter(|value| value.is_object()))
        })
        .and_then(Value::as_object)
    else {
        return false;
    };
    if usage
        .get("total_tokens")
        .or_else(|| usage.get("totalTokenCount"))
        .and_then(Value::as_f64)
        .is_some_and(|total| total > 0.0)
    {
        return true;
    }
    for key in [
        "input_tokens",
        "output_tokens",
        "total_input_tokens",
        "total_output_tokens",
        "total_thought_tokens",
        "total_cached_tokens",
        "prompt_tokens",
        "completion_tokens",
        "promptTokenCount",
        "candidatesTokenCount",
        "totalTokenCount",
    ] {
        if usage
            .get(key)
            .and_then(Value::as_f64)
            .is_some_and(|value| value > 0.0)
        {
            return true;
        }
    }
    false
}

/// `_response_usage`:归一化 `{"prompt_tokens","completion_tokens"}`,全 0
/// → null。
fn response_usage(data: &Value) -> Value {
    let Some(usage) = data
        .as_object()
        .and_then(|m| {
            m.get("usage")
                .filter(|value| value.is_object())
                .or_else(|| m.get("usageMetadata").filter(|value| value.is_object()))
        })
        .and_then(Value::as_object)
    else {
        return Value::Null;
    };
    let pick = |keys: &[&str]| -> i64 {
        for key in keys {
            if let Some(value) = usage
                .get(*key)
                .and_then(wr_domain::python_semantics::py_int)
            {
                return value;
            }
        }
        0
    };
    let prompt = pick(&[
        "prompt_tokens",
        "input_tokens",
        "total_input_tokens",
        "promptTokenCount",
        "inputTokenCount",
    ]);
    let completion = pick(&[
        "completion_tokens",
        "output_tokens",
        "total_output_tokens",
        "candidatesTokenCount",
        "outputTokenCount",
    ]);
    if prompt == 0 && completion == 0 {
        return Value::Null;
    }
    json!({"prompt_tokens": prompt, "completion_tokens": completion})
}

/// `_response_model_echo`:响应声称服务的 model 名(空串 = 不可用)。
fn response_model_echo(data: &Value) -> String {
    response_model_echo_for("", data)
}

fn response_model_echo_for(client_protocol: &str, data: &Value) -> String {
    let key = if client_protocol == "gemini" {
        "modelVersion"
    } else {
        "model"
    };
    match data.as_object().and_then(|m| m.get(key)) {
        Some(value) if !value.is_null() => py_str(value).unwrap_or_default().trim().to_owned(),
        _ => String::new(),
    }
}

/// `_normalize_model_name`:lower+strip;`-_./` 与空白折叠为单个 `-`;
/// 再剥首尾 `-`。
pub fn normalize_model_name(value: &Value) -> String {
    // str(value or ""):falsy(Null/空串/0)先落 "" 再 str()。
    let text = if py_bool(value) {
        py_str(value).unwrap_or_default()
    } else {
        String::new()
    };
    let text = text.trim().to_lowercase();
    if text.is_empty() {
        return String::new();
    }
    let mut collapsed = String::new();
    let mut last_was_sep = false;
    for ch in text.chars() {
        if matches!(ch, '-' | '_' | '.' | '/') || ch.is_whitespace() {
            if !last_was_sep {
                collapsed.push('-');
                last_was_sep = true;
            }
            continue;
        }
        collapsed.push(ch);
        last_was_sep = false;
    }
    collapsed.trim_matches('-').to_owned()
}

/// `_model_echo_matches`:相等,或一侧以另一侧 + "-" 为前缀且余串含数字
/// (容忍 `deepseek-v4-flash` → `deepseek-v4-flash-ga-260731` 带日期后缀,
/// 拒绝 `gpt-4o` ↔ `gpt-4o-mini` 换型号)。
pub fn model_echo_matches(requested: &str, echoed: &str) -> bool {
    if requested.is_empty() || echoed.is_empty() {
        return false;
    }
    let req = normalize_model_name(&Value::String(requested.to_owned()));
    let echo = normalize_model_name(&Value::String(echoed.to_owned()));
    if req == echo {
        return true;
    }
    let has_digit = |text: &str| text.chars().any(|c| c.is_ascii_digit());
    if let Some(rest) = echo.strip_prefix(&format!("{req}-")) {
        return has_digit(rest);
    }
    if let Some(rest) = req.strip_prefix(&format!("{echo}-")) {
        return has_digit(rest);
    }
    false
}

/// 模型名回显校验(2026-12-01):名称对不上不再是「不可用」判定 —— 中转
/// /聚合网关普遍会回写自己登记的上游名。返回非空串 = 仅作警告展示。
pub(crate) fn model_echo_warning(requested: &str, echoed: &str) -> Option<String> {
    if echoed.is_empty() || model_echo_matches(requested, echoed) {
        return None;
    }
    Some(format!(
        "Upstream echoed model '{echoed}' instead of requested '{requested}'."
    ))
}

/// 构造真实 Provider 视图,让聊天/模型列表/决策探针与运行时共用 URL、
/// 认证头和指纹构造。headers 仅存在载荷内存中,不进入结果或错误消息。
fn probe_provider(
    base_url: &str,
    api_key: &str,
    family: &str,
    provider_headers: Option<&Map<String, Value>>,
    client_fingerprint: Option<&Value>,
    url_mode_full: bool,
    protocol_style: Option<&str>,
) -> Provider {
    Provider {
        id: "probe".to_owned(),
        name: "probe".to_owned(),
        base_url: base_url.to_owned(),
        api_key: api_key.to_owned(),
        protocol: ProviderProtocol::parse(family).unwrap_or(ProviderProtocol::OpenAi),
        enabled: true,
        models: Vec::new(),
        headers: provider_headers
            .map(|headers| {
                headers
                    .iter()
                    .map(|(key, value)| (key.to_ascii_lowercase(), value.clone()))
                    .collect()
            })
            .unwrap_or_default(),
        timeout_seconds: 120.0,
        non_stream_timeout_seconds: None,
        max_retries: 0,
        max_in_flight: None,
        protocol_style: protocol_style.map(str::to_owned),
        url_mode: if url_mode_full {
            UrlMode::Full
        } else {
            UrlMode::Base
        },
        billing: Map::new(),
        failure_threshold: None,
        cooldown_ms: None,
        accounts: Vec::new(),
        credential_strategy: wr_domain::provider::ProviderCredentialStrategy::default(),
        pinned_account_id: None,
        context_windows: Default::default(),
        model_prices: Default::default(),
        proxy: None,
        client_fingerprint: wr_domain::provider::ClientFingerprintOverride::from_value(
            client_fingerprint,
        ),
        endpoints: Default::default(),
        model_wires: Default::default(),
        decision_model_wires: Default::default(),
    }
}

/// 单次探针的共享请求上下文;由调用方持有,不在结果中序列化。
pub struct ProbeRequest<'a> {
    pub base_url: &'a str,
    pub api_key: &'a str,
    pub model: &'a str,
    pub proxy_config: Option<&'a Map<String, Value>>,
    pub url_mode_full: bool,
    pub client_fingerprint: Option<&'a Value>,
    pub provider_headers: Option<&'a Map<String, Value>>,
}

/// 实探一次 chat 请求;返回
/// `{"ok","status","endpoint","message","warning","duration_ms","usage"}`。
/// `warning` 非空表示探测通过但有可疑迹象(2026-12-01:模型名回显不一致
/// 不再判不可用,只作为警告随结果返回)。完整 URL 与客户端指纹语义随
/// 请求上下文透传,并与运行时共用 URL、认证头和指纹构造。
/// 兼容既有调用的无 provider headers 探针入口。
pub async fn probe_model_protocol(
    base_url: &str,
    api_key: &str,
    frontend_protocol: &str,
    model: &str,
    proxy_config: Option<&Map<String, Value>>,
    url_mode_full: bool,
    client_fingerprint: Option<&Value>,
) -> Value {
    probe_model_protocol_with_headers(
        frontend_protocol,
        ProbeRequest {
            base_url,
            api_key,
            model,
            proxy_config,
            url_mode_full,
            client_fingerprint,
            provider_headers: None,
        },
    )
    .await
}

pub async fn probe_model_protocol_with_headers(
    frontend_protocol: &str,
    request: ProbeRequest<'_>,
) -> Value {
    let ProbeRequest {
        base_url,
        api_key,
        model,
        proxy_config,
        url_mode_full,
        client_fingerprint,
        provider_headers,
    } = request;
    if api_key.is_empty() {
        return json!({
            "ok": false, "status": Value::Null, "endpoint": base_url,
            "message": "No API key available.", "duration_ms": 0.0, "usage": Value::Null,
        });
    }
    if model.trim().is_empty() {
        return json!({
            "ok": false, "status": Value::Null, "endpoint": base_url,
            "message": "No probe model available.", "duration_ms": 0.0, "usage": Value::Null,
        });
    }
    let Some(family) = frontend_protocol_family(frontend_protocol) else {
        return json!({
            "ok": false, "status": Value::Null, "endpoint": base_url,
            "message": "This API format does not support real chat probing.",
            "duration_ms": 0.0,
        });
    };
    let Some(client_protocol) = frontend_protocol_client(frontend_protocol) else {
        return json!({
            "ok": false, "status": Value::Null, "endpoint": base_url,
            "message": "This API format does not support real chat probing.",
            "duration_ms": 0.0,
        });
    };
    let Some(probe_source) = wr_domain::semantic::SourceProtocol::parse(client_protocol) else {
        return json!({
            "ok": false, "status": Value::Null, "endpoint": base_url,
            "message": "This API format does not support real chat probing.",
            "duration_ms": 0.0,
        });
    };
    // 声明原生线格式，让 URL 与 payload 转换共用运行时同款端点选择语义。
    let style = match frontend_protocol {
        "openai_responses" => Some("openai_responses"),
        endpoint_wire::GEMINI_INTERACTIONS => Some(endpoint_wire::GEMINI_INTERACTIONS),
        _ => None,
    };
    let provider = probe_provider(
        base_url,
        api_key,
        family,
        provider_headers,
        client_fingerprint,
        url_mode_full,
        style,
    );
    let selected = SelectedEndpoint {
        source: EndpointSource::Main,
        key: provider.canonical_wire_protocol().to_owned(),
        base_url: provider.base_url.clone(),
        url_mode: provider.url_mode,
        family: provider.protocol,
        native_responses: provider.serves_openai_responses_natively(),
        protocol_style: provider.protocol_style.clone(),
        models: None,
    };
    let url = match protocol_convert::endpoint_for_selected(
        &provider,
        &selected,
        probe_source,
        model,
        false,
        wr_domain::protocol::client_fingerprint::resolve_fingerprint_query(&provider, None)
            .as_deref(),
    ) {
        Ok(url) => url,
        Err(error) => {
            return json!({
                "ok": false, "status": Value::Null, "endpoint": base_url,
                "message": error, "duration_ms": 0.0, "usage": Value::Null,
                "warning": Value::Null,
            });
        }
    };
    // 2026-10-17 脱敏审查:Gemini query 鉴权线的 url 带 `?key=<api_key>`,
    // 回显给管理面的 endpoint 只保留剥掉 query 的形态(凭据不进探测结果;
    // 实际请求仍用完整 url)。
    let endpoint_display = {
        let mut shown = url.clone();
        if let Some(cut) = shown.find(['?', '#']) {
            shown.truncate(cut);
        }
        shown
    };
    // Interactions 探针本身就是原生线格式，不能经 OpenAI→Interactions
    // 转换器改写 input；其余协议继续复用运行时语义转换。
    let body = if client_protocol == endpoint_wire::GEMINI_INTERACTIONS {
        probe_body(client_protocol, model)
    } else {
        match protocol_convert::upstream_payload(
            client_protocol,
            &probe_body(client_protocol, model),
            &provider,
        ) {
            Ok(body) => body,
            // 语义矩阵不支持组合(embeddings×anthropic/gemini 等):探针直接
            // 报不支持,不再把不兼容 payload 发往上游。
            Err(failure) => {
                return json!({
                    "ok": false, "status": Value::Null, "endpoint": endpoint_display,
                    "message": failure.message().to_owned(),
                    "duration_ms": 0.0,
                });
            }
        }
    };
    // 实探与转发同一出站头构造(20261016_03 批3):preset 生效;passthrough
    // 无入站上下文(inbound = None)自然降级为仅注入认证。
    let headers = protocol_convert::upstream_headers_with_fingerprint(&provider, None);

    let started = Instant::now();
    let client = probe_client(&probe_proxy_decision(proxy_config, base_url));
    let mut request = client.post(&url);
    for (key, value) in &headers {
        if let Some(text) = value.as_str() {
            request = request.header(key.as_str(), text);
        }
    }
    // workspace reqwest 未启用 json feature:手动序列化(upstream_headers
    // 已带 content-type: application/json)。序列化失败 → 构造请求失败分支。
    let body_bytes = serde_json::to_vec(&body).unwrap_or_else(|_| b"{}".to_vec());
    request = request.body(body_bytes);

    let result: Result<(Option<i64>, String, Value), String> = async {
        // 错误串经 reqwest_error_message 脱敏(2026-10-17):query 鉴权线
        // 的 key 不得随 reqwest 内嵌 URL 进探测错误消息。
        let response = request
            .send()
            .await
            .map_err(|e| wr_infra::upstream::reqwest_error_message(&e))?;
        let status = i64::from(response.status().as_u16());
        let text = response
            .text()
            .await
            .map_err(|e| wr_infra::upstream::reqwest_error_message(&e))?;
        // 内层 try/except:data 解析失败记 parse_error,流程继续。
        let parse_result: Result<Value, String> =
            serde_json::from_str(&text).map_err(|e| e.to_string());
        let (data, parse_error) = match parse_result {
            Ok(data) => (Some(data), None),
            Err(e) => (None, Some(e)),
        };
        Ok((
            Some(status),
            text,
            json!({"data": data, "parse_error": parse_error}),
        ))
    }
    .await;

    // 以下聚合逻辑与 Python 逐行对应;网络错误(HTTPError)路径单独处理。
    let (status, text, envelope) = match result {
        Ok(parts) => parts,
        Err(exc) => {
            return json!({
                "ok": false, "status": Value::Null, "endpoint": endpoint_display,
                "message": if exc.is_empty() { "Endpoint unreachable.".to_owned() } else { format!("Endpoint unreachable: {exc}") },
                "duration_ms": duration_ms(started),
                "usage": Value::Null,
            });
        }
    };

    let data = envelope.get("data").cloned().unwrap_or(Value::Null);
    let parse_error = envelope
        .get("parse_error")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let status_value = status.map(|s| json!(s)).unwrap_or(Value::Null);
    let status_num = status.unwrap_or(0);

    // error_detail:error.message(dict)→ error(str)→ parse_error →
    // (status≥400 且有 body)text[:200].strip()。
    let mut error_detail = String::new();
    if let Some(err) = data.as_object().and_then(|m| m.get("error")) {
        if let Some(obj) = err.as_object() {
            error_detail = obj
                .get("message")
                .filter(|v| py_bool(v))
                .and_then(py_str)
                .unwrap_or_default()
                .trim()
                .to_owned();
        } else if let Some(text) = err.as_str() {
            error_detail = text.trim().to_owned();
        }
    }
    if error_detail.is_empty() && !parse_error.is_empty() {
        error_detail = parse_error;
    }
    if error_detail.is_empty() && status_num >= 400 && !text.is_empty() {
        error_detail = text.chars().take(200).collect::<String>().trim().to_owned();
    }

    let status_message = if status_num < 400 {
        if error_detail.is_empty() {
            format!("HTTP {status_num}")
        } else {
            format!("HTTP {status_num}: {error_detail}")
        }
    } else if error_detail.is_empty() {
        format!("HTTP {status_num}")
    } else {
        format!("HTTP {status_num}: {error_detail}")
    };

    // 5 重判定门(全过才 ok)。
    let mut ok = status_num < 400;
    if ok && response_has_error(&data) {
        ok = false;
        if error_detail.is_empty() {
            error_detail = "Upstream returned an error object.".to_owned();
        }
    }
    if ok
        && client_protocol == endpoint_wire::GEMINI_INTERACTIONS
        && let Some(error) = interactions_response_error(&data)
    {
        ok = false;
        error_detail = error;
    }
    if ok && response_output_text(client_protocol, &data).is_empty() {
        ok = false;
        error_detail =
            "Upstream returned an empty response — the model may not be available.".to_owned();
    }
    let interactions = client_protocol == endpoint_wire::GEMINI_INTERACTIONS;
    let usage_reported = response_has_usage(&data);
    if ok && !interactions && !usage_reported {
        ok = false;
        error_detail =
            "Upstream did not report token usage — the model may not have been invoked.".to_owned();
    }
    // 2026-12-01:第 5 门降级 —— 名称回显不一致只记警告,不翻转 ok。
    // Interactions 的 usage 是可选观测数据：缺失只标 unknown，不推翻成功。
    let mut warnings = Vec::new();
    if ok {
        if interactions && !usage_reported {
            warnings.push("Upstream did not report token usage; usage is unknown.".to_owned());
        }
        if let Some(warning) =
            model_echo_warning(model, &response_model_echo_for(client_protocol, &data))
        {
            warnings.push(warning);
        }
    }
    let warning = warnings.join(" ");

    let message = if ok {
        status_message
    } else {
        let tail = if error_detail.is_empty() {
            String::new()
        } else {
            format!(": {error_detail}")
        };
        if status_num >= 400 {
            format!("HTTP {status_num}{tail}")
        } else {
            format!("Model not available{tail}")
        }
    };
    let usage = response_usage(&data);
    // 20260906_01 §4.6:标注实探走的出口(url 随后被 json! 移动,先算标签)。
    let proxy_label = probe_proxy_label(proxy_config, &url);
    json!({
        "ok": ok,
        "status": status_value,
        "endpoint": endpoint_display,
        "message": message,
        "warning": warning,
        "duration_ms": duration_ms(started),
        "usage": usage,
        "proxy": proxy_label,
    })
}

// ---------------------------------------------------------------------------
// checkProviderConnectivity(候选矩阵 + 聚合)
// ---------------------------------------------------------------------------

/// `check_connectivity`:candidate × protocol × model 矩阵,并发 6 保序。
pub async fn check_connectivity(
    payload: &Map<String, Value>,
    proxy_config: Option<&Map<String, Value>>,
) -> Result<Value, String> {
    let api_key = pick_api_key(payload);
    let mut models = str_list(py_iter(payload.get("models"))?);
    if models.is_empty() {
        models = vec!["default".to_owned()];
    }
    let declared_protocols = str_list(py_iter(payload.get("protocols"))?);

    let mut candidates: Vec<(String, Vec<String>, bool)> = Vec::new();
    for raw in py_iter(payload.get("candidates"))? {
        let Some(map) = raw.as_object() else {
            continue; // Python:非 dict 项跳过
        };
        let base_raw = ["baseUrl", "base_url"]
            .iter()
            .find_map(|key| map.get(*key).filter(|v| py_bool(v)).and_then(py_str))
            .unwrap_or_default()
            .trim()
            .to_owned();
        if base_raw.is_empty() {
            continue;
        }
        // 20261014_01:完整 URL 模式随候选透传 —— 探测对用户填写的地址
        // 原样发请求体(不剥尾斜杠、不拼端点);缺省 base 维持剥除。
        let url_mode_full = map
            .get("urlMode")
            .or_else(|| map.get("url_mode"))
            .and_then(Value::as_str)
            .map(|value| UrlMode::parse(value).is_full())
            .unwrap_or(false);
        let base_url = if url_mode_full {
            base_raw
        } else {
            base_raw.trim_end_matches('/').to_owned()
        };
        let protocols = {
            let own = str_list(py_iter(map.get("protocols"))?);
            if own.is_empty() {
                declared_protocols.clone()
            } else {
                own
            }
        };
        candidates.push((base_url, protocols, url_mode_full));
    }

    if candidates.is_empty() {
        return Ok(json!({
            "failed": models.iter().map(|model| json!({
                "message": "No endpoint candidates available.",
                "model": model,
                "protocols": [],
                "supported": false,
            })).collect::<Vec<_>>(),
            "passed": [],
            "probe": {"capabilities": [], "detectedProtocol": Value::Null, "models": [], "protocols": []},
            "results": [],
        }));
    }

    // 任务矩阵:candidate → protocol → model(与 Python 列表推导同序);
    // buffered(6) 保序(镜像 gather)。
    let api_key = std::sync::Arc::new(api_key);
    // 20260906_01 §4.6:载荷里的供应商级代理覆盖并入配置(缺省 = 全局默认)。
    let proxy_ptr: Option<std::sync::Arc<Map<String, Value>>> =
        with_payload_override(proxy_config, payload).map(std::sync::Arc::new);
    // 20261016_03:客户端指纹随载荷透传到每个实探任务(宽松解析在
    // probe_model_protocol 内,非法结构 = off)。
    let fingerprint_ptr: Option<std::sync::Arc<Value>> = payload
        .get("clientFingerprint")
        .filter(|value| value.is_object())
        .cloned()
        .map(std::sync::Arc::new);
    let headers_ptr: Option<std::sync::Arc<Map<String, Value>>> = payload
        .get("headers")
        .filter(|value| value.is_object())
        .and_then(Value::as_object)
        .cloned()
        .map(std::sync::Arc::new);
    let tasks = candidates
        .iter()
        .flat_map(|(base_url, protocols, url_mode_full)| {
            protocols
                .iter()
                .flat_map(|protocol| {
                    models.iter().map(move |model| {
                        (
                            base_url.clone(),
                            protocol.clone(),
                            model.clone(),
                            *url_mode_full,
                        )
                    })
                })
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();

    let raw_rows: Vec<(String, String, String, Value)> = futures_util::stream::iter(tasks)
        .map(|(base_url, protocol, model, url_mode_full)| {
            let api_key = api_key.clone();
            let proxy_ptr = proxy_ptr.clone();
            let fingerprint_ptr = fingerprint_ptr.clone();
            let headers_ptr = headers_ptr.clone();
            async move {
                let raw = probe_model_protocol_with_headers(
                    &protocol,
                    ProbeRequest {
                        base_url: &base_url,
                        api_key: &api_key,
                        model: &model,
                        proxy_config: proxy_ptr.as_deref(),
                        url_mode_full,
                        client_fingerprint: fingerprint_ptr.as_deref(),
                        provider_headers: headers_ptr.as_deref(),
                    },
                )
                .await;
                let proto_result = json!({
                    "endpoint": raw.get("endpoint").cloned().unwrap_or(Value::Null),
                    "message": raw.get("message").cloned().unwrap_or(Value::Null),
                    "protocol": protocol,
                    // 20260906_01 §4.6:探测所用出口(直连/系统/预设名)。
                    "proxy": raw.get("proxy").cloned().unwrap_or(Value::Null),
                    "status": raw.get("status").cloned().unwrap_or(Value::Null),
                    "supported": raw.get("ok").and_then(Value::as_bool).unwrap_or(false),
                    "durationMs": raw.get("duration_ms").cloned().unwrap_or(json!(0.0)),
                    "usage": raw.get("usage").cloned().unwrap_or(Value::Null),
                    // 2026-12-01:探测通过但有可疑迹象时的警告(如模型名回显不一致)。
                    "warning": raw.get("warning").cloned().unwrap_or(Value::Null),
                });
                (base_url, protocol, model, proto_result)
            }
        })
        .buffered(PROBE_CONCURRENCY)
        .collect()
        .await;

    // 首个 supported 的 protocol(候选/模型序)。
    let best_protocol = raw_rows
        .iter()
        .find(|(_, _, _, proto_result)| {
            proto_result
                .get("supported")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        })
        .map(|(_, protocol, _, _)| Value::String(protocol.clone()))
        .unwrap_or(Value::Null);

    let mut results: Vec<Value> = Vec::new();
    let mut passed: Vec<Value> = Vec::new();
    let mut failed: Vec<Value> = Vec::new();
    let mut ok_models: Vec<String> = Vec::new();
    let mut seen_models: std::collections::HashSet<String> = Default::default();
    let mut capabilities: Vec<Value> = Vec::new();
    let mut probe_protocol_rows: Vec<Value> = Vec::new();
    let mut seen_caps: std::collections::HashSet<(String, String)> = Default::default();

    for (base_url, _protocol, model, proto_result) in raw_rows {
        let supported = proto_result
            .get("supported")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let result_row = json!({
            "message": proto_result.get("message").cloned().unwrap_or(Value::Null),
            "model": model,
            "protocols": [proto_result.clone()],
            "supported": supported,
        });
        let result_row_for_list = result_row.clone();
        results.push(result_row);
        if supported {
            passed.push(result_row_for_list);
            if seen_models.insert(model.clone()) {
                ok_models.push(model);
            }
        } else {
            failed.push(result_row_for_list);
        }
        let protocol_text = proto_result
            .get("protocol")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if seen_caps.insert((base_url.clone(), protocol_text.clone())) {
            capabilities.push(json!({
                "baseUrl": base_url,
                "source": "preset",
                "type": proto_result.get("protocol").cloned().unwrap_or(Value::Null),
            }));
            probe_protocol_rows.push(proto_result);
        }
    }

    Ok(json!({
        "failed": failed,
        "passed": passed,
        "probe": {
            "capabilities": capabilities,
            "detectedProtocol": best_protocol,
            "models": ok_models,
            "protocols": probe_protocol_rows,
        },
        "results": results,
    }))
}

/// P3:从 Base URL 发现五种聊天协议,或逐个探测已配置决策端点。
/// 只检测、不保存;决策多端点并发上限 3 且逐端点返回错误。
pub async fn detect_endpoints(
    payload: &Map<String, Value>,
    proxy_config: Option<&Map<String, Value>>,
) -> Result<Value, String> {
    let kind = payload
        .get("kind")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|kind| !kind.is_empty())
        .unwrap_or("chat");
    let merged_proxy = with_payload_override(proxy_config, payload);
    match kind {
        "chat" => detect_chat_endpoints(payload, merged_proxy.as_ref()).await,
        "decision" => detect_decision_endpoints(payload, merged_proxy.as_ref()).await,
        other => Err(format!("unsupported endpoint detection kind '{other}'")),
    }
}

fn detection_result(
    wire: &str,
    base_url: &str,
    url_mode: &str,
    raw: &Value,
    fallback_model: Value,
) -> Value {
    json!({
        "wire": wire,
        "baseUrl": base_url,
        "urlMode": url_mode,
        "detectedAt": chrono::Utc::now().timestamp_millis(),
        "ok": raw.get("ok").cloned().unwrap_or(Value::Bool(false)),
        "model": raw.get("model").cloned().unwrap_or(fallback_model),
        "endpoint": raw.get("endpoint").cloned().unwrap_or(Value::Null),
        "durationMs": raw.get("duration_ms").cloned().unwrap_or(json!(0.0)),
        "status": raw.get("status").cloned().unwrap_or(Value::Null),
        "message": raw.get("message").cloned().unwrap_or(Value::Null),
        "usage": raw.get("usage").cloned().unwrap_or(Value::Null),
        "warning": raw.get("warning").cloned().unwrap_or(Value::Null),
    })
}

async fn detect_chat_endpoints(
    payload: &Map<String, Value>,
    proxy_config: Option<&Map<String, Value>>,
) -> Result<Value, String> {
    let base_raw = ["baseUrl", "base_url"]
        .iter()
        .find_map(|key| {
            payload
                .get(*key)
                .filter(|value| py_bool(value))
                .and_then(py_str)
        })
        .unwrap_or_default()
        .trim()
        .to_owned();
    if base_raw.is_empty() {
        return Err("baseUrl is required".to_owned());
    }
    let url_mode = payload
        .get("urlMode")
        .or_else(|| payload.get("url_mode"))
        .and_then(Value::as_str)
        .map(UrlMode::parse)
        .unwrap_or_default();
    let full = url_mode.is_full();
    let declared_wire = ["protocol", "wire"]
        .iter()
        .find_map(|key| payload.get(*key).and_then(Value::as_str))
        .or_else(|| {
            payload
                .get("protocols")
                .and_then(Value::as_array)
                .filter(|items| items.len() == 1)
                .and_then(|items| items.first())
                .and_then(Value::as_str)
        });
    // Full 模式没有可枚举的公共路径：显式单 wire 或旧前端未传 protocol、
    // 但地址本身以 /interactions 结尾时，才按 Interactions 逐端点检测。
    let multiple_declared = payload
        .get("protocols")
        .and_then(Value::as_array)
        .is_some_and(|items| items.len() > 1);
    if full && multiple_declared {
        return Err("full URL mode can only detect gemini_interactions; use base URL mode for multiple protocols".to_owned());
    }
    let full_wire = declared_wire.or_else(|| {
        let path = base_raw.split(['?', '#']).next().unwrap_or(&base_raw);
        path.ends_with("/interactions")
            .then_some(endpoint_wire::GEMINI_INTERACTIONS)
    });
    if full && full_wire != Some(endpoint_wire::GEMINI_INTERACTIONS) {
        return Err("full URL mode can only detect gemini_interactions; use base URL mode for multiple protocols".to_owned());
    }
    let base = if full {
        base_raw.clone()
    } else {
        normalize_detection_base(&base_raw)
    };
    if base.is_empty() {
        return Err("baseUrl is empty after normalization".to_owned());
    }
    let models = str_list(py_iter(payload.get("models"))?);
    let api_key = pick_api_key(payload);
    let wires: &[&str] = if full {
        &[endpoint_wire::GEMINI_INTERACTIONS]
    } else {
        &[
            endpoint_wire::OPENAI_CHAT,
            endpoint_wire::OPENAI_RESPONSES,
            endpoint_wire::ANTHROPIC_MESSAGES,
            endpoint_wire::GEMINI_GENERATE_CONTENT,
            endpoint_wire::GEMINI_INTERACTIONS,
        ]
    };
    let fingerprint = payload.get("clientFingerprint").cloned();
    let headers = payload.get("headers").and_then(Value::as_object).cloned();
    let mut results = Vec::new();
    for wire in wires {
        let raw = if api_key.is_empty() || models.is_empty() {
            json!({
                "ok": false, "status": Value::Null, "endpoint": Value::Null,
                "message": if api_key.is_empty() { "No API key available." } else { "No probe model available." },
                "duration_ms": 0.0, "usage": Value::Null, "warning": Value::Null,
            })
        } else {
            let mut probe_payload = Map::new();
            probe_payload.insert("apiKey".to_owned(), Value::String(api_key.clone()));
            probe_payload.insert(
                "models".to_owned(),
                Value::Array(models.iter().cloned().map(Value::String).collect()),
            );
            probe_payload.insert(
                "candidates".to_owned(),
                Value::Array(vec![json!({
                    "baseUrl": base,
                    "urlMode": if full { "full" } else { "base" },
                    "protocols": [wire],
                })]),
            );
            if let Some(value) = &fingerprint {
                probe_payload.insert("clientFingerprint".to_owned(), value.clone());
            }
            if let Some(value) = &headers {
                probe_payload.insert("headers".to_owned(), Value::Object(value.clone()));
            }
            let report = check_connectivity(&probe_payload, proxy_config).await?;
            let rows = report
                .get("results")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let supported = rows.iter().find(|row| {
                row.get("supported")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            });
            let selected = supported.or_else(|| rows.first());
            match selected.and_then(|selected| {
                selected
                    .get("protocols")
                    .and_then(Value::as_array)
                    .and_then(|items| items.first())
                    .cloned()
            }) {
                Some(mut raw) => {
                    raw["ok"] = raw.get("supported").cloned().unwrap_or(Value::Bool(false));
                    raw["model"] = selected
                        .and_then(|selected| selected.get("model"))
                        .cloned()
                        .unwrap_or(Value::Null);
                    raw
                }
                None => json!({"ok": false, "status": Value::Null, "endpoint": Value::Null,
                    "message": "No probe result", "duration_ms": 0.0, "usage": Value::Null,
                    "warning": Value::Null}),
            }
        };
        results.push(detection_result(
            wire,
            &base,
            if full { "full" } else { "base" },
            &raw,
            Value::Null,
        ));
    }
    Ok(json!({ "results": results }))
}

/// 聊天检测也接受用户填写的完整 action 地址,但只保留 Base 部分。
fn normalize_detection_base(base_url: &str) -> String {
    let base = strip_endpoint_suffix(base_url);
    let without_query = base
        .split(['?', '#'])
        .next()
        .unwrap_or(&base)
        .trim_end_matches('/');
    if let Some(index) = without_query.to_ascii_lowercase().find("/models/") {
        return without_query[..index].to_owned();
    }
    without_query.to_owned()
}

fn decision_answer_valid(wire: &str, data: &Value) -> Result<(), String> {
    let answer = match wire {
        wr_domain::provider::endpoint_wire::OPENAI_DECISIONS => data
            .get("answers")
            .and_then(Value::as_array)
            .and_then(|answers| answers.first())
            .ok_or_else(|| "Upstream did not return the expected decision answer.".to_owned())?,
        wr_domain::provider::endpoint_wire::SYSTEMONE => data
            .get("answers")
            .and_then(Value::as_object)
            .and_then(|answers| answers.get("ok"))
            .ok_or_else(|| "Upstream did not return the expected System One answer.".to_owned())?,
        _ => return Err("Unsupported decision endpoint wire.".to_owned()),
    };
    let answer = answer
        .as_object()
        .ok_or_else(|| "Upstream returned an invalid decision answer.".to_owned())?;
    let (expected_type, value_key) = if wire == wr_domain::provider::endpoint_wire::SYSTEMONE {
        ("noul", "noul")
    } else {
        ("predicate", "probability")
    };
    if answer.get("type").and_then(Value::as_str) != Some(expected_type) {
        return Err(format!(
            "Upstream returned an unexpected decision answer type; expected '{expected_type}'."
        ));
    }
    let valid = answer
        .get(value_key)
        .and_then(Value::as_f64)
        .is_some_and(|value| value.is_finite() && (0.0..=1.0).contains(&value));
    if !valid {
        return Err(format!(
            "Upstream decision answer is missing a valid '{value_key}' value."
        ));
    }
    Ok(())
}

async fn probe_decision_protocol(wire: &str, request: ProbeRequest<'_>) -> Value {
    let ProbeRequest {
        base_url,
        api_key,
        model,
        proxy_config,
        url_mode_full,
        client_fingerprint,
        provider_headers,
    } = request;
    if api_key.is_empty() || model.trim().is_empty() {
        return json!({
            "ok": false, "status": Value::Null, "endpoint": Value::Null,
            "message": if api_key.is_empty() { "No API key available." } else { "No probe model available." },
            "duration_ms": 0.0, "usage": Value::Null, "warning": Value::Null,
        });
    }
    // 决策端点有效家族固定 OpenAI,不继承 Anthropic/Gemini 主协议认证。
    let provider = probe_provider(
        base_url,
        api_key,
        "openai",
        provider_headers,
        client_fingerprint,
        url_mode_full,
        None,
    );
    let Some(url) = protocol_convert::decision_endpoint(&provider, wire) else {
        return json!({"ok": false, "status": Value::Null, "endpoint": Value::Null,
            "message": "Unsupported decision endpoint wire.", "duration_ms": 0.0,
            "usage": Value::Null, "warning": Value::Null});
    };
    let endpoint_display = url.split(['?', '#']).next().unwrap_or(&url).to_owned();
    let body = if wire == wr_domain::provider::endpoint_wire::SYSTEMONE {
        json!({"model": model, "state": "ok", "questions": {"ok": {"type": "noul"}}})
    } else {
        json!({"model": model, "input": "ok", "questions": [{"type": "predicate", "name": "ok"}]})
    };
    let headers = protocol_convert::upstream_headers_with_fingerprint(&provider, None);
    let started = Instant::now();
    let client = probe_client(&probe_proxy_decision(proxy_config, &url));
    let mut request = client.post(&url);
    for (key, value) in &headers {
        if let Some(text) = value.as_str() {
            request = request.header(key.as_str(), text);
        }
    }
    request = request.body(serde_json::to_vec(&body).unwrap_or_else(|_| b"{}".to_vec()));
    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => {
            return json!({"ok": false, "status": Value::Null, "endpoint": endpoint_display,
                "message": format!("Endpoint unreachable: {}", wr_infra::upstream::reqwest_error_message(&error)),
                "duration_ms": duration_ms(started), "usage": Value::Null, "warning": Value::Null});
        }
    };
    let status = i64::from(response.status().as_u16());
    let text = response.text().await.unwrap_or_default();
    let data = serde_json::from_str::<Value>(&text).ok();
    let failure = if status >= 400 {
        Some(format!("HTTP {status}"))
    } else if data.is_none() {
        Some("Upstream returned an invalid JSON response.".to_owned())
    } else if response_has_error(data.as_ref().expect("checked")) {
        Some("Upstream returned an error object.".to_owned())
    } else {
        decision_answer_valid(wire, data.as_ref().expect("checked")).err()
    };
    // 2xx 形状错误是协议不可用,不回显正文,避免上游反射认证头。
    let warning = if failure.is_none() {
        model_echo_warning(model, &response_model_echo(data.as_ref().expect("checked")))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let ok = failure.is_none();
    let message = failure
        .map(|reason| {
            if status >= 400 {
                reason
            } else {
                format!("Model not available: {reason}")
            }
        })
        .unwrap_or_else(|| format!("HTTP {status}"));
    json!({
        "ok": ok, "status": status, "endpoint": endpoint_display, "message": message,
        "warning": warning, "duration_ms": duration_ms(started),
        "usage": data.as_ref().map(response_usage).unwrap_or(Value::Null),
        "proxy": probe_proxy_label(proxy_config, &url),
    })
}

async fn detect_decision_endpoints(
    payload: &Map<String, Value>,
    proxy_config: Option<&Map<String, Value>>,
) -> Result<Value, String> {
    let endpoints = py_iter(payload.get("endpoints"))?;
    let models = str_list(py_iter(payload.get("models"))?);
    let api_key = pick_api_key(payload);
    let fingerprint = payload
        .get("clientFingerprint")
        .filter(|value| value.is_object())
        .cloned();
    let headers = payload
        .get("headers")
        .filter(|value| value.is_object())
        .and_then(Value::as_object)
        .cloned();
    let proxy = proxy_config.cloned();
    let rows = futures_util::stream::iter(endpoints)
        .map(|endpoint| {
            let api_key = api_key.clone();
            let models = models.clone();
            let fingerprint = fingerprint.clone();
            let headers = headers.clone();
            let proxy = proxy.clone();
            async move {
                let Some(endpoint) = endpoint.as_object() else {
                    return json!({"wire": Value::Null, "baseUrl": Value::Null, "urlMode": "base",
                        "detectedAt": chrono::Utc::now().timestamp_millis(), "ok": false,
                        "status": Value::Null, "endpoint": Value::Null, "model": Value::Null,
                        "durationMs": 0.0, "message": "Decision endpoint must be an object.",
                        "usage": Value::Null, "warning": Value::Null});
                };
                let wire = endpoint.get("wire").and_then(Value::as_str).unwrap_or_default().trim().to_owned();
                let base = ["baseUrl", "base_url"]
                    .iter()
                    .find_map(|key| endpoint.get(*key).and_then(Value::as_str))
                    .unwrap_or_default()
                    .trim()
                    .to_owned();
                let url_mode = endpoint
                    .get("urlMode")
                    .or_else(|| endpoint.get("url_mode"))
                    .and_then(Value::as_str)
                    .map(UrlMode::parse)
                    .unwrap_or_default();
                let full = url_mode.is_full();
                let endpoint_models = endpoint
                    .get("models")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items.iter().filter_map(Value::as_str).map(str::trim)
                            .filter(|model| !model.is_empty()).map(str::to_owned).collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                let model = endpoint_models.first().or_else(|| models.first()).cloned().unwrap_or_default();
                let raw = if base.is_empty() {
                    json!({"ok": false, "status": Value::Null, "endpoint": Value::Null,
                        "message": "No base URL.", "duration_ms": 0.0, "usage": Value::Null, "warning": Value::Null})
                } else if !matches!(wire.as_str(), wr_domain::provider::endpoint_wire::OPENAI_DECISIONS | wr_domain::provider::endpoint_wire::SYSTEMONE) {
                    json!({"ok": false, "status": Value::Null, "endpoint": Value::Null,
                        "message": "Unsupported decision endpoint wire.", "duration_ms": 0.0, "usage": Value::Null, "warning": Value::Null})
                } else {
                    probe_decision_protocol(
                        &wire,
                        ProbeRequest {
                            base_url: &base,
                            api_key: &api_key,
                            model: &model,
                            proxy_config: proxy.as_ref(),
                            url_mode_full: full,
                            client_fingerprint: fingerprint.as_ref(),
                            provider_headers: headers.as_ref(),
                        },
                    )
                    .await
                };
                detection_result(&wire, &base, if full { "full" } else { "base" }, &raw, json!(model))
            }
        })
        .buffered(DECISION_PROBE_CONCURRENCY)
        .collect::<Vec<_>>()
        .await;
    Ok(json!({"results": rows}))
}

// ---------------------------------------------------------------------------
// probeProviderCandidates(模型列表合并 + 最优候选)
// ---------------------------------------------------------------------------

/// `probe_candidates`:逐候选 GET /v1/models(并发 gather),合并模型与
/// capabilities,选首个 ok 候选为 best。
pub async fn probe_candidates(
    payload: &Map<String, Value>,
    proxy_config: Option<&Map<String, Value>>,
) -> Result<Value, String> {
    let api_key = pick_api_key(payload);
    let models = str_list(py_iter(payload.get("models"))?);
    let _ = &models; // Python 同样只解析不使用(保持签名一致)

    let raw_candidates: Vec<Value> = py_iter(payload.get("candidates"))?;
    if raw_candidates.is_empty() {
        return Ok(json!({
            "candidate": Value::Null,
            "probe": {"capabilities": [], "detectedProtocol": Value::Null, "models": [], "protocols": []},
        }));
    }

    // 非候选(非 dict)元素 → Python AttributeError → 500。
    for candidate in &raw_candidates {
        if !candidate.is_object() {
            return Err("'dict' object has no attribute 'get'".to_owned());
        }
    }

    let api_key = std::sync::Arc::new(api_key);
    // 20260906_01 §4.6:载荷里的供应商级代理覆盖并入配置(缺省 = 全局默认)。
    let proxy_ptr: Option<std::sync::Arc<Map<String, Value>>> =
        with_payload_override(proxy_config, payload).map(std::sync::Arc::new);
    let collected: Vec<Result<Value, String>> =
        futures_util::stream::iter(raw_candidates.iter().cloned())
            .map(|candidate| {
                let api_key = api_key.clone();
                let proxy_ptr = proxy_ptr.clone();
                async move { probe_candidate(&candidate, &api_key, proxy_ptr.as_deref()).await }
            })
            .buffered(PROBE_CONCURRENCY)
            .collect()
            .await;
    let mut results: Vec<Value> = Vec::with_capacity(collected.len());
    for item in collected {
        results.push(item?);
    }

    let mut all_models: Vec<Value> = Vec::new();
    let mut all_capabilities: Vec<Value> = Vec::new();
    let mut detected_protocol = Value::Null;
    let mut best_candidate: Option<Value> = None;
    let mut best_protocols: Vec<Value> = Vec::new();

    for (idx, result) in results.iter().enumerate() {
        if !result.get("ok").and_then(Value::as_bool).unwrap_or(false) {
            continue;
        }
        if let Some(models) = result.get("models").and_then(Value::as_array) {
            all_models.extend(models.clone());
        }
        let candidate = &raw_candidates[idx];
        let map = candidate.as_object().expect("checked above");
        // 2026-10-14 整治:同 probe_candidate 统一走 provider_base_url
        // (原 baseUrl→base_url 链缺 api_base_url;null 键由统一函数按
        // 假值跳过,展示为空串而非 Python 的 "None" 字面)。
        let base_raw = wr_domain::provider::provider_base_url(map).unwrap_or_default();
        let base_url = base_raw.trim_end_matches('/').to_owned();
        let declared = map
            .get("protocols")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut protocols: Vec<Value> = Vec::new();
        for proto in &declared {
            protocols.push(json!({
                "endpoint": base_url,
                "message": if result.get("ok").and_then(Value::as_bool).unwrap_or(false) {
                    "Endpoint responded successfully."
                } else {
                    "Endpoint unreachable."
                },
                "protocol": proto,
                "supported": result.get("ok").and_then(Value::as_bool).unwrap_or(false),
            }));
        }
        // `(declared or [None])[0] if declared else ""`:declared 非空时
        // 首元素原样采用(即使 falsy),空时 ""。
        let capability_type = if declared.is_empty() {
            Value::String(String::new())
        } else {
            declared.first().cloned().unwrap_or(Value::Null)
        };
        all_capabilities.push(json!({
            "baseUrl": base_url,
            "source": "detected",
            "type": capability_type,
        }));
        if best_candidate.is_none() {
            best_candidate = Some(candidate.clone());
            best_protocols = protocols;
            // `(declared or [None])[0] if declared else None`。
            detected_protocol = declared.first().cloned().unwrap_or(Value::Null);
        }
    }

    // list(dict.fromkeys(all_models)):保序去重。
    let mut seen = std::collections::HashSet::new();
    let models_dedup: Vec<Value> = all_models
        .into_iter()
        .filter(|m| seen.insert(m.to_string()))
        .collect();

    Ok(json!({
        "candidate": best_candidate.unwrap_or(Value::Null),
        "probe": {
            "capabilities": all_capabilities,
            "detectedProtocol": detected_protocol,
            "models": models_dedup,
            "protocols": best_protocols,
        },
    }))
}

// ---------------------------------------------------------------------------
// fetchProviderModels(方案 20261017_01:添加模型弹窗「快速获取」)
// ---------------------------------------------------------------------------

/// Gemini 列表分页:单页上限与翻页硬顶(token 防环)。
const MODEL_LIST_PAGE_SIZE: i64 = 1000;
const MODEL_LIST_MAX_PAGES: usize = 50;

/// 列表请求的认证形态(协议驱动)。
#[derive(Clone, Copy, PartialEq)]
enum ListAuth {
    /// `Authorization: Bearer`(OpenAI 系;anthropic 的 401/403 回落)。
    Bearer,
    /// `x-api-key` + `anthropic-version`。
    Anthropic,
}

impl ListAuth {
    fn headers(self, api_key: &str) -> Vec<(&'static str, String)> {
        match self {
            // 缺密钥时不带认证头(镜像 probe_candidate 的条件注入)。
            Self::Bearer if api_key.is_empty() => Vec::new(),
            Self::Bearer => vec![("authorization", format!("Bearer {api_key}"))],
            Self::Anthropic => vec![
                ("x-api-key", api_key.to_owned()),
                ("anthropic-version", "2023-06-01".to_owned()),
            ],
        }
    }
}

/// 协议 → 模型列表端点候选(依次试,首个 2xx 且可解析即停)。入参
/// `base_url` 已由调用方定形(base 模式剥端点后缀 / full 模式原样)。
fn model_list_candidates(base_url: &str, protocol: &str) -> Vec<String> {
    let base = base_url.trim_end_matches('/');
    if protocol == endpoint_wire::GEMINI_INTERACTIONS {
        // Full Interactions 可能带 query：只替换 path 尾部，query 原样保留，
        // 避免生成 `/interactions/models` 或把路径拼到 query 后面。
        let (path, query) = base.split_once('?').unwrap_or((base, ""));
        let stripped = strip_endpoint_suffix(path);
        let suffix = if query.is_empty() {
            String::new()
        } else {
            format!("?{query}")
        };
        return vec![format!("{stripped}/models{suffix}")];
    }
    // Gemini 家族:含 /v1(含 /v1beta)→ 同版本段下 /models;根 →
    // /v1beta/models。
    if protocol.starts_with("gemini") {
        if base.contains("/v1") {
            return vec![format!("{base}/models")];
        }
        return vec![format!("{base}/v1beta/models")];
    }
    // OpenAI/Anthropic 系共用端点链(差异只在认证头)。
    if base.ends_with("/v1") {
        return vec![format!("{base}/models")];
    }
    vec![format!("{base}/v1/models"), format!("{base}/models")]
}

/// 与 `protocol::endpoint()` 的 Gemini query-key 语义一致;指纹 query
/// 同样附加(模型列表端点没有内置预设 query,仅保留统一入口)。
fn gemini_model_list_url(provider: &Provider, url: &str) -> String {
    let mut url = url.to_owned();
    let mut append = |query: String| {
        url.push(if url.contains('?') { '&' } else { '?' });
        url.push_str(&query);
    };
    let query_mode = provider
        .headers
        .get("x-wrouter-gemini-key-mode")
        .and_then(Value::as_str)
        .is_some_and(|mode| mode.eq_ignore_ascii_case("query"));
    if query_mode && !provider.api_key.is_empty() {
        // 直接复用运行时 Gemini URL 构造的 query-key 编码；临时 Base 视图
        // 避免 Full Interactions 地址短路后取不到鉴权 query。
        let auth_provider = Provider {
            base_url: String::new(),
            url_mode: UrlMode::Base,
            ..provider.clone()
        };
        let auth_url = protocol_convert::endpoint("gemini", &auth_provider, "", false);
        if let Some((_, query)) = auth_url.split_once('?') {
            append(query.to_owned());
        }
    }
    if let Some(query) =
        wr_domain::protocol::client_fingerprint::resolve_fingerprint_query(provider, None)
    {
        append(query);
    }
    url
}

/// 解析 Gemini 分页页:`models[].name` 剥 `models/` 前缀;返回
/// (模型名, nextPageToken)。响应不是分页形态(缺 `models` 数组)时
/// 回落通用抽取(`data[]`/`models[]` 的 id/model/name)。
fn parse_gemini_models_page(page: &Value) -> (Vec<String>, Option<String>) {
    let mut models = Vec::new();
    if let Some(list) = page.get("models").and_then(Value::as_array) {
        for item in list {
            if let Some(name) = item.get("name").and_then(Value::as_str) {
                let name = name.strip_prefix("models/").unwrap_or(name).trim();
                if !name.is_empty() {
                    models.push(name.to_owned());
                }
            }
        }
        let token = page
            .get("nextPageToken")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|token| !token.is_empty())
            .map(str::to_owned);
        return (models, token);
    }
    if let Some(items) = extract_model_items(page) {
        for item in items {
            if let Some(name) = item.as_str().map(str::trim).filter(|n| !n.is_empty()) {
                models.push(name.to_owned());
            }
        }
    }
    (models, None)
}

/// 保序去重(镜像 probe_candidates 的 list(dict.fromkeys))。
fn dedup_preserve_order(models: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    models
        .into_iter()
        .filter(|model| seen.insert(model.clone()))
        .collect()
}

/// RPC `fetchProviderModels`(方案 20261017_01):添加模型弹窗按当前
/// 表单/供应商上下文拉取上游全量模型列表。载荷
/// `{baseUrl, protocol, urlMode?, apiKey?, proxy?}`,返回
/// `{"ok","status","models","message","durationMs","proxy"}`。
///
/// 与 [`probe_candidate`] 的差异:协议感知认证(anthropic `x-api-key`,
/// 全链 401/403 后回落 `Bearer`;gemini `x-goog-api-key` + 分页),
/// `ok` 以「拿到非空模型列表」为准(200 空列表/不可解析体对拾取器
/// 同样是失败,message 带原因)。
pub async fn fetch_provider_models(
    payload: &Map<String, Value>,
    proxy_config: Option<&Map<String, Value>>,
) -> Result<Value, String> {
    let base_raw = payload
        .get("baseUrl")
        .or_else(|| payload.get("base_url"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned();
    let protocol = payload
        .get("protocol")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned();
    let url_mode_full = payload
        .get("urlMode")
        .or_else(|| payload.get("url_mode"))
        .and_then(Value::as_str)
        .map(|value| UrlMode::parse(value).is_full())
        .unwrap_or(false);
    let api_key = pick_api_key(payload);
    if base_raw.is_empty() {
        return Ok(json!({
            "ok": false, "status": Value::Null, "models": [],
            "message": "No base URL.", "durationMs": 0.0,
        }));
    }

    // base 模式剥已知端点后缀(与 probe_candidate 同款,DeepSeek 形态
    // 的 base 也能重建列表端点);full 模式地址原样(仅去尾斜杠防 //)
    // —— 完整地址模式的列表端点无权威规则,按同前缀猜。
    let base_url = if url_mode_full {
        base_raw.trim_end_matches('/').to_owned()
    } else {
        strip_endpoint_suffix(&base_raw)
    };
    let merged_proxy = with_payload_override(proxy_config, payload);
    let family = if protocol.starts_with("gemini") {
        "gemini"
    } else if protocol.starts_with("anthropic") {
        "anthropic"
    } else {
        "openai"
    };
    let style = if protocol == "openai_responses" {
        Some("openai_responses")
    } else {
        None
    };
    let provider = probe_provider(
        &base_url,
        &api_key,
        family,
        payload.get("headers").and_then(Value::as_object),
        payload
            .get("clientFingerprint")
            .filter(|value| value.is_object()),
        url_mode_full,
        style,
    );
    let outbound_headers = protocol_convert::upstream_headers_with_fingerprint(&provider, None);
    let client = probe_client(&probe_proxy_decision(merged_proxy.as_ref(), &base_url));
    let started = Instant::now();
    let mut status: Option<i64> = None;
    let mut models: Vec<String> = Vec::new();
    let mut message = "Endpoint unreachable.".to_owned();

    if protocol.starts_with("gemini") {
        // 分页拉取:首个非 2xx/不可解析页即止;同 token 回显防环。
        let url = model_list_candidates(&base_url, &protocol)
            .into_iter()
            .next()
            .expect("gemini candidates are never empty");
        let url = gemini_model_list_url(&provider, &url);
        let mut page_token = String::new();
        for _ in 0..MODEL_LIST_MAX_PAGES {
            let mut request = client
                .get(&url)
                .header("accept", "application/json")
                .query(&[("pageSize", MODEL_LIST_PAGE_SIZE.to_string())]);
            for (key, value) in &outbound_headers {
                if let Some(text) = value.as_str() {
                    request = request.header(key.as_str(), text);
                }
            }
            if !page_token.is_empty() {
                request = request.query(&[("pageToken", page_token.clone())]);
            }
            let response = match request.send().await {
                Ok(response) => response,
                Err(_) => break,
            };
            let code = i64::from(response.status().as_u16());
            status = Some(code);
            if code >= 400 {
                message = format!("Endpoint returned HTTP {code}.");
                break;
            }
            let body_text = response.text().await.unwrap_or_default();
            let Ok(page) = serde_json::from_str::<Value>(&body_text) else {
                message = "Endpoint responded but the body was not a model list.".to_owned();
                break;
            };
            let (page_models, next_token) = parse_gemini_models_page(&page);
            models.extend(page_models);
            match next_token {
                Some(token) if token != page_token => page_token = token,
                _ => break,
            }
        }
    } else {
        // 认证遍历:anthropic 先 x-api-key,全链 401/403 → 回落 Bearer
        // (兼容只认 Bearer 的中转站);openai 单 Bearer。
        let passes: &[ListAuth] = if protocol.starts_with("anthropic") {
            &[ListAuth::Anthropic, ListAuth::Bearer]
        } else {
            &[ListAuth::Bearer]
        };
        let urls = model_list_candidates(&base_url, &protocol);
        'passes: for auth in passes {
            // 本轮任一 401/403 即视为认证被拒(后续候选可能是 404 等
            // 无关失败,不能覆盖这个事实)→ 下一轮换 Bearer。
            let mut saw_auth_rejection = false;
            for url in &urls {
                let mut request = client.get(url).header("accept", "application/json");
                // Bearer 回落轮必须移除 Anthropic 认证头;显式自定义认证头仍优先。
                let mut pass_headers = outbound_headers.clone();
                for key in ["authorization", "x-api-key", "api-key"] {
                    pass_headers.remove(key);
                }
                for (key, value) in &provider.headers {
                    if matches!(
                        key.to_ascii_lowercase().as_str(),
                        "authorization" | "x-api-key" | "api-key"
                    ) && let Some(text) = value.as_str()
                    {
                        pass_headers
                            .insert(key.to_ascii_lowercase(), Value::String(text.to_owned()));
                    }
                }
                for (key, value) in auth.headers(&api_key) {
                    pass_headers
                        .entry(key.to_owned())
                        .or_insert_with(|| Value::String(value));
                }
                for (key, value) in &pass_headers {
                    if let Some(text) = value.as_str() {
                        request = request.header(key.as_str(), text);
                    }
                }
                let response = match request.send().await {
                    Ok(response) => response,
                    Err(_) => continue,
                };
                let code = i64::from(response.status().as_u16());
                status = Some(code);
                if code >= 400 {
                    message = format!("Endpoint returned HTTP {code}.");
                    if matches!(code, 401 | 403) {
                        saw_auth_rejection = true;
                    }
                    continue;
                }
                let body_text = response.text().await.unwrap_or_default();
                let Ok(data) = serde_json::from_str::<Value>(&body_text) else {
                    message = "Endpoint responded but the body was not a model list.".to_owned();
                    continue;
                };
                if let Some(items) = extract_model_items(&data) {
                    models.extend(items.into_iter().filter_map(|item| {
                        item.as_str()
                            .map(str::trim)
                            .filter(|name| !name.is_empty())
                            .map(str::to_owned)
                    }));
                    break 'passes;
                }
                message = "Endpoint responded but the body was not a model list.".to_owned();
            }
            if !saw_auth_rejection {
                break;
            }
        }
    }

    let models = dedup_preserve_order(models);
    let ok = !models.is_empty();
    if ok {
        message = format!("Fetched {} models.", models.len());
    }

    Ok(json!({
        "ok": ok,
        "status": status.map(|s| json!(s)).unwrap_or(Value::Null),
        "models": models,
        "message": message,
        "durationMs": duration_ms(started),
        // 方案 20260906_01 §4.6 同款:本次获取实际走的出口(凭据已掩码)。
        "proxy": probe_proxy_label(merged_proxy.as_ref(), &base_url),
    }))
}

// ---------------------------------------------------------------------------
// testProxyPreset(方案 20260906_01 §4.9a)
// ---------------------------------------------------------------------------

/// 内置检测目标:连通性探针(204 无正文,最轻)+ 国际两大 LLM 上游
/// (验证代理能承载 TLS/SNI)+ 国内主流 LLM 上游(DeepSeek/智谱/百炼/Kimi;
/// 规则型代理可能只对部分域名走代理,故多测几个,2026-09-13)。
/// 用户可在设置页代理章节追加自定义目标(config.proxy.testTargets 落盘),
/// 检测时经 RPC `targets` 参数透传;此处列表是缺省与「内置」徽标的口径。
const PRESET_TEST_TARGETS: &[&str] = &[
    "https://www.gstatic.com/generate_204",
    "https://api.openai.com",
    "https://api.anthropic.com",
    "https://api.deepseek.com",
    "https://open.bigmodel.cn",
    "https://dashscope.aliyuncs.com",
    "https://api.moonshot.cn",
];

/// 自定义检测目标(RPC `targets` 参数透传):最多 12 个,仅接受 http/https,
/// 去重;缺省/全部非法 → None(回落内置 [`PRESET_TEST_TARGETS`])。
fn parse_custom_targets(payload: &Map<String, Value>) -> Option<Vec<String>> {
    let raw = payload.get("targets")?.as_array()?;
    let mut out: Vec<String> = Vec::new();
    for value in raw {
        let Some(url) = value
            .as_str()
            .map(str::trim)
            .filter(|url| url.starts_with("http://") || url.starts_with("https://"))
        else {
            continue;
        };
        if !out.iter().any(|item| item == url) {
            out.push(url.to_owned());
        }
        if out.len() >= 12 {
            break;
        }
    }
    Some(out).filter(|list| !list.is_empty())
}

/// RPC `testProxyPreset`:用**给定预设**(含设置页里尚未保存的编辑值)
/// 对 [`PRESET_TEST_TARGETS`] 逐个探测。
///
/// 入参:`{"preset": {id?, name?, server, port, username?, password?}}`。
/// 返回:`{"ok", "proxy", "targets": [{"url","ok","status","latencyMs","error"}]}`
/// —— 拿到任何 HTTP 响应即判该目标 `ok`(代理转发成功;404/204 都算通),
/// 连不上代理才是 `false`(多目标探测口径)。
/// `proxy` 是掩码后的来源标签,便于用户确认「测的就是将来的走法」。
pub async fn test_proxy_preset(payload: &Map<String, Value>) -> Result<Value, String> {
    let preset = ProxyPreset::from_value(payload.get("preset").unwrap_or(&Value::Null))
        .ok_or_else(|| "'preset' must be an object with a non-empty id".to_owned())?;
    let proxy_url = preset.to_proxy_url().ok_or_else(|| {
        "preset server/port is invalid (scheme must be http/https/socks5/socks5h, port 1-65535)"
            .to_owned()
    })?;
    let decision = ProxyDecision::Url(proxy_url);
    // 合成一张只含该预设的配置,复用同一套标签逻辑(凭据在标签里被掩掉)。
    let synthetic = json!({
        "presets": [{
            "id": preset.id,
            "name": preset.name,
            "server": preset.server,
            "port": preset.port,
            "username": preset.username,
            "password": preset.password,
        }]
    })
    .as_object()
    .cloned()
    .unwrap_or_default();
    let label = describe_proxy_source(Some(&synthetic), &decision);
    let client = probe_client(&decision);

    let target_urls = parse_custom_targets(payload).unwrap_or_else(|| {
        PRESET_TEST_TARGETS
            .iter()
            .map(|url| url.to_string())
            .collect()
    });
    let mut targets = Vec::with_capacity(target_urls.len());
    let mut ok = true;
    for url in &target_urls {
        let started = Instant::now();
        let row = match client.get(url.as_str()).send().await {
            Ok(response) => json!({
                "url": url,
                "ok": true,
                "status": i64::from(response.status().as_u16()),
                "latencyMs": duration_ms(started),
                "error": Value::Null,
            }),
            Err(error) => {
                ok = false;
                let message = if error.is_timeout() {
                    "Proxy connect timeout.".to_owned()
                } else if error.is_connect() {
                    "Proxy unreachable.".to_owned()
                } else {
                    wr_infra::upstream::reqwest_error_message(&error)
                };
                json!({
                    "url": url,
                    "ok": false,
                    "status": error.status().map(|s| json!(s.as_u16())).unwrap_or(Value::Null),
                    "latencyMs": Value::Null,
                    "error": message,
                })
            }
        };
        targets.push(row);
    }
    Ok(json!({"ok": ok, "proxy": label, "targets": targets}))
}

#[cfg(test)]
mod tests;
