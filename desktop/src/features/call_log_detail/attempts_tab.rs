//! 请求尝试 tab（P9 方案 §13.1，`AttemptsTab`）：执行式尝试卡（元信息 5 格、
//! 错误信息、捕获的上游请求 / 响应卡与 JSON 树、转换诊断）、流事件入口与
//! 执行轨迹列表（分页加载更多）。尝试卡 JSON 树走同步小树（U7 可点加载更多）。

use cpui::{Style, Ui};
use serde_json::Value;
use wr_viewmodel::call_log_detail::{
    attempt_upstream_curl, pretty_json, render_captured, trace_item_text,
};
use wr_viewmodel::dto::logs::{
    CallLogConversion, CallLogConversionDiagnostic, CallLogEntry, CallLogRetryAttempt,
};
use wr_viewmodel::format::{format_bytes, format_duration};
use wr_viewmodel::logs::format_log_datetime;

use crate::features::call_log_detail::shared::{copy_text_button, save_button};
use crate::features::call_log_detail::state::{
    AttemptCardUiState, CallLogDetailAction, CallLogDetailContext, CallLogDetailOutcome,
    CallLogDetailUiState, TRACE_PAGE_LIMIT,
};
use crate::ui::ClipboardFn;
use crate::ui::feedback::CopiedFeedback;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;
use crate::widgets::json_tree::JsonTreeState;

pub(crate) fn view(
    ui: &mut Ui<'_>,
    state: &mut CallLogDetailUiState,
    item: &CallLogEntry,
    ctx: &CallLogDetailContext<'_>,
    clipboard: &mut ClipboardFn,
    outcome: &mut CallLogDetailOutcome,
) {
    let lang = ctx.lang;
    let CallLogDetailUiState {
        derived,
        attempt_cards,
        trace_items,
        trace_loading,
        trace_loading_more,
        trace_error,
        trace_has_more,
        trace_next_offset,
        trace_open,
        trace_dialog,
        curl_dialog,
        copied,
        ..
    } = state;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    ui.column()
        .w_fill()
        .min_w(0.0)
        .gap(10.0)
        .fill()
        .children(|ui| {
            // 工具栏：标题 + 流事件入口。
            ui.row()
                .w_fill()
                .min_w(0.0)
                .flex_wrap()
                .items_center()
                .gap(8.0)
                .children(|ui| {
                    ui.text(t(lang, TextKey::RequestAttempts).to_owned())
                        .text_size(12.5)
                        .font_semibold();
                    let trace_count = trace_items.len();
                    let trace_label = if trace_count > 0 {
                        format!("{} ({trace_count})", t(lang, TextKey::StreamEvents))
                    } else {
                        t(lang, TextKey::StreamEvents).to_owned()
                    };
                    if ui
                        .button(trace_label)
                        .outline()
                        .small()
                        .icon(icons::icon_source("Layers", muted))
                        .disabled(trace_count == 0)
                        .clicked()
                    {
                        *trace_dialog = Some(
                            crate::features::call_log_detail::state::TraceDialogState::default(),
                        );
                    }
                });

            if derived.attempts.is_empty() {
                empty_hint(ui, t(lang, TextKey::NoRetryAttempts), 56.0);
            } else {
                for (index, attempt) in derived.attempts.iter().enumerate() {
                    let Some(card_state) = attempt_cards.get_mut(index) else {
                        continue;
                    };
                    attempt_card(
                        ui,
                        index,
                        attempt,
                        card_state,
                        ctx,
                        clipboard,
                        outcome,
                        copied,
                        curl_dialog,
                    );
                }
            }

            // 执行轨迹。
            if *trace_loading && trace_items.is_empty() {
                ui.text(t(lang, TextKey::LoadingDetails).to_owned())
                    .text_size(11.0)
                    .text_color(muted);
            } else if let Some(error) = trace_error.clone() {
                ui.row()
                    .w_fill()
                    .min_w(0.0)
                    .items_center()
                    .gap(8.0)
                    .children(|ui| {
                        ui.text(error)
                            .text_size(11.0)
                            .text_color(theme.danger)
                            .w_fill();
                        if ui
                            .button(t(lang, TextKey::Retry).to_owned())
                            .outline()
                            .small()
                            .clicked()
                        {
                            *trace_loading = true;
                            *trace_error = None;
                            outcome.actions.push(CallLogDetailAction::FetchTrace {
                                request_id: item.request_id.clone(),
                                offset: trace_next_offset.unwrap_or(0),
                                limit: TRACE_PAGE_LIMIT,
                            });
                        }
                    });
            } else if trace_items.is_empty() {
                ui.container(
                    Style::row()
                        .w_fill()
                        .min_w(0.0)
                        .px(10.0)
                        .py(6.0)
                        .rounded(theme.radius)
                        .border(1.0, theme.border),
                )
                .children(|ui| {
                    ui.text(
                        t(
                            lang,
                            TextKey::ExecutionAttemptOrStreamEventDetailsWereNotCaptured,
                        )
                        .to_owned(),
                    )
                    .text_size(11.0)
                    .text_color(muted);
                });
            } else {
                ui.text(format!(
                    "{} ({})",
                    t(lang, TextKey::ExecutionTrace),
                    trace_items.len()
                ))
                .text_size(12.0)
                .font_semibold()
                .text_color(muted);
                for (index, trace_item) in trace_items.iter().enumerate() {
                    let open = trace_open.contains(&index);
                    ui.container(
                        Style::column()
                            .w_fill()
                            .min_w(0.0)
                            .rounded(theme.radius)
                            .border(1.0, theme.border),
                    )
                    .children(|ui| {
                        let title = trace_item
                            .created_at
                            .as_deref()
                            .filter(|value| !value.is_empty())
                            .map(|created| {
                                format!("{} · {}", trace_item.kind, format_log_datetime(created))
                            })
                            .unwrap_or_else(|| trace_item.kind.clone());
                        let ((), response) = ui
                            .container(
                                Style::row()
                                    .w_fill()
                                    .min_w(0.0)
                                    .items_center()
                                    .px(10.0)
                                    .py(6.0),
                            )
                            .children_with_response(|ui| {
                                ui.text(title).text_size(11.0).font_semibold();
                            });
                        if response.clicked() {
                            if open {
                                trace_open.remove(&index);
                            } else {
                                trace_open.insert(index);
                            }
                        }
                        if open {
                            ui.container(Style::row().w_fill().h(1.0).bg(theme.border.alpha(0.6)));
                            ui.container(Style::column().w_fill().min_w(0.0).p(10.0))
                                .children(|ui| {
                                    ui.scroll().w_fill().max_h(320.0).children(|ui| {
                                        ui.text(trace_item_text(trace_item))
                                            .mono()
                                            .text_size(11.0)
                                            .text_color(muted)
                                            .selectable()
                                            .w_fill();
                                    });
                                });
                        }
                    });
                }
                if *trace_has_more {
                    let label = if *trace_loading_more {
                        t(lang, TextKey::LoadingDetails)
                    } else {
                        t(lang, TextKey::LoadMore)
                    };
                    if ui
                        .button(label.to_owned())
                        .outline()
                        .small()
                        .disabled(*trace_loading_more)
                        .clicked()
                    {
                        *trace_loading_more = true;
                        outcome.actions.push(CallLogDetailAction::FetchTrace {
                            request_id: item.request_id.clone(),
                            offset: trace_next_offset.unwrap_or(0),
                            limit: TRACE_PAGE_LIMIT,
                        });
                    }
                }
            }
        });
}

fn empty_hint(ui: &mut Ui<'_>, text: &str, height: f32) {
    let theme = ui.theme();
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .min_h(height)
            .items_center()
            .justify_center(),
    )
    .children(|ui| {
        ui.text(text.to_owned())
            .text_size(12.0)
            .text_color(theme.muted_foreground);
    });
}

#[allow(clippy::too_many_arguments)]
fn attempt_header(
    ui: &mut Ui<'_>,
    lang: Lang,
    index: usize,
    attempt: &CallLogRetryAttempt,
    strategy: Option<String>,
    diagnostics_len: usize,
    is_original: bool,
    upstream_curl: &str,
    curl_dialog: &mut Option<String>,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    // 标题行。
    ui.container(
        Style::row()
            .w_fill()
            .min_w(0.0)
            .flex_wrap()
            .items_center()
            .gap(6.0)
            .px(12.0)
            .py(8.0),
    )
    .children(|ui| {
        ui.container(
            Style::row()
                .w(22.0)
                .h(22.0)
                .items_center()
                .justify_center()
                .rounded(11.0)
                .bg(theme.accent.alpha(0.12)),
        )
        .children(|ui| {
            ui.text(format!("{}", index + 1))
                .text_size(11.0)
                .font_bold()
                .text_color(theme.accent);
        });
        ui.text(format!(
            "{} #{}",
            t(lang, TextKey::Attempt),
            attempt.attempt
        ))
        .text_size(12.5)
        .font_semibold();
        if let Some(attempt_id) = attempt
            .attempt_id
            .clone()
            .flatten()
            .filter(|value| !value.is_empty())
        {
            ui.text(attempt_id.clone())
                .mono()
                .text_size(10.5)
                .text_color(muted)
                .tooltip(t(lang, TextKey::AttemptID).to_owned());
        }
        if is_original {
            let _ = ui.badge(t(lang, TextKey::Original).to_owned());
        } else {
            let badge = ui.badge(t(lang, TextKey::RetryRequest).to_owned());
            badge.primary();
        }
        if let Some(code) = attempt.status_code {
            if code > 0 {
                let badge = ui.badge(format!("HTTP {code}"));
                if code < 400 {
                    badge.success();
                } else {
                    badge.danger();
                }
            } else {
                ui.badge(t(lang, TextKey::NoResponse).to_owned()).warning();
            }
        }
        if attempt.r#final {
            ui.badge(t(lang, TextKey::FinalAttempt).to_owned())
                .success();
        }
        if let Some(strategy) = strategy.clone() {
            let _ = ui.badge(strategy);
        }
        if diagnostics_len > 0 {
            let badge = ui.badge(format!(
                "{} {}",
                t(lang, TextKey::Diagnostics),
                diagnostics_len
            ));
            badge.warning();
        }
        ui.spacer();
        if ui
            .button(t(lang, TextKey::ReplayAsCURL).to_owned())
            .outline()
            .small()
            .icon(icons::icon_source("Terminal", muted))
            .disabled(upstream_curl.is_empty())
            .clicked()
        {
            *curl_dialog = Some(upstream_curl.to_owned());
        }
    });
}

fn attempt_meta_grid(ui: &mut Ui<'_>, lang: Lang, attempt: &CallLogRetryAttempt) {
    // 元信息 5 格（宽 5 列 / 窄 2 列）。
    let cols = if ui.available_width() >= 760.0 { 5 } else { 2 };
    let provider = attempt
        .provider
        .clone()
        .flatten()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "-".to_owned());
    let model = attempt
        .model
        .clone()
        .flatten()
        .filter(|value| !value.is_empty());
    let provider_text = match model {
        Some(model) => format!("{provider} · {model}"),
        None => provider,
    };
    let started_at = attempt
        .started_at
        .clone()
        .flatten()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "-".to_owned());
    let duration_text = attempt
        .duration_ms
        .flatten()
        .map(format_duration)
        .unwrap_or_else(|| "-".to_owned());
    let wait_text = if attempt.r#final {
        "-".to_owned()
    } else {
        format_duration(attempt.delay_ms)
    };
    let wait_tip = attempt
        .wait_source
        .clone()
        .flatten()
        .map(|source| match source.as_str() {
            "retry-after" => t(lang, TextKey::WaitHonoredFromUpstreamRetryAfterHeader).to_owned(),
            "backoff" => t(lang, TextKey::ExponentialBackoff).to_owned(),
            other => other.to_owned(),
        });
    let account = attempt
        .account
        .clone()
        .flatten()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "-".to_owned());
    ui.grid_cols(cols as u32).w_fill().gap(8.0).children(|ui| {
        meta_cell(ui, t(lang, TextKey::Provider), &provider_text, true, None);
        meta_cell(ui, t(lang, TextKey::StartedAt), &started_at, true, None);
        meta_cell(
            ui,
            t(lang, TextKey::AttemptDuration),
            &duration_text,
            true,
            None,
        );
        meta_cell(
            ui,
            t(lang, TextKey::NextRetryWait),
            &wait_text,
            true,
            wait_tip,
        );
        meta_cell(ui, t(lang, TextKey::Account), &account, true, None);
    });
}

fn attempt_error_box(ui: &mut Ui<'_>, lang: Lang, attempt: &CallLogRetryAttempt) {
    let theme = ui.theme();
    // 错误信息。
    if let Some(error) = attempt
        .error
        .clone()
        .flatten()
        .filter(|value| !value.is_empty())
    {
        ui.container(
            Style::column()
                .w_fill()
                .min_w(0.0)
                .gap(4.0)
                .p(8.0)
                .rounded(theme.radius)
                .border(1.0, theme.danger.alpha(0.25))
                .bg(theme.danger.alpha(0.05)),
        )
        .children(|ui| {
            ui.row().items_center().gap(6.0).children(|ui| {
                icons::draw(ui, "CircleAlert", 13.0, theme.danger);
                ui.text(t(lang, TextKey::Error).to_owned())
                    .text_size(11.0)
                    .font_semibold()
                    .text_color(theme.danger);
            });
            ui.container(
                Style::row()
                    .w_fill()
                    .min_w(0.0)
                    .p(8.0)
                    .rounded(theme.radius_sm)
                    .border(1.0, theme.danger.alpha(0.25))
                    .bg(theme.danger.alpha(0.08)),
            )
            .children(|ui| {
                ui.text(error)
                    .text_size(11.0)
                    .text_color(theme.danger)
                    .selectable()
                    .w_fill();
            });
        });
    }
}

fn attempt_uncaptured_hint(ui: &mut Ui<'_>, lang: Lang, has_request: bool, has_response: bool) {
    let muted = ui.theme().muted_foreground;
    // 未捕获提示（显式说明，不以空白代替）。
    if !has_request || !has_response {
        ui.row()
            .w_fill()
            .min_w(0.0)
            .flex_wrap()
            .gap(12.0)
            .children(|ui| {
                if !has_request {
                    ui.text(t(lang, TextKey::UpstreamRequestNotCaptured).to_owned())
                        .text_size(11.0)
                        .text_color(muted);
                }
                if !has_response {
                    ui.text(t(lang, TextKey::UpstreamResponseNotCaptured).to_owned())
                        .text_size(11.0)
                        .text_color(muted);
                }
            });
    }
}

#[allow(clippy::too_many_arguments)]
fn attempt_request_card(
    ui: &mut Ui<'_>,
    lang: Lang,
    attempt: &CallLogRetryAttempt,
    request_text: &str,
    request_headers_text: &str,
    has_request: bool,
    has_request_headers: bool,
    card_state: &mut AttemptCardUiState,
    copied: &mut Option<CopiedFeedback>,
    clipboard: &mut ClipboardFn,
    outcome: &mut CallLogDetailOutcome,
) {
    // 捕获卡：上游请求。
    if has_request {
        card_state.request_body_tree.sync(request_text);
        if has_request_headers {
            card_state.request_headers_tree.sync(request_headers_text);
        }
        captured_card_header(
            ui,
            lang,
            request_text,
            copied,
            clipboard,
            "attempt-{index}-request",
            "attempt-request",
            attempt.attempt,
            "json",
            outcome,
            &mut card_state.show_request,
            TextKey::UpstreamRequest,
            Some(t(lang, TextKey::SanitizedAuthHeadersRemoved).to_owned()),
        );
        if card_state.show_request {
            captured_body(
                ui,
                lang,
                has_request_headers,
                |ui, label| {
                    captured_section(ui, lang, label, &mut card_state.request_headers_tree);
                },
                |ui, label| {
                    captured_section(ui, lang, label, &mut card_state.request_body_tree);
                },
                t(lang, TextKey::RequestHeaders),
                t(lang, TextKey::RequestBody),
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn attempt_response_card(
    ui: &mut Ui<'_>,
    lang: Lang,
    attempt: &CallLogRetryAttempt,
    response_text: &str,
    headers_text: &str,
    has_response: bool,
    has_headers: bool,
    card_state: &mut AttemptCardUiState,
    copied: &mut Option<CopiedFeedback>,
    clipboard: &mut ClipboardFn,
    outcome: &mut CallLogDetailOutcome,
) {
    // 捕获卡：上游响应。
    if has_response {
        card_state.response_body_tree.sync(response_text);
        if has_headers {
            card_state.response_headers_tree.sync(headers_text);
        }
        let response_note = attempt.upstream_response_size.flatten().map(|size| {
            let mut note = format_bytes(size);
            if attempt.upstream_response_truncated == Some(true) {
                note.push_str(" · ");
                note.push_str(t(lang, TextKey::Truncated));
            }
            note
        });
        captured_card_header(
            ui,
            lang,
            response_text,
            copied,
            clipboard,
            "attempt-{index}-response",
            "attempt-response",
            attempt.attempt,
            "txt",
            outcome,
            &mut card_state.show_response,
            TextKey::UpstreamResponse,
            response_note,
        );
        if card_state.show_response {
            captured_body(
                ui,
                lang,
                has_headers,
                |ui, label| {
                    captured_section(ui, lang, label, &mut card_state.response_headers_tree);
                },
                |ui, label| {
                    captured_section(ui, lang, label, &mut card_state.response_body_tree);
                },
                t(lang, TextKey::ResponseHeaders),
                t(lang, TextKey::ResponseBody),
            );
        }
    }
}

fn attempt_diagnostics(
    ui: &mut Ui<'_>,
    lang: Lang,
    diagnostics: &[CallLogConversionDiagnostic],
    card_state: &mut AttemptCardUiState,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    // 转换诊断（折叠）。
    if !diagnostics.is_empty() {
        ui.container(
            Style::column()
                .w_fill()
                .min_w(0.0)
                .rounded(theme.radius)
                .border(1.0, theme.border),
        )
        .children(|ui| {
            ui.container(
                Style::row()
                    .w_fill()
                    .min_w(0.0)
                    .items_center()
                    .gap(6.0)
                    .px(10.0)
                    .py(6.0),
            )
            .children(|ui| {
                if ui
                    .button(t(lang, TextKey::ConversionDiagnostics).to_owned())
                    .ghost()
                    .small()
                    .icon(icons::icon_source(
                        if card_state.diagnostics_open {
                            "ChevronDown"
                        } else {
                            "ChevronRight"
                        },
                        muted,
                    ))
                    .clicked()
                {
                    card_state.diagnostics_open = !card_state.diagnostics_open;
                }
            });
            if card_state.diagnostics_open {
                ui.container(Style::row().w_fill().h(1.0).bg(theme.border.alpha(0.6)));
                ui.container(Style::column().w_fill().min_w(0.0).gap(2.0).p(10.0))
                    .children(|ui| {
                        for (diagnostic_index, diagnostic) in diagnostics.iter().enumerate() {
                            ui.text(format!(
                                "{} {} — {}",
                                diagnostic.code, diagnostic.path, diagnostic.detail
                            ))
                            .text_size(11.0)
                            .text_color(muted)
                            .when(diagnostic_index > 0, |text| text)
                            .w_fill();
                        }
                    });
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn attempt_card(
    ui: &mut Ui<'_>,
    index: usize,
    attempt: &CallLogRetryAttempt,
    card_state: &mut AttemptCardUiState,
    ctx: &CallLogDetailContext<'_>,
    clipboard: &mut ClipboardFn,
    outcome: &mut CallLogDetailOutcome,
    copied: &mut Option<CopiedFeedback>,
    curl_dialog: &mut Option<String>,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let has_request = attempt.upstream_request.is_some();
    let request_text = attempt
        .upstream_request
        .as_ref()
        .map(render_captured)
        .unwrap_or_default();
    let request_headers_map = attempt
        .upstream_request_headers
        .as_ref()
        .and_then(Value::as_object)
        .filter(|map| !map.is_empty());
    let has_request_headers = request_headers_map.is_some();
    let request_headers_text = attempt
        .upstream_request_headers
        .as_ref()
        .filter(|value| value.as_object().is_some_and(|map| !map.is_empty()))
        .map(pretty_json)
        .unwrap_or_default();
    let response_text = attempt
        .upstream_response
        .clone()
        .flatten()
        .filter(|text| !text.is_empty())
        .unwrap_or_default();
    let has_response = !response_text.is_empty();
    let headers_map = attempt
        .upstream_headers
        .as_ref()
        .and_then(Value::as_object)
        .filter(|map| !map.is_empty());
    let has_headers = headers_map.is_some();
    let headers_text = attempt
        .upstream_headers
        .as_ref()
        .filter(|value| value.as_object().is_some_and(|map| !map.is_empty()))
        .map(pretty_json)
        .unwrap_or_default();
    let conversion: Option<CallLogConversion> = attempt
        .conversion
        .as_ref()
        .and_then(|value| serde_json::from_value::<CallLogConversion>(value.clone()).ok());
    let strategy = conversion
        .as_ref()
        .and_then(|conversion| conversion.strategy.as_ref())
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let diagnostics: &[CallLogConversionDiagnostic] = conversion
        .as_ref()
        .and_then(|conversion| conversion.diagnostics.as_deref())
        .unwrap_or(&[]);
    let is_original = attempt.attempt <= 1;
    let upstream_curl = attempt_upstream_curl(attempt);

    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .rounded(theme.radius_lg)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.18)),
    )
    .children(|ui| {
        attempt_header(
            ui,
            lang,
            index,
            attempt,
            strategy,
            diagnostics.len(),
            is_original,
            &upstream_curl,
            curl_dialog,
        );
        ui.container(Style::column().w_fill().min_w(0.0).gap(10.0).p(12.0))
            .children(|ui| {
                attempt_meta_grid(ui, lang, attempt);
                attempt_error_box(ui, lang, attempt);
                attempt_uncaptured_hint(ui, lang, has_request, has_response);
                if has_request {
                    attempt_request_card(
                        ui,
                        lang,
                        attempt,
                        &request_text,
                        &request_headers_text,
                        has_request,
                        has_request_headers,
                        card_state,
                        copied,
                        clipboard,
                        outcome,
                    );
                }
                if has_response {
                    attempt_response_card(
                        ui,
                        lang,
                        attempt,
                        &response_text,
                        &headers_text,
                        has_response,
                        has_headers,
                        card_state,
                        copied,
                        clipboard,
                        outcome,
                    );
                }
                if !diagnostics.is_empty() {
                    attempt_diagnostics(ui, lang, diagnostics, card_state);
                }
            });
    });
}

fn meta_cell(ui: &mut Ui<'_>, label: &str, value: &str, mono: bool, tooltip: Option<String>) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .gap(2.0)
            .p(8.0)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.4)),
    )
    .children(|ui| {
        ui.text(label.to_owned())
            .text_size(10.5)
            .font_medium()
            .text_color(muted);
        ui.text(value.to_owned())
            .text_size(10.5)
            .text_color(muted)
            .when(mono, |text| text.mono())
            .w_fill()
            .tooltip(tooltip.unwrap_or_else(|| value.to_owned()));
    });
}

#[allow(clippy::too_many_arguments)]
fn captured_card_header(
    ui: &mut Ui<'_>,
    lang: Lang,
    content: &str,
    copied: &mut Option<CopiedFeedback>,
    clipboard: &mut ClipboardFn,
    copy_key: &str,
    file_prefix: &str,
    attempt_number: i64,
    extension: &str,
    outcome: &mut CallLogDetailOutcome,
    open: &mut bool,
    label: TextKey,
    note: Option<String>,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let is_open = *open;
    ui.container(
        Style::row()
            .w_fill()
            .min_w(0.0)
            .flex_wrap()
            .items_center()
            .gap(8.0)
            .px(10.0)
            .py(6.0),
    )
    .children(|ui| {
        if ui
            .button(t(lang, label).to_owned())
            .ghost()
            .small()
            .icon(icons::icon_source(
                if is_open {
                    "ChevronDown"
                } else {
                    "ChevronRight"
                },
                muted,
            ))
            .clicked()
        {
            *open = !is_open;
        }
        let has_note = note.is_some();
        if let Some(note) = note {
            ui.text(note)
                .text_size(11.0)
                .text_color(muted)
                .truncate()
                .w_fill();
        }
        if is_open {
            if !has_note {
                ui.spacer();
            }
            copy_text_button(
                ui, lang, copied, clipboard, copy_key, content, "Copy", false,
            );
            let base = format!("{file_prefix}-{attempt_number}");
            save_button(ui, lang, &base, extension, content, false, outcome);
        }
    });
}

fn captured_body(
    ui: &mut Ui<'_>,
    _lang: Lang,
    has_headers: bool,
    headers_section: impl FnOnce(&mut Ui<'_>, &str),
    body_section: impl FnOnce(&mut Ui<'_>, &str),
    headers_label: &str,
    body_label: &str,
) {
    ui.container(Style::column().w_fill().min_w(0.0).p(10.0))
        .children(|ui| {
            let split = has_headers && ui.available_width() >= 680.0;
            if split {
                ui.row()
                    .w_fill()
                    .min_w(0.0)
                    .items_start()
                    .gap(8.0)
                    .children(|ui| {
                        ui.column().w(230.0).min_w(230.0).children(|ui| {
                            headers_section(ui, headers_label);
                        });
                        ui.column().w_fill().min_w(0.0).children(|ui| {
                            body_section(ui, body_label);
                        });
                    });
            } else if has_headers {
                ui.column().w_fill().min_w(0.0).gap(8.0).children(|ui| {
                    headers_section(ui, headers_label);
                    body_section(ui, body_label);
                });
            } else {
                body_section(ui, body_label);
            }
        });
}

fn captured_section(ui: &mut Ui<'_>, lang: Lang, label: &str, tree: &mut JsonTreeState) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .rounded(theme.radius)
            .border(1.0, theme.border),
    )
    .children(|ui| {
        ui.container(
            Style::row()
                .w_fill()
                .min_w(0.0)
                .items_center()
                .gap(6.0)
                .px(10.0)
                .py(4.0),
        )
        .children(|ui| {
            ui.text(label.to_owned())
                .text_size(11.0)
                .font_semibold()
                .text_color(muted);
            if tree.has_containers() {
                ui.spacer();
                let all_open = tree.all_open();
                let toggle_label = t(
                    lang,
                    if all_open {
                        TextKey::CollapseAll
                    } else {
                        TextKey::ExpandAll
                    },
                )
                .to_owned();
                if ui
                    .button("")
                    .icon(icons::icon_source(
                        if all_open {
                            "ChevronsDownUp"
                        } else {
                            "ChevronsUpDown"
                        },
                        muted,
                    ))
                    .icon_only()
                    .ghost()
                    .small()
                    .tooltip(toggle_label.clone())
                    .aria_label(toggle_label)
                    .clicked()
                {
                    tree.toggle_all();
                }
            }
        });
        ui.container(Style::row().w_fill().h(1.0).bg(theme.border.alpha(0.5)));
        tree.view(ui, lang);
    });
}
