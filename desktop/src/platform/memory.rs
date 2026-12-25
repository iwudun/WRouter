//! 空闲内存回收：把 mimalloc 已释放的空闲段交还系统。
//!
//! 窗口不可见/长时间空闲时才调用，避免在正常交互路径上支付强制回收的
//! 开销；只释放空闲页，不影响仍在使用的堆块。

/// 强制回收 mimalloc 的空闲段。
pub fn collect_free_pages() {
    // SAFETY: `mi_collect` 可在任意线程调用，`force=true` 只是更积极地归还
    // 空闲页；调用点均在空闲/不可见回收路径，不持有分配器内部锁。
    unsafe {
        libmimalloc_sys::mi_collect(true);
    }
}

/// 同一线程内限频的空闲回收（后台线程 park/空闲时使用）。
///
/// 只回收当前线程堆里的空闲页，所以跨线程释放后的留存需要由分配它的
/// 线程各自回收；这里按线程节流，避免每次 park 都遍历。
pub fn collect_free_pages_throttled() {
    use std::cell::Cell;
    use std::time::{Duration, Instant};

    const INTERVAL: Duration = Duration::from_secs(5);

    thread_local! {
        static LAST: Cell<Option<Instant>> = const { Cell::new(None) };
    }
    let now = Instant::now();
    let due = LAST.with(|slot| match slot.get() {
        Some(last) if now.duration_since(last) < INTERVAL => false,
        _ => {
            slot.set(Some(now));
            true
        }
    });
    if due {
        collect_free_pages();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collect_free_pages_is_safe_to_call() {
        let _keep = vec![7u8; 4096];
        collect_free_pages();
        collect_free_pages_throttled();
    }
}
