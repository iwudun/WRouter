//! 用量活跃度日历（移植 `lib/usage-activity.ts`）。
//!
//! L12：日期与月份标签统一跟随界面语言（[`Lang`]），不再依赖系统 `Intl`。

use chrono::{Datelike, Duration, Local, NaiveDate, Weekday};

use crate::Lang;
use crate::datetime::{format_date_short, format_month_short, parse_datetime};
use crate::dto::usage::{UsageSeriesPoint, UsageTotals};

/// 活跃度格子（`TokenActivityCell`）。
#[derive(Clone, Debug, PartialEq)]
pub struct TokenActivityCell {
    pub date: NaiveDate,
    pub date_key: String,
    pub date_label: String,
    pub day_index: u32,
    pub in_observed_range: bool,
    /// 强度 0..4。
    pub intensity: u8,
    /// 当日汇总点（请求数 / 成功失败 / token 构成 / 费用等）；无数据为 None。
    pub point: Option<UsageSeriesPoint>,
    pub total_tokens: i64,
    pub week_index: u32,
}

/// 月份标签（`TokenActivityMonthLabel`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenActivityMonthLabel {
    pub label: String,
    pub last_week_index: u32,
    pub week_index: u32,
}

/// 活跃度汇总（`TokenActivitySummary`）。
#[derive(Clone, Debug, PartialEq)]
pub struct TokenActivitySummary {
    pub active_days: i64,
    pub avg_per_day: f64,
    pub avg_per_week: f64,
    pub cells: Vec<TokenActivityCell>,
    pub day_count: i64,
    pub longest_streak: i64,
    pub max_tokens: i64,
    pub months: Vec<TokenActivityMonthLabel>,
    pub total_tokens: i64,
    pub week_count: u32,
}

/// 构建选项（`TokenActivityOptions`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TokenActivityOptions {
    pub max_weeks: Option<u32>,
    pub min_weeks: Option<u32>,
}

/// 日期键 `YYYY-MM-DD`（本地日历日）。
pub fn activity_date_key(date: NaiveDate) -> String {
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}

/// 起周：周一（`startOfActivityWeek`）。
fn start_of_activity_week(date: NaiveDate) -> NaiveDate {
    let offset = match date.weekday() {
        Weekday::Mon => 0,
        Weekday::Tue => 1,
        Weekday::Wed => 2,
        Weekday::Thu => 3,
        Weekday::Fri => 4,
        Weekday::Sat => 5,
        Weekday::Sun => 6,
    };
    date - Duration::days(offset)
}

fn end_of_activity_week(date: NaiveDate) -> NaiveDate {
    start_of_activity_week(date) + Duration::days(6)
}

fn days_between(start: NaiveDate, end: NaiveDate) -> i64 {
    ((end - start).num_days()).max(0)
}

fn weeks_between(start: NaiveDate, end: NaiveDate) -> u32 {
    (days_between(start, end) / 7 + 1).max(1) as u32
}

fn token_activity_intensity(value: i64, max_value: i64) -> u8 {
    if value <= 0 || max_value <= 0 {
        return 0;
    }
    let ratio = value as f64 / max_value as f64;
    if ratio >= 0.75 {
        4
    } else if ratio >= 0.45 {
        3
    } else if ratio >= 0.2 {
        2
    } else {
        1
    }
}

/// 同一本地日的多个桶（小时粒度）合并成当日汇总点。
fn merge_day_point(first: &UsageSeriesPoint, second: &UsageSeriesPoint) -> UsageSeriesPoint {
    let a = &first.totals;
    let b = &second.totals;
    let count = a.request_count + b.request_count;
    let errors = a.error_count + b.error_count;
    let input_tokens = a.input_tokens + b.input_tokens;
    let output_tokens = a.output_tokens + b.output_tokens;
    let total_tokens = a.total_tokens + b.total_tokens;
    let cache_tokens = a.cache_tokens + b.cache_tokens;
    let cost_usd = a.cost_usd + b.cost_usd;
    let unpriced_requests = a.unpriced_requests.unwrap_or(0) + b.unpriced_requests.unwrap_or(0);
    let duration_usd =
        a.avg_duration_ms * a.request_count as f64 + b.avg_duration_ms * b.request_count as f64;
    let mut merged = second.clone();
    merged.totals = UsageTotals {
        avg_duration_ms: if count > 0 {
            duration_usd / count as f64
        } else {
            0.0
        },
        cache_ratio: if input_tokens > 0 {
            cache_tokens as f64 / input_tokens as f64
        } else {
            0.0
        },
        cache_tokens,
        cost_usd,
        error_count: errors,
        input_tokens,
        output_tokens,
        request_count: count,
        success_rate: if count > 0 {
            (count - errors) as f64 / count as f64
        } else {
            0.0
        },
        total_tokens,
        unpriced_requests: Some(unpriced_requests),
        ..b.clone()
    };
    merged
}

fn walk_days(start: NaiveDate, end: NaiveDate, mut visit: impl FnMut(NaiveDate)) {
    let mut date = start;
    while date <= end {
        visit(date);
        date += Duration::days(1);
    }
}

/// 构建 token 活跃度日历（`buildTokenActivity`）。
pub fn build_token_activity(
    series: &[UsageSeriesPoint],
    options: TokenActivityOptions,
    lang: Lang,
) -> TokenActivitySummary {
    let mut totals_by_day: std::collections::HashMap<String, i64> =
        std::collections::HashMap::new();
    let mut points_by_day: std::collections::HashMap<String, UsageSeriesPoint> =
        std::collections::HashMap::new();
    let mut observed_start: Option<NaiveDate> = None;
    let mut observed_end: Option<NaiveDate> = None;

    for point in series {
        let Some(datetime) = parse_datetime(&point.bucket) else {
            continue;
        };
        let date = datetime.date_naive();
        let key = activity_date_key(date);
        *totals_by_day.entry(key.clone()).or_insert(0) += point.totals.total_tokens.max(0);
        let merged = match points_by_day.get(&key) {
            Some(existing) => merge_day_point(existing, point),
            None => point.clone(),
        };
        points_by_day.insert(key, merged);
        observed_start = Some(match observed_start {
            Some(current) if current <= date => current,
            _ => date,
        });
        observed_end = Some(match observed_end {
            Some(current) if current >= date => current,
            _ => date,
        });
    }

    let today = Local::now().date_naive();
    let observed_start = observed_start.unwrap_or(today);
    let observed_end = observed_end.unwrap_or(today);

    let mut grid_start = start_of_activity_week(observed_start);
    let grid_end = end_of_activity_week(observed_end);
    let mut week_count = weeks_between(grid_start, grid_end);
    let min_weeks = options.min_weeks.filter(|weeks| *weeks > 0);
    let max_weeks = options.max_weeks.filter(|weeks| *weeks > 0);
    if let Some(min_weeks) = min_weeks
        && week_count < min_weeks
    {
        grid_start -= Duration::days(((min_weeks - week_count) * 7) as i64);
        week_count = min_weeks;
    }
    if let Some(max_weeks) = max_weeks
        && week_count > max_weeks
    {
        grid_start = grid_end - Duration::days((max_weeks * 7 - 1) as i64);
        grid_start = start_of_activity_week(grid_start);
        week_count = max_weeks;
    }

    let day_count = (days_between(observed_start, observed_end) + 1).max(1);
    let mut total_tokens = 0i64;
    walk_days(observed_start, observed_end, |date| {
        total_tokens += totals_by_day
            .get(&activity_date_key(date))
            .copied()
            .unwrap_or(0);
    });
    let max_tokens = totals_by_day.values().copied().max().unwrap_or(0).max(0);

    let mut cells = Vec::with_capacity((week_count * 7) as usize);
    for week_index in 0..week_count {
        for day_index in 0..7u32 {
            let date = grid_start + Duration::days((week_index * 7 + day_index) as i64);
            let date_key = activity_date_key(date);
            let total = totals_by_day.get(&date_key).copied().unwrap_or(0);
            cells.push(TokenActivityCell {
                date,
                date_key: date_key.clone(),
                date_label: format_date_short(date, lang),
                day_index,
                in_observed_range: date >= observed_start && date <= observed_end,
                intensity: token_activity_intensity(total, max_tokens),
                point: points_by_day.get(&date_key).cloned(),
                total_tokens: total,
                week_index,
            });
        }
    }

    let mut active_days = 0i64;
    let mut longest_streak = 0i64;
    let mut current_streak = 0i64;
    walk_days(observed_start, observed_end, |date| {
        let value = totals_by_day
            .get(&activity_date_key(date))
            .copied()
            .unwrap_or(0);
        if value > 0 {
            active_days += 1;
            current_streak += 1;
            longest_streak = longest_streak.max(current_streak);
        } else {
            current_streak = 0;
        }
    });

    let months = activity_month_labels(&cells, week_count, lang);

    TokenActivitySummary {
        active_days,
        avg_per_day: total_tokens as f64 / day_count as f64,
        avg_per_week: total_tokens as f64 / (day_count as f64 / 7.0).max(1.0),
        cells,
        day_count,
        longest_streak,
        max_tokens,
        months,
        total_tokens,
        week_count,
    }
}

fn activity_month_labels(
    cells: &[TokenActivityCell],
    week_count: u32,
    lang: Lang,
) -> Vec<TokenActivityMonthLabel> {
    let mut ranges: Vec<(i32, u32, u32, u32, NaiveDate)> = Vec::new();
    for cell in cells {
        let key = (cell.date.year(), cell.date.month());
        match ranges
            .iter_mut()
            .find(|(year, month, _, _, _)| *year == key.0 && *month == key.1)
        {
            Some((_, _, first, last, _)) => {
                *first = (*first).min(cell.week_index);
                *last = (*last).max(cell.week_index);
            }
            None => ranges.push((key.0, key.1, cell.week_index, cell.week_index, cell.date)),
        }
    }
    ranges.sort_by_key(|(_, _, first, _, _)| *first);
    ranges
        .iter()
        .enumerate()
        .map(|(index, (_, _, first, _, date))| {
            let next = ranges.get(index + 1);
            let last_week_index = match next {
                Some((_, _, next_first, _, _)) => next_first.saturating_sub(1),
                None => week_count.saturating_sub(1),
            };
            TokenActivityMonthLabel {
                label: format_month_short(*date, lang),
                last_week_index,
                week_index: *first,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(bucket: &str, unpriced: Option<i64>) -> UsageSeriesPoint {
        UsageSeriesPoint {
            bucket: bucket.to_owned(),
            label: bucket.to_owned(),
            totals: UsageTotals {
                request_count: 1,
                input_tokens: 0,
                output_tokens: 0,
                total_tokens: 0,
                cost_usd: 0.0,
                avg_duration_ms: 0.0,
                cache_ratio: 0.0,
                cache_tokens: 0,
                avg_first_byte_ms: Some(0.0),
                avg_decode_tps: Some(0.0),
                success_rate: 1.0,
                unpriced_requests: unpriced,
                ..Default::default()
            },
        }
    }

    #[test]
    fn same_day_hourly_points_add_unpriced_requests() {
        let summary = build_token_activity(
            &[
                point("2026-11-29T01:00:00+00:00", Some(2)),
                point("2026-11-29T02:00:00+00:00", Some(1)),
            ],
            TokenActivityOptions::default(),
            Lang::En,
        );
        let day = summary
            .cells
            .iter()
            .find(|cell| cell.date_key == "2026-11-29")
            .expect("包含观测日");
        let merged = day.point.as_ref().unwrap();
        assert_eq!(merged.totals.unpriced_requests, Some(3));
        assert_eq!(merged.totals.request_count, 2);
        assert_eq!(summary.active_days, 0);
    }

    #[test]
    fn missing_unpriced_counts_as_zero() {
        let summary = build_token_activity(
            &[
                point("2026-11-29T01:00:00+00:00", None),
                point("2026-11-29T02:00:00+00:00", Some(4)),
            ],
            TokenActivityOptions::default(),
            Lang::En,
        );
        let day = summary
            .cells
            .iter()
            .find(|cell| cell.date_key == "2026-11-29")
            .unwrap();
        assert_eq!(
            day.point.as_ref().unwrap().totals.unpriced_requests,
            Some(4)
        );
    }

    #[test]
    fn month_labels_follow_language() {
        let series = vec![point("2026-11-29T01:00:00Z", Some(0))];
        let en = build_token_activity(&series, TokenActivityOptions::default(), Lang::En);
        let zh = build_token_activity(&series, TokenActivityOptions::default(), Lang::Zh);
        assert!(en.months.iter().any(|month| month.label == "Nov"));
        assert!(zh.months.iter().any(|month| month.label == "11月"));
        let cell = en
            .cells
            .iter()
            .find(|cell| cell.date_key == "2026-11-29")
            .unwrap();
        assert_eq!(cell.date_label, "Nov 29");
        let zh_cell = zh
            .cells
            .iter()
            .find(|cell| cell.date_key == "2026-11-29")
            .unwrap();
        assert_eq!(zh_cell.date_label, "11月29日");
    }

    #[test]
    fn min_and_max_weeks_bound_the_grid() {
        let series = vec![point("2026-11-29T01:00:00Z", Some(0))];
        let min = build_token_activity(
            &series,
            TokenActivityOptions {
                min_weeks: Some(5),
                max_weeks: None,
            },
            Lang::En,
        );
        assert_eq!(min.week_count, 5);
        assert_eq!(min.cells.len(), 35);
        let empty = build_token_activity(
            &[],
            TokenActivityOptions {
                max_weeks: Some(3),
                min_weeks: None,
            },
            Lang::En,
        );
        assert_eq!(empty.week_count, 1);
        assert_eq!(empty.cells.len(), 7);
    }
}
