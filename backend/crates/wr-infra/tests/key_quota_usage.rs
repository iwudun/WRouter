//! 20261129_01:`key_quota_usage`(路由密钥额度门的持久读侧)。
//!
//! 覆盖:按密钥隔离、窗口下界(`bucket_epoch >= since`)、「总共」无下界、
//! 无行密钥与空 id → `(0, 0.0)`;`api_key_usage_totals`(2026-12-05,
//! 密钥列表的累计调用 / Token / 成本列)按密钥聚合。

use std::path::PathBuf;

use wr_app::ports::{PortError, UsageStore};
use wr_infra::sqlite::SqliteStore;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("wr-key-quota-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn store(name: &str) -> (SqliteStore, PathBuf) {
    let dir = temp_dir(name);
    let store = SqliteStore::open(&dir).await.unwrap();
    (store, dir)
}

/// 插一行卷积(小时桶)行;`api_key_id` 与金额可控。
async fn insert_rollup(store: &SqliteStore, bucket_epoch: i64, key: &str, tokens: i64, cost: f64) {
    let key = key.to_owned();
    store
        .engine()
        .write(move |connection| {
            connection
                .execute(
                    "INSERT OR REPLACE INTO usage_rollup(bucket_epoch, model, upstream_model, \
                     requested_model, provider, client, api_key_id, api_key_name, request_count, \
                     error_count, input_tokens, output_tokens, total_tokens, cache_tokens, cost_usd) \
                     VALUES(?1, 'm1', '', 'm1', 'p1', 'c1', ?2, '', 1, 0, ?3, 0, ?3, 0, ?4)",
                    rusqlite::params![bucket_epoch, key, tokens, cost],
                )
                .map_err(|e| PortError::storage(e.to_string()))?;
            Ok(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn sums_per_key_with_window_and_lifetime() {
    let (store, _dir) = store("sums").await;
    insert_rollup(&store, 1_000, "key-a", 100, 0.5).await;
    insert_rollup(&store, 2_000, "key-a", 40, 0.25).await;
    insert_rollup(&store, 3_000, "key-b", 7, 0.1).await;

    // 「总共」(since = None):该密钥保留期内全部
    let (tokens, cost) = store.key_quota_usage("key-a", None).await.unwrap();
    assert_eq!(tokens, 140);
    assert!((cost - 0.75).abs() < 1e-9);
    // 窗口化(since = 2_000):只含该桶(含)之后
    let (tokens, cost) = store.key_quota_usage("key-a", Some(2_000)).await.unwrap();
    assert_eq!(tokens, 40);
    assert!((cost - 0.25).abs() < 1e-9);
    // 密钥隔离
    let (tokens, cost) = store.key_quota_usage("key-b", None).await.unwrap();
    assert_eq!(tokens, 7);
    assert!((cost - 0.1).abs() < 1e-9);
    // 无行密钥 → (0, 0.0);空 id 直通短路
    let empty = store.key_quota_usage("key-missing", None).await.unwrap();
    assert_eq!(empty, (0, 0.0));
    let blank = store.key_quota_usage("", None).await.unwrap();
    assert_eq!(blank, (0, 0.0));

    // 累计用量聚合(密钥列表的调用 / Token / 成本列):每密钥一行,
    // 口径同「总共」窗口;空 id 的行不出现。
    let mut totals = store.api_key_usage_totals().await.unwrap();
    totals.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(totals.len(), 2, "只应有用量密钥: {totals:?}");
    assert_eq!(totals[0].0, "key-a");
    assert_eq!((totals[0].1, totals[0].2), (2, 140));
    assert!((totals[0].3 - 0.75).abs() < 1e-9);
    assert_eq!(totals[1].0, "key-b");
    assert_eq!((totals[1].1, totals[1].2), (1, 7));
    assert!((totals[1].3 - 0.1).abs() < 1e-9);
}
