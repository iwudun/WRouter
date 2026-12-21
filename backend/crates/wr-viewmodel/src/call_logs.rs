//! 调用日志列表的纯逻辑（P8）：状态归一（L12 未知状态兜底）、在途耗时
//! 插值与冻结（`answerEndMs`）、尝试表合成、缓存率展示（L4）。
//!
//! 口径来源：`frontend/src/pages/home/components/call-logs.tsx`。

use chrono::Utc;

use crate::Lang;
use crate::datetime::epoch_millis;
use crate::dto::logs::{CallLogEntry, CallLogPage, CallLogRetryAttempt, CallLogStatusCounts};
use crate::format::{CacheHitRate, NumberUnitLocale, cache_hit_rate, format_exact_number};

/// 调用日志宽表最小内容宽度（`CALL_LOG_MIN_WIDTH = 1310`）。
pub const CALL_LOG_MIN_WIDTH: f32 = 1310.0;
/// 搜索输入提交防抖（`SEARCH_DEBOUNCE_MS = 300`）。
pub const CALL_LOG_SEARCH_DEBOUNCE_MS: u64 = 300;
/// 默认每页条数。
pub const CALL_LOG_DEFAULT_PAGE_SIZE: i64 = 25;

/// 五档状态（`CallLogEntryStatus`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallLogStatus {
    Pending,
    Processing,
    Completed,
    Failed,
    Canceled,
}

impl CallLogStatus {
    pub const ALL: [CallLogStatus; 5] = [
        CallLogStatus::Pending,
        CallLogStatus::Processing,
        CallLogStatus::Completed,
        CallLogStatus::Failed,
        CallLogStatus::Canceled,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            CallLogStatus::Pending => "pending",
            CallLogStatus::Processing => "processing",
            CallLogStatus::Completed => "completed",
            CallLogStatus::Failed => "failed",
            CallLogStatus::Canceled => "canceled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        CallLogStatus::ALL
            .into_iter()
            .find(|status| status.as_str() == value)
    }
}

/// 状态归一（L12）：已知五档直接取；缺失或未知取值按 `ok` 兜底推导，
/// 保证界面永远有确定的标签可显示。
pub fn effective_status(item: &CallLogEntry) -> CallLogStatus {
    CallLogStatus::parse(item.status.trim()).unwrap_or(if item.ok {
        CallLogStatus::Completed
    } else {
        CallLogStatus::Failed
    })
}

/// 是否在途（等待中 / 处理中）。
pub fn is_in_flight(item: &CallLogEntry) -> bool {
    matches!(
        effective_status(item),
        CallLogStatus::Pending | CallLogStatus::Processing
    )
}

/// 在途行总耗时（毫秒）：按 `createdAt` 到 `now` 插值；观察到答案完成
/// （`answerEndMs`）即冻结在该时刻（L12）。
pub fn live_duration_ms(created_at: &str, answer_end_ms: Option<f64>, now_ms: i64) -> f64 {
    let Some(created) = epoch_millis(created_at) else {
        return 0.0;
    };
    let end = match answer_end_ms.filter(|value| value.is_finite() && *value >= 0.0) {
        Some(answer_end) => (created as f64 + answer_end).min(now_ms as f64),
        None => now_ms as f64,
    };
    (end - created as f64).max(0.0)
}

/// 列表 / 展开区共用的耗时：在途行取本地插值，落库行取 `durationMs`。
pub fn display_duration_ms(item: &CallLogEntry, now_ms: i64) -> f64 {
    if is_in_flight(item) {
        live_duration_ms(&item.created_at, item.answer_end_ms.flatten(), now_ms)
    } else {
        item.duration_ms
    }
}

/// 缓存命中率（L4：列表 / 详情 / 统计共用 [`cache_hit_rate`] 口径）。
pub fn entry_cache_hit_rate(item: &CallLogEntry) -> Option<CacheHitRate> {
    cache_hit_rate(
        item.cache_read_tokens,
        item.input_tokens,
        item.cache_write_tokens,
        &item.protocol,
    )
}

/// 缓存率单元格文案：两位小数 + `%`，无缓存读或分母非正显示 `-`。
pub fn format_hit_rate_cell(rate: Option<&CacheHitRate>) -> String {
    match rate {
        Some(rate) => {
            let percent = (rate.ratio * 10_000.0).round() / 100.0;
            format!("{percent:.2}%")
        }
        None => "-".to_owned(),
    }
}

/// 缓存率悬停说明（公式里用精确数，可与两位小数结果核对）。
pub fn cache_hit_rate_tooltip(
    item: &CallLogEntry,
    rate: &CacheHitRate,
    lang: Lang,
    locale: NumberUnitLocale,
) -> String {
    let label = match lang {
        Lang::Zh => "缓存命中率",
        Lang::En => "Cache hit rate",
    };
    let percent = format_hit_rate_cell(Some(rate));
    if rate.expanded {
        format!(
            "{label} = {} ÷ ({} + {} + {}) = {percent}",
            format_exact_number(rate.numerator as f64, locale),
            format_exact_number(item.input_tokens as f64, locale),
            format_exact_number(rate.numerator as f64, locale),
            format_exact_number(item.cache_write_tokens as f64, locale),
        )
    } else {
        format!(
            "{label} = {} ÷ {} = {percent}",
            format_exact_number(rate.numerator as f64, locale),
            format_exact_number(rate.denominator as f64, locale),
        )
    }
}

/// 请求模型链：`requestedModel -> modelLabel`（不同才显示链）。
pub fn model_chain(item: &CallLogEntry) -> String {
    match item
        .requested_model
        .as_deref()
        .filter(|requested| !requested.is_empty() && *requested != item.model_label)
    {
        Some(requested) => format!("{requested} -> {}", item.model_label),
        None => item.model_label.clone(),
    }
}

/// 解码速度 / 输出速度（后端统一计算；缺失为 `None`）。
pub fn decode_tps(item: &CallLogEntry) -> Option<f64> {
    item.decode_tps.flatten().filter(|value| value.is_finite())
}

pub fn output_tps(item: &CallLogEntry) -> Option<f64> {
    item.output_tps.flatten().filter(|value| value.is_finite())
}

/// 思考强度是否已知归一枚举（未知取值按原文显示）。
pub const REASONING_EFFORT_LEVELS: [&str; 6] =
    ["minimal", "low", "medium", "high", "xhigh", "none"];

pub fn known_reasoning_effort(value: &str) -> bool {
    REASONING_EFFORT_LEVELS.contains(&value)
}

/// 尝试表的「类型」列：原始请求 / 重试请求。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttemptKind {
    Original,
    Retry,
}

/// 尝试表的「结果」列。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttemptResult {
    /// 在途活动行（处理中）。
    Live,
    Http(i64),
    NoResponse,
    None,
}

/// 尝试表的「请求与响应」捕获态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttemptCapture {
    /// 在途活动行（正文要完成后才有）。
    Live,
    /// 无上游尝试明细的合成行（错误信息承载者）。
    Synthesized,
    Captured,
    NotCaptured,
}

/// 尝试表的一行（`CallLogRetryAttempt` 归一 + 合成规则后的展示形态）。
#[derive(Clone, Debug, PartialEq)]
pub struct AttemptRow {
    pub attempt: i64,
    pub kind: AttemptKind,
    /// 悬浮提示用：`provider · model` 或 `provider`。
    pub provider: String,
    /// 「请求模型」列：model 优先，回落 provider（旧行只有 provider）。
    pub model_text: String,
    pub result: AttemptResult,
    pub duration_ms: Option<f64>,
    /// 下次重试等待（final 为 `None`）。
    pub wait_ms: Option<f64>,
    pub wait_source: Option<String>,
    pub error: Option<String>,
    pub capture: AttemptCapture,
}

fn attempt_row(attempt: &CallLogRetryAttempt) -> AttemptRow {
    let provider = attempt
        .provider
        .clone()
        .flatten()
        .filter(|value| !value.is_empty())
        .or_else(|| attempt.status.clone().filter(|value| !value.is_empty()))
        .unwrap_or_else(|| "-".to_owned());
    let model = attempt
        .model
        .clone()
        .flatten()
        .filter(|value| !value.is_empty());
    let model_text = model.clone().unwrap_or_else(|| provider.clone());
    let result = match attempt.status_code {
        Some(code) if code > 0 => AttemptResult::Http(code),
        Some(_) => AttemptResult::NoResponse,
        None => AttemptResult::None,
    };
    let captured = attempt.captured == Some(true)
        || attempt.upstream_request.is_some()
        || attempt
            .upstream_response
            .clone()
            .flatten()
            .is_some_and(|text| !text.is_empty());
    AttemptRow {
        attempt: attempt.attempt,
        kind: if attempt.attempt <= 1 {
            AttemptKind::Original
        } else {
            AttemptKind::Retry
        },
        provider,
        model_text,
        result,
        duration_ms: attempt.duration_ms.flatten(),
        wait_ms: if attempt.r#final {
            None
        } else {
            Some(attempt.delay_ms)
        },
        wait_source: attempt.wait_source.clone().flatten(),
        error: attempt.error.clone().flatten(),
        capture: if captured {
            AttemptCapture::Captured
        } else {
            AttemptCapture::NotCaptured
        },
    }
}

/// 尝试表合成顺序：真实 attempt > 无 attempt 但有错误的合成行 > 在途活动行。
/// 在途请求不逐次上报重试，完成事件刷新后由真实明细替换。
pub fn attempt_rows(item: &CallLogEntry, live_elapsed_ms: f64) -> Vec<AttemptRow> {
    let in_flight = is_in_flight(item);
    if !item.retry_attempts.is_empty() {
        return item
            .retry_attempts
            .iter()
            .map(attempt_row)
            .collect::<Vec<_>>();
    }
    if let Some(error) = item.error.as_deref().filter(|value| !value.is_empty()) {
        return vec![AttemptRow {
            attempt: 1,
            kind: AttemptKind::Original,
            provider: item
                .provider
                .clone()
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "-".to_owned()),
            model_text: item
                .provider
                .clone()
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "-".to_owned()),
            result: if item.status_code > 0 {
                AttemptResult::Http(item.status_code)
            } else if item.status_code < 0 {
                AttemptResult::NoResponse
            } else {
                AttemptResult::None
            },
            duration_ms: Some(item.duration_ms),
            wait_ms: None,
            wait_source: None,
            error: Some(error.to_owned()),
            capture: AttemptCapture::Synthesized,
        }];
    }
    if in_flight {
        let provider = item
            .provider
            .clone()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "-".to_owned());
        let model_text = if item.base_model.is_empty() {
            provider.clone()
        } else {
            item.base_model.clone()
        };
        return vec![AttemptRow {
            attempt: 1,
            kind: AttemptKind::Original,
            provider,
            model_text,
            result: AttemptResult::Live,
            duration_ms: Some(live_elapsed_ms),
            wait_ms: None,
            wait_source: None,
            error: None,
            capture: AttemptCapture::Live,
        }];
    }
    Vec::new()
}

/// 空调用日志页（首帧 / 取数前的占位，`createEmptyCallLogPage`）。
pub fn empty_call_log_page(page: i64, page_size: i64) -> CallLogPage {
    let page = if page > 0 { page } else { 1 };
    let page_size = if page_size > 0 { page_size } else { 25 };
    CallLogPage {
        generated_at: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        items: Vec::new(),
        options: Default::default(),
        page,
        page_size,
        status_counts: CallLogStatusCounts::default(),
        total: 0,
        total_rows: 0,
        total_pages: 1,
        window_size: 0,
        extra: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entry(status: &str, ok: bool) -> CallLogEntry {
        CallLogEntry {
            id: 1,
            request_id: "req-1".to_owned(),
            status: status.to_owned(),
            ok,
            created_at: "2026-12-21T00:00:00+00:00".to_owned(),
            duration_ms: 1200.0,
            base_model: "m1".to_owned(),
            model_label: "P1/m1".to_owned(),
            protocol: "openai".to_owned(),
            ..Default::default()
        }
    }

    #[test]
    fn unknown_status_falls_back_by_ok() {
        assert_eq!(
            effective_status(&entry("completed", true)),
            CallLogStatus::Completed
        );
        assert_eq!(
            effective_status(&entry("failed", false)),
            CallLogStatus::Failed
        );
        assert_eq!(
            effective_status(&entry("processing", false)),
            CallLogStatus::Processing
        );
        assert_eq!(
            effective_status(&entry("weird", true)),
            CallLogStatus::Completed
        );
        assert_eq!(effective_status(&entry("", false)), CallLogStatus::Failed);
        assert!(is_in_flight(&entry("pending", false)));
        assert!(is_in_flight(&entry("processing", false)));
        assert!(!is_in_flight(&entry("completed", true)));
    }

    #[test]
    fn live_duration_interpolates_and_freezes_at_answer_end() {
        let created = "2026-12-21T00:00:00+00:00";
        let created_ms = epoch_millis(created).unwrap();
        assert_eq!(live_duration_ms(created, None, created_ms + 4_000), 4_000.0);
        assert_eq!(live_duration_ms(created, None, created_ms - 5_000), 0.0);
        // 观察到答案完成（3s）即冻结，不再随 now 增长。
        assert_eq!(
            live_duration_ms(created, Some(3_000.0), created_ms + 10_000),
            3_000.0
        );
        assert_eq!(
            live_duration_ms(created, Some(3_000.0), created_ms + 2_000),
            2_000.0
        );
        assert_eq!(live_duration_ms("not a date", None, created_ms), 0.0);

        let mut in_flight = entry("processing", false);
        in_flight.answer_end_ms = Some(Some(3_000.0));
        assert_eq!(
            display_duration_ms(&in_flight, created_ms + 10_000),
            3_000.0
        );
        let done = entry("completed", true);
        assert_eq!(display_duration_ms(&done, created_ms + 10_000), 1200.0);
    }

    #[test]
    fn cache_rate_cell_matches_old_two_decimal_formula() {
        let mut item = entry("completed", true);
        item.cache_read_tokens = 32_000;
        item.input_tokens = 21_000;
        item.cache_write_tokens = 8_192;
        item.protocol = "anthropic_messages".to_owned();
        let rate = entry_cache_hit_rate(&item).unwrap();
        assert!(rate.expanded);
        assert_eq!(format_hit_rate_cell(Some(&rate)), "52.29%");
        assert!(
            cache_hit_rate_tooltip(&item, &rate, Lang::Zh, NumberUnitLocale::ZhCn)
                .contains("缓存命中率 = 32,000 ÷ (21,000 + 32,000 + 8,192) = 52.29%")
        );

        let mut openai = entry("completed", true);
        openai.input_tokens = 4816;
        openai.cache_read_tokens = 1205;
        let rate = entry_cache_hit_rate(&openai).unwrap();
        assert!(!rate.expanded);
        assert_eq!(format_hit_rate_cell(Some(&rate)), "25.02%");
        assert_eq!(format_hit_rate_cell(None), "-");

        // Anthropic 分母补齐三段：永不出现超过 100%。
        openai.protocol = "anthropic".to_owned();
        openai.input_tokens = 0;
        let rate = entry_cache_hit_rate(&openai).unwrap();
        assert!((rate.ratio - 1.0).abs() < 1e-12);
        assert_eq!(format_hit_rate_cell(Some(&rate)), "100.00%");
    }

    #[test]
    fn model_chain_only_when_requested_differs() {
        let mut item = entry("completed", true);
        assert_eq!(model_chain(&item), "P1/m1");
        item.requested_model = Some("P1/m1".to_owned());
        assert_eq!(model_chain(&item), "P1/m1");
        item.requested_model = Some("gpt-4o".to_owned());
        assert_eq!(model_chain(&item), "gpt-4o -> P1/m1");
    }

    #[test]
    fn attempt_rows_follow_synthesis_order() {
        let mut item = entry("failed", false);
        item.error = Some("Unauthorized".to_owned());
        item.status_code = 401;
        item.provider = Some("p1".to_owned());
        let rows = attempt_rows(&item, 0.0);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].kind, AttemptKind::Original);
        assert_eq!(rows[0].result, AttemptResult::Http(401));
        assert_eq!(rows[0].capture, AttemptCapture::Synthesized);
        assert_eq!(rows[0].error.as_deref(), Some("Unauthorized"));
        assert_eq!(rows[0].wait_ms, None);

        // 在途活动行：无真实 attempt 时渲染 #1 处理中，耗时为本地插值。
        let mut live = entry("processing", false);
        live.base_model = "m1".to_owned();
        live.provider = Some("p1".to_owned());
        let rows = attempt_rows(&live, 420.0);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].result, AttemptResult::Live);
        assert_eq!(rows[0].capture, AttemptCapture::Live);
        assert_eq!(rows[0].duration_ms, Some(420.0));

        // 真实 attempt 优先，并保留重试等待与捕获态。
        let mut with_attempts = entry("completed", true);
        with_attempts.retry_attempts = serde_json::from_value::<Vec<CallLogRetryAttempt>>(json!([
            {"attempt": 1, "delayMs": 30000.0, "durationMs": 120.5, "error": "rate limited", "final": false, "provider": "p1", "model": "m1", "statusCode": 429, "waitSource": "retry-after"},
            {"attempt": 2, "delayMs": 0.0, "durationMs": 1080.0, "final": true, "provider": "p1", "model": "m1", "statusCode": 200, "captured": true}
        ]))
        .unwrap();
        let rows = attempt_rows(&with_attempts, 0.0);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].kind, AttemptKind::Original);
        assert_eq!(rows[0].wait_ms, Some(30_000.0));
        assert_eq!(rows[0].wait_source.as_deref(), Some("retry-after"));
        assert_eq!(rows[0].capture, AttemptCapture::NotCaptured);
        assert_eq!(rows[1].kind, AttemptKind::Retry);
        assert_eq!(rows[1].wait_ms, None);
        assert_eq!(rows[1].capture, AttemptCapture::Captured);
        assert_eq!(rows[1].result, AttemptResult::Http(200));
    }

    #[test]
    fn empty_page_is_normalized() {
        let page = empty_call_log_page(0, 0);
        assert_eq!(page.page, 1);
        assert_eq!(page.page_size, 25);
        assert_eq!(page.total_pages, 1);
        assert_eq!(page.status_counts.all, 0);
        assert!(page.items.is_empty());
    }
}
