//! 用量趋势卡（P8 方案 §12）：指标页签（Token / 请求）× 图型页签（面积 /
//! 柱状）+ 自绘图表（`widgets::charts`，多列 tooltip）+ 空态。

use cpui::{Style, Ui};
use wr_viewmodel::usage_view::TrendMetric;

use crate::features::usage_stats::state::UsageStatsUiState;
use crate::features::usage_stats::view::UsageStatsContext;
use crate::ui::i18n::{TextKey, t};
use crate::ui::icons;
use crate::widgets::charts::{ChartColumn, ChartData, ChartKind, ChartSeries};

/// 趋势图区域高度（`h-[340px]`）。
pub const TREND_HEIGHT: f32 = 340.0;

fn metric_label(lang: crate::ui::i18n::Lang, metric: TrendMetric) -> &'static str {
    match metric {
        TrendMetric::Tokens => t(lang, TextKey::Tokens),
        TrendMetric::Requests => t(lang, TextKey::Requests),
    }
}

/// 渲染用量趋势卡。
pub fn card(ui: &mut Ui<'_>, state: &mut UsageStatsUiState, ctx: &UsageStatsContext<'_>) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let metric = state.metric;
    let chart_kind = state.chart_kind;

    // 图表数据（从缓存的趋势数据投影为中性结构）。
    let data = {
        let trend = state.trend(metric);
        ChartData {
            series: trend
                .models
                .iter()
                .map(|model| ChartSeries {
                    name: model.name.clone(),
                    color_index: model.color_index,
                })
                .collect(),
            columns: trend
                .rows
                .iter()
                .map(|row| ChartColumn {
                    label: row.label.clone(),
                    values: row.values.clone(),
                })
                .collect(),
        }
    };
    state.chart.set_content(
        data,
        chart_kind,
        ctx.number_locale,
        metric_label(lang, metric).to_owned(),
        t(lang, TextKey::Total).to_owned(),
    );

    crate::ui::components::surface::card(ui)
        .w_fill()
        .min_w(0.0)
        .px(16.0)
        .py(12.0)
        .gap(10.0)
        .children(|ui| {
            ui.row()
                .w_fill()
                .min_w(0.0)
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(8.0)
                .children(|ui| {
                    ui.row().items_center().gap(10.0).children(|ui| {
                        icon_tile(
                            ui,
                            "ChartNoAxesCombined",
                            crate::ui::theme::tone_color(
                                &theme,
                                crate::ui::theme::ToneColor::Purple,
                            ),
                        );
                        ui.text(t(lang, TextKey::UsageTrend).to_owned())
                            .text_size(15.0)
                            .font_semibold();
                        let mut selected = metric;
                        let aria = t(lang, TextKey::UsageTrend).to_owned();
                        if ui.with_theme(crate::ui::theme::segmented_theme(&ui.theme()), |ui| {
                            ui.segmented(&mut selected)
                                .small()
                                .aria_label(aria)
                                .children(|group| {
                                    group.item(TrendMetric::Tokens, t(lang, TextKey::Tokens));
                                    group.item(TrendMetric::Requests, t(lang, TextKey::Requests));
                                })
                        }) {
                            state.set_metric(selected);
                        }
                    });
                    ui.row().items_center().gap(4.0).children(|ui| {
                        for (kind, icon, label_key) in [
                            (ChartKind::Area, "ChartArea", TextKey::AreaChart),
                            (ChartKind::Bar, "ChartColumn", TextKey::BarChart),
                        ] {
                            let selected = chart_kind == kind;
                            let label = t(lang, label_key).to_owned();
                            let color = if selected { theme.foreground } else { muted };
                            let button = ui
                                .button("")
                                .icon(icons::icon_source(icon, color))
                                .icon_only()
                                .small();
                            let button = if selected {
                                button.outline()
                            } else {
                                button.ghost()
                            };
                            if button.tooltip(label.clone()).aria_label(label).clicked() {
                                state.set_chart_kind(kind);
                            }
                        }
                    });
                });

            let totals = &state.stats.totals;
            if totals.total_tokens <= 0 && totals.request_count <= 0 {
                ui.container(
                    Style::row()
                        .w_fill()
                        .min_w(0.0)
                        .h(TREND_HEIGHT)
                        .items_center()
                        .justify_center(),
                )
                .children(|ui| {
                    ui.text(t(lang, TextKey::NoUsageDataAvailable).to_owned())
                        .text_size(12.0)
                        .text_color(muted);
                });
            } else {
                let aria = format!(
                    "{} {}",
                    t(lang, TextKey::UsageTrend),
                    metric_label(lang, metric)
                );
                ui.container(Style::row().w_fill().min_w(0.0).h(TREND_HEIGHT))
                    .children(|ui| {
                        state.chart.view(ui, TREND_HEIGHT, &aria);
                    });
            }
        });
}

pub(crate) fn icon_tile(ui: &mut Ui<'_>, icon: &'static str, tint: cpui::Color) {
    let theme = ui.theme();
    ui.container(
        Style::row()
            .w(24.0)
            .h(24.0)
            .items_center()
            .justify_center()
            .rounded(theme.radius_sm)
            .border(1.0, tint.alpha(0.18))
            .bg(tint.alpha(0.12)),
    )
    .children(|ui| {
        icons::draw(ui, icon, 13.0, tint);
    });
}
