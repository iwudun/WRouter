//! 详情页概览卡（P9 方案 §13.1，`OverviewCard`）：请求概览 + Token 用量合并
//! 单卡。路由 / 性能 / Token 三组迷你统计格（标签在上、值在下）；缓存率走
//! L4 单一口径（[`entry_cache_hit_rate`]，Anthropic 不再超过 100%）。

use cpui::{Style, Ui};
use wr_viewmodel::call_logs::{
    decode_tps, display_duration_ms, effective_status, entry_cache_hit_rate, output_tps,
};
use wr_viewmodel::dto::logs::CallLogEntry;
use wr_viewmodel::format::{format_cost, format_duration, format_exact_number};

use crate::features::call_log_detail::state::CallLogDetailContext;
use crate::features::call_logs::state::status_keys::status_label_key;
use crate::ui::components::surface;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

const STAT_WIDTH: f32 = 176.0;
const STAT_HEIGHT: f32 = 40.0;

/// 概览卡。
pub(crate) fn card(
    ui: &mut Ui<'_>,
    item: &CallLogEntry,
    ctx: &CallLogDetailContext<'_>,
    now_ms: i64,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    surface::card(ui)
        .w_fill()
        .min_w(0.0)
        .gap(8.0)
        .p(12.0)
        .children(|ui| {
            // 标题行：图标 + 标题 + 转换链徽标 + 状态徽标。
            ui.row()
                .w_fill()
                .min_w(0.0)
                .items_center()
                .gap(8.0)
                .children(|ui| {
                    ui.container(
                        Style::row()
                            .w(26.0)
                            .h(26.0)
                            .items_center()
                            .justify_center()
                            .rounded(theme.radius)
                            .bg(theme.accent.alpha(0.12)),
                    )
                    .children(|ui| {
                        icons::draw(ui, "Gauge", 14.0, theme.accent);
                    });
                    ui.text(t(lang, TextKey::RequestOverview).to_owned())
                        .text_size(13.0)
                        .font_semibold();
                    ui.spacer();
                    if let Some(chain) = item
                        .conversion_chain
                        .as_deref()
                        .filter(|chain| !chain.is_empty())
                    {
                        let badge = ui.badge(chain.to_owned());
                        let _ = badge;
                    }
                    let status = status_label_key(effective_status(item));
                    let badge = ui.badge(t(lang, status).to_owned());
                    if item.ok {
                        badge.success();
                    } else {
                        badge.danger();
                    }
                });
            // 统计格（自动换行）。
            ui.row()
                .w_fill()
                .min_w(0.0)
                .flex_wrap()
                .items_start()
                .gap(10.0)
                .children(|ui| {
                    let exact = |value: i64| format_exact_number(value as f64, ctx.number_locale);
                    // 路由组。
                    stat(
                        ui,
                        lang,
                        t(lang, TextKey::RequestedModel),
                        &item.model_label,
                        None,
                        None,
                        true,
                        None,
                    );
                    let provider = match (item.provider_name.as_deref(), item.provider.as_deref()) {
                        (Some(name), _) if !name.is_empty() => name.to_owned(),
                        (_, Some(id)) if !id.is_empty() => id.to_owned(),
                        _ => t(lang, TextKey::NotRouted).to_owned(),
                    };
                    stat(
                        ui,
                        lang,
                        t(lang, TextKey::Provider),
                        &provider,
                        None,
                        None,
                        true,
                        None,
                    );
                    stat(
                        ui,
                        lang,
                        t(lang, TextKey::Key68a7b2),
                        item.api_key_name
                            .as_deref()
                            .filter(|value| !value.is_empty())
                            .unwrap_or("-"),
                        None,
                        None,
                        false,
                        None,
                    );
                    let endpoint = if !item.endpoint_path.is_empty() {
                        item.endpoint_path.as_str()
                    } else if !item.path.is_empty() {
                        item.path.as_str()
                    } else {
                        "-"
                    };
                    stat(
                        ui,
                        lang,
                        t(lang, TextKey::RequestEndpoint),
                        endpoint,
                        None,
                        None,
                        true,
                        None,
                    );

                    // 性能组。
                    stat(
                        ui,
                        lang,
                        t(lang, TextKey::RequestDuration),
                        &format_duration(display_duration_ms(item, now_ms)),
                        None,
                        None,
                        false,
                        None,
                    );
                    if let Some(sent) = item.sent_ms.flatten() {
                        stat(
                            ui,
                            lang,
                            t(lang, TextKey::SentOffset),
                            &format_duration(sent),
                            None,
                            None,
                            false,
                            Some(t(lang, TextKey::TimeFromRequestStartToTheUpstreamRequestGoingOutFirstTokenLatenc).to_owned()),
                        );
                    }
                    if let Some(queued) = item.queued_ms.flatten() {
                        stat(
                            ui,
                            lang,
                            t(lang, TextKey::QueueWait),
                            &format_duration(queued),
                            None,
                            None,
                            false,
                            None,
                        );
                    }
                    if let Some(retried) = item.retried_ms.flatten() {
                        stat(
                            ui,
                            lang,
                            t(lang, TextKey::RetryTotal),
                            &format_duration(retried),
                            None,
                            None,
                            false,
                            None,
                        );
                    }
                    if let Some(flow) = item.flow_ms.flatten() {
                        stat(
                            ui,
                            lang,
                            t(lang, TextKey::ContentSpan),
                            &format_duration(flow),
                            None,
                            None,
                            false,
                            Some(t(lang, TextKey::MeasuredSpanOfTheContentS10To90NearZeroMeansTheVendorDumpedItInO).to_owned()),
                        );
                    }
                    if let Some(answer) = item.first_answer_byte_ms.flatten() {
                        stat(
                            ui,
                            lang,
                            t(lang, TextKey::AnswerTTFT),
                            &format_duration(answer),
                            None,
                            None,
                            false,
                            Some(t(lang, TextKey::TimeToTheFirstAnswerTokenExcludesThinking).to_owned()),
                        );
                    }
                    if let Some(reasoning) = item.reasoning_decode_ms.flatten() {
                        stat(
                            ui,
                            lang,
                            t(lang, TextKey::ThinkingTime),
                            &format_duration(reasoning),
                            None,
                            None,
                            false,
                            Some(t(lang, TextKey::MeasuredSpanOfThinkingContent1090DiagnosticsOnlyNotPartOfThrough).to_owned()),
                        );
                    }
                    if let Some(tail) = item.stream_tail_ms.flatten().filter(|value| *value > 0.0) {
                        stat(
                            ui,
                            lang,
                            t(lang, TextKey::TailDrain),
                            &format_duration(tail),
                            None,
                            None,
                            false,
                            Some(t(lang, TextKey::GapBetweenAnswerCompletionAndTheProtocolTerminalFrameNotPartOfRe).to_owned()),
                        );
                    }
                    let decode_text = decode_tps(item)
                        .map(|value| format!("{} tok/s", value.round() as i64))
                        .unwrap_or_else(|| "-".to_owned());
                    stat(
                        ui,
                        lang,
                        t(lang, TextKey::DecodeSpeed),
                        &decode_text,
                        None,
                        None,
                        false,
                        Some(t(lang, TextKey::VisibleTokensMeasuredDecodeWindowHiddenReasoningRowsSubtractReas).to_owned()),
                    );
                    let output_text = output_tps(item)
                        .map(|value| format!("{} tok/s", value.round() as i64))
                        .unwrap_or_else(|| "-".to_owned());
                    stat(
                        ui,
                        lang,
                        t(lang, TextKey::OutputSpeed),
                        &output_text,
                        None,
                        None,
                        false,
                        Some(t(lang, TextKey::AllReportedOutputTokensTotalRequestTimeIncludingFirstTokenThinki).to_owned()),
                    );

                    // Token 组。
                    let input_sub = (item.cache_read_tokens > 0).then(|| {
                        format!(
                            "{} {}",
                            t(lang, TextKey::CacheReadF68b09),
                            exact(item.cache_read_tokens)
                        )
                    });
                    stat(
                        ui,
                        lang,
                        t(lang, TextKey::Input),
                        &exact(item.input_tokens),
                        input_sub.as_deref(),
                        None,
                        false,
                        None,
                    );
                    let output_sub = (item.reasoning_tokens > 0).then(|| {
                        format!("{} {}", t(lang, TextKey::Thinking), exact(item.reasoning_tokens))
                    });
                    stat(
                        ui,
                        lang,
                        t(lang, TextKey::Output),
                        &exact(item.output_tokens),
                        output_sub.as_deref(),
                        None,
                        false,
                        None,
                    );
                    let cache_badge = entry_cache_hit_rate(item)
                        .map(|rate| format!("{:.1}%", rate.ratio * 100.0));
                    let cache_sub = (item.cache_write_tokens > 0).then(|| {
                        format!(
                            "{} {}",
                            t(lang, TextKey::CacheWrite11f6ef),
                            exact(item.cache_write_tokens)
                        )
                    });
                    stat(
                        ui,
                        lang,
                        t(lang, TextKey::CacheRead),
                        &exact(item.cache_read_tokens),
                        cache_sub.as_deref(),
                        cache_badge.as_deref(),
                        false,
                        None,
                    );
                    let total_sub = if item.cost_unpriced == Some(true) {
                        Some(t(lang, TextKey::Unpriced).to_owned())
                    } else {
                        item.cost_usd.map(|usd| {
                            format_cost(
                                Some(usd),
                                ctx.currency,
                                ctx.usd_cny_rate,
                                ctx.number_locale,
                            )
                        })
                    };
                    stat(
                        ui,
                        lang,
                        t(lang, TextKey::Total),
                        &exact(item.total_tokens),
                        total_sub.as_deref(),
                        None,
                        false,
                        None,
                    );
                });
        });
}

/// 迷你统计格：标签（上，灰小字）/ 值（下，半粗，可带内联徽标与子值）。
#[allow(clippy::too_many_arguments)]
fn stat(
    ui: &mut Ui<'_>,
    _lang: Lang,
    label: &str,
    value: &str,
    sub: Option<&str>,
    badge: Option<&str>,
    mono: bool,
    tooltip: Option<String>,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    ui.column()
        .w(STAT_WIDTH)
        .min_w(STAT_WIDTH)
        .h(STAT_HEIGHT)
        .justify_center()
        .gap(1.0)
        .children(|ui| {
            ui.text(label.to_owned())
                .text_size(9.5)
                .font_medium()
                .text_color(muted)
                .when_some(tooltip, |text, tip| text.tooltip(tip));
            ui.row()
                .w_fill()
                .min_w(0.0)
                .items_center()
                .gap(4.0)
                .children(|ui| {
                    ui.text(value.to_owned())
                        .text_size(12.5)
                        .font_semibold()
                        .when(mono, |text| text.mono())
                        .truncate()
                        .w_fill()
                        .tooltip(value.to_owned());
                    if let Some(badge) = badge {
                        ui.badge(badge.to_owned()).success();
                    }
                    if let Some(sub) = sub {
                        ui.text(sub.to_owned())
                            .text_size(10.0)
                            .text_color(muted)
                            .truncate()
                            .tooltip(sub.to_owned());
                    }
                });
        });
}
