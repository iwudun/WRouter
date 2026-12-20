//! 用量统计通用逻辑（移植 `pages/home/shared/usage.ts` 的纯逻辑部分）。

use chrono::{Datelike, Duration, Local, NaiveDate, Timelike, Utc};
use regex::Regex;
use serde_json::Value;

use crate::dto::logs::CallLogCredentialOption;
use crate::dto::usage::{ApiKeyQuotaUsageEntry, UsageSeriesPoint, UsageStatsSnapshot, UsageTotals};
use crate::format::{NumberUnitLocale, format_compact_number};
use crate::options::SelectOption;

/// 自定义时间窗口的线格式：`YYYY-MM-DD..YYYY-MM-DD`（本地日历日，两端都含）。
pub fn encode_usage_custom_range(from: &str, to: &str) -> String {
    format!("{from}..{to}")
}

/// 解析自定义时间窗口；不是自定义窗口返回 `None`。
pub fn parse_usage_custom_range(range: &str) -> Option<(String, String)> {
    let re = Regex::new(r"^(\d{4}-\d{2}-\d{2})\.\.(\d{4}-\d{2}-\d{2})$").ok()?;
    let caps = re.captures(range)?;
    Some((caps[1].to_owned(), caps[2].to_owned()))
}

fn short_day_label(key: &str) -> String {
    let parts: Vec<&str> = key.split('-').collect();
    if parts.len() < 3 {
        return key.to_owned();
    }
    let month = parts[1].parse::<u32>().unwrap_or(0);
    let day = parts[2].parse::<u32>().unwrap_or(0);
    format!("{month}/{day}")
}

/// 自定义窗口的展示名：`10/1 – 10/7`（同一天只显示一个）。
pub fn format_usage_custom_range(from: &str, to: &str) -> String {
    if from == to {
        short_day_label(from)
    } else {
        format!("{} – {}", short_day_label(from), short_day_label(to))
    }
}

/// `"YYYY-MM-DD"` → 日历日（非 UTC 解析，避免跨时区串日）。
pub fn parse_usage_day_key(key: &str) -> Option<NaiveDate> {
    let re = Regex::new(r"^(\d{4})-(\d{2})-(\d{2})$").ok()?;
    let caps = re.captures(key)?;
    let year = caps[1].parse::<i32>().ok()?;
    let month = caps[2].parse::<u32>().ok()?;
    let day = caps[3].parse::<u32>().ok()?;
    NaiveDate::from_ymd_opt(year, month, day)
}

/// 自定义窗口跨的天数（含首尾）。
pub fn usage_custom_range_days(from: &str, to: &str) -> i64 {
    let (Some(from), Some(to)) = (parse_usage_day_key(from), parse_usage_day_key(to)) else {
        return 1;
    };
    ((to - from).num_days() + 1).max(1)
}

/// 空用量汇总（全 0；`unpricedRequests` 记 0）。
pub fn empty_usage_totals() -> UsageTotals {
    UsageTotals {
        unpriced_requests: Some(0),
        ..UsageTotals::default()
    }
}

/// 空用量快照（按给定范围生成占位桶）。
pub fn create_empty_usage_stats(range: &str) -> UsageStatsSnapshot {
    UsageStatsSnapshot {
        client_models: Vec::new(),
        generated_at: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        model_series: Vec::new(),
        models: Vec::new(),
        provider_models: Vec::new(),
        range: range.to_owned(),
        recent_requests: Vec::new(),
        series: create_empty_usage_series(range),
        totals: empty_usage_totals(),
        extra: Default::default(),
    }
}

fn hour_point(date: NaiveDate, hour: u32) -> UsageSeriesPoint {
    UsageSeriesPoint {
        bucket: format!("{}-{}-{} {}", date.year(), date.month(), date.day(), hour),
        label: format!("{hour:02}:00"),
        totals: empty_usage_totals(),
    }
}

fn day_point(date: NaiveDate) -> UsageSeriesPoint {
    UsageSeriesPoint {
        bucket: format!("{}-{}-{}", date.year(), date.month(), date.day()),
        label: format!("{}/{}", date.month(), date.day()),
        totals: empty_usage_totals(),
    }
}

/// 空用量序列（`createEmptyUsageSeries`）：今天 / 24h 用小时桶，其余用日桶。
pub fn create_empty_usage_series(range: &str) -> Vec<UsageSeriesPoint> {
    let now = Local::now();
    let today = now.date_naive();
    if range == "today" || range == "24h" {
        let count = if range == "today" {
            now.hour() as i64 + 1
        } else {
            24
        };
        let start_hour = if range == "today" {
            now.date_naive()
                .and_hms_opt(0, 0, 0)
                .expect("本地零点必须合法")
        } else {
            now.date_naive()
                .and_hms_opt(0, 0, 0)
                .expect("本地零点必须合法")
                + Duration::hours(now.hour() as i64)
                - Duration::hours(23)
        };
        return (0..count)
            .map(|index| {
                let slot = start_hour + Duration::hours(index);
                hour_point(slot.date(), slot.hour())
            })
            .collect();
    }

    let custom = parse_usage_custom_range(range);
    let count = match (&custom, range) {
        (Some((from, to)), _) => usage_custom_range_days(from, to),
        (None, "7d") => 7,
        (None, _) => 30,
    };
    let start = match &custom {
        Some((from, _)) => parse_usage_day_key(from).unwrap_or(today),
        None => today - Duration::days(count - 1),
    };
    (0..count)
        .map(|index| day_point(start + Duration::days(index)))
        .collect()
}

/// 坐标轴数字（`formatAxisNumber`）。
pub fn format_axis_number(value: f64, locale: NumberUnitLocale) -> String {
    format_compact_number(value, locale)
}

/// 通用下拉选项：`{label, ""}` + 去重后的输入值（空值不参与）。
pub fn log_select_options(
    label: &str,
    values: &[String],
    selected: Option<&str>,
) -> Vec<SelectOption> {
    let mut merged: Vec<String> = Vec::new();
    for value in values {
        if !merged.contains(value) {
            merged.push(value.clone());
        }
    }
    if let Some(selected) = selected
        && !selected.is_empty()
        && !merged.iter().any(|value| value == selected)
    {
        merged.push(selected.to_owned());
    }
    let mut options = vec![SelectOption {
        label: label.to_owned(),
        value: String::new(),
    }];
    options.extend(merged.into_iter().map(|value| SelectOption {
        label: value.clone(),
        value,
    }));
    options
}

/// 凭据筛选下拉：`value` 为密钥 id（后端按 `api_key_id` 过滤），label 为
/// 显示名；选中的 id 已不在当前窗口时保留合成选项，控件不静默回退为全部。
pub fn credential_select_options(
    label: &str,
    credentials: &[CallLogCredentialOption],
    selected_id: Option<&str>,
) -> Vec<SelectOption> {
    let mut options = vec![SelectOption {
        label: label.to_owned(),
        value: String::new(),
    }];
    for credential in credentials {
        let display = if credential.name.is_empty() {
            credential.id.clone()
        } else {
            credential.name.clone()
        };
        options.push(SelectOption {
            label: display,
            value: credential.id.clone(),
        });
    }
    if let Some(selected) = selected_id
        && !selected.is_empty()
        && !credentials
            .iter()
            .any(|credential| credential.id == selected)
    {
        options.push(SelectOption {
            label: selected.to_owned(),
            value: selected.to_owned(),
        });
    }
    options
}

/// 解析 `getApiKeyQuotaUsage` 回包为 `密钥 id → 条目`。
pub fn parse_quota_usage_entries(
    value: &Value,
) -> std::collections::BTreeMap<String, ApiKeyQuotaUsageEntry> {
    let mut entries = std::collections::BTreeMap::new();
    if let Some(map) = value.as_object() {
        for (key, entry) in map {
            if let Ok(parsed) = serde_json::from_value::<ApiKeyQuotaUsageEntry>(entry.clone()) {
                entries.insert(key.clone(), parsed);
            }
        }
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_range_parse_and_format() {
        assert_eq!(
            encode_usage_custom_range("2026-10-01", "2026-10-07"),
            "2026-10-01..2026-10-07"
        );
        assert_eq!(
            parse_usage_custom_range("2026-10-01..2026-10-07"),
            Some(("2026-10-01".to_owned(), "2026-10-07".to_owned()))
        );
        assert_eq!(parse_usage_custom_range("7d"), None);
        assert_eq!(
            format_usage_custom_range("2026-10-01", "2026-10-07"),
            "10/1 – 10/7"
        );
        assert_eq!(
            format_usage_custom_range("2026-10-01", "2026-10-01"),
            "10/1"
        );
        assert_eq!(usage_custom_range_days("2026-10-01", "2026-10-07"), 7);
        assert_eq!(usage_custom_range_days("2026-10-07", "2026-10-01"), 1);
        assert_eq!(usage_custom_range_days("bad", "bad"), 1);
    }

    #[test]
    fn empty_series_counts_follow_range() {
        assert_eq!(create_empty_usage_series("7d").len(), 7);
        assert_eq!(create_empty_usage_series("30d").len(), 30);
        assert_eq!(create_empty_usage_series("all").len(), 30);
        assert_eq!(create_empty_usage_series("24h").len(), 24);
        let custom = create_empty_usage_series("2026-10-01..2026-10-03");
        assert_eq!(custom.len(), 3);
        assert_eq!(custom[0].bucket, "2026-10-1");
        assert_eq!(custom[0].label, "10/1");
        assert_eq!(custom[2].bucket, "2026-10-3");
        let today = create_empty_usage_series("today");
        assert!(!today.is_empty() && today.len() <= 24);
        assert!(today[0].label.ends_with(":00"));
    }

    #[test]
    fn credential_select_options_uses_id_as_value() {
        let credentials = vec![
            CallLogCredentialOption {
                id: "key_1".to_owned(),
                name: "Key One".to_owned(),
                ..Default::default()
            },
            CallLogCredentialOption {
                id: "key_2".to_owned(),
                name: "Key Two".to_owned(),
                ..Default::default()
            },
        ];
        let options = credential_select_options("全部密钥", &credentials, None);
        assert_eq!(
            options,
            vec![
                SelectOption {
                    label: "全部密钥".into(),
                    value: "".into()
                },
                SelectOption {
                    label: "Key One".into(),
                    value: "key_1".into()
                },
                SelectOption {
                    label: "Key Two".into(),
                    value: "key_2".into()
                },
            ]
        );
        let options = credential_select_options("全部密钥", &credentials, Some("key_stale"));
        assert!(options.contains(&SelectOption {
            label: "key_stale".into(),
            value: "key_stale".into()
        }));
        assert_eq!(options.len(), 4);
        let fallback = vec![CallLogCredentialOption {
            id: "key_3".to_owned(),
            name: String::new(),
            ..Default::default()
        }];
        let options = credential_select_options("全部密钥", &fallback, None);
        assert!(options.contains(&SelectOption {
            label: "key_3".into(),
            value: "key_3".into()
        }));
    }
}
