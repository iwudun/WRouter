//! 详情页弹窗（P9 方案 §13.1）：cURL 重放预览（原样 + 非流式变体复制）与
//! 流事件查看器（分页 + 逐条 JSON + 全量复制 / 导出）。同一时刻只开一个模态。

use crate::ui::components::dialog::close_dialog_button;
use crate::ui::components::select::UiSelectExt;
use cpui::{Style, Ui};
use wr_viewmodel::call_log_detail::{strip_stream_field, trace_export_text, trace_item_text};
use wr_viewmodel::dto::logs::RequestLogTraceItem;
use wr_viewmodel::logs::format_log_datetime;

use crate::features::call_log_detail::shared::copy_text_button;
use crate::features::call_log_detail::state::{
    CallLogDetailAction, CallLogDetailContext, CallLogDetailOutcome, TraceDialogState, timestamp_ms,
};
use crate::ui::ClipboardFn;
use crate::ui::feedback::{self, CopiedFeedback};
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

pub const CURL_DIALOG_KEY: &str = "call-log-detail-curl";
pub const TRACE_DIALOG_KEY: &str = "call-log-detail-trace";

/// 渲染当前打开的弹窗（cURL / 流事件）。
pub(crate) fn render(
    ui: &mut Ui<'_>,
    state: &mut crate::features::call_log_detail::state::CallLogDetailUiState,
    ctx: &CallLogDetailContext<'_>,
    clipboard: &mut ClipboardFn,
    outcome: &mut CallLogDetailOutcome,
) {
    let crate::features::call_log_detail::state::CallLogDetailUiState {
        curl_dialog,
        trace_dialog,
        copied,
        trace_items,
        ..
    } = state;
    render_curl_dialog(ui, curl_dialog, copied, clipboard, ctx);
    render_trace_dialog(
        ui,
        trace_dialog,
        trace_items,
        copied,
        clipboard,
        ctx,
        outcome,
    );
}

fn render_curl_dialog(
    ui: &mut Ui<'_>,
    dialog: &mut Option<String>,
    copied: &mut Option<CopiedFeedback>,
    clipboard: &mut ClipboardFn,
    ctx: &CallLogDetailContext<'_>,
) {
    let Some(curl) = dialog.clone() else {
        if ui.is_dialog_open(CURL_DIALOG_KEY) {
            ui.close_dialog(CURL_DIALOG_KEY);
        }
        return;
    };
    let lang = ctx.lang;
    let theme = ui.theme();
    let non_stream = strip_stream_field(&curl);
    let mut close = false;
    ui.open_dialog(CURL_DIALOG_KEY);
    let _ = ui
        .dialog(CURL_DIALOG_KEY)
        .title(t(lang, TextKey::ReplayAsCURL).to_owned())
        .children(|ui| {
            close |= close_dialog_button(ui, lang);
            ui.row()
                .w_fill()
                .min_w(0.0)
                .flex_wrap()
                .items_center()
                .gap(8.0)
                .children(|ui| {
                    copy_text_button(
                        ui, lang, copied, clipboard, "curl-raw", &curl, "Copy", false,
                    );
                    let variant_label = t(lang, TextKey::CopyNonStreamingVariant).to_owned();
                    let copied_now = feedback::is_copied(copied, "curl-nostream");
                    if feedback::copy_button(
                        ui,
                        lang,
                        copied_now,
                        false,
                        variant_label.clone(),
                        variant_label,
                    ) {
                        feedback::copy_value(
                            ui,
                            copied,
                            clipboard,
                            lang,
                            "curl-nostream",
                            &non_stream,
                        );
                    }
                });
            ui.container(
                Style::column()
                    .w_fill()
                    .min_w(0.0)
                    .p(10.0)
                    .rounded(theme.radius)
                    .border(1.0, theme.border)
                    .bg(theme.muted.alpha(0.3)),
            )
            .children(|ui| {
                ui.scroll().w_fill().max_h(360.0).children(|ui| {
                    ui.text(curl.clone())
                        .mono()
                        .text_size(11.5)
                        .selectable()
                        .w_fill();
                });
            });
        });
    if close {
        *dialog = None;
        ui.close_dialog(CURL_DIALOG_KEY);
    } else if ui.dialog_dismissed(CURL_DIALOG_KEY) {
        *dialog = None;
    }
}

#[allow(clippy::too_many_arguments)]
fn render_trace_dialog(
    ui: &mut Ui<'_>,
    dialog: &mut Option<TraceDialogState>,
    items: &[RequestLogTraceItem],
    copied: &mut Option<CopiedFeedback>,
    clipboard: &mut ClipboardFn,
    ctx: &CallLogDetailContext<'_>,
    outcome: &mut CallLogDetailOutcome,
) {
    if dialog.is_none() {
        if ui.is_dialog_open(TRACE_DIALOG_KEY) {
            ui.close_dialog(TRACE_DIALOG_KEY);
        }
        return;
    }
    let lang = ctx.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let total = items.len();
    let all_text = trace_export_text(items);
    let state = dialog.as_mut().expect("dialog checked");
    let total_pages = total.div_ceil(state.page_size.max(1)).max(1);
    if state.page == 0 {
        state.page = 1;
        state.page_input = "1".to_owned();
    }
    if state.page > total_pages {
        state.page = total_pages;
        state.page_input = state.page.to_string();
    }
    let page = state.page;
    let page_size = state.page_size.max(1);
    let start = (page - 1) * page_size;
    let end = (page * page_size).min(total);
    let paginated = items.get(start..end).unwrap_or(&[]);
    let title = format!(
        "{} ({} {})",
        t(lang, TextKey::StreamEvents),
        total,
        t(lang, TextKey::Events)
    );
    let mut close = false;
    ui.open_dialog(TRACE_DIALOG_KEY);
    let _ = ui.dialog(TRACE_DIALOG_KEY).title(title).children(|ui| {
        close |= close_dialog_button(ui, lang);
        // 顶部操作行：全量复制 / 导出 + 页码概览。
        ui.row()
            .w_fill()
            .min_w(0.0)
            .flex_wrap()
            .items_center()
            .gap(8.0)
            .children(|ui| {
                let copy_all = t(lang, TextKey::Copy).to_owned();
                let copied_all = feedback::is_copied(copied, "trace-all");
                if feedback::copy_button(
                    ui,
                    lang,
                    copied_all,
                    total == 0,
                    copy_all.clone(),
                    copy_all,
                ) {
                    feedback::copy_value(ui, copied, clipboard, lang, "trace-all", &all_text);
                }
                let download_label = t(lang, TextKey::Download).to_owned();
                if ui
                    .button("")
                    .icon(icons::icon_source("Download", muted))
                    .icon_only()
                    .outline()
                    .small()
                    .disabled(total == 0)
                    .tooltip(download_label.clone())
                    .aria_label(download_label)
                    .clicked()
                {
                    outcome.actions.push(CallLogDetailAction::SaveFile {
                        suggested_name: format!("trace-events-{}.json", timestamp_ms()),
                        content: all_text.clone(),
                    });
                }
                ui.spacer();
                ui.text(format!("{page} / {total_pages}"))
                    .text_size(10.5)
                    .text_color(muted);
            });
        if total == 0 {
            ui.container(
                Style::column()
                    .w_fill()
                    .min_w(0.0)
                    .min_h(160.0)
                    .items_center()
                    .justify_center(),
            )
            .children(|ui| {
                ui.text(
                    t(
                        lang,
                        TextKey::ExecutionAttemptOrStreamEventDetailsWereNotCaptured,
                    )
                    .to_owned(),
                )
                .text_size(12.0)
                .text_color(muted);
            });
            return;
        }
        // 当页事件卡。
        ui.scroll().w_fill().min_w(0.0).max_h(340.0).children(|ui| {
            ui.column().w_fill().min_w(0.0).gap(8.0).children(|ui| {
                for (offset, item) in paginated.iter().enumerate() {
                    chunk_card(ui, lang, start + offset, item, copied, clipboard);
                }
            });
        });
        if total_pages > 1 {
            ui.row()
                .w_fill()
                .min_w(0.0)
                .flex_wrap()
                .items_center()
                .gap(10.0)
                .children(|ui| {
                    ui.text(format!(
                        "{} {}-{} / {total}",
                        t(lang, TextKey::Showing),
                        start + 1,
                        end
                    ))
                    .text_size(10.5)
                    .text_color(muted);
                    ui.spacer();
                    ui.text(t(lang, TextKey::PerPage).to_owned())
                        .text_size(10.5)
                        .text_color(muted);
                    let sizes = [10usize, 20, 30, 50];
                    let size_pairs: Vec<(String, String)> = sizes
                        .iter()
                        .map(|size| (size.to_string(), size.to_string()))
                        .collect();
                    let mut size_value = state.page_size.to_string();
                    if ui
                        .select_adaptive(&mut size_value, &size_pairs)
                        .w(76.0)
                        .small()
                        .aria_label(t(lang, TextKey::PerPage).to_owned())
                        .changed()
                        && let Ok(next_size) = size_value.parse::<usize>()
                    {
                        state.page_size = next_size.max(1);
                        state.page = 1;
                        state.page_input = "1".to_owned();
                    }
                    let page_response = ui
                        .text_input(&mut state.page_input)
                        .w(56.0)
                        .small()
                        .aria_label(t(lang, TextKey::PageNumber).to_owned())
                        .response();
                    if page_response.submitted() || page_response.lost_focus() {
                        commit_page_input(state, total_pages);
                    }
                    ui.text(format!("/ {total_pages}"))
                        .text_size(10.5)
                        .text_color(muted);
                    if icon_button(ui, "ChevronsLeft", t(lang, TextKey::FirstPage), page == 1) {
                        change_page(state, 1, total_pages);
                    }
                    if icon_button(ui, "ChevronLeft", t(lang, TextKey::PreviousPage), page == 1) {
                        change_page(state, page - 1, total_pages);
                    }
                    if icon_button(
                        ui,
                        "ChevronRight",
                        t(lang, TextKey::NextPage),
                        page == total_pages,
                    ) {
                        change_page(state, page + 1, total_pages);
                    }
                    if icon_button(
                        ui,
                        "ChevronsRight",
                        t(lang, TextKey::LastPage),
                        page == total_pages,
                    ) {
                        change_page(state, total_pages, total_pages);
                    }
                });
        }
    });
    if close {
        *dialog = None;
        ui.close_dialog(TRACE_DIALOG_KEY);
    } else if ui.dialog_dismissed(TRACE_DIALOG_KEY) {
        *dialog = None;
    }
}

fn commit_page_input(state: &mut TraceDialogState, total_pages: usize) {
    match state.page_input.trim().parse::<usize>() {
        Ok(next) if (1..=total_pages).contains(&next) => {
            state.page = next;
            state.page_input = next.to_string();
        }
        _ => {
            state.page_input = state.page.to_string();
        }
    }
}

fn change_page(state: &mut TraceDialogState, next: usize, total_pages: usize) {
    let clamped = next.clamp(1, total_pages.max(1));
    state.page = clamped;
    state.page_input = clamped.to_string();
}

fn icon_button(ui: &mut Ui<'_>, icon: &'static str, label: &str, disabled: bool) -> bool {
    let theme = ui.theme();
    ui.button("")
        .icon(icons::icon_source(icon, theme.muted_foreground))
        .icon_only()
        .outline()
        .small()
        .disabled(disabled)
        .tooltip(label.to_owned())
        .aria_label(label.to_owned())
        .clicked()
}

fn chunk_card(
    ui: &mut Ui<'_>,
    lang: Lang,
    index: usize,
    item: &RequestLogTraceItem,
    copied: &mut Option<CopiedFeedback>,
    clipboard: &mut ClipboardFn,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .p(8.0)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.25)),
    )
    .children(|ui| {
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_start()
            .gap(8.0)
            .children(|ui| {
                ui.text(format!("#{}", index + 1))
                    .text_size(10.5)
                    .font_semibold()
                    .text_color(muted)
                    .w(36.0);
                ui.column().w_fill().min_w(0.0).gap(4.0).children(|ui| {
                    ui.row()
                        .w_fill()
                        .min_w(0.0)
                        .flex_wrap()
                        .items_center()
                        .gap(6.0)
                        .children(|ui| {
                            let _ = ui.badge(item.kind.clone());
                            if let Some(created) =
                                item.created_at.as_deref().filter(|value| !value.is_empty())
                            {
                                ui.text(format_log_datetime(created))
                                    .mono()
                                    .text_size(10.5)
                                    .text_color(muted);
                            }
                        });
                    let text = trace_item_text(item);
                    ui.scroll().w_fill().max_h(240.0).children(|ui| {
                        ui.text(text)
                            .mono()
                            .text_size(10.5)
                            .text_color(muted)
                            .selectable()
                            .w_fill();
                    });
                });
                let key = format!("trace-item:{index}");
                let chunk_text = trace_item_text(item);
                let copied_now = feedback::is_copied(copied, &key);
                let label = t(lang, TextKey::Copy).to_owned();
                if feedback::copy_button(ui, lang, copied_now, false, label.clone(), label) {
                    feedback::copy_value(ui, copied, clipboard, lang, &key, &chunk_text);
                }
            });
    });
}
