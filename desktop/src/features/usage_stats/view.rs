//! 使用统计页主视图（P8 方案 §12）：固定工具栏（时间范围 / 密钥 / 模型 /
//! 客户端 / 刷新 / 网关状态）+ 自滚动内容（数据总览 2×2、排行榜、活跃度
//! 热力图、用量趋势）+ 当日明细弹窗。

use crate::ui::components::select::UiSelectExt;
use cpui::{Scrollbar, Style, Ui};
use wr_viewmodel::dto::config::ApiKeyConfig;
use wr_viewmodel::format::{
    DisplayCurrency, NumberUnitLocale, format_compact_number, format_cost, format_duration,
    format_percent,
};
use wr_viewmodel::usage_view::{RankingDimension, RankingMetric, RankingRow};
use wr_viewmodel::usage_view::{RankingView, ranking_view};

use crate::features::usage_stats::activity;
use crate::features::usage_stats::range_picker::{self, RangePickerContext, range_badge_text};
use crate::features::usage_stats::state::{FetchPlan, UsageStatsUiState, local_today};
use crate::features::usage_stats::trend;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;
use crate::ui::tokens::USAGE_PANEL_HEIGHT;
use crate::widgets::ranking::{self, RankingRowData};
use crate::widgets::usage_calendar;

/// 使用统计视图上下文。
#[derive(Clone, Copy)]
pub struct UsageStatsContext<'a> {
    pub lang: Lang,
    pub compact: bool,
    pub number_locale: NumberUnitLocale,
    pub currency: DisplayCurrency,
    pub usd_cny_rate: f64,
    pub api_keys: &'a [ApiKeyConfig],
    pub gateway_state: Option<&'a str>,
}

/// 视图交给应用执行的意图。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsageStatsAction {
    Fetch(FetchPlan),
}

/// 一帧的产出。
#[derive(Debug, Default, PartialEq)]
pub struct UsageStatsOutcome {
    pub actions: Vec<UsageStatsAction>,
}

fn push_plan(outcome: &mut UsageStatsOutcome, plan: FetchPlan) {
    if plan.any() {
        outcome.actions.push(UsageStatsAction::Fetch(plan));
    }
}

pub fn view(
    ui: &mut Ui<'_>,
    state: &mut UsageStatsUiState,
    ctx: &UsageStatsContext<'_>,
) -> UsageStatsOutcome {
    let mut outcome = UsageStatsOutcome::default();
    let api_key_ids: Vec<String> = ctx
        .api_keys
        .iter()
        .filter_map(|key| key.id.clone())
        .filter(|id| !id.is_empty())
        .collect();
    let plan = state.reconcile_filters(&api_key_ids);
    push_plan(&mut outcome, plan);
    let today = local_today();
    // 固定内容宽：53 周热力图 / 双列卡片的最小内容宽度不应把主内容列撑出视口。
    let page_width = crate::ui::layout::inner_width(ui, ctx.compact);

    ui.column()
        .w(page_width)
        .min_w(page_width)
        .max_w(page_width)
        .h_fill()
        .gap(12.0)
        .children(|ui| {
            toolbar(ui, state, ctx, today, &mut outcome);
            if let Some(error) = state
                .stats_error
                .clone()
                .or_else(|| state.activity_error.clone())
            {
                error_box(ui, &error);
            }
            ui.scroll()
                .fill()
                .w(page_width)
                .min_w(page_width)
                .scrollbar(Scrollbar::Hover)
                .children_with_response(|ui| {
                    // 外层竖向滚动默认预留 10px 右侧沟槽（GUTTER），内部固定宽列同步减去 10px，
                    // 保证内容完整让开滑块且不产生横向溢出滚动。
                    ui.column()
                        .w(page_width - 10.0)
                        .min_w(page_width - 10.0)
                        .gap(16.0)
                        .pb(8.0)
                        .children(|ui| {
                            if ctx.compact {
                                ui.column().w_fill().min_w(0.0).gap(16.0).children(|ui| {
                                    overview_card(ui, state, ctx);
                                    ranking_card(ui, state, ctx);
                                });
                            } else {
                                ui.row()
                                    .w_fill()
                                    .min_w(0.0)
                                    .items_stretch()
                                    .gap(16.0)
                                    .children(|ui| {
                                        overview_card(ui, state, ctx);
                                        ranking_card(ui, state, ctx);
                                    });
                            }
                            activity_card(ui, state, ctx);
                            trend::card(ui, state, ctx);
                        });
                });
        });
    activity::day_dialog(
        ui,
        state,
        ctx.lang,
        ctx.compact,
        ctx.number_locale,
        ctx.currency,
        ctx.usd_cny_rate,
    );
    outcome
}

fn error_box(ui: &mut Ui<'_>, error: &str) {
    let theme = ui.theme();
    ui.container(
        Style::row()
            .w_fill()
            .min_w(0.0)
            .items_center()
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

fn toolbar(
    ui: &mut Ui<'_>,
    state: &mut UsageStatsUiState,
    ctx: &UsageStatsContext<'_>,
    today: chrono::NaiveDate,
    outcome: &mut UsageStatsOutcome,
) {
    let lang = ctx.lang;

    ui.row()
        .w_fill()
        .min_w(0.0)
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(8.0)
        .children(|ui| {
            ui.row()
                .min_w(0.0)
                .flex_wrap()
                .items_center()
                .gap(8.0)
                .children(|ui| {
                    let plan = range_picker::view(ui, state, &RangePickerContext { lang, today });
                    push_plan(outcome, plan);

                    // 路由密钥筛选（value = 密钥 id）。
                    let mut credential = state.credential.clone();
                    let mut credential_options: Vec<(String, String)> =
                        vec![(String::new(), t(lang, TextKey::AllRoutingKeys).to_owned())];
                    for key in ctx.api_keys {
                        let Some(id) = key.id.clone().filter(|id| !id.is_empty()) else {
                            continue;
                        };
                        let name = key
                            .name
                            .as_deref()
                            .map(str::trim)
                            .filter(|value| !value.is_empty())
                            .map(str::to_owned)
                            .unwrap_or_else(|| id.clone());
                        credential_options.push((id, name));
                    }
                    let credential_aria = t(lang, TextKey::RoutingKey).to_owned();
                    if ui
                        .select_adaptive(&mut credential, &credential_options)
                        .w(168.0)
                        .aria_label(credential_aria)
                        .changed()
                    {
                        push_plan(outcome, state.set_credential(credential));
                    }

                    // 模型筛选（value = 展示 label）。
                    let mut model = state.model.clone();
                    let mut model_options: Vec<(String, String)> =
                        vec![(String::new(), t(lang, TextKey::AllModels).to_owned())];
                    for label in &state.model_options {
                        model_options.push((label.clone(), label.clone()));
                    }
                    let model_aria = t(lang, TextKey::Model).to_owned();
                    if ui
                        .select_adaptive(&mut model, &model_options)
                        .w(210.0)
                        .aria_label(model_aria)
                        .changed()
                    {
                        push_plan(outcome, state.set_model(model));
                    }

                    // 调用方筛选（value = 归一 id）。
                    let mut client = state.client.clone();
                    let mut client_options: Vec<(String, String)> =
                        vec![(String::new(), t(lang, TextKey::AllClients).to_owned())];
                    for label in &state.client_options {
                        client_options.push((label.clone(), label.clone()));
                    }
                    let client_aria = t(lang, TextKey::Client).to_owned();
                    if ui
                        .select_adaptive(&mut client, &client_options)
                        .w(210.0)
                        .aria_label(client_aria)
                        .changed()
                    {
                        push_plan(outcome, state.set_client(client));
                    }
                });
            ui.row().items_center().gap(8.0).children(|ui| {
                let loading = state.stats_loading || state.activity_loading;
                let refresh_aria = t(lang, TextKey::RefreshUsageStats).to_owned();
                if crate::ui::components::refresh_button::refresh_button(
                    ui,
                    &mut state.refresh_feedback,
                    loading,
                    refresh_aria.clone(),
                    refresh_aria,
                ) {
                    outcome
                        .actions
                        .push(UsageStatsAction::Fetch(FetchPlan::both()));
                }
                if let Some(gateway_state) = ctx.gateway_state {
                    let running = gateway_state == "running";
                    let label = if running {
                        t(lang, TextKey::RunningLabel)
                    } else {
                        t(lang, TextKey::NotRunning)
                    };
                    if running {
                        ui.badge(label).success();
                    } else {
                        ui.badge(label).warning();
                    }
                }
            });
        });
}

fn card_header(
    ui: &mut Ui<'_>,
    icon: &'static str,
    tint: cpui::Color,
    title: &str,
    badge: Option<String>,
    controls: impl FnOnce(&mut Ui<'_>),
) {
    ui.row()
        .w_fill()
        .min_w(0.0)
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(8.0)
        .children(|ui| {
            ui.row().items_center().gap(8.0).children(|ui| {
                trend::icon_tile(ui, icon, tint);
                ui.text(title.to_owned()).text_size(15.0).font_semibold();
                if let Some(badge) = badge {
                    ui.badge(badge);
                }
            });
            controls(ui);
        });
}

fn overview_card(ui: &mut Ui<'_>, state: &UsageStatsUiState, ctx: &UsageStatsContext<'_>) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let locale = ctx.number_locale;
    let totals = &state.stats.totals;
    let range_badge = format!(
        "{}: {}",
        t(lang, TextKey::Range),
        range_badge_text(&state.range)
    );
    surface_card(ui, ctx.compact).children(|ui| {
        card_header(
            ui,
            "LayoutDashboard",
            crate::ui::theme::tone_color(&theme, crate::ui::theme::ToneColor::Blue),
            t(lang, TextKey::DataOverview),
            Some(range_badge),
            |_| {},
        );
        ui.column()
            .w_fill()
            .min_w(0.0)
            .fill()
            .gap(0.0)
            .children(|ui| {
                let divider = theme.border.alpha(0.7);
                ui.row()
                    .w_fill()
                    .min_w(0.0)
                    .fill()
                    .gap(0.0)
                    .children(|ui| {
                        ui.container(
                            Style::column()
                                .w_fill()
                                .min_w(0.0)
                                .fill()
                                .pr(20.0),
                        )
                        .children(|ui| {
                        // Token
                        stat_block(
                            ui,
                            t(lang, TextKey::Tokens),
                            format_compact_number(totals.total_tokens as f64, locale),
                            None,
                            |ui| {
                                ui.text(
                                    format!(
                                        "{} {} · {} {} · {} {} · {} {}",
                                        t(lang, TextKey::Input),
                                        format_compact_number(totals.input_tokens as f64, locale),
                                        t(lang, TextKey::Output),
                                        format_compact_number(totals.output_tokens as f64, locale),
                                        t(lang, TextKey::CacheReadShort),
                                        format_compact_number(totals.cache_tokens as f64, locale),
                                        t(lang, TextKey::CacheWriteShort),
                                        format_compact_number(
                                            totals.cache_write_tokens as f64,
                                            locale
                                        ),
                                    ),
                                )
                                .text_size(10.5)
                                .text_color(muted)
                                .w_fill();
                            },
                        );
                        });
                        ui.container(Style::row().w(1.0).h_fill().bg(divider));
                        ui.container(
                            Style::column()
                                .w_fill()
                                .min_w(0.0)
                                .fill()
                                .pl(20.0),
                        )
                        .children(|ui| {
                        // 请求数（失败为红色语义）
                        stat_block(
                            ui,
                            t(lang, TextKey::Requests),
                            format_compact_number(totals.request_count as f64, locale),
                            None,
                            |ui| {
                                ui.row().items_center().gap(4.0).children(|ui| {
                                    let failed = format!(
                                        "{} {}",
                                        format_compact_number(totals.error_count as f64, locale),
                                        t(lang, TextKey::Failed)
                                    );
                                    if totals.error_count > 0 {
                                        ui.text(failed)
                                            .text_size(11.0)
                                            .text_color(theme.danger);
                                    } else {
                                        ui.text(failed).text_size(11.0).text_color(muted);
                                    }
                                    ui.text(format!(
                                        "· {} {}",
                                        t(lang, TextKey::SuccessRate),
                                        format_percent(totals.success_rate)
                                    ))
                                    .text_size(11.0)
                                    .text_color(muted);
                                });
                            },
                        );
                        });
                    });
                ui.container(Style::row().w_fill().h(1.0).bg(divider));
                ui.row()
                    .w_fill()
                    .min_w(0.0)
                    .fill()
                    .gap(0.0)
                    .children(|ui| {
                        ui.container(
                            Style::column()
                                .w_fill()
                                .min_w(0.0)
                                .fill()
                                .pr(20.0)
                                .pt(14.0),
                        )
                        .children(|ui| {
                        // 费用
                        let unpriced = totals.unpriced_requests.unwrap_or(0);
                        let priced = (totals.request_count - unpriced).max(0);
                        stat_block(
                            ui,
                            t(lang, TextKey::CostColumn),
                            format_cost(Some(totals.cost_usd), ctx.currency, ctx.usd_cny_rate, locale),
                            Some(t(lang, TextKey::TotalCost).to_owned()),
                            |ui| {
                                ui.text(format!(
                                    "{} {} · {} {}",
                                    t(lang, TextKey::Priced),
                                    format_compact_number(priced as f64, locale),
                                    t(lang, TextKey::Unpriced),
                                    format_compact_number(unpriced as f64, locale),
                                ))
                                .text_size(11.0)
                                .text_color(muted);
                            },
                        );
                        });
                        ui.container(Style::row().w(1.0).h_fill().bg(divider));
                        ui.container(
                            Style::column()
                                .w_fill()
                                .min_w(0.0)
                                .fill()
                                .pl(20.0)
                                .pt(14.0),
                        )
                        .children(|ui| {
                        // 缓存命中率（后端协议感知口径；进度条）
                        let ratio = if totals.cache_ratio.is_finite() {
                            totals.cache_ratio.clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let bar_bg = theme.muted;
                        let bar_fg = theme.success;
                        stat_block(
                            ui,
                            t(lang, TextKey::CacheHitRate),
                            format_percent(totals.cache_ratio),
                            Some(
                                t(
                                    lang,
                                    TextKey::CachedReadTokensDividedByProtocolAwarePromptTokensInTheSelectedR,
                                )
                                .to_owned(),
                            ),
                            move |ui| {
                                ui.canvas(cpui::Sizing::FILL, 4.0).paint(move |p| {
                                    let (w, h) = p.size();
                                    p.rounded(cpui::Rect::new(0.0, 0.0, w, h), 2.0, bar_bg);
                                    if ratio > 0.0 {
                                        p.rounded(
                                            cpui::Rect::new(0.0, 0.0, w * ratio as f32, h),
                                            2.0,
                                            bar_fg,
                                        );
                                    }
                                });
                            },
                        );
                        });
                    });
            });
    });
}

fn surface_card<'u, 'a>(ui: &'u mut Ui<'a>, _compact: bool) -> cpui::Container<'u, 'a> {
    // 总览 / 排行榜同为 284 高（旧版样式；排行列表内部滚动依赖有界高度，
    // 紧凑布局堆叠时也必须保留这个高度）。
    crate::ui::components::surface::card(ui)
        .w_fill()
        .min_w(0.0)
        .h(USAGE_PANEL_HEIGHT)
        .px(16.0)
        .py(12.0)
        .gap(10.0)
}

fn stat_block(
    ui: &mut Ui<'_>,
    label: &str,
    value: String,
    title: Option<String>,
    body: impl FnOnce(&mut Ui<'_>),
) {
    let theme = ui.theme();
    ui.column()
        .w_fill()
        .min_w(0.0)
        .fill()
        .gap(2.0)
        .justify_center()
        .children(|ui| {
            ui.text(label.to_owned())
                .text_size(11.0)
                .font_medium()
                .text_color(theme.muted_foreground)
                .when_some(title, |text, tip| text.tooltip(tip));
            ui.text(value).text_size(24.0).font_semibold();
            body(ui);
        });
}

fn ranking_card(ui: &mut Ui<'_>, state: &mut UsageStatsUiState, ctx: &UsageStatsContext<'_>) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let mut dimension = state.ranking_dimension;
    let metric = state.ranking_metric;
    let view_data: RankingView = ranking_view(&state.stats, &state.client_rows, dimension, metric);
    let client_mode = dimension == RankingDimension::Clients;
    let active_badge = format!(
        "{} {}",
        view_data.active_count,
        if client_mode {
            t(lang, TextKey::Clients)
        } else {
            t(lang, TextKey::Models)
        }
    );

    surface_card(ui, ctx.compact).children(|ui| {
        card_header(
            ui,
            "Trophy",
            crate::ui::theme::tone_color(&theme, crate::ui::theme::ToneColor::Amber),
            t(lang, TextKey::Rankings),
            Some(active_badge),
            |ui| {
                let aria = t(lang, TextKey::Rankings).to_owned();
                let clients_tip = t(
                    lang,
                    TextKey::ClientsAreIdentifiedByTheUserAgentProductNameSoDifferentVersions,
                )
                .to_owned();
                let changed = ui.with_theme(crate::ui::theme::segmented_theme(&ui.theme()), |ui| {
                    ui.segmented(&mut dimension)
                        .small()
                        .aria_label(aria)
                        .children(|group| {
                            group.item(RankingDimension::Models, t(lang, TextKey::Models));
                            group
                                .item(RankingDimension::Clients, t(lang, TextKey::Clients))
                                .tooltip(clients_tip);
                        })
                });
                if changed {
                    state.set_ranking_dimension(dimension);
                }
            },
        );
        // 7 个指标页签（客户端维度下首字 / 解码禁用）。
        ui.row()
            .w_fill()
            .min_w(0.0)
            .flex_wrap()
            .gap(4.0)
            .children(|ui| {
                let metric_tabs: [(RankingMetric, TextKey); 7] = [
                    (RankingMetric::Tokens, TextKey::Tokens),
                    (RankingMetric::Requests, TextKey::Requests),
                    (RankingMetric::Cost, TextKey::CostColumn),
                    (RankingMetric::FirstByte, TextKey::FirstByte),
                    (RankingMetric::Decode, TextKey::Decode),
                    (RankingMetric::Cache, TextKey::Cache),
                    (RankingMetric::Failures, TextKey::Failed),
                ];
                let disabled_tip =
                    t(lang, TextKey::ClientPerformanceRankingsAreNotAvailableYet).to_owned();
                for (value, label_key) in metric_tabs {
                    let disabled = client_mode && !value.client_available();
                    let selected = metric == value;
                    if ranking::tab_button(
                        ui,
                        t(lang, label_key),
                        selected,
                        disabled,
                        if disabled {
                            Some(disabled_tip.as_str())
                        } else {
                            None
                        },
                    ) {
                        state.set_ranking_metric(value);
                    }
                }
            });
        // 排行行（文案在此格式化）。
        let rows: Vec<RankingRowData> = view_data
            .rows
            .iter()
            .map(|row| RankingRowData {
                key: row.key.clone(),
                name: row.name.clone(),
                title: row.title.clone(),
                secondary: ranking_secondary(row, metric, client_mode, ctx),
                primary: ranking_primary(row, metric, ctx),
            })
            .collect();
        let empty_label = if view_data.active_count == 0 {
            t(lang, TextKey::NoUsageDataAvailable)
        } else if metric == RankingMetric::Failures {
            t(lang, TextKey::NoFailedRequestsInTheSelectedRange)
        } else if metric == RankingMetric::Cost {
            t(lang, TextKey::NoPricedUsageDataAvailable)
        } else {
            t(lang, TextKey::NoDataAvailableForThisMetric)
        };
        ranking::list(ui, &rows, empty_label);
    });
}

fn format_success_rate(value: f64) -> String {
    let clamped = if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let rounded = (clamped * 1000.0).round() / 10.0;
    format!("{rounded}%")
}

fn format_decode_tps(value: f64, locale: NumberUnitLocale) -> String {
    format!("{} tok/s", format_compact_number(value, locale))
}

fn ranking_primary(row: &RankingRow, metric: RankingMetric, ctx: &UsageStatsContext<'_>) -> String {
    let locale = ctx.number_locale;
    match metric {
        RankingMetric::Tokens => format_compact_number(row.total_tokens as f64, locale),
        RankingMetric::Requests => format_compact_number(row.request_count as f64, locale),
        RankingMetric::Cost => format!(
            "{}{}",
            if row.unpriced_requests > 0 { "≥" } else { "" },
            format_cost(Some(row.cost_usd), ctx.currency, ctx.usd_cny_rate, locale)
        ),
        RankingMetric::FirstByte => format_duration(row.p50_first_byte_ms.unwrap_or(0.0)),
        RankingMetric::Decode => format_decode_tps(row.avg_decode_tps, locale),
        RankingMetric::Cache => format_success_rate(row.cache_ratio),
        RankingMetric::Failures => format_compact_number(row.error_count as f64, locale),
    }
}

fn ranking_secondary(
    row: &RankingRow,
    metric: RankingMetric,
    client_mode: bool,
    ctx: &UsageStatsContext<'_>,
) -> String {
    let lang = ctx.lang;
    let locale = ctx.number_locale;
    match metric {
        RankingMetric::Tokens => format!(
            "{} {} · {} {}",
            format_compact_number(row.request_count as f64, locale),
            t(lang, TextKey::Requests),
            t(lang, TextKey::CacheHitRate),
            format_success_rate(row.cache_ratio)
        ),
        RankingMetric::Requests => format!(
            "{} {} · {} {}",
            format_compact_number(row.error_count as f64, locale),
            t(lang, TextKey::Failed),
            t(lang, TextKey::SuccessRate),
            format_success_rate(row.success_rate)
        ),
        RankingMetric::Cost => {
            if row.unpriced_requests > 0 {
                format!(
                    "{} {} · {} {}",
                    t(lang, TextKey::Unpriced),
                    format_compact_number(row.unpriced_requests as f64, locale),
                    format_compact_number(row.request_count as f64, locale),
                    t(lang, TextKey::Requests),
                )
            } else {
                format!(
                    "{} {}",
                    format_compact_number(row.request_count as f64, locale),
                    t(lang, TextKey::Requests)
                )
            }
        }
        RankingMetric::FirstByte => {
            if !client_mode && let Some(p95) = row.p95_first_byte_ms.filter(|value| *value > 0.0) {
                format!(
                    "P95 {} · {} {}",
                    format_duration(p95),
                    format_compact_number(row.request_count as f64, locale),
                    t(lang, TextKey::Requests)
                )
            } else {
                format!(
                    "{} {}",
                    format_compact_number(row.request_count as f64, locale),
                    t(lang, TextKey::Requests)
                )
            }
        }
        RankingMetric::Decode => {
            let mut parts: Vec<String> = Vec::new();
            if !client_mode && let Some(p50) = row.p50_decode_tps.filter(|value| *value > 0.0) {
                parts.push(format!("P50 {}", format_decode_tps(p50, locale)));
            }
            if !client_mode && let Some(p95) = row.p95_decode_tps.filter(|value| *value > 0.0) {
                parts.push(format!("P95 {}", format_decode_tps(p95, locale)));
            }
            if parts.is_empty() {
                format!(
                    "{} {}",
                    format_compact_number(row.request_count as f64, locale),
                    t(lang, TextKey::Requests)
                )
            } else {
                parts.join(" · ")
            }
        }
        RankingMetric::Cache => format!(
            "{} {} · {} {}",
            t(lang, TextKey::Input),
            format_compact_number(row.input_tokens as f64, locale),
            t(lang, TextKey::Cache),
            format_compact_number(row.cache_tokens as f64, locale)
        ),
        RankingMetric::Failures => format!(
            "{} {} · {} {}",
            t(lang, TextKey::SuccessRate),
            format_success_rate(row.success_rate),
            format_compact_number(row.request_count as f64, locale),
            t(lang, TextKey::Requests)
        ),
    }
}

fn activity_card(ui: &mut Ui<'_>, state: &mut UsageStatsUiState, ctx: &UsageStatsContext<'_>) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let data = activity::calendar_data(state, lang, ctx.number_locale);
    let empty_label = t(lang, TextKey::NoUsageDataAvailable).to_owned();
    crate::ui::components::surface::card(ui)
        .w_fill()
        .min_w(0.0)
        .px(16.0)
        .py(12.0)
        .gap(10.0)
        .children(|ui| {
            card_header(
                ui,
                "CalendarDays",
                crate::ui::theme::tone_color(&theme, crate::ui::theme::ToneColor::Green),
                t(lang, TextKey::Activity),
                Some(t(lang, TextKey::Last30Days).to_owned()),
                |_| {},
            );
            if let Some(date_key) = usage_calendar::view(ui, &data, &empty_label) {
                state.open_day_dialog(date_key);
            }
        });
}
