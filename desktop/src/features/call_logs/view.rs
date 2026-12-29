//! 调用日志页主视图（P8 方案 §12）：工具行（搜索 / 状态筛选片 / 模型 /
//! 密钥 / 刷新）→ 错误盒 → 日志表卡片（宽表 + 分页栏）。页面占满高度：
//! 工具栏与分页固定，表体自滚动、表头固定。

use std::time::Duration;

use crate::ui::components::select::UiSelectExt;
use cpui::{Style, Ui};
use wr_viewmodel::RequestSource;
use wr_viewmodel::call_logs::{CALL_LOG_MIN_WIDTH, is_in_flight};
use wr_viewmodel::format::{DisplayCurrency, NumberUnitLocale};
use wr_viewmodel::options::call_log_page_size_options;
use wr_viewmodel::usage::{credential_select_options, log_select_options};

use crate::features::call_logs::state::status_keys::chip_label_key;
use crate::features::call_logs::state::{CallLogStatusFilter, CallLogsUiState};
use crate::features::call_logs::{details, table};
use crate::ui::ClipboardFn;
use crate::ui::components::surface;
use crate::ui::feedback;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;
use crate::widgets::wide_table::{self, WideTableSpec};

/// 调用日志视图上下文（只读输入）。
#[derive(Clone, Copy)]
pub struct CallLogsContext {
    pub lang: Lang,
    pub compact: bool,
    pub number_locale: NumberUnitLocale,
    pub currency: DisplayCurrency,
    pub usd_cny_rate: f64,
}

/// 调用日志视图交给应用执行的意图。
#[derive(Clone, Debug, PartialEq)]
pub enum CallLogsAction {
    /// 发起 `getCallLogs`（`manual=true` 手动刷新显示旋转反馈）。
    Fetch { manual: bool },
    /// 打开某条日志的详情（P9 路由）。
    OpenDetail { request_id: String },
    /// 「去定价」跳转：选中供应商并打开该模型的定价编辑。
    OpenPricing {
        provider_id: Option<String>,
        provider_name: Option<String>,
        model: String,
    },
}

/// 一帧的产出。
#[derive(Debug, Default, PartialEq)]
pub struct CallLogsOutcome {
    pub actions: Vec<CallLogsAction>,
}

pub fn view(
    ui: &mut Ui<'_>,
    state: &mut CallLogsUiState,
    clipboard: &mut ClipboardFn,
    ctx: &CallLogsContext,
) -> CallLogsOutcome {
    let mut outcome = CallLogsOutcome::default();
    feedback::tick(ui, &mut state.copied);
    let elapsed = ui.elapsed();
    if state.poll_search_debounce(elapsed) {
        outcome
            .actions
            .push(CallLogsAction::Fetch { manual: false });
    }
    if let Some(deadline) = state.search_deadline() {
        let delay = deadline.saturating_sub(elapsed);
        ui.request_repaint_after(delay.max(Duration::from_millis(1)));
    }
    let now_ms = state.now_ms(elapsed);
    let error = state.error.clone();
    // 固定内容宽（同使用统计页）：1310 宽表不应把主内容列横向撑出视口。
    let page_width = crate::ui::layout::inner_width(ui, ctx.compact);

    ui.column()
        .w(page_width)
        .min_w(page_width)
        .max_w(page_width)
        .h_fill()
        .gap(8.0)
        .children(|ui| {
            toolbar(ui, state, ctx, &mut outcome);
            if let Some(error) = error {
                error_box(ui, ctx.lang, &error);
            }
            table_card(ui, state, clipboard, ctx, now_ms, &mut outcome);
        });

    // 在途行的本地 1s 计时：仅当有未冻结（无 answerEndMs）的在途行时请求下一帧；
    // 视图不可见时本函数不运行，不再排帧（S7）。无在途行时空闲 0 帧。
    let needs_ticker = state
        .page
        .items
        .iter()
        .any(|item| is_in_flight(item) && item.answer_end_ms.flatten().is_none());
    if needs_ticker {
        let remainder = now_ms.rem_euclid(1_000);
        let delay = if remainder == 0 {
            1_000
        } else {
            1_000 - remainder
        };
        ui.request_repaint_after(Duration::from_millis(delay.max(1) as u64));
    }
    outcome
}

fn toolbar(
    ui: &mut Ui<'_>,
    state: &mut CallLogsUiState,
    ctx: &CallLogsContext,
    outcome: &mut CallLogsOutcome,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let search_placeholder = t(lang, TextKey::SearchByRequestIDModelOrKey).to_owned();
    let search_aria = t(lang, TextKey::SearchCallLogs).to_owned();

    ui.row()
        .w_fill()
        .min_w(0.0)
        .min_h(40.0)
        .flex_wrap()
        .items_center()
        .gap(8.0)
        .children(|ui| {
            // 搜索（300ms 防抖提交）。
            ui.container(Style::row().w_fill().min_w(200.0))
                .children(|ui| {
                    let response = ui
                        .text_input(&mut state.search_text)
                        .icon(icons::icon_source("Search", muted))
                        .placeholder(search_placeholder.clone())
                        .aria_label(search_aria.clone())
                        .response();
                    if response.changed() {
                        state.on_search_changed(ui.elapsed());
                    }
                });

            // 状态筛选（下拉；选项带当前其他筛选条件下的计数）。
            let mut status = state.filter.status;
            let counts = state.page.status_counts.clone();
            let status_pairs: Vec<(CallLogStatusFilter, String)> = CallLogStatusFilter::ALL
                .into_iter()
                .map(|value| {
                    let label = format!(
                        "{} ({})",
                        t(lang, chip_label_key(value)),
                        value.count(&counts)
                    );
                    (value, label)
                })
                .collect();
            let status_aria = t(lang, TextKey::FilterCallLogStatus).to_owned();
            if ui
                .select_adaptive(&mut status, &status_pairs)
                .w(132.0)
                .small()
                .aria_label(status_aria)
                .changed()
                && state.set_status(status)
            {
                outcome
                    .actions
                    .push(CallLogsAction::Fetch { manual: false });
            }

            // 来源筛选（全部来源 / 本地 / 外部）。
            let mut source = state.filter.source;
            let source_pairs: Vec<(Option<RequestSource>, String)> = vec![
                (None, t(lang, TextKey::AllSources).to_owned()),
                (
                    Some(RequestSource::Local),
                    t(lang, TextKey::SourceLocal).to_owned(),
                ),
                (
                    Some(RequestSource::External),
                    t(lang, TextKey::SourceExternal).to_owned(),
                ),
            ];
            let source_aria = t(lang, TextKey::FilterCallLogSource).to_owned();
            if ui
                .select_adaptive(&mut source, &source_pairs)
                .w(122.0)
                .small()
                .aria_label(source_aria)
                .changed()
                && state.set_source(source)
            {
                outcome
                    .actions
                    .push(CallLogsAction::Fetch { manual: false });
            }

            // 请求方式筛选（全部方式 / 流式 / 非流式）。
            let mut stream = state.filter.stream;
            let stream_pairs: Vec<(Option<bool>, String)> = vec![
                (None, t(lang, TextKey::AllRequestModes).to_owned()),
                (Some(true), t(lang, TextKey::Streaming).to_owned()),
                (Some(false), t(lang, TextKey::NonStreaming).to_owned()),
            ];
            let stream_aria = t(lang, TextKey::FilterCallLogStream).to_owned();
            if ui
                .select_adaptive(&mut stream, &stream_pairs)
                .w(136.0)
                .small()
                .aria_label(stream_aria)
                .changed()
                && state.set_stream(stream)
            {
                outcome
                    .actions
                    .push(CallLogsAction::Fetch { manual: false });
            }

            // 模型筛选（选中值不在当前窗口时保留合成选项）。
            let mut model_value = state.filter.model.clone().unwrap_or_default();
            let model_options = log_select_options(
                t(lang, TextKey::AllModels),
                &state.page.options.models,
                state.filter.model.as_deref(),
            );
            let model_pairs: Vec<(String, String)> = model_options
                .into_iter()
                .map(|option| (option.value, option.label))
                .collect();
            let model_aria = t(lang, TextKey::FilterCallLogModel).to_owned();
            if ui
                .select_adaptive(&mut model_value, &model_pairs)
                .w(168.0)
                .small()
                .aria_label(model_aria)
                .changed()
                && state.set_model(if model_value.is_empty() {
                    None
                } else {
                    Some(model_value)
                })
            {
                outcome
                    .actions
                    .push(CallLogsAction::Fetch { manual: false });
            }

            // 密钥筛选（value = 密钥 id，不是显示名）。
            let mut credential_value = state.filter.credential.clone().unwrap_or_default();
            let credential_options = credential_select_options(
                t(lang, TextKey::AllKeys),
                &state.page.options.credentials,
                state.filter.credential.as_deref(),
            );
            let credential_pairs: Vec<(String, String)> = credential_options
                .into_iter()
                .map(|option| (option.value, option.label))
                .collect();
            let credential_aria = t(lang, TextKey::FilterCallLogCredential).to_owned();
            if ui
                .select_adaptive(&mut credential_value, &credential_pairs)
                .w(150.0)
                .small()
                .aria_label(credential_aria)
                .changed()
                && state.set_credential(if credential_value.is_empty() {
                    None
                } else {
                    Some(credential_value)
                })
            {
                outcome
                    .actions
                    .push(CallLogsAction::Fetch { manual: false });
            }

            // 刷新（最短旋转 + 绿色对勾反馈，对齐旧版 RefreshButton）。
            let refresh_aria = t(lang, TextKey::RefreshCallLogs).to_owned();
            if crate::ui::components::refresh_button::refresh_button(
                ui,
                &mut state.refresh_feedback,
                state.loading,
                refresh_aria.clone(),
                refresh_aria,
            ) {
                outcome.actions.push(CallLogsAction::Fetch { manual: true });
            }
        });
}

fn error_box(ui: &mut Ui<'_>, _lang: Lang, error: &str) {
    let theme = ui.theme();
    ui.container(
        Style::row()
            .w_fill()
            .min_w(0.0)
            .items_start()
            .gap(8.0)
            .px(12.0)
            .py(8.0)
            .rounded(theme.radius)
            .border(1.0, theme.danger.alpha(0.30))
            .bg(theme.danger.alpha(0.05)),
    )
    .children(|ui| {
        icons::draw(ui, "CircleAlert", 14.0, theme.danger);
        ui.text(error.to_owned())
            .text_size(12.0)
            .text_color(theme.danger)
            .w_fill();
    });
}

fn table_card(
    ui: &mut Ui<'_>,
    state: &mut CallLogsUiState,
    clipboard: &mut ClipboardFn,
    ctx: &CallLogsContext,
    now_ms: i64,
    outcome: &mut CallLogsOutcome,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    surface::card(ui)
        .w_fill()
        .fill()
        .min_w(0.0)
        .overflow_hidden()
        .children(|ui| {
            let available = ui.available_width();
            let columns = table::columns(available.max(CALL_LOG_MIN_WIDTH));
            let content_width = table::content_width(&columns);
            let spec = WideTableSpec {
                columns: &columns,
                header_height: table::HEADER_HEIGHT,
                min_width: content_width,
            };
            let items = state.items();
            let loading = state.loading;
            let expanded_id = state.expanded_id;
            wide_table::view(
                ui,
                &spec,
                |ui| table::header(ui, lang, &columns),
                |ui| {
                    if items.is_empty() {
                        ui.container(
                            Style::column()
                                .w(content_width)
                                .min_w(content_width)
                                .h(240.0)
                                .items_center()
                                .justify_center()
                                .gap(8.0),
                        )
                        .children(|ui| {
                            icons::draw(ui, "ScrollText", 28.0, theme.muted_foreground.alpha(0.4));
                            ui.text(
                                t(
                                    lang,
                                    if loading {
                                        TextKey::LoadingCallLogs
                                    } else {
                                        TextKey::NoCallLogs
                                    },
                                )
                                .to_owned(),
                            )
                            .text_size(12.5)
                            .text_color(theme.muted_foreground);
                        });
                        return;
                    }
                    let last = items.len().saturating_sub(1);
                    for (index, item) in items.iter().enumerate() {
                        let expanded = expanded_id == Some(item.id);
                        // 整行（除复制等行内控件外）点击切换展开/收起。
                        let ((), row_response) = table::row_container(ui, content_width, expanded)
                            .children_with_response(|ui| {
                                table::row_cells(
                                    ui, ctx, &columns, item, expanded, now_ms, clipboard, state,
                                );
                            });
                        if row_response.clicked() {
                            state.toggle_expanded(item.id);
                        }
                        if expanded {
                            details::expanded(
                                ui,
                                ctx,
                                content_width,
                                available,
                                item,
                                now_ms,
                                clipboard,
                                state,
                                outcome,
                            );
                        }
                        if index != last {
                            ui.container(
                                Style::row()
                                    .w(content_width)
                                    .h(1.0)
                                    .bg(theme.border.alpha(0.6)),
                            );
                        }
                    }
                },
            );
            footer(ui, state, ctx, outcome);
        });
}

fn footer(
    ui: &mut Ui<'_>,
    state: &mut CallLogsUiState,
    ctx: &CallLogsContext,
    outcome: &mut CallLogsOutcome,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let page = state.page.page;
    let page_size = state.page.page_size;
    let total = state.page.total;
    let total_pages = state.page.total_pages.max(1);
    let total_rows = state.page.total_rows;
    let window_size = state.page.window_size;
    let first_item = if total == 0 {
        0
    } else {
        (page - 1) * page_size + 1
    };
    let last_item = (page * page_size).min(total);
    let window_truncated = total_rows > window_size && window_size > 0;

    ui.container(
        Style::row()
            .w_fill()
            .min_h(44.0)
            .items_center()
            .gap(8.0)
            .px(8.0)
            .py(6.0),
    )
    .children(|ui| {
        ui.badge(format!("{first_item}-{last_item} / {total}"));
        if window_truncated {
            let hint = t(lang, TextKey::ShowingTheMostRecentNRecords)
                .replace("{n}", &window_size.to_string());
            ui.text(hint).text_size(10.0).text_color(muted);
        }
        ui.container(Style::row().w_fill().min_w(0.0));
        ui.text(t(lang, TextKey::PerPage).to_owned())
            .text_size(11.0)
            .text_color(muted);
        let mut size_value = page_size.to_string();
        let size_pairs: Vec<(String, String)> = call_log_page_size_options()
            .into_iter()
            .map(|option| (option.value, option.label))
            .collect();
        let size_aria = t(lang, TextKey::CallLogPageSize).to_owned();
        if ui
            .select_adaptive(&mut size_value, &size_pairs)
            .w(84.0)
            .small()
            .aria_label(size_aria)
            .changed()
            && let Ok(size) = size_value.parse::<i64>()
            && state.set_page_size(size)
        {
            outcome
                .actions
                .push(CallLogsAction::Fetch { manual: false });
        }

        let prev_aria = t(lang, TextKey::PreviousPage).to_owned();
        if ui
            .button("")
            .icon(icons::icon_source("ChevronLeft", muted))
            .icon_only()
            .outline()
            .small()
            .disabled(page <= 1)
            .tooltip(prev_aria.clone())
            .aria_label(prev_aria)
            .clicked()
            && state.set_page(page - 1)
        {
            outcome
                .actions
                .push(CallLogsAction::Fetch { manual: false });
        }
        ui.badge(format!("{page} / {total_pages}"));
        let next_aria = t(lang, TextKey::NextPage).to_owned();
        if ui
            .button("")
            .icon(icons::icon_source("ChevronRight", muted))
            .icon_only()
            .outline()
            .small()
            .disabled(page >= total_pages)
            .tooltip(next_aria.clone())
            .aria_label(next_aria)
            .clicked()
            && state.set_page(page + 1)
        {
            outcome
                .actions
                .push(CallLogsAction::Fetch { manual: false });
        }
    });
}

/// 供测试断言：可见错误盒文本。
pub fn status_filter_label(lang: Lang, filter: CallLogStatusFilter) -> &'static str {
    t(lang, chip_label_key(filter))
}
