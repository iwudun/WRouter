//! 日志详情页主视图（P9 方案 §13）：头部（返回 / 标题 / 可复制 requestId /
//! 时间与摘要）→ 概览卡 → 状态卡（在途 / 加载 / 错误 / 未找到）→ 详情卡
//! （请求 / 响应 / 请求尝试三标签页）→ 弹窗（cURL 重放 / 流事件）。

use cpui::{Style, Ui};
use wr_viewmodel::call_logs::{display_duration_ms, is_in_flight};
use wr_viewmodel::dto::logs::CallLogEntry;
use wr_viewmodel::format::format_duration;
use wr_viewmodel::logs::format_log_datetime;

use crate::features::call_log_detail::state::{
    CallLogDetailAction, CallLogDetailContext, CallLogDetailOutcome, CallLogDetailUiState,
    DetailTab,
};
use crate::features::call_log_detail::{
    attempts_tab, dialogs, overview, request_tab, response_tab,
};
use crate::ui::ClipboardFn;
use crate::ui::components::surface;
use crate::ui::feedback;
use crate::ui::i18n::{TextKey, t};
use crate::ui::icons;
use crate::ui::layout;

/// 渲染日志详情页；`request_id` 来自路由，`item` 为调用日志列表中的对应条目
/// （未加载或不存在时为 `None`，显示「未找到请求记录」空态）。
pub fn view(
    ui: &mut Ui<'_>,
    state: &mut CallLogDetailUiState,
    request_id: &str,
    item: Option<&CallLogEntry>,
    clipboard: &mut ClipboardFn,
    ctx: &CallLogDetailContext<'_>,
) -> CallLogDetailOutcome {
    let mut outcome = CallLogDetailOutcome::default();
    let lang = ctx.lang;
    state.bind_request(request_id);
    state.sync_derived(item);
    feedback::tick(ui, &mut state.copied);
    state.collect_fetch_actions(item, &mut outcome);

    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let compact = ctx.compact;
    let page_width = layout::inner_width(ui, compact);

    ui.column()
        .w(page_width)
        .min_w(page_width)
        .max_w(page_width)
        .h_fill()
        .gap(10.0)
        .children(|ui| {
            header(ui, state, request_id, item, clipboard, ctx, &mut outcome);
            ui.scroll()
                .w_fill()
                .min_w(0.0)
                .fill()
                .children(|ui| {
                    ui.column()
                        .w_fill()
                        .min_w(0.0)
                        .gap(12.0)
                        .pb(8.0)
                        .children(|ui| {
                            match item {
                                None => {
                                    surface::card(ui)
                                        .w_fill()
                                        .min_w(0.0)
                                        .min_h(200.0)
                                        .items_center()
                                        .justify_center()
                                        .gap(10.0)
                                        .children(|ui| {
                                            ui.text(t(lang, TextKey::RequestRecordNotFound).to_owned())
                                                .text_size(12.0)
                                                .text_color(muted);
                                            if ui
                                                .button(t(lang, TextKey::BackToCallLogs).to_owned())
                                                .outline()
                                                .small()
                                                .icon(icons::icon_source("ArrowLeft", muted))
                                                .clicked()
                                            {
                                                outcome.actions.push(CallLogDetailAction::Back);
                                            }
                                        });
                                }
                                Some(item) => {
                                    let now_ms = crate::runtime::now_ms();
                                    overview::card(ui, item, ctx, crate::runtime::now_ms());
                                    if is_in_flight(item) {
                                        info_card(
                                            ui,
                                            t(
                                                lang,
                                                TextKey::RequestInProgressBodyAndHeadersBecomeAvailableAfterCompletion,
                                            )
                                            .to_owned(),
                                            muted,
                                        );
                                        ui.request_repaint_after(std::time::Duration::from_secs(1));
                                    } else if state.detail_loading && state.detail.is_none() {
                                        loading_card(ui, lang, muted);
                                    } else if let Some(error) = state.detail_error.clone() {
                                        error_card(ui, lang, error, item, &theme, &mut outcome);
                                    } else if state.detail.is_none() {
                                        info_card(
                                            ui,
                                            t(lang, TextKey::RequestRecordNotFound).to_owned(),
                                            muted,
                                        );
                                    } else {
                                        detail_card(ui, state, item, clipboard, ctx, &mut outcome);
                                    }
                                    let _ = now_ms;
                                }
                            }
                        });
                });
        });

    // 模态弹窗最后声明（单模态，D17）。
    dialogs::render(ui, state, ctx, clipboard, &mut outcome);
    outcome
}

#[allow(clippy::too_many_arguments)]
fn header(
    ui: &mut Ui<'_>,
    state: &mut CallLogDetailUiState,
    request_id: &str,
    item: Option<&CallLogEntry>,
    clipboard: &mut ClipboardFn,
    ctx: &CallLogDetailContext<'_>,
    outcome: &mut CallLogDetailOutcome,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    ui.row()
        .w_fill()
        .min_w(0.0)
        .flex_wrap()
        .items_center()
        .gap(10.0)
        .children(|ui| {
            if ui
                .button(t(lang, TextKey::BackToCallLogs).to_owned())
                .outline()
                .small()
                .icon(icons::icon_source("ArrowLeft", muted))
                .clicked()
            {
                outcome.actions.push(CallLogDetailAction::Back);
            }
            ui.container(
                Style::row()
                    .w(32.0)
                    .h(32.0)
                    .items_center()
                    .justify_center()
                    .rounded(theme.radius)
                    .bg(theme.accent.alpha(0.1)),
            )
            .children(|ui| {
                icons::draw(ui, "FileText", 16.0, theme.accent);
            });
            ui.column().w_fill().min_w(160.0).gap(2.0).children(|ui| {
                ui.text(t(lang, TextKey::RequestResponseDetails).to_owned())
                    .text_size(15.0)
                    .font_semibold()
                    .truncate()
                    .w_fill();
                ui.row().items_center().gap(4.0).children(|ui| {
                    ui.text(request_id.to_owned())
                        .mono()
                        .text_size(11.0)
                        .text_color(muted);
                    let copy_label = t(lang, TextKey::CopyRequestID).to_owned();
                    let copied_now = feedback::is_copied(&state.copied, "detail-request-id");
                    if feedback::copy_button(
                        ui,
                        lang,
                        copied_now,
                        false,
                        copy_label.clone(),
                        copy_label,
                    ) {
                        feedback::copy_value(
                            ui,
                            &mut state.copied,
                            clipboard,
                            lang,
                            "detail-request-id",
                            request_id,
                        );
                    }
                });
            });
            if let Some(item) = item {
                let endpoint = if !item.endpoint_path.is_empty() {
                    item.endpoint_path.as_str()
                } else {
                    item.path.as_str()
                };
                let status = if item.status_code != 0 {
                    item.status_code.to_string()
                } else {
                    "-".to_owned()
                };
                let duration = format_duration(display_duration_ms(item, crate::runtime::now_ms()));
                ui.column().items_end().gap(2.0).children(|ui| {
                    ui.text(format_log_datetime(&item.created_at))
                        .text_size(10.5)
                        .text_color(muted);
                    ui.text(format!(
                        "{} {endpoint} · HTTP {status} · {duration}",
                        item.method
                    ))
                    .text_size(10.5)
                    .text_color(muted);
                });
            }
        });
}

fn info_card(ui: &mut Ui<'_>, text: String, muted: cpui::Color) {
    surface::card(ui)
        .w_fill()
        .min_w(0.0)
        .p(14.0)
        .children(|ui| {
            ui.text(text).text_size(12.0).text_color(muted);
        });
}

fn loading_card(ui: &mut Ui<'_>, lang: crate::ui::i18n::Lang, muted: cpui::Color) {
    surface::card(ui)
        .w_fill()
        .min_w(0.0)
        .min_h(160.0)
        .items_center()
        .justify_center()
        .gap(8.0)
        .children(|ui| {
            icons::draw(ui, "LoaderCircle", 16.0, muted);
            ui.text(t(lang, TextKey::LoadingDetails).to_owned())
                .text_size(12.0)
                .text_color(muted);
        });
}

fn error_card(
    ui: &mut Ui<'_>,
    lang: crate::ui::i18n::Lang,
    error: String,
    item: &CallLogEntry,
    theme: &cpui::Theme,
    outcome: &mut CallLogDetailOutcome,
) {
    ui.container(
        Style::row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(8.0)
            .p(14.0)
            .rounded(theme.radius_lg)
            .border(1.0, theme.danger.alpha(0.3))
            .bg(theme.danger.alpha(0.05)),
    )
    .children(|ui| {
        icons::draw(ui, "CircleAlert", 14.0, theme.danger);
        ui.text(error)
            .text_size(12.0)
            .text_color(theme.danger)
            .w_fill()
            .selectable();
        if ui
            .button(t(lang, TextKey::Retry).to_owned())
            .outline()
            .small()
            .clicked()
        {
            outcome.actions.push(CallLogDetailAction::FetchDetail {
                request_id: item.request_id.clone(),
            });
        }
    });
}

fn detail_card(
    ui: &mut Ui<'_>,
    state: &mut CallLogDetailUiState,
    item: &CallLogEntry,
    clipboard: &mut ClipboardFn,
    ctx: &CallLogDetailContext<'_>,
    outcome: &mut CallLogDetailOutcome,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    surface::card(ui).w_fill().min_w(0.0).children(|ui| {
        ui.container(
            Style::column()
                .w_fill()
                .min_w(0.0)
                .gap(8.0)
                .px(12.0)
                .pt(10.0),
        )
        .children(|ui| {
            let mut tab = state.active_tab;
            let changed = ui.with_theme(crate::ui::theme::segmented_theme(&ui.theme()), |ui| {
                ui.segmented(&mut tab)
                    .w_fill()
                    .aria_label(t(lang, TextKey::RequestDetailSections))
                    .children(|group| {
                        group.item(DetailTab::Request, t(lang, TextKey::Request));
                        group.item(DetailTab::Response, t(lang, TextKey::Response));
                        group.item(DetailTab::Attempts, t(lang, TextKey::RequestAttempts));
                    })
            });
            if changed {
                state.select_tab(tab);
            }
        });
        ui.container(Style::row().w_fill().h(1.0).bg(theme.border.alpha(0.6)));
        // 旧版详情卡撑满窗口剩余高度（请求头/空态贴在底部）；这里按窗口高扣除
        // 头部、概览卡、标签栏与内边距的固定占用，紧凑布局退回内容高度。
        let body_height = if ctx.compact {
            260.0
        } else {
            (ui.window_size().1 - 362.0).max(240.0)
        };
        ui.container(
            Style::column()
                .w_fill()
                .min_w(0.0)
                .min_h(body_height)
                .p(12.0),
        )
        .children(|ui| match state.active_tab {
            DetailTab::Request => {
                request_tab::view(ui, state, item, ctx, clipboard, outcome);
            }
            DetailTab::Response => {
                response_tab::view(ui, state, item, ctx, clipboard, outcome);
            }
            DetailTab::Attempts => {
                attempts_tab::view(ui, state, item, ctx, clipboard, outcome);
            }
        });
    });
}
