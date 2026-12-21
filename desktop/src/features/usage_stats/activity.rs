//! 活跃度热力图数据投影与当日明细弹窗（P8 方案 §12）：
//! 53 周 × 7 天（周一起始）；当日弹窗展示 11 项指标 + 模型用量前 8。

use cpui::{Rect, Style, Ui};
use wr_viewmodel::format::{
    DisplayCurrency, NumberUnitLocale, format_compact_number, format_cost, format_duration,
    format_percent,
};
use wr_viewmodel::usage_activity::{TokenActivityCell, TokenActivityOptions, build_token_activity};
use wr_viewmodel::usage_view::{day_models_for, top_day_models};

use crate::features::usage_stats::state::{ACTIVITY_WEEKS, UsageStatsUiState};
use crate::ui::i18n::{Lang as UiLang, TextKey, t};
use crate::ui::theme::MODEL_PALETTE;
use crate::widgets::usage_calendar::{CalendarCell, CalendarData, CalendarMonthLabel};

/// 当日明细弹窗键。
pub const DAY_DIALOG_KEY: &str = "usage-day-summary";

fn vm_lang(lang: UiLang) -> wr_viewmodel::Lang {
    if lang.is_zh() {
        wr_viewmodel::Lang::Zh
    } else {
        wr_viewmodel::Lang::En
    }
}

/// 从活跃度快照构建热力图数据（文案与数值格式化在此完成）。
pub fn calendar_data(
    state: &UsageStatsUiState,
    lang: UiLang,
    number_locale: NumberUnitLocale,
) -> CalendarData {
    let summary = build_token_activity(
        &state.activity.series,
        TokenActivityOptions {
            max_weeks: Some(ACTIVITY_WEEKS),
            min_weeks: Some(ACTIVITY_WEEKS),
        },
        vm_lang(lang),
    );
    let months: Vec<CalendarMonthLabel> = summary
        .months
        .iter()
        .map(|month| CalendarMonthLabel {
            label: month.label.clone(),
            week_index: month.week_index,
            last_week_index: month.last_week_index,
        })
        .collect();
    let cells: Vec<CalendarCell> = summary
        .cells
        .iter()
        .map(|cell| calendar_cell(cell, lang, number_locale))
        .collect();
    let day_labels = [
        TextKey::M,
        TextKey::T,
        TextKey::W,
        TextKey::T826929,
        TextKey::F,
        TextKey::S,
        TextKey::S14bb94,
    ]
    .into_iter()
    .map(|key| t(lang, key).to_owned())
    .collect();
    CalendarData {
        week_count: summary.week_count,
        cells,
        months,
        total_tokens: summary.total_tokens,
        day_labels,
        less_label: t(lang, TextKey::Less).to_owned(),
        more_label: t(lang, TextKey::More).to_owned(),
    }
}

fn calendar_cell(
    cell: &TokenActivityCell,
    lang: UiLang,
    number_locale: NumberUnitLocale,
) -> CalendarCell {
    let vl = vm_lang(lang);
    let requests = cell
        .point
        .as_ref()
        .map(|point| point.totals.request_count)
        .unwrap_or(0);
    let aria_label = if cell.point.is_some() {
        format!(
            "{}: {} {}, {} {}",
            cell.date_key,
            format_compact_number(cell.total_tokens as f64, number_locale),
            t(lang, TextKey::Tokens),
            format_compact_number(requests as f64, number_locale),
            t(lang, TextKey::Requests),
        )
    } else {
        String::new()
    };
    CalendarCell {
        date_key: cell.date_key.clone(),
        day_index: cell.day_index,
        week_index: cell.week_index,
        intensity: cell.intensity,
        in_observed_range: cell.in_observed_range,
        has_point: cell.point.is_some(),
        aria_label,
        tooltip_title: format!(
            "{} {}",
            wr_viewmodel::datetime::format_date_long(cell.date, vl),
            wr_viewmodel::datetime::format_weekday_long(cell.date, vl)
        ),
        tooltip_rows: vec![
            (
                t(lang, TextKey::Tokens).to_owned(),
                format_compact_number(cell.total_tokens as f64, number_locale),
            ),
            (
                t(lang, TextKey::Requests).to_owned(),
                format_compact_number(requests as f64, number_locale),
            ),
        ],
    }
}

/// 当日明细弹窗：打开时展示 11 项指标 + 模型用量前 8；Esc / 点外 / 关闭按钮
/// 关闭。
#[allow(clippy::too_many_arguments)]
pub fn day_dialog(
    ui: &mut Ui<'_>,
    state: &mut UsageStatsUiState,
    lang: UiLang,
    _compact: bool,
    number_locale: NumberUnitLocale,
    currency: DisplayCurrency,
    usd_cny_rate: f64,
) {
    let Some(date_key) = state.day_dialog.clone() else {
        if ui.is_dialog_open(DAY_DIALOG_KEY) {
            ui.close_dialog(DAY_DIALOG_KEY);
        }
        return;
    };
    let summary = build_token_activity(
        &state.activity.series,
        TokenActivityOptions {
            max_weeks: Some(ACTIVITY_WEEKS),
            min_weeks: Some(ACTIVITY_WEEKS),
        },
        vm_lang(lang),
    );
    let Some(cell) = summary
        .cells
        .into_iter()
        .find(|cell| cell.date_key == date_key)
    else {
        state.close_day_dialog();
        ui.close_dialog(DAY_DIALOG_KEY);
        return;
    };
    let Some(point) = cell.point.clone() else {
        state.close_day_dialog();
        ui.close_dialog(DAY_DIALOG_KEY);
        return;
    };
    let vl = vm_lang(lang);
    let theme = ui.theme();
    let title = format!(
        "{} {}",
        wr_viewmodel::datetime::format_date_long(cell.date, vl),
        wr_viewmodel::datetime::format_weekday_long(cell.date, vl)
    );
    let models = top_day_models(day_models_for(&state.activity.model_series, &date_key), 8);
    let mut close = false;

    ui.open_dialog(DAY_DIALOG_KEY);
    let _ = ui.dialog(DAY_DIALOG_KEY).title(title).children(|ui| {
        // 弹窗宽度由 CPUI 对话框决定（不可自定义）：内容自适应宽度，指标两列。
        ui.column().w_fill().min_w(0.0).gap(12.0).children(|ui| {
            ui.text(t(lang, TextKey::DaySummary).to_owned())
                .text_size(11.5)
                .text_color(theme.muted_foreground);
            let totals = &point.totals;
            let successful = (totals.request_count - totals.error_count).max(0);
            let count = |value: i64, locale: NumberUnitLocale| {
                format_compact_number(value.max(0) as f64, locale)
            };
            let metrics: Vec<(TextKey, String)> = vec![
                (
                    TextKey::Requests,
                    count(totals.request_count, number_locale),
                ),
                (
                    TextKey::SuccessfulRequests,
                    count(successful, number_locale),
                ),
                (
                    TextKey::FailedRequests,
                    count(totals.error_count, number_locale),
                ),
                (TextKey::SuccessRate, format_percent(totals.success_rate)),
                (
                    TextKey::TotalTokens,
                    count(totals.total_tokens, number_locale),
                ),
                (
                    TextKey::InputTokens,
                    count(totals.input_tokens, number_locale),
                ),
                (
                    TextKey::OutputTokens,
                    count(totals.output_tokens, number_locale),
                ),
                (
                    TextKey::CachedTokens,
                    count(totals.cache_tokens, number_locale),
                ),
                (TextKey::CacheHitRate, format_percent(totals.cache_ratio)),
                (
                    TextKey::Cost,
                    format_cost(Some(totals.cost_usd), currency, usd_cny_rate, number_locale),
                ),
                (TextKey::Duration, format_duration(totals.avg_duration_ms)),
            ];
            let columns = 2;
            for chunk in metrics.chunks(columns) {
                ui.row().w_fill().min_w(0.0).gap(8.0).children(|ui| {
                    for (key, value) in chunk {
                        ui.container(
                            Style::row()
                                .w_fill()
                                .min_w(0.0)
                                .items_center()
                                .justify_between()
                                .gap(6.0)
                                .px(8.0)
                                .py(6.0)
                                .rounded(theme.radius)
                                .border(1.0, theme.border.alpha(0.6))
                                .bg(theme.background.alpha(0.5)),
                        )
                        .children(|ui| {
                            ui.text(t(lang, *key).to_owned())
                                .text_size(11.0)
                                .text_color(theme.muted_foreground)
                                .truncate()
                                .w_fill();
                            ui.text(value.clone()).text_size(11.0).font_semibold();
                        });
                    }
                });
            }
            if !models.is_empty() {
                ui.column().w_fill().min_w(0.0).gap(6.0).children(|ui| {
                    ui.text(t(lang, TextKey::TopModels).to_owned())
                        .text_size(11.0)
                        .font_medium()
                        .text_color(theme.muted_foreground);
                    for (index, row) in models.iter().enumerate() {
                        let color = cpui::Color::hex(MODEL_PALETTE[index % MODEL_PALETTE.len()]);
                        ui.row()
                            .w_fill()
                            .min_w(0.0)
                            .items_center()
                            .gap(8.0)
                            .children(|ui| {
                                ui.canvas(8.0, 8.0).paint(move |p| {
                                    p.rounded(Rect::new(0.0, 0.0, 8.0, 8.0), 4.0, color);
                                });
                                ui.text(row.label.clone())
                                    .text_size(12.0)
                                    .truncate()
                                    .w_fill()
                                    .tooltip(row.label.clone());
                                ui.text(format!(
                                    "{} {}",
                                    count(row.request_count, number_locale),
                                    t(lang, TextKey::Requests)
                                ))
                                .text_size(11.0)
                                .text_color(theme.muted_foreground);
                                ui.text(format_compact_number(
                                    row.total_tokens as f64,
                                    number_locale,
                                ))
                                .text_size(11.0)
                                .font_medium();
                            });
                    }
                });
            }
            ui.row().w_fill().justify_end().children(|ui| {
                if ui
                    .button(t(lang, TextKey::Close))
                    .outline()
                    .small()
                    .clicked()
                {
                    close = true;
                }
            });
        });
    });
    if close || ui.dialog_dismissed(DAY_DIALOG_KEY) {
        state.close_day_dialog();
        ui.close_dialog(DAY_DIALOG_KEY);
    }
}

/// 某日期的模型用量前 8（供测试直接断言）。
pub fn top_models_for_day(
    state: &UsageStatsUiState,
    date_key: &str,
) -> Vec<wr_viewmodel::usage_view::DayModelRow> {
    top_day_models(day_models_for(&state.activity.model_series, date_key), 8)
}

/// 找到某日期的格子（测试用；返回日键与 token 数）。
pub fn cell_totals(state: &UsageStatsUiState, date_key: &str) -> Option<(String, i64)> {
    let summary = build_token_activity(
        &state.activity.series,
        TokenActivityOptions {
            max_weeks: Some(ACTIVITY_WEEKS),
            min_weeks: Some(ACTIVITY_WEEKS),
        },
        wr_viewmodel::Lang::Zh,
    );
    summary
        .cells
        .into_iter()
        .find(|cell| cell.date_key == date_key)
        .map(|cell| (cell.date_key, cell.total_tokens))
}
