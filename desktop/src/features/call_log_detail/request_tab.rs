//! 请求 tab（P9 方案 §13.1，`RequestTab`）：正文模式切换（对话阅览 / JSON
//! 原文）、cURL 重放（L2：origin 取网关展示端点、协议取日志记录的 protocol）、
//! 会话查看器与正文面板、复制 / 另存原始文本、请求头折叠块。

use cpui::{Style, Ui};
use serde_json::Value;
use wr_viewmodel::call_log_detail::{
    CurlSource, generate_curl, protocol_path_for_log, wire_protocol_for_log,
};
use wr_viewmodel::dto::logs::{CallLogEntry, RequestLogDetail};
use wr_viewmodel::logs::PreviewFormat;

use crate::features::call_log_detail::shared::{
    copy_text_button, empty_body_hint, headers_block, save_button,
};
use crate::features::call_log_detail::state::{
    CallLogDetailContext, CallLogDetailOutcome, CallLogDetailUiState, RequestBodyMode,
};
use crate::ui::ClipboardFn;
use crate::ui::i18n::{TextKey, t};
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
        request_mode,
        conversation,
        request_body_panel,
        log_body_service,
        derived,
        request_headers_open,
        copied,
        curl_dialog,
        ..
    } = state;
    let Some(detail) = detail_slot.as_ref() else {
        return;
    };
    let conversation_available = derived.request_preview.format == PreviewFormat::Conversation;
    if !conversation_available && *request_mode == RequestBodyMode::Conversation {
        *request_mode = RequestBodyMode::Json;
    }
    let theme = ui.theme();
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
                        ui.segmented(&mut *request_mode)
                            .small()
                            .aria_label(t(lang, TextKey::RequestDetailSections))
                            .children(|group| {
                                if conversation_available {
                                    group.item(
                                        RequestBodyMode::Conversation,
                                        t(lang, TextKey::Conversation),
                                    );
                                }
                                group.item(RequestBodyMode::Json, t(lang, TextKey::JSONRaw));
                            })
                    });
                    if ui
                        .button(t(lang, TextKey::ReplayAsCURL).to_owned())
                        .outline()
                        .small()
                        .icon(icons::icon_source("Terminal", theme.muted_foreground))
                        .clicked()
                    {
                        *curl_dialog = Some(build_request_curl(item, detail, derived, ctx));
                    }
                    ui.spacer();
                    if let Some(body) = derived.request_body.as_ref() {
                        copy_text_button(
                            ui,
                            lang,
                            copied,
                            clipboard,
                            "request-body-copy",
                            body.text.as_str(),
                            "Copy",
                            false,
                        );
                        save_button(
                            ui,
                            lang,
                            "request-body",
                            "json",
                            body.text.as_str(),
                            false,
                            outcome,
                        );
                    }
                });

            // 会话控件（对话模式激活时渲染在内容上方）。
            let conversation_active =
                *request_mode == RequestBodyMode::Conversation && conversation_available;
            if conversation_active {
                conversation.toolbar(ui, &derived.request_preview, lang);
                ui.container(
                    Style::column()
                        .w_fill()
                        .min_w(0.0)
                        .p(8.0)
                        .rounded(theme.radius)
                        .border(1.0, theme.border.alpha(0.6)),
                )
                .children(|ui| {
                    conversation.viewer(
                        ui,
                        &derived.request_preview,
                        lang,
                        ctx.number_locale,
                        ctx.compact,
                        clipboard,
                    );
                });
            } else if let Some(body) = derived.request_body.as_ref() {
                let props = LogBodyProps {
                    lang,
                    number_locale: ctx.number_locale,
                    title: t(lang, TextKey::RequestBody),
                    subtitle: None,
                    subtitle_error: false,
                    hide_toolbar_search: false,
                };
                request_body_panel.view(ui, log_body_service, Some(body), &props, clipboard);
            } else {
                empty_body_hint(
                    ui,
                    lang,
                    detail.request_body_capture_status.as_deref(),
                    TextKey::NoRequestBody,
                );
            }

            // 请求头折叠块。
            headers_block(
                ui,
                lang,
                t(lang, TextKey::RequestHeaders),
                t(lang, TextKey::NoRequestHeaders),
                detail.request_headers.as_ref(),
                request_headers_open,
                copied,
                "request-headers-copy",
                clipboard,
                outcome,
            );
        });
}

/// 生成主请求的 cURL 重放命令（L2）：origin 取网关展示端点；协议优先取日志
/// 记录的 `protocol`（映射为精确端点路径），不靠正文猜协议。
pub(crate) fn build_request_curl(
    item: &CallLogEntry,
    detail: &RequestLogDetail,
    derived: &crate::features::call_log_detail::state::DetailDerived,
    ctx: &CallLogDetailContext<'_>,
) -> String {
    let body_value: Option<Value> = derived.request_body.as_ref().and_then(|body| {
        if derived.request_preview.parsed {
            serde_json::from_str::<Value>(&body.text).ok()
        } else {
            Some(Value::String(body.text.clone()))
        }
    });
    let log_protocol = item.protocol.trim();
    let path = protocol_path_for_log(log_protocol);
    let infer_model_path = path.is_none_or(|path| path == "/v1beta/models:generateContent");
    generate_curl(&CurlSource {
        body: body_value.as_ref(),
        headers: detail.request_headers.as_ref().and_then(Value::as_object),
        infer_model_path,
        origin: (!ctx.gateway_endpoint.trim().is_empty()).then_some(ctx.gateway_endpoint),
        protocol: Some(wire_protocol_for_log(log_protocol)),
        path,
    })
}
