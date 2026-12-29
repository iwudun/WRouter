//! 展开行：四个详情区（请求与路由 / 耗时与速度 / Token 用量 / 费用与结果）
//! 加 8 列「请求尝试」表（真实 attempt > 合成错误行 > 在途活动行）。
//! 展开行不读正文、不发 RPC；「查看详情」只导航到详情路由（P9）。

use cpui::{Style, Ui};
use serde_json::Value;
use wr_viewmodel::RequestSource;
use wr_viewmodel::call_logs::{
    AttemptCapture, AttemptKind, AttemptResult, attempt_rows, display_duration_ms,
};
use wr_viewmodel::dto::logs::{CallLogCostBreakdown, CallLogEntry};
use wr_viewmodel::format::{DisplayCurrency, format_cost, format_duration, format_exact_number};

use crate::features::call_logs::{
    CallLogsAction, CallLogsContext, CallLogsOutcome, CallLogsUiState,
};
use crate::ui::ClipboardFn;
use crate::ui::feedback;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

/// 展开区内容（放在表体内容列里，宽度 = 表内容宽度）。
#[allow(clippy::too_many_arguments)]
pub fn expanded(
    ui: &mut Ui<'_>,
    ctx: &CallLogsContext,
    width: f32,
    visible_width: f32,
    item: &CallLogEntry,
    now_ms: i64,
    clipboard: &mut ClipboardFn,
    state: &mut CallLogsUiState,
    outcome: &mut CallLogsOutcome,
) {
    let theme = ui.theme();
    let lang = ctx.lang;
    ui.column()
        .w(width)
        .min_w(width)
        .gap(12.0)
        .px(20.0)
        .py(14.0)
        .bg(theme.muted.alpha(0.35))
        .children(|ui| {
            // 四个信息区并排同一行、均分宽度，便于横向对照。
            ui.row()
                .w_fill()
                .min_w(0.0)
                .items_start()
                .gap(16.0)
                .children(|ui| {
                    ui.column().w_fill().min_w(0.0).gap(4.0).children(|ui| {
                        section_title(ui, lang, TextKey::RequestAndRouting, "Info");
                        request_routing_section(ui, ctx, item, clipboard, state);
                    });
                    ui.column().w_fill().min_w(0.0).gap(4.0).children(|ui| {
                        section_title(ui, lang, TextKey::TimingAndThroughput, "Gauge");
                        timing_section(ui, ctx, item, now_ms);
                    });
                    ui.column().w_fill().min_w(0.0).gap(4.0).children(|ui| {
                        section_title(ui, lang, TextKey::TokenUsage, "Gauge");
                        token_section(ui, ctx, item);
                    });
                    ui.column().w_fill().min_w(0.0).gap(4.0).children(|ui| {
                        section_title(ui, lang, TextKey::CostAndResult, "Info");
                        cost_section(ui, ctx, item, outcome);
                    });
                });
            attempts_section(ui, ctx, width, visible_width, item, now_ms, outcome);
        });
}

fn section_title(ui: &mut Ui<'_>, lang: Lang, key: TextKey, icon: &'static str) {
    let theme = ui.theme();
    ui.container(Style::row().items_center().gap(6.0).min_h(20.0))
        .children(|ui| {
            icons::draw(ui, icon, 13.0, theme.muted_foreground);
            ui.text(t(lang, key).to_owned())
                .text_size(11.0)
                .font_semibold()
                .text_color(theme.muted_foreground);
        });
}

fn divider(ui: &mut Ui<'_>) {
    let theme = ui.theme();
    ui.container(Style::row().w_fill().h(1.0).bg(theme.border.alpha(0.5)));
}

/// 左侧标签 + 右侧值（可选复制按钮）。
#[allow(clippy::too_many_arguments)]
fn value_row(
    ui: &mut Ui<'_>,
    lang: Lang,
    label: &str,
    value: &str,
    mono: bool,
    emphasized: bool,
    copy: Option<(
        &str,
        &mut ClipboardFn,
        &mut Option<feedback::CopiedFeedback>,
        &str,
    )>,
    tooltip: Option<String>,
) {
    let theme = ui.theme();
    ui.row()
        .w_fill()
        .min_w(0.0)
        .items_center()
        .justify_between()
        .gap(10.0)
        .py(3.0)
        .children(|ui| {
            ui.text(label.to_owned())
                .text_size(11.0)
                .text_color(theme.muted_foreground)
                .w(94.0)
                .truncate()
                .tooltip(label.to_owned());
            ui.row()
                .min_w(0.0)
                .items_center()
                .justify_end()
                .gap(4.0)
                .children(|ui| {
                    let size = if emphasized { 13.0 } else { 12.0 };
                    ui.text(value.to_owned())
                        .text_size(size)
                        .when(mono, |element| element.mono())
                        .when(emphasized, |element| element.font_semibold())
                        .truncate()
                        .tooltip(tooltip.unwrap_or_else(|| value.to_owned()));
                    if let Some((copy_label, clipboard, copied, key)) = copy
                        && feedback::copy_button(ui, lang, false, false, copy_label, copy_label)
                    {
                        feedback::copy_value(ui, copied, clipboard, lang, key, value);
                    }
                });
        });
    divider(ui);
}

fn plain_row(
    ui: &mut Ui<'_>,
    lang: Lang,
    label: &str,
    value: &str,
    mono: bool,
    emphasized: bool,
    tooltip: Option<String>,
) {
    value_row(ui, lang, label, value, mono, emphasized, None, tooltip);
}

fn request_routing_section(
    ui: &mut Ui<'_>,
    ctx: &CallLogsContext,
    item: &CallLogEntry,
    clipboard: &mut ClipboardFn,
    state: &mut CallLogsUiState,
) {
    let lang = ctx.lang;
    let chain = wr_viewmodel::call_logs::model_chain(item);
    let endpoint = if !item.endpoint_path.is_empty() {
        item.endpoint_path.as_str()
    } else if !item.path.is_empty() {
        item.path.as_str()
    } else {
        "-"
    };
    let provider = match (item.provider_name.as_deref(), item.provider.as_deref()) {
        (Some(name), _) if !name.is_empty() => name.to_owned(),
        (_, Some(id)) if !id.is_empty() => id.to_owned(),
        _ => t(lang, TextKey::NotRouted).to_owned(),
    };
    let req_key = format!("detail-req:{}", item.id);
    value_row(
        ui,
        lang,
        t(lang, TextKey::RequestID),
        &item.request_id,
        true,
        false,
        Some((
            t(lang, TextKey::CopyRequestID),
            clipboard,
            &mut state.copied,
            &req_key,
        )),
        None,
    );
    let source = item
        .request_source
        .as_deref()
        .and_then(RequestSource::parse)
        .map(|source| match source {
            RequestSource::Local => t(lang, TextKey::SourceLocal),
            RequestSource::External => t(lang, TextKey::SourceExternal),
        })
        .unwrap_or("-");
    plain_row(
        ui,
        lang,
        t(lang, TextKey::RequestSource),
        source,
        false,
        false,
        None,
    );
    plain_row(
        ui,
        lang,
        t(lang, TextKey::CallerIp),
        item.caller_ip
            .as_deref()
            .filter(|value| !value.is_empty())
            .unwrap_or("-"),
        true,
        false,
        None,
    );
    plain_row(
        ui,
        lang,
        t(lang, TextKey::RequestEndpoint),
        endpoint,
        true,
        false,
        None,
    );
    let model_key = format!("detail-model:{}", item.id);
    value_row(
        ui,
        lang,
        t(lang, TextKey::RequestedModel),
        &chain,
        true,
        false,
        Some((
            t(lang, TextKey::CopyModelName),
            clipboard,
            &mut state.copied,
            &model_key,
        )),
        None,
    );
    plain_row(
        ui,
        lang,
        t(lang, TextKey::ConversionChain),
        item.conversion_chain
            .as_deref()
            .filter(|value| !value.is_empty())
            .unwrap_or("-"),
        true,
        false,
        None,
    );
    plain_row(
        ui,
        lang,
        t(lang, TextKey::Provider),
        &provider,
        false,
        false,
        item.provider.clone(),
    );
    plain_row(
        ui,
        lang,
        t(lang, TextKey::Key),
        item.api_key_name
            .as_deref()
            .filter(|value| !value.is_empty())
            .unwrap_or("-"),
        false,
        false,
        None,
    );
    if let Some(proxy) = item.proxy.as_deref().filter(|value| !value.is_empty()) {
        plain_row(
            ui,
            lang,
            t(lang, TextKey::ProxyEgress),
            proxy,
            true,
            false,
            None,
        );
    }
}

fn timing_section(ui: &mut Ui<'_>, ctx: &CallLogsContext, item: &CallLogEntry, now_ms: i64) {
    let lang = ctx.lang;
    let decode = item
        .decode_tps
        .flatten()
        .map(|value| format!("{} tok/s", value.round() as i64))
        .unwrap_or_else(|| "-".to_owned());
    let output = item
        .output_tps
        .flatten()
        .map(|value| format!("{} tok/s", value.round() as i64))
        .unwrap_or_else(|| "-".to_owned());
    plain_row(
        ui,
        lang,
        t(lang, TextKey::RequestDuration),
        &format_duration(display_duration_ms(item, now_ms)),
        false,
        false,
        None,
    );
    plain_row(
        ui,
        lang,
        t(lang, TextKey::FirstByteTime),
        &item
            .first_byte_ms
            .map(format_duration)
            .unwrap_or_else(|| "-".to_owned()),
        false,
        false,
        None,
    );
    plain_row(
        ui,
        lang,
        t(lang, TextKey::DecodeSpeed),
        &decode,
        false,
        false,
        None,
    );
    plain_row(
        ui,
        lang,
        t(lang, TextKey::OutputSpeed),
        &output,
        false,
        false,
        None,
    );
}

fn token_section(ui: &mut Ui<'_>, ctx: &CallLogsContext, item: &CallLogEntry) {
    let lang = ctx.lang;
    let exact = |value: i64| format_exact_number(value as f64, ctx.number_locale);
    for (key, value, emphasized) in [
        (TextKey::Input, item.input_tokens, false),
        (TextKey::CacheReadShort, item.cache_read_tokens, false),
        (TextKey::CacheWriteShort, item.cache_write_tokens, false),
        (TextKey::Output, item.output_tokens, false),
        (TextKey::ReasoningThinking, item.reasoning_tokens, false),
        (TextKey::Total, item.total_tokens, true),
    ] {
        plain_row(
            ui,
            lang,
            t(lang, key),
            &exact(value),
            false,
            emphasized,
            None,
        );
    }
}

fn cost_section(
    ui: &mut Ui<'_>,
    ctx: &CallLogsContext,
    item: &CallLogEntry,
    outcome: &mut CallLogsOutcome,
) {
    let lang = ctx.lang;
    let unpriced = item.cost_unpriced == Some(true);
    let cost_text = if unpriced {
        t(lang, TextKey::ModelPriceNotConfigured).to_owned()
    } else if let Some(usd) = item.cost_usd {
        format_cost(Some(usd), ctx.currency, ctx.usd_cny_rate, ctx.number_locale)
    } else {
        "-".to_owned()
    };
    let theme = ui.theme();
    ui.row()
        .w_fill()
        .min_w(0.0)
        .items_center()
        .justify_between()
        .gap(10.0)
        .py(3.0)
        .children(|ui| {
            ui.text(t(lang, TextKey::Cost).to_owned())
                .text_size(11.0)
                .text_color(theme.muted_foreground)
                .w(94.0)
                .truncate()
                .tooltip(t(lang, TextKey::Cost).to_owned());
            ui.row()
                .min_w(0.0)
                .items_center()
                .justify_end()
                .gap(8.0)
                .children(|ui| {
                    ui.text(cost_text.clone())
                        .text_size(12.0)
                        .font_medium()
                        .truncate()
                        .tooltip(cost_text.clone());
                    if unpriced
                        && ui
                            .button(t(lang, TextKey::SetPricing))
                            .ghost()
                            .small()
                            .clicked()
                    {
                        outcome.actions.push(CallLogsAction::OpenPricing {
                            provider_id: item.provider.clone().filter(|v| !v.is_empty()),
                            provider_name: item.provider_name.clone().filter(|v| !v.is_empty()),
                            model: if item.base_model.is_empty() {
                                item.model_label.clone()
                            } else {
                                item.base_model.clone()
                            },
                        });
                    }
                });
        });
    divider(ui);

    if let Some(value) = item.cost_breakdown.as_ref()
        && let Ok(breakdown) = serde_json::from_value::<CallLogCostBreakdown>(value.clone())
    {
        cost_breakdown_rows(ui, ctx, &breakdown);
    }

    plain_row(
        ui,
        lang,
        t(lang, TextKey::StreamingRequest),
        t(
            lang,
            if item.is_stream {
                TextKey::Yes
            } else {
                TextKey::No
            },
        ),
        false,
        false,
        None,
    );
    if let Some(effort) = item
        .reasoning_effort
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        plain_row(
            ui,
            lang,
            t(lang, TextKey::ReasoningEffort),
            effort,
            false,
            false,
            None,
        );
    }
    plain_row(
        ui,
        lang,
        t(lang, TextKey::EndReason),
        item.end_reason
            .as_deref()
            .filter(|value| !value.is_empty())
            .unwrap_or("-"),
        true,
        false,
        None,
    );
}

fn unit_price_text(unit: f64, currency: DisplayCurrency, rate: f64) -> String {
    let rate_valid = rate.is_finite() && rate > 0.0;
    let (symbol, value) = if currency == DisplayCurrency::Cny && rate_valid {
        ("¥", unit * rate)
    } else {
        ("$", unit)
    };
    let rounded = (value * 1_000_000.0).round() / 1_000_000.0;
    let mut text = format!("{rounded:.6}");
    while text.contains('.') && text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    format!("{symbol}{text}")
}

fn breakdown_unit(unit_prices: &Value, key: &str) -> f64 {
    unit_prices.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

fn cost_breakdown_rows(ui: &mut Ui<'_>, ctx: &CallLogsContext, breakdown: &CallLogCostBreakdown) {
    let lang = ctx.lang;
    let exact = |value: i64| format_exact_number(value as f64, ctx.number_locale);
    let money =
        |usd: f64| format_cost(Some(usd), ctx.currency, ctx.usd_cny_rate, ctx.number_locale);
    let unit = |key: &str| {
        unit_price_text(
            breakdown_unit(&breakdown.unit_prices, key),
            ctx.currency,
            ctx.usd_cny_rate,
        )
    };
    plain_row(
        ui,
        lang,
        &format!(
            "{} {} × {}",
            t(lang, TextKey::BillableInput),
            exact(breakdown.billable_input_tokens),
            unit("input")
        ),
        &money(breakdown.input_usd),
        false,
        false,
        None,
    );
    plain_row(
        ui,
        lang,
        &format!(
            "{} {} × {}",
            t(lang, TextKey::Output),
            exact(breakdown.billable_output_tokens),
            unit("output")
        ),
        &money(breakdown.output_usd),
        false,
        false,
        None,
    );
    plain_row(
        ui,
        lang,
        &format!("{} × {}", t(lang, TextKey::CacheRead), unit("cacheRead")),
        &money(breakdown.cache_read_usd),
        false,
        false,
        None,
    );
    plain_row(
        ui,
        lang,
        &format!("{} × {}", t(lang, TextKey::CacheWrite), unit("cacheWrite")),
        &money(breakdown.cache_write_usd),
        false,
        false,
        None,
    );
    if let Some(above) = breakdown.tier_above_tokens {
        plain_row(
            ui,
            lang,
            t(lang, TextKey::LongContextTiers),
            &format!("> {}", format_exact_number(above, ctx.number_locale)),
            false,
            false,
            None,
        );
    }
    if breakdown.clamped == Some(true) {
        plain_row(
            ui,
            lang,
            t(lang, TextKey::Clamped),
            t(lang, TextKey::UpstreamUsageInconsistent),
            false,
            false,
            None,
        );
    }
}

fn attempts_header_row(ui: &mut Ui<'_>, lang: Lang, widths: [f32; 8]) {
    let theme = ui.theme();
    let header_labels = [
        t(lang, TextKey::Attempt),
        t(lang, TextKey::Type),
        t(lang, TextKey::RequestedModel),
        t(lang, TextKey::Result),
        t(lang, TextKey::AttemptDuration),
        t(lang, TextKey::NextRetryWait),
        t(lang, TextKey::Error),
        t(lang, TextKey::RequestResponse),
    ];
    for (index, label) in header_labels.iter().enumerate() {
        attempt_cell(ui, widths[index], |ui| {
            ui.text((*label).to_owned())
                .text_size(11.0)
                .font_semibold()
                .text_color(theme.muted_foreground);
        });
    }
}

fn attempt_capture_cell(
    ui: &mut Ui<'_>,
    ctx: &CallLogsContext,
    item: &CallLogEntry,
    capture: AttemptCapture,
    outcome: &mut CallLogsOutcome,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let dot_color = match capture {
        AttemptCapture::Captured => theme.success,
        AttemptCapture::NotCaptured | AttemptCapture::Synthesized => {
            theme.muted_foreground.alpha(0.4)
        }
        AttemptCapture::Live => theme.accent,
    };
    ui.canvas(8.0, 8.0).paint(move |p| {
        p.rounded(cpui::Rect::new(0.0, 0.0, 8.0, 8.0), 4.0, dot_color);
    });
    match capture {
        AttemptCapture::Live => {
            ui.text(t(lang, TextKey::Processing).to_owned())
                .text_size(11.0)
                .text_color(theme.muted_foreground)
                .tooltip(
                    t(
                        lang,
                        TextKey::RequestInProgressBodyAndHeadersBecomeAvailableAfterCompletion,
                    )
                    .to_owned(),
                );
        }
        AttemptCapture::Synthesized => {
            let tip = t(lang, TextKey::NoUpstreamAttemptDetails).to_owned();
            if ui
                .button(t(lang, TextKey::ViewDetails))
                .link()
                .small()
                .tooltip(tip)
                .clicked()
            {
                outcome.actions.push(CallLogsAction::OpenDetail {
                    request_id: item.request_id.clone(),
                });
            }
        }
        AttemptCapture::Captured => {
            let tip = t(lang, TextKey::UpstreamRequestResponseCaptured).to_owned();
            if ui
                .button(t(lang, TextKey::ViewDetails))
                .link()
                .small()
                .tooltip(tip)
                .clicked()
            {
                outcome.actions.push(CallLogsAction::OpenDetail {
                    request_id: item.request_id.clone(),
                });
            }
        }
        AttemptCapture::NotCaptured => {
            let tip = t(
                lang,
                TextKey::NoBodyCapturedBodyCaptureIsOffOrThisRecordHasNoBodyEnableItInSet,
            )
            .to_owned();
            ui.text(t(lang, TextKey::NotCaptured).to_owned())
                .text_size(11.0)
                .text_color(theme.muted_foreground)
                .tooltip(tip);
        }
    }
}

/// 8 列尝试表（错误信息独占一列）。
fn attempts_section(
    ui: &mut Ui<'_>,
    ctx: &CallLogsContext,
    width: f32,
    visible_width: f32,
    item: &CallLogEntry,
    now_ms: i64,
    outcome: &mut CallLogsOutcome,
) {
    let lang = ctx.lang;
    let live_elapsed = display_duration_ms(item, now_ms);
    let rows = attempt_rows(item, live_elapsed);
    if rows.is_empty() {
        let muted = ui.theme().muted_foreground;
        ui.row().w_fill().min_w(0.0).children(|ui| {
            if ui
                .button(t(lang, TextKey::ViewRequestResponseDetails))
                .outline()
                .small()
                .icon(icons::icon_source("FileText", muted))
                .clicked()
            {
                outcome.actions.push(CallLogsAction::OpenDetail {
                    request_id: item.request_id.clone(),
                });
            }
        });
        return;
    }
    section_title(ui, lang, TextKey::RequestAttempts, "Info");
    let theme = ui.theme();
    // 尝试表不超出当前视口（旧版默认 1280 下「查看详情」直接可见）；窄于 960
    // 时保留最小宽并交给横向滚动。
    let natural_width = (width - 40.0).max(960.0);
    let viewport_cap = (visible_width - 40.0).max(960.0);
    let table_width = natural_width.min(viewport_cap);
    // 列宽：序号 / 类型 / 请求模型 / 结果 / 尝试耗时 / 下次重试等待 / 错误信息（弹性）/ 请求与响应。
    let fixed = [56.0, 88.0, 150.0, 92.0, 92.0, 116.0, 132.0];
    let fixed_sum: f32 = fixed.iter().sum();
    let error_width = (table_width - fixed_sum).max(220.0);
    let widths = [
        fixed[0],
        fixed[1],
        fixed[2],
        fixed[3],
        fixed[4],
        fixed[5],
        error_width,
        fixed[6],
    ];
    // 注意：不要在这里加 `overflow_hidden`——CPUI 的该样式沿主轴（列方向）
    // 不撑开容器高度，会导致尝试表容器高度崩塌、行溢出并盖住后续行（L-038）。
    ui.container(
        Style::column()
            .w(table_width)
            .min_w(table_width)
            .rounded(theme.radius)
            .border(1.0, theme.border.alpha(0.6)),
    )
    .children(|ui| {
        // 表头。
        ui.container(
            Style::row()
                .w(table_width)
                .items_center()
                .bg(theme.muted.alpha(0.4)),
        )
        .children(|ui| {
            attempts_header_row(ui, lang, widths);
        });
        ui.container(
            Style::row()
                .w(table_width)
                .h(1.0)
                .bg(theme.border.alpha(0.6)),
        );

        for row in &rows {
            ui.container(Style::row().w(table_width).min_w(table_width).items_start())
                .children(|ui| {
                    attempt_cell(ui, widths[0], |ui| {
                        ui.text(format!("#{}", row.attempt))
                            .mono()
                            .text_size(11.0)
                            .font_semibold();
                    });
                    attempt_cell(ui, widths[1], |ui| {
                        if row.kind == AttemptKind::Original {
                            ui.badge(t(lang, TextKey::Original));
                        } else {
                            ui.badge(t(lang, TextKey::RetryRequest)).primary();
                        }
                    });
                    attempt_cell(ui, widths[2], |ui| {
                        let tip = if row.model_text == row.provider || row.model_text == "-" {
                            row.provider.clone()
                        } else {
                            format!("{} · {}", row.provider, row.model_text)
                        };
                        ui.text(row.model_text.clone())
                            .mono()
                            .text_size(11.0)
                            .truncate()
                            .w_fill()
                            .tooltip(tip);
                    });
                    attempt_cell(ui, widths[3], |ui| match row.result {
                        AttemptResult::Live => {
                            ui.badge(t(lang, TextKey::Processing)).primary();
                        }
                        AttemptResult::Http(code) => {
                            ui.text(format!("HTTP {code}"))
                                .mono()
                                .text_size(11.0)
                                .font_medium();
                        }
                        AttemptResult::NoResponse => {
                            ui.text(t(lang, TextKey::NoResponse).to_owned())
                                .mono()
                                .text_size(11.0)
                                .font_medium();
                        }
                        AttemptResult::None => {
                            ui.text("-".to_owned()).mono().text_size(11.0);
                        }
                    });
                    attempt_cell(ui, widths[4], |ui| {
                        let text = row
                            .duration_ms
                            .map(format_duration)
                            .unwrap_or_else(|| "-".to_owned());
                        ui.text(text).mono().text_size(11.0).font_medium();
                    });
                    attempt_cell(ui, widths[5], |ui| {
                        let text = match row.wait_ms {
                            Some(wait) => format_duration(wait),
                            None => "-".to_owned(),
                        };
                        let tip = row.wait_source.as_deref().map(|source| match source {
                            "retry-after" => {
                                t(lang, TextKey::WaitHonoredFromUpstreamRetryAfterHeader).to_owned()
                            }
                            "backoff" => t(lang, TextKey::ExponentialBackoff).to_owned(),
                            other => other.to_owned(),
                        });
                        ui.text(text)
                            .mono()
                            .text_size(11.0)
                            .font_medium()
                            .when_some(tip, |label, tip| label.tooltip(tip));
                    });
                    attempt_cell(ui, widths[6], |ui| {
                        let text = row.error.clone().unwrap_or_else(|| "-".to_owned());
                        ui.text(text.clone())
                            .text_size(11.0)
                            .truncate()
                            .w_fill()
                            .tooltip(text);
                    });
                    attempt_cell(ui, widths[7], |ui| {
                        attempt_capture_cell(ui, ctx, item, row.capture, outcome);
                    });
                });
            ui.container(
                Style::row()
                    .w(table_width)
                    .h(1.0)
                    .bg(theme.border.alpha(0.4)),
            );
        }
    });
}

fn attempt_cell(ui: &mut Ui<'_>, width: f32, content: impl FnOnce(&mut Ui<'_>)) {
    ui.container(
        Style::row()
            .w(width)
            .min_w(width)
            .min_h(30.0)
            .items_center()
            .gap(4.0)
            .px(8.0)
            .py(5.0),
    )
    .children(content);
}
