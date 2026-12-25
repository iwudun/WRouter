//! 壳运行日志（方案 §3.1）。
//!
//! 与后端共用同一个日志目录与 tracing 管道（`wr_server::logging::init_with_file`
//! 落在 `<log_dir>/backend.log`，5MB 轮转 ×9，含统一 panic 钩子）。壳用独立 target
//! `wrouter.desktop` 写入，可观测事件（ASCII `event` 字段便于检索与验收）：
//!
//! - 后端生命周期（启动、就绪、排空、退出、异常退出）
//! - SSE 状态迁移（连接 / 重连 / 停机通告）
//! - RPC 失败的方法名与耗时
//! - 保存失败与回滚（P3 起配置保存内核使用）
//! - panic（`wr_server::install_panic_hook` 落盘）

use std::path::Path;

use tracing::{error, info, warn};

/// 壳日志的 tracing target。
pub const TARGET: &str = "wrouter.desktop";

/// 安装文件日志与 panic 钩子；返回是否安装成功（已初始化时返回 false）。
pub fn init(log_dir: &Path) -> bool {
    let installed = wr_server::logging::init_with_file(log_dir);
    wr_server::install_panic_hook();
    if !installed {
        eprintln!(
            "[wrouter-desktop] 文件日志未安装(可能已初始化): {}",
            log_dir.display()
        );
    }
    installed
}

pub fn backend_start(version: &str, data_dir: &str, log_dir: &str) {
    info!(
        target: TARGET,
        event = "shell_start",
        version, data_dir, log_dir, "WRouter 桌面壳启动"
    );
}

pub fn backend_ready(ready_ms: u128, web_port: u16) {
    info!(
        target: TARGET,
        event = "backend_ready",
        ready_ms = ready_ms as u64,
        web_port, "后端就绪"
    );
}

pub fn backend_stop_requested() {
    info!(target: TARGET, event = "drain_requested", "关闭窗口：请求后端开始排空");
}

pub fn backend_drained(drain_ms: u128) {
    info!(target: TARGET, event = "backend_drained", drain_ms = drain_ms as u64, "后端排空完成");
}

pub fn backend_exited(result: Result<(), &str>) {
    match result {
        Ok(()) => info!(target: TARGET, event = "backend_exited", ok = true, "后端正常停机"),
        Err(message) => {
            error!(target: TARGET, event = "backend_exited", ok = false, message, "后端异常退出")
        }
    }
}

pub fn sse_status(status: &str) {
    info!(target: TARGET, event = "sse_status", status, "SSE 状态迁移");
}

pub fn sse_reconnected() {
    info!(target: TARGET, event = "sse_reconnected", "SSE 重连成功：全量刷新可见视图");
}

pub fn sse_service_stopping(data_len: usize) {
    warn!(
        target: TARGET,
        event = "service_stopping",
        data_len, "收到 service-stopping：停止重连并切入停机态"
    );
}

pub fn rpc_failed(method: &str, elapsed_ms: u64, reason: &str) {
    warn!(
        target: TARGET,
        event = "rpc_failed",
        method, elapsed_ms, reason, "RPC 失败"
    );
}

pub fn rpc_done(method: &str, elapsed_ms: u64) {
    info!(target: TARGET, event = "rpc_done", method, elapsed_ms, "RPC 完成");
}

pub fn status_refreshed(method: &str) {
    info!(target: TARGET, event = "status_refreshed", method, "状态已更新（静默刷新）");
}

pub fn save_failed(scope: &str, reason: &str, rolled_back: bool) {
    warn!(target: TARGET, event = "save_failed", scope, reason, rolled_back, "保存失败");
}

pub fn recoverable(message: &str) {
    warn!(target: TARGET, event = "recoverable", message, "壳可恢复错误");
}

pub fn memory_reclaimed(hidden_ms: u128) {
    info!(
        target: TARGET,
        event = "memory_reclaimed",
        hidden_ms = hidden_ms as u64,
        "窗口不可见超时：释放可重建缓存并回收空闲内存"
    );
}

pub fn fatal(message: &str) {
    error!(target: TARGET, event = "fatal", message, "壳致命错误");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_is_callable_with_temp_dir() {
        // 全局 tracing 只能安装一次；重复调用返回 false 但不 panic。
        let dir = std::env::temp_dir().join(format!("wrouter-log-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let first = init(&dir);
        let second = init(&dir);
        assert!(!(first && second), "全局日志管道只能安装一次");
        if first {
            backend_start("0.2.6", "data", "logs");
            backend_ready(12, 3462);
            backend_stop_requested();
            backend_drained(34);
            backend_exited(Ok(()));
            sse_status("Live");
            rpc_failed("getConfig", 12, "boom");
            save_failed("config", "boom", true);
            recoverable("test");
            fatal("test");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
