//! 使用统计的时间范围选择器（P8 方案 §12）：四个预设段（今天 / 7 天 / 30 天 /
//! 全部）+「自定义」段与选日面板（先点首日再点末日，四个快捷区间）。
//! 面板用 CPUI popover 锚定在触发按钮下方（fixed 浮层语义，点外 / Esc 收起）。

use chrono::{Datelike, Duration, NaiveDate};
use cpui::{Style, Ui};
use wr_viewmodel::datetime::{format_date_long, format_month_year};
use wr_viewmodel::options::usage_range_options;
use wr_viewmodel::usage::{
    encode_usage_custom_range, format_usage_custom_range, parse_usage_custom_range,
    parse_usage_day_key,
};

use crate::features::usage_stats::state::{FetchPlan, UsageStatsUiState, day_key};
use crate::ui::i18n::{Lang, Lang as UiLang, TextKey, t};
use crate::ui::icons;

/// 选日面板上下文。
#[derive(Clone, Copy)]
pub struct RangePickerContext {
    pub lang: UiLang,
    pub today: NaiveDate,
}

/// 预设范围值 → 文案键。
pub fn preset_label_key(value: &str) -> Option<TextKey> {
    match value {
        "today" => Some(TextKey::Today),
        "7d" => Some(TextKey::K7d),
        "30d" => Some(TextKey::K30d),
        "all" => Some(TextKey::All),
        _ => None,
    }
}

/// 时间范围控件：预设分段 + 自定义按钮与选日面板。返回需要重取的快照。
pub fn view(ui: &mut Ui<'_>, state: &mut UsageStatsUiState, ctx: &RangePickerContext) -> FetchPlan {
    let lang = ctx.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let mut plan = FetchPlan::NONE;
    let custom = parse_usage_custom_range(&state.range);

    ui.row().items_center().gap(8.0).flex_wrap().children(|ui| {
        // 预设段：自定义范围时所有预设都不选中。
        let mut selected = if custom.is_some() {
            "__custom__".to_owned()
        } else {
            state.range.clone()
        };
        let options = usage_range_options();
        let aria = t(lang, TextKey::UsageOverTime).to_owned();
        let changed = ui.with_theme(crate::ui::theme::segmented_theme(&ui.theme()), |ui| {
            ui.segmented(&mut selected)
                .small()
                .aria_label(aria)
                .children(|group| {
                    for option in &options {
                        let Some(key) = preset_label_key(&option.value) else {
                            continue;
                        };
                        group.item(option.value.clone(), t(lang, key));
                    }
                })
        });
        if changed && selected != "__custom__" {
            plan = plan.merge(state.set_range(selected));
        }

        // 自定义段（日历图标 + 文案；已选时显示日期区间）。
        let custom_label = match &custom {
            Some((from, to)) => format_usage_custom_range(from, to),
            None => t(lang, TextKey::Custom).to_owned(),
        };
        let trigger = ui
            .button(custom_label)
            .small()
            .when(custom.is_some(), |button| button.outline())
            .when(custom.is_none(), |button| button.ghost())
            .icon(icons::icon_source("CalendarDays", muted))
            .response();
        let picker = ui
            .popover(&trigger)
            .w(272.0)
            .children(|ui| picker_panel(ui, state, ctx, &mut plan));
        if picker.is_none()
            && (state.picker_month.is_some() || state.picker_pending_start.is_some())
        {
            state.picker_close();
        }
    });
    plan
}

/// 选日面板内容（仅在 popover 打开时调用）。
fn picker_quick_ranges(
    ui: &mut Ui<'_>,
    lang: Lang,
    today: NaiveDate,
    current: &Option<(String, String)>,
    state: &mut UsageStatsUiState,
    plan: &mut FetchPlan,
) {
    // 快捷区间：昨天 / 本月 / 上月 / 90 天。
    let this_month_start = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
    let last_month_end = this_month_start - Duration::days(1);
    let last_month_start =
        NaiveDate::from_ymd_opt(last_month_end.year(), last_month_end.month(), 1)
            .unwrap_or(last_month_end);
    let spans: [(NaiveDate, NaiveDate, TextKey); 4] = [
        (
            today - Duration::days(1),
            today - Duration::days(1),
            TextKey::Yesterday,
        ),
        (this_month_start, today, TextKey::ThisMonth),
        (last_month_start, last_month_end, TextKey::LastMonth),
        (today - Duration::days(89), today, TextKey::K90Days),
    ];
    ui.row().w_fill().flex_wrap().gap(4.0).children(|ui| {
        for (from, to, key) in spans {
            let from_key = day_key(from);
            let to_key = day_key(to);
            let active = current
                .as_ref()
                .is_some_and(|(a, b)| *a == from_key && *b == to_key);
            let button = ui.button(t(lang, key)).small();
            let button = if active {
                button.outline()
            } else {
                button.ghost()
            };
            if button.clicked() {
                *plan = plan.merge(state.set_range(encode_usage_custom_range(&from_key, &to_key)));
                state.picker_close();
                ui.close_popover();
            }
        }
    });
}

fn picker_month_header(
    ui: &mut Ui<'_>,
    lang: Lang,
    state: &mut UsageStatsUiState,
    shown: NaiveDate,
    year: i32,
    month: u32,
    today: NaiveDate,
) {
    let muted = ui.theme().muted_foreground;
    // 月份切换：上个月 / 年月标题 / 下个月（不越过今天所在月）。
    let next_month = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1)
    }
    .unwrap_or(today);
    let next_disabled = next_month > today;
    ui.row()
        .w_fill()
        .items_center()
        .justify_between()
        .gap(4.0)
        .children(|ui| {
            let prev_aria = t(lang, TextKey::PreviousMonth).to_owned();
            if ui
                .button("")
                .icon(icons::icon_source("ChevronLeft", muted))
                .icon_only()
                .ghost()
                .small()
                .tooltip(prev_aria.clone())
                .aria_label(prev_aria)
                .clicked()
            {
                state.picker_shift_month(-1);
            }
            ui.text(format_month_year(shown, lang.to_viewmodel()))
                .text_size(11.5)
                .font_medium();
            let next_aria = t(lang, TextKey::NextMonth).to_owned();
            if ui
                .button("")
                .icon(icons::icon_source("ChevronRight", muted))
                .icon_only()
                .ghost()
                .small()
                .disabled(next_disabled)
                .tooltip(next_aria.clone())
                .aria_label(next_aria)
                .clicked()
            {
                state.picker_shift_month(1);
            }
        });
}

fn picker_week_head(ui: &mut Ui<'_>, lang: Lang) {
    let muted = ui.theme().muted_foreground;
    // 星期缩写行（周一起始）。
    let week_head = [
        TextKey::M,
        TextKey::T,
        TextKey::W,
        TextKey::WeekdayThursday,
        TextKey::F,
        TextKey::S,
        TextKey::WeekdaySunday,
    ];
    ui.row().w_fill().items_center().children(|ui| {
        for key in week_head {
            ui.container(Style::row().w(34.0).h(24.0).items_center().justify_center())
                .children(|ui| {
                    ui.text(t(lang, key).to_owned())
                        .text_size(10.0)
                        .text_color(muted);
                });
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn picker_day_grid(
    ui: &mut Ui<'_>,
    lang: Lang,
    state: &mut UsageStatsUiState,
    shown: NaiveDate,
    year: i32,
    month: u32,
    next_month: NaiveDate,
    today_key: &str,
    from: Option<&str>,
    to: Option<&str>,
) -> Option<String> {
    // 日期格：7 列 × 6 行。
    let first_weekday = (shown.weekday().num_days_from_monday()) as usize;
    let days_in_month = (next_month - shown).num_days().max(28) as u32;
    let mut cells: Vec<Option<NaiveDate>> = vec![None; first_weekday];
    for day in 1..=days_in_month {
        if let Some(date) = NaiveDate::from_ymd_opt(year, month, day) {
            cells.push(Some(date));
        }
    }
    while !cells.len().is_multiple_of(7) {
        cells.push(None);
    }
    let mut chosen_range: Option<String> = None;
    for chunk in cells.chunks(7) {
        ui.row().w_fill().items_center().children(|ui| {
            for cell in chunk {
                ui.container(Style::row().w(34.0).h(30.0).items_center().justify_center())
                    .children(|ui| {
                        let Some(date) = cell else {
                            return;
                        };
                        let key = day_key(*date);
                        let disabled = key.as_str() > today_key;
                        let is_edge = from == Some(key.as_str()) || to == Some(key.as_str());
                        let inside = match (from, to) {
                            (Some(from), Some(to)) => key.as_str() > from && key.as_str() < to,
                            _ => false,
                        };
                        let label = format_date_long(*date, lang.to_viewmodel());
                        let button = ui
                            .button(date.day().to_string())
                            .small()
                            .w_fill()
                            .disabled(disabled)
                            .aria_label(label);
                        let button = if is_edge {
                            button.primary()
                        } else if inside {
                            button.outline()
                        } else {
                            button.ghost()
                        };
                        if button.clicked()
                            && let Some(range) = state.pick_day(&key)
                        {
                            chosen_range = Some(range);
                        }
                    });
            }
        });
    }
    chosen_range
}

fn picker_panel(
    ui: &mut Ui<'_>,
    state: &mut UsageStatsUiState,
    ctx: &RangePickerContext,
    plan: &mut FetchPlan,
) {
    let lang = ctx.lang;
    let muted = ui.theme().muted_foreground;
    let today = ctx.today;
    let today_key = day_key(today);
    let current = parse_usage_custom_range(&state.range);
    let pending = state.picker_pending_start.clone();
    let (year, month) = state.picker_open_month(today);
    let shown = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or(today);
    let next_month = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1)
    }
    .unwrap_or(today);
    let from = pending
        .clone()
        .or_else(|| current.as_ref().map(|(from, _)| from.clone()));
    let to = if pending.is_some() {
        None
    } else {
        current.as_ref().map(|(_, to)| to.clone())
    };

    ui.column().w_fill().min_w(0.0).gap(8.0).children(|ui| {
        ui.text(
            t(
                lang,
                if pending.is_some() {
                    TextKey::NowTheLastDay
                } else {
                    TextKey::PickTheFirstDayThenTheLast
                },
            )
            .to_owned(),
        )
        .text_size(11.0)
        .text_color(muted);

        picker_quick_ranges(ui, lang, today, &current, state, plan);
        picker_month_header(ui, lang, state, shown, year, month, today);
        picker_week_head(ui, lang);
        if let Some(range) = picker_day_grid(
            ui,
            lang,
            state,
            shown,
            year,
            month,
            next_month,
            &today_key,
            from.as_deref(),
            to.as_deref(),
        ) {
            *plan = plan.merge(state.set_range(range));
            state.picker_close();
            ui.close_popover();
        }
    });
}

/// 当前范围在界面上的展示名（卡片角标用）：预设用原始值，自定义显示区间。
pub fn range_badge_text(range: &str) -> String {
    match parse_usage_custom_range(range) {
        Some((from, to)) => format_usage_custom_range(&from, &to),
        None => range.to_owned(),
    }
}

/// 自定义范围解析成两个本地日（非法即 None；测试与展示用）。
pub fn custom_range_days(range: &str) -> Option<(NaiveDate, NaiveDate)> {
    let (from, to) = parse_usage_custom_range(range)?;
    Some((parse_usage_day_key(&from)?, parse_usage_day_key(&to)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_badge_text_formats_custom_ranges() {
        assert_eq!(range_badge_text("7d"), "7d");
        assert_eq!(range_badge_text("2026-10-01..2026-10-07"), "10/1 – 10/7");
        let (from, to) = custom_range_days("2026-10-01..2026-10-07").unwrap();
        assert_eq!(
            (from, to),
            (
                NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(),
                NaiveDate::from_ymd_opt(2026, 10, 7).unwrap()
            )
        );
        assert!(custom_range_days("7d").is_none());
    }
}
