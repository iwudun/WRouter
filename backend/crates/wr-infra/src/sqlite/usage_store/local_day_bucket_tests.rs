//! L1 回归：使用统计日桶按本地日切分（固定时区向量）。

use super::*;

fn utc(text: &str) -> DateTime<Utc> {
    parse_iso(text).expect("测试时间必须可解析")
}

#[test]
fn day_bucket_uses_local_midnight_not_utc_midnight() {
    let shanghai = FixedOffset::east_opt(8 * 3600).unwrap();
    // 东八区 12-21 01:30（UTC 12-20 17:30）必须落到 12-21 的桶；
    // 桶键是本地零点 12-21 00:00+08:00 = 12-20 16:00Z。
    let early_morning = utc("2026-12-20T17:30:00+00:00");
    assert_eq!(
        series_bucket_key(early_morning, 86_400, shanghai),
        "2026-12-20T16:00:00+00:00"
    );
    // 东八区 12-20 23:59（UTC 12-20 15:59）属于 12-20 的桶。
    let late_night = utc("2026-12-20T15:59:59+00:00");
    assert_eq!(
        series_bucket_key(late_night, 86_400, shanghai),
        "2026-12-19T16:00:00+00:00"
    );
    // 同一本地日的两个时刻归入同一个桶；跨本地零点归入相邻桶。
    let midnight = utc("2026-12-20T16:00:00+00:00");
    assert_eq!(
        series_bucket_key(midnight, 86_400, shanghai),
        series_bucket_key(early_morning, 86_400, shanghai)
    );
    assert_ne!(
        series_bucket_key(late_night, 86_400, shanghai),
        series_bucket_key(midnight, 86_400, shanghai)
    );
}

#[test]
fn day_bucket_handles_negative_offset() {
    let new_york = FixedOffset::west_opt(5 * 3600).unwrap();
    // UTC 12-21 02:00 = 西五区 12-20 21:00 → 12-20 的桶（起点 12-20 05:00Z）。
    let moment = utc("2026-12-21T02:00:00+00:00");
    assert_eq!(
        series_bucket_key(moment, 86_400, new_york),
        "2026-12-20T05:00:00+00:00"
    );
}

#[test]
fn hour_bucket_stays_utc_aligned() {
    let shanghai = FixedOffset::east_opt(8 * 3600).unwrap();
    let moment = utc("2026-12-20T17:30:00+00:00");
    assert_eq!(
        series_bucket_key(moment, 3_600, shanghai),
        "2026-12-20T17:00:00+00:00"
    );
}

#[test]
fn complete_buckets_fills_local_days_within_range() {
    let start = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
    let next = start + chrono::Duration::days(1);
    let end = start + chrono::Duration::days(2);
    let mut buckets: OrderedTable<SeriesRow> = OrderedTable::default();
    let first_key = iso_format(&local_midnight_local(start));
    buckets.get_or_insert_with(&first_key, || SeriesRow::new(&first_key));

    // 自定义窗口 [start, end) → 两个本地日桶；上界不含。
    complete_buckets(
        &mut buckets,
        86_400,
        Some(local_midnight_local(start)),
        Some(local_midnight_local(end)),
    );
    let keys: Vec<String> = buckets
        .sorted()
        .into_iter()
        .map(|(key, _)| key.clone())
        .collect();
    let expected: Vec<String> = vec![
        iso_format(&local_midnight_local(start)),
        iso_format(&local_midnight_local(next)),
    ];
    assert_eq!(keys, expected);
    for (_, row) in buckets.iter() {
        assert_eq!(row.label.len(), 5, "日桶标签为 MM-DD");
    }
}
