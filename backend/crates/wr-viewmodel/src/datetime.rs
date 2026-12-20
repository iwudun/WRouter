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
        Lang::Zh => format!("{:04}/{:02}/{:02}", date.year(), date.month(), date.day()),
        Lang::En => format!("{:02}/{:02}/{:04}", date.month(), date.day(), date.year()),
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
}
