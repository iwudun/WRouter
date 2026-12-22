//! 日期时间解析与本地化格式化（L12：日期时间统一跟随界面语言）。
//!
//! CPUI 没有 `Intl`，这里用 chrono 复刻现版
//! `Intl.DateTimeFormat(locale, …)` / `formatLogDateTime` 的输出，并按
//! 界面语言出文案（中文「12月20日 / 2026年12月20日」，英文「Dec 20 /
//! December 20, 2026」）。

use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveDateTime, TimeZone, Timelike};

use crate::Lang;

const SHORT_MONTHS_EN: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const LONG_MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// 解析时间串：优先 RFC 3339（ISO 带时区），其次 `YYYY-MM-DD HH:MM:SS`
/// （按本地时间解释，对齐 JS `new Date("YYYY-MM-DD HH:MM:SS")`），再其次
/// 纯日期 `YYYY-MM-DD`（本地零点）。
pub fn parse_datetime(value: &str) -> Option<DateTime<Local>> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(parsed) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(parsed.with_timezone(&Local));
    }
    if let Ok(naive) = NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S") {
        return Local.from_local_datetime(&naive).single();
    }
    if let Ok(date) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        && let Some(naive) = date.and_hms_opt(0, 0, 0)
    {
        return Local.from_local_datetime(&naive).single();
    }
    None
}

/// 解析时间串为 Unix 毫秒（在途耗时插值 / 冻结用，L12）。
pub fn epoch_millis(value: &str) -> Option<i64> {
    parse_datetime(value).map(|dt| dt.timestamp_millis())
}

/// 星期全称（跟随界面语言：zh `星期一`… / en `Monday`…）。
pub fn format_weekday_long(date: NaiveDate, lang: Lang) -> String {
    let weekday = date.weekday();
    match lang {
        Lang::Zh => match weekday {
            chrono::Weekday::Mon => "星期一",
            chrono::Weekday::Tue => "星期二",
            chrono::Weekday::Wed => "星期三",
            chrono::Weekday::Thu => "星期四",
            chrono::Weekday::Fri => "星期五",
            chrono::Weekday::Sat => "星期六",
            chrono::Weekday::Sun => "星期日",
        }
        .to_owned(),
        Lang::En => match weekday {
            chrono::Weekday::Mon => "Monday",
            chrono::Weekday::Tue => "Tuesday",
            chrono::Weekday::Wed => "Wednesday",
            chrono::Weekday::Thu => "Thursday",
            chrono::Weekday::Fri => "Friday",
            chrono::Weekday::Sat => "Saturday",
            chrono::Weekday::Sun => "Sunday",
        }
        .to_owned(),
    }
}

/// 年月标题（日期选择面板）：zh `2026年12月` / en `December 2026`。
pub fn format_month_year(date: NaiveDate, lang: Lang) -> String {
    match lang {
        Lang::Zh => format!("{}年{}月", date.year(), date.month()),
        Lang::En => format!("{} {}", long_month_en(date.month()), date.year()),
    }
}

/// 本地时间 `YYYY-MM-DD HH:mm:ss`（`formatLogDateTime`）；无法解析返回空串。
pub fn format_datetime_seconds(value: &str) -> String {
    let Some(dt) = parse_datetime(value) else {
        return String::new();
    };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second()
    )
}

fn short_month_en(month: u32) -> &'static str {
    SHORT_MONTHS_EN
        .get(month.saturating_sub(1) as usize)
        .copied()
        .unwrap_or("")
}

fn long_month_en(month: u32) -> &'static str {
    LONG_MONTHS_EN
        .get(month.saturating_sub(1) as usize)
        .copied()
        .unwrap_or("")
}

/// `{month: "short", day: "numeric"}`：zh `12月20日` / en `Dec 20`。
pub fn format_date_short(date: NaiveDate, lang: Lang) -> String {
    match lang {
        Lang::Zh => format!("{}月{}日", date.month(), date.day()),
        Lang::En => format!("{} {}", short_month_en(date.month()), date.day()),
    }
}

/// `{month: "short"}`：zh `12月` / en `Dec`。
pub fn format_month_short(date: NaiveDate, lang: Lang) -> String {
    match lang {
        Lang::Zh => format!("{}月", date.month()),
        Lang::En => short_month_en(date.month()).to_owned(),
    }
}

/// `{month: "long", day: "numeric", year: "numeric"}`：
/// zh `2026年12月20日` / en `December 20, 2026`。
pub fn format_date_long(date: NaiveDate, lang: Lang) -> String {
    match lang {
        Lang::Zh => format!("{}年{}月{}日", date.year(), date.month(), date.day()),
        Lang::En => format!(
            "{} {}, {}",
            long_month_en(date.month()),
            date.day(),
            date.year()
        ),
    }
}

/// `{year: "numeric", month: "numeric", day: "numeric"}`：
/// zh `2026/12/20` / en `12/20/2026`。
pub fn format_date_numeric(date: NaiveDate, lang: Lang) -> String {
    match lang {
        Lang::Zh => format!("{}/{}/{}", date.year(), date.month(), date.day()),
        Lang::En => format!("{}/{}/{}", date.month(), date.day(), date.year()),
    }
}

/// `{hour: "2-digit", minute: "2-digit"}`：
/// zh 24 小时制 `21:03` / en 12 小时制 `09:03 PM`。
pub fn format_time_short(dt: DateTime<Local>, lang: Lang) -> String {
    match lang {
        Lang::Zh => format!("{:02}:{:02}", dt.hour(), dt.minute()),
        Lang::En => {
            let hour = dt.hour() % 12;
            let hour = if hour == 0 { 12 } else { hour };
            let suffix = if dt.hour() < 12 { "AM" } else { "PM" };
            format!("{hour:02}:{:02} {suffix}", dt.minute())
        }
    }
}

/// 时间戳拆成（日期、时间、完整提示）：列表时间列用（`format_date_numeric` +
/// `format_time_short`）。无法解析返回 `None`。
pub fn format_timestamp_parts(value: &str, lang: Lang) -> Option<(String, String, String)> {
    let dt = parse_datetime(value)?;
    let date = format_date_numeric(dt.date_naive(), lang);
    let time = format_time_short(dt, lang);
    let full = format!("{} {}", format_date_long(dt.date_naive(), lang), time);
    Some((date, time, full))
}

/// 仅日期（`{month:"short", day:"numeric"}`；与当前年份不同时带回年份）。
pub fn format_date_with_optional_year(value: &str, lang: Lang) -> Option<String> {
    let dt = parse_datetime(value)?;
    let date = dt.date_naive();
    if date.year() == Local::now().year() {
        Some(format_date_short(date, lang))
    } else {
        Some(format_date_long(date, lang))
    }
}

/// 完整时间提示（`format_date_long` + `format_time_short`）。
pub fn format_datetime_full(value: &str, lang: Lang) -> Option<String> {
    let dt = parse_datetime(value)?;
    Some(format!(
        "{} {}",
        format_date_long(dt.date_naive(), lang),
        format_time_short(dt, lang)
    ))
}

/// 按本地日期时间构造 RFC 3339 串（测试夹具 / 需要「本地显示恒定」的场景用：
/// 同一组数字在不同时区的机器上回读显示一致）。
pub fn local_datetime_iso(
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
) -> Option<String> {
    let date = NaiveDate::from_ymd_opt(year, month, day)?;
    let naive = date.and_hms_opt(hour, minute, 0)?;
    Local
        .from_local_datetime(&naive)
        .single()
        .map(|dt| dt.to_rfc3339())
}

/// 毫秒时间戳 → 本地时间完整提示（端点检测徽标的「Detected at」）。
pub fn format_timestamp_millis(millis: f64, lang: Lang) -> String {
    let seconds = (millis / 1000.0).floor() as i64;
    let nanos = (((millis / 1000.0) - seconds as f64).max(0.0) * 1e9) as u32;
    match Local
        .timestamp_opt(seconds, nanos.min(999_999_999))
        .single()
    {
        Some(dt) => format!(
            "{} {}",
            format_date_long(dt.date_naive(), lang),
            format_time_short(dt, lang)
        ),
        None => "—".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveTime;

    fn date() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()
    }

    #[test]
    fn locale_date_labels_follow_interface_language() {
        assert_eq!(format_date_short(date(), Lang::Zh), "12月20日");
        assert_eq!(format_date_short(date(), Lang::En), "Dec 20");
        assert_eq!(format_month_short(date(), Lang::Zh), "12月");
        assert_eq!(format_month_short(date(), Lang::En), "Dec");
        assert_eq!(format_date_long(date(), Lang::Zh), "2026年12月20日");
        assert_eq!(format_date_long(date(), Lang::En), "December 20, 2026");
        assert_eq!(format_date_numeric(date(), Lang::Zh), "2026/12/20");
        assert_eq!(format_date_numeric(date(), Lang::En), "12/20/2026");
        // 与旧版 toLocaleDateString numeric 一致：月/日不补零。
        let single = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap();
        assert_eq!(format_date_numeric(single, Lang::Zh), "2026/1/5");
        assert_eq!(format_date_numeric(single, Lang::En), "1/5/2026");
        assert_eq!(
            format_month_short(NaiveDate::from_ymd_opt(2026, 1, 5).unwrap(), Lang::En),
            "Jan"
        );
    }

    #[test]
    fn time_short_switches_between_24h_and_12h() {
        let base = Local
            .from_local_datetime(&date().and_time(NaiveTime::from_hms_opt(21, 3, 0).unwrap()))
            .single()
            .unwrap();
        assert_eq!(format_time_short(base, Lang::Zh), "21:03");
        assert_eq!(format_time_short(base, Lang::En), "09:03 PM");
        let morning = Local
            .from_local_datetime(&date().and_time(NaiveTime::from_hms_opt(0, 5, 0).unwrap()))
            .single()
            .unwrap();
        assert_eq!(format_time_short(morning, Lang::En), "12:05 AM");
    }

    #[test]
    fn timestamp_parts_and_expiry_label_follow_language() {
        let date = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let dt = Local
            .from_local_datetime(&date.and_time(NaiveTime::from_hms_opt(12, 34, 0).unwrap()))
            .single()
            .unwrap();
        let iso = dt.to_rfc3339();
        let (day, time, full) = format_timestamp_parts(&iso, Lang::En).unwrap();
        assert_eq!(day, "12/2/2026");
        assert_eq!(time, "12:34 PM");
        assert!(full.contains("December 2, 2026"));
        let (zh_day, zh_time, _) = format_timestamp_parts(&iso, Lang::Zh).unwrap();
        assert_eq!(zh_day, "2026/12/2");
        assert_eq!(zh_time, "12:34");
        assert!(format_timestamp_parts("not-a-date", Lang::En).is_none());
        // 当年到期只给短日期；跨年给长日期。
        let this_year = Local::now().date_naive();
        let same = format_date_with_optional_year(&this_year.to_string(), Lang::En).unwrap();
        assert!(!same.contains(','));
        let other = format_date_with_optional_year("2000-01-02", Lang::En).unwrap();
        assert!(other.contains("2000"));
        assert!(
            format_datetime_full("2000-01-02", Lang::Zh)
                .unwrap()
                .contains("2000年1月2日")
        );
        // 本地时间构造的串回读后显示同一组本地数字（跨时区快照稳定）。
        let iso = local_datetime_iso(2026, 12, 2, 12, 34).unwrap();
        let (day, time, _) = format_timestamp_parts(&iso, Lang::Zh).unwrap();
        assert_eq!(day, "2026/12/2");
        assert_eq!(time, "12:34");
        assert!(local_datetime_iso(2026, 2, 30, 0, 0).is_none());
    }

    #[test]
    fn log_datetime_seconds_formats_without_locale() {
        // 使用本地时区可复现的带偏移时间串。
        let local = parse_datetime("2026-12-20T21:03:12+00:00").unwrap();
        let expected = format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            local.year(),
            local.month(),
            local.day(),
            local.hour(),
            local.minute(),
            local.second()
        );
        assert_eq!(
            format_datetime_seconds("2026-12-20T21:03:12+00:00"),
            expected
        );
        assert_eq!(
            format_datetime_seconds("2026-12-20 21:03:12"),
            "2026-12-20 21:03:12"
        );
        assert_eq!(format_datetime_seconds("not a date"), "");
        assert_eq!(format_datetime_seconds(""), "");
    }

    #[test]
    fn weekday_and_month_year_follow_language() {
        let date = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        assert_eq!(format_weekday_long(date, Lang::Zh), "星期一");
        assert_eq!(format_weekday_long(date, Lang::En), "Monday");
        assert_eq!(format_month_year(date, Lang::Zh), "2026年12月");
        assert_eq!(format_month_year(date, Lang::En), "December 2026");
    }

    #[test]
    fn epoch_millis_parses_offset_and_local_text() {
        let iso = local_datetime_iso(2026, 12, 21, 1, 30).unwrap();
        let parsed = parse_datetime(&iso).unwrap();
        assert_eq!(epoch_millis(&iso), Some(parsed.timestamp_millis()));
        assert_eq!(
            epoch_millis("2026-12-21T00:00:00+00:00"),
            Some(1_797_811_200_000)
        );
        assert_eq!(epoch_millis("bad"), None);
    }
}
