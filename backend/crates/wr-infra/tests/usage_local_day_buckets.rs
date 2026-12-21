//! L1 回归：使用统计的日桶按本地日历日切分。
//!
//! 口径：日桶键 = 该本地日零点对应的 UTC 时刻（`iso_format`）。本测试在任意
//! 时区下运行都成立（期望值由 `Local` 现算），覆盖原始行与卷积行两条路径。

use std::path::PathBuf;

use chrono::{DateTime, Duration, Local, NaiveDate, TimeZone, Utc};
use serde_json::{Value, json};

use wr_app::ports::{PortError, UsageStore};
use wr_infra::sqlite::SqliteStore;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("wr-usage-localday-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn store(name: &str) -> (SqliteStore, PathBuf) {
    let dir = temp_dir(name);
    let store = SqliteStore::open(&dir).await.unwrap();
    (store, dir)
}

fn local_day(offset_days: i64) -> NaiveDate {
    Local::now().date_naive() + Duration::days(offset_days)
}

/// 某本地日的指定钟点 → UTC epoch。
fn local_epoch(date: NaiveDate, hour: u32, minute: u32) -> i64 {
    let naive = date.and_hms_opt(hour, minute, 0).unwrap();
    Local
        .from_local_datetime(&naive)
        .earliest()
        .unwrap()
        .with_timezone(&Utc)
        .timestamp()
}

/// 某本地日的桶键（本地零点 → UTC `iso_format` 形态）。
fn local_day_bucket_key(date: NaiveDate) -> String {
    Utc.timestamp_opt(local_epoch(date, 0, 0), 0)
        .single()
        .unwrap()
        .to_rfc3339()
}

fn created_text(epoch: i64) -> String {
    Utc.timestamp_opt(epoch, 0)
        .single()
        .unwrap()
        .format("%Y-%m-%d %H:%M:%S")
        .to_string()
}

fn usage_payload(input_tokens: i64) -> Value {
    json!({
        "protocol": "openai", "model": "m1", "provider": "p1", "status": 200,
        "stream": true, "duration_ms": 20.0,
        "input_tokens": input_tokens, "output_tokens": 10, "total_tokens": input_tokens + 10,
        "cache_read_tokens": 0, "cache_write_tokens": 0, "cost_usd": 0.002,
        "api_key_id": "k1",
    })
}

async fn insert_log_at(store: &SqliteStore, request_id: &str, created_at: &str, payload: Value) {
    let text = wr_domain::json_py::py_json_dumps(&payload);
    let request_id = request_id.to_owned();
    let created_at = created_at.to_owned();
    store
        .engine()
        .write(move |connection| {
            connection
                .execute(
                    "INSERT OR REPLACE INTO request_logs(request_id, created_at, payload) \
                     VALUES(?1, ?2, ?3)",
                    rusqlite::params![request_id, created_at, text],
                )
                .map_err(|e| PortError::storage(e.to_string()))?;
            Ok(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn early_morning_request_stays_in_its_local_day_bucket() {
    let (store, dir) = store("raw").await;
    let day = local_day(-2);
    // 本地 01:00（东八区即 UTC 前一天 17:00）：修复前会落到前一天的 UTC 日桶。
    let epoch = local_epoch(day, 1, 0);
    insert_log_at(&store, "early", &created_text(epoch), usage_payload(100)).await;

    let summary = store.usage_summary(Some("7d"), &json!({})).await.unwrap();
    let series = summary["series"].as_array().unwrap();
    let expected = local_day_bucket_key(day);
    let point = series
        .iter()
        .find(|point| point["bucket"].as_str() == Some(expected.as_str()))
        .unwrap_or_else(|| {
            panic!(
                "本地日桶 {expected} 缺失；现有桶={:?}",
                series
                    .iter()
                    .map(|p| p["bucket"].as_str().unwrap_or(""))
                    .collect::<Vec<_>>()
            )
        });
    assert_eq!(point["requestCount"], json!(1));
    assert_eq!(point["inputTokens"], json!(100));
    // 桶键解析回本地时间必须是当天零点。
    let local = DateTime::parse_from_rfc3339(&expected)
        .unwrap()
        .with_timezone(&Local);
    assert_eq!(local.date_naive(), day);
    assert_eq!(local.format("%H:%M:%S").to_string(), "00:00:00");
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn rollup_rows_merge_into_local_day_bucket() {
    let (store, dir) = store("rollup").await;
    let day = local_day(-2);
    // 卷积行（小时桶）落在该本地日中午；合并时也必须归到本地日桶。
    let epoch = local_epoch(day, 12, 0);
    store
        .engine()
        .write(move |connection| {
            connection
                .execute(
                    "INSERT OR REPLACE INTO usage_rollup(bucket_epoch, model, upstream_model, \
                     requested_model, provider, client, api_key_id, api_key_name, request_count, \
                     error_count, input_tokens, output_tokens, total_tokens, cache_tokens, cost_usd) \
                     VALUES(?1, 'm1', '', 'm1', 'p1', 'c1', 'k1', '', 2, 0, 20, 0, 20, 0, 0.0)",
                    rusqlite::params![epoch],
                )
                .map_err(|e| PortError::storage(e.to_string()))?;
            Ok(())
        })
        .await
        .unwrap();

    let summary = store.usage_summary(Some("7d"), &json!({})).await.unwrap();
    let expected = local_day_bucket_key(day);
    let series = summary["series"].as_array().unwrap();
    let point = series
        .iter()
        .find(|point| point["bucket"].as_str() == Some(expected.as_str()))
        .unwrap_or_else(|| panic!("卷积行未并入本地日桶 {expected}"));
    assert_eq!(point["requestCount"], json!(2));
    std::fs::remove_dir_all(&dir).ok();
}
