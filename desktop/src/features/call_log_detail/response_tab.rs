//! 响应 tab（P9 方案 §12/§13，`ResponseTab`）：内容预览 / JSON 原文双模式、
//! 流事件入口、HTTP 状态、终端态摘要条（未捕获 usage 不补 0）、响应流渲染
//! （reasoning 折叠 / Markdown / 工具卡 / refusal）、响应头折叠块。

use cpui::{Style, Ui};
use wr_viewmodel::dto::logs::CallLogEntry;
use wr_viewmodel::format::format_exact_number;
use wr_viewmodel::logs::{PreviewFormat, ResponseSummary, ResponseTerminal, WireProtocol};

use crate::features::call_log_detail::shared::{
    copy_text_button, empty_body_hint, exact_or_dash, headers_block, save_button,
};
use crate::features::call_log_detail::state::{
    CallLogDetailAction, CallLogDetailContext, CallLogDetailOutcome, CallLogDetailUiState,
    ResponseBodyMode, ResponseFlowData, TraceDialogState,
};
use crate::ui::ClipboardFn;
use crate::ui::feedback;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;
use crate::widgets::log_body::LogBodyProps;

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
        detail: detail_slot,
        response_mode,
        response_body_panel,
        log_body_service,
        derived,
        response_headers_open,
        flow_reasoning_open,
        copied,
        trace_items,
        trace_dialog,
        ..
    } = state;
    let Some(detail) = detail_slot.as_ref() else {
        return;
    };
    let preview_available = derived.response_preview.format == PreviewFormat::Response;
    if !preview_available && *response_mode == ResponseBodyMode::Preview {
        *response_mode = ResponseBodyMode::Json;
    }
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let status_text = format!(
        "HTTP {}",
        if item.status_code != 0 {
            item.status_code.to_string()
        } else {
            "-".to_owned()
        }
    );
    let trace_count = trace_items.len();
    ui.column()
        .w_fill()
        .min_w(0.0)
        .gap(10.0)
        .fill()
        .children(|ui| {
            // 工具栏。
            ui.row()
                .w_fill()
                .min_w(0.0)
                .flex_wrap()
                .items_center()
                .gap(8.0)
                .children(|ui| {
                    let _ = ui.with_theme(crate::ui::theme::segmented_theme(&ui.theme()), |ui| {
                        ui.segmented(&mut *response_mode)
                            .small()
                            .aria_label(t(lang, TextKey::ResponseBody))
                            .children(|group| {
                                if preview_available {
                                    group.item(
                                        ResponseBodyMode::Preview,
                                        t(lang, TextKey::ContentPreview),
                                    );
                                }
                                group.item(ResponseBodyMode::Json, t(lang, TextKey::JSONRaw));
                            })
                    });
                    if *response_mode == ResponseBodyMode::Json && derived.response_body.is_some() {
                        let filter_aria = format!(
                            "{} {} JSON",
                            t(lang, TextKey::Filter),
                            t(lang, TextKey::ResponseBody)
                        );
                        ui.text_input(&mut response_body_panel.query)
                            .icon(icons::icon_source("Search", muted))
                            .placeholder(t(lang, TextKey::FilterJSON).to_owned())
                            .aria_label(filter_aria)
                            .w(190.0)
                            .small();
                    }
                    ui.spacer();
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
                        *trace_dialog = Some(TraceDialogState::default());
                    }
                    ui.text(status_text.clone())
                        .text_size(11.0)
                        .font_semibold()
                        .text_color(if item.ok { muted } else { theme.danger });
                    if let Some(body) = derived.response_body.as_ref() {
                        copy_text_button(
                            ui,
                            lang,
                            copied,
                            clipboard,
                            "response-body-copy",
                            body.text.as_str(),
                            "Copy",
                            false,
                        );
                        save_button(
                            ui,
                            lang,
                            "response-body",
                            "json",
                            body.text.as_str(),
                            false,
                            outcome,
                        );
                    }
                });

            // 终端态 + usage 摘要条（没有任何证据时整行不渲染）。
            let summary = &derived.summary;
            if summary.terminal != ResponseTerminal::Unknown
                || summary.finish_reason.is_some()
                || summary.usage.is_some()
            {
                summary_bar(ui, summary, lang, ctx.number_locale);
            }

            // 内容区。
            let response_active = *response_mode == ResponseBodyMode::Preview && preview_available;
            if response_active {
                if derived.flow.content.is_empty()
                    && derived.flow.reasoning.is_empty()
                    && derived.flow.refusal.is_empty()
                    && derived.flow.tools.is_empty()
                {
                    empty_body_hint(ui, lang, None, TextKey::NoResponseBody);
                } else {
                    if derived.flow.truncated {
                        ui.text(t(lang, TextKey::ResponsePreviewTruncated).to_owned())
                            .text_size(11.0)
                            .text_color(muted)
                            .w_fill();
                    }
                    derived.flow.ensure_docs();
                    flow_view(
                        ui,
                        &derived.flow,
                        derived.response_preview.protocol,
                        flow_reasoning_open,
                        copied,
                        clipboard,
                        lang,
                        outcome,
                    );
                }
            } else if let Some(body) = derived.response_body.as_ref() {
                let props = LogBodyProps {
                    lang,
                    number_locale: ctx.number_locale,
                    title: t(lang, TextKey::ResponseBody),
                    subtitle: Some(&status_text),
                    subtitle_error: !item.ok,
                    hide_toolbar_search: true,
                };
                response_body_panel.view(ui, log_body_service, Some(body), &props, clipboard);
            } else {
                empty_body_hint(
                    ui,
                    lang,
                    detail.response_body_capture_status.as_deref(),
                    TextKey::NoResponseBody,
                );
            }

            // 响应头折叠块。
            headers_block(
                ui,
                lang,
                t(lang, TextKey::ResponseHeaders),
                t(lang, TextKey::NoResponseHeaders),
                detail.response_headers.as_ref(),
                response_headers_open,
                copied,
                "response-headers-copy",
                clipboard,
                outcome,
            );
        });
}

/// 终端态 + finish/incomplete 原因 + usage（只来自实际捕获，缺失显示 `-`）。
fn summary_bar(
    ui: &mut Ui<'_>,
    summary: &ResponseSummary,
    lang: Lang,
    number_locale: wr_viewmodel::format::NumberUnitLocale,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    ui.container(
        Style::row()
            .w_fill()
            .min_w(0.0)
            .flex_wrap()
            .items_center()
            .gap(10.0)
            .px(10.0)
            .py(6.0)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.15)),
    )
    .children(|ui| {
        match summary.terminal {
            ResponseTerminal::Complete => {
                ui.badge(t(lang, TextKey::Completed).to_owned()).success();
            }
            ResponseTerminal::Failed => {
                ui.badge(t(lang, TextKey::Failed).to_owned()).danger();
            }
            ResponseTerminal::Incomplete => {
                ui.badge(t(lang, TextKey::Incomplete).to_owned()).warning();
            }
            ResponseTerminal::Unknown => {
                ui.badge(t(lang, TextKey::TerminalStateUnknown).to_owned())
                    .warning();
            }
        }
        if let Some(reason) = summary.finish_reason.as_deref() {
            ui.text(format!("{}: {reason}", t(lang, TextKey::EndReason)))
                .text_size(10.5)
                .text_color(muted);
        }
        if let Some(reason) = summary.incomplete_reason.as_deref() {
            ui.text(format!("{}: {reason}", t(lang, TextKey::IncompleteReason)))
                .text_size(10.5)
                .text_color(theme.danger);
        }
        if let Some(usage) = summary.usage.as_ref() {
            ui.spacer();
            ui.text(format!(
                "{} {}",
                t(lang, TextKey::Input),
                exact_or_dash(usage.input, number_locale)
            ))
            .mono()
            .text_size(10.5)
            .text_color(muted);
            ui.text(format!(
                "{} {}",
                t(lang, TextKey::Output),
                exact_or_dash(usage.output, number_locale)
            ))
            .mono()
            .text_size(10.5)
            .text_color(muted);
            if let Some(reasoning) = usage.reasoning {
                ui.text(format!(
                    "Thinking {}",
                    format_exact_number(reasoning, number_locale)
                ))
                .mono()
                .text_size(10.5)
                .text_color(muted);
            }
            if let Some(cache_read) = usage.cache_read {
                ui.text(format!(
                    "{} {}",
                    t(lang, TextKey::CacheRead),
                    format_exact_number(cache_read, number_locale)
                ))
                .mono()
                .text_size(10.5)
                .text_color(muted);
            }
            ui.text(format!(
                "{} {}",
                t(lang, TextKey::Total),
                exact_or_dash(usage.total, number_locale)
            ))
            .mono()
            .text_size(10.5)
            .text_color(muted);
        }
    });
}

/// 响应流渲染：reasoning 折叠块（琥珀虚线框）→ 正文 Markdown → refusal 红块
/// → 工具调用卡片；协议未识别时底部提示按原文解析。
#[allow(clippy::too_many_arguments)]
fn flow_view(
    ui: &mut Ui<'_>,
    flow: &ResponseFlowData,
    protocol: WireProtocol,
    reasoning_open: &mut bool,
    copied: &mut Option<feedback::CopiedFeedback>,
    clipboard: &mut ClipboardFn,
    lang: Lang,
    outcome: &mut CallLogDetailOutcome,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .gap(10.0)
            .p(10.0)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.1)),
    )
    .children(|ui| {
        if !flow.reasoning.is_empty() {
            ui.container(
                Style::column()
                    .w_fill()
                    .min_w(0.0)
                    .gap(6.0)
                    .p(8.0)
                    .rounded(theme.radius)
                    .border(1.0, theme.warning.alpha(0.4))
                    .border_dashed()
                    .bg(theme.warning.alpha(0.06)),
            )
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .min_w(0.0)
                    .items_center()
                    .gap(6.0)
                    .children(|ui| {
                        let marker = if *reasoning_open { "▾" } else { "▸" };
                        if ui
                            .button(format!("{marker} ◆ REASONING"))
                            .ghost()
                            .small()
                            .tooltip(t(lang, TextKey::ReasoningThinking).to_owned())
                            .clicked()
                        {
                            *reasoning_open = !*reasoning_open;
                        }
                        ui.spacer();
                        ui.text(format!("{} chars", flow.reasoning.encode_utf16().count()))
                            .text_size(10.0)
                            .text_color(muted);
                    });
                if *reasoning_open
                    && let Some(doc) = &flow.reasoning_doc
                    && let Some(url) = doc.view(ui)
                {
                    outcome.actions.push(CallLogDetailAction::OpenUrl { url });
                }
            });
        }
        if let Some(doc) = &flow.content_doc
            && let Some(url) = doc.view(ui)
        {
            outcome.actions.push(CallLogDetailAction::OpenUrl { url });
        }
        if !flow.refusal.is_empty() {
            ui.container(
                Style::column()
                    .w_fill()
                    .min_w(0.0)
                    .p(8.0)
                    .rounded(theme.radius)
                    .border(1.0, theme.danger.alpha(0.3))
                    .bg(theme.danger.alpha(0.06)),
            )
            .children(|ui| {
                ui.text(flow.refusal.clone())
                    .text_size(12.0)
                    .text_color(theme.danger)
                    .selectable()
                    .w_fill();
            });
        }
        for (index, (name, args)) in flow.tools.iter().enumerate() {
            let pretty = serde_json::from_str::<serde_json::Value>(args)
                .map(|value| wr_viewmodel::call_log_detail::pretty_json(&value))
                .unwrap_or_else(|_| args.clone());
            ui.container(
                Style::column()
                    .w_fill()
                    .min_w(0.0)
                    .gap(4.0)
                    .p(8.0)
                    .rounded(theme.radius)
                    .border(1.0, theme.border)
                    .bg(theme.muted.alpha(0.25)),
            )
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .min_w(0.0)
                    .items_center()
                    .gap(6.0)
                    .children(|ui| {
                        ui.text(name.clone())
                            .mono()
                            .text_size(12.0)
                            .font_semibold()
                            .text_color(theme.accent);
                        ui.badge(t(lang, TextKey::ToolCall).to_owned()).primary();
                        ui.spacer();
                        let key = format!("flow-tool:{index}");
                        let copied_now = feedback::is_copied(copied, &key);
                        let label = if copied_now {
                            t(lang, TextKey::Copied)
                        } else {
                            t(lang, TextKey::CopyArgs)
                        };
                        if ui.button(label.to_owned()).link().small().clicked() {
                            feedback::copy_value(ui, copied, clipboard, lang, &key, &pretty);
                        }
                    });
                ui.container(
                    Style::column()
                        .w_fill()
                        .min_w(0.0)
                        .p(8.0)
                        .rounded(theme.radius_sm)
                        .border(1.0, theme.border)
                        .bg(theme.muted.alpha(0.35)),
                )
                .children(|ui| {
                    ui.scroll().w_fill().max_h(200.0).children(|ui| {
                        ui.text(pretty).mono().text_size(11.0).selectable().w_fill();
                    });
                });
            });
        }
        if protocol == WireProtocol::Unknown {
            ui.badge(t(lang, TextKey::ProtocolNotRecognizedParsedAsRawText).to_owned())
                .warning();
        }
    });
}
