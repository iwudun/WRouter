//! WAL 截断行为(20261210 内存/WAL 优化)的存储层测试。
//!
//! 背景:WAL 文件停在「历史最高水位」—— VACUUM 是单个写事务,会把整库
//! 重写进 WAL,压缩后文件反而 ≈ 库大小;被读者钉住旧快照时 TRUNCATE 不
//! 报错、只返回 `busy=1` 的结果行(`execute_batch` 会把这一行丢掉,截断
//! 失败被静默当成成功)。本文件锁定两条行为:
//! - `compact`(VACUUM → TRUNCATE)结束后 WAL 文件必须归零;
//! - 读者钉住快照时 `truncate_wal` 必须显式报 busy,释放后重试成功。

use std::path::{Path, PathBuf};

use rusqlite::OpenFlags;
use serde_json::json;

use wr_app::ports::{LogBodies, PendingRequestLog, RequestLogStore};
use wr_infra::sqlite::SqliteStore;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("wr-wal-truncate-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn store(name: &str) -> (SqliteStore, PathBuf) {
    let dir = temp_dir(name);
    let store = SqliteStore::open(&dir).await.unwrap();
    (store, dir)
}

fn wal_size(dir: &Path) -> u64 {
    std::fs::metadata(dir.join("config.sqlite-wal"))
        .map(|meta| meta.len())
        .unwrap_or(0)
}

/// 攒出一个 WAL 非零的库:200 行 × 8KB 正文。
async fn seed(store: &SqliteStore) {
    for chunk in 0..10 {
        let batch: Vec<PendingRequestLog> = (0..20)
            .map(|i| PendingRequestLog {
                request_id: format!("req-{chunk}-{i}"),
                payload: json!({"protocol": "openai"}),
                bodies: Some(LogBodies {
                    request_body: Some("x".repeat(4096)),
                    response_body: Some("y".repeat(4096)),
                    ..Default::default()
                }),
            })
            .collect();
        store.append_request_log_batch(&batch).await.unwrap();
    }
}

/// compact 内部顺序是 VACUUM → TRUNCATE:VACUUM 必然把整库重写进 WAL,
/// 结尾没有 TRUNCATE 文件就会停在 ≈ 库大小(旧顺序的实测回归)。
#[tokio::test]
async fn compact_ends_with_empty_wal() {
    let (store, dir) = store("compact-wal").await;
    seed(&store).await;
    store.compact().await.unwrap();
    let size = wal_size(&dir);
    assert_eq!(size, 0, "compact 后 WAL 文件应截断到 0,实际 {size} 字节");
    store.close().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// 读者钉住旧快照时 TRUNCATE 报 busy(而不是静默成功);读者释放后
/// 重试成功且文件归零。这是「execute_batch 丢掉 busy 结果行」的回归。
#[tokio::test]
async fn truncate_wal_reports_busy_while_reader_pins_snapshot() {
    let (store, dir) = store("busy").await;
    seed(&store).await;
    assert!(wal_size(&dir) > 0, "seed 后 WAL 文件应非零");
    // 镜像 engine.rs 的读者形态:READ_WRITE 打开(WAL 下建 -shm),靠
    // query_only 禁写;打开读事务并消费一行,读锁即保持到 COMMIT。
    let reader = rusqlite::Connection::open_with_flags(
        dir.join("config.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .unwrap();
    reader
        .execute_batch("PRAGMA query_only=ON; PRAGMA busy_timeout=10000;")
        .unwrap();
    reader.execute_batch("BEGIN").unwrap();
    reader
        .query_row("SELECT COUNT(*) FROM request_logs", [], |_| Ok(()))
        .unwrap();

    let error = store
        .truncate_wal()
        .await
        .expect_err("读者钉住快照时 truncate_wal 必须报 busy");
    assert!(
        error.to_string().contains("busy"),
        "错误消息应携带 busy 信息: {error}"
    );

    reader.execute_batch("COMMIT").unwrap();
    drop(reader);
    store.truncate_wal().await.expect("读者释放后应截断成功");
    let size = wal_size(&dir);
    assert_eq!(size, 0, "读者释放后 WAL 文件应截断到 0,实际 {size} 字节");
    store.close().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// journal_size_limit=64MB 已在**写连接**生效(默认 -1)。连接级 pragma,
/// 读连接不带 —— 断言走 write_autocommit(写线程上的那条连接)。
#[tokio::test]
async fn write_connection_sets_journal_size_limit() {
    let (store, _dir) = store("pragma").await;
    let limit: i64 = store
        .engine()
        .write_autocommit(|connection| {
            connection
                .query_row("PRAGMA journal_size_limit", [], |row| row.get(0))
                .map_err(|e| wr_app::ports::PortError::storage(e.to_string()))
        })
        .await
        .unwrap();
    assert_eq!(limit, 64 * 1024 * 1024);
    store.close().await;
}
