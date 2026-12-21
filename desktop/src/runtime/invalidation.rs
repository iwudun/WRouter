//! 事件 → 失效域表、去抖合并器与可见性门控（方案 §3.2，修 S7）。
//!
//! 对齐 `frontend/src/lib/gateway-events.ts`：
//! - 映射表 [`event_invalidation_targets`]：`gateway-status` 同时刷新网关状态与
//!   运行时控制；`config-changed` → config + routeDiagnostics；`log-appended` /
//!   `inflight-changed` → callLogs；`usage-updated` → usage；`service-stopping` 无目标。
//! - 合并器 [`EventInvalidationCoalescer`]：config / callLogs / usage 300ms 去抖；
//!   status 组 0 去抖但 3s 最小间隔（1s 心跳不至于打回 1s 轮询）。
//! - [`DomainInvalidator`]：到期后先标脏，只有视图可见时才交出待重取列表
//!   （不可见只标脏，回到可见时一次取走）。

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

/// 三组查询 300ms 去抖；status 组不额外去抖（有 3s 最小间隔）。
pub const DEBOUNCE: Duration = Duration::from_millis(300);
/// status 组（gateway-status 1s 心跳）的最小刷新间隔。
pub const STATUS_MIN_INTERVAL: Duration = Duration::from_secs(3);

/// 事件失效分组。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EventGroup {
    Config,
    CallLogs,
    Usage,
    Status,
}

impl EventGroup {
    pub const ALL: [EventGroup; 4] = [
        EventGroup::Config,
        EventGroup::CallLogs,
        EventGroup::Usage,
        EventGroup::Status,
    ];

    pub const fn debounce(self) -> Duration {
        match self {
            EventGroup::Status => Duration::ZERO,
            EventGroup::Config | EventGroup::CallLogs | EventGroup::Usage => DEBOUNCE,
        }
    }

    pub const fn min_interval(self) -> Duration {
        match self {
            EventGroup::Status => STATUS_MIN_INTERVAL,
            EventGroup::Config | EventGroup::CallLogs | EventGroup::Usage => Duration::ZERO,
        }
    }
}

/// 一个失效目标：分组 + 查询键前缀（对齐 `queryKeys`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InvalidationTarget {
    pub group: EventGroup,
    pub prefix: &'static [&'static str],
}

const TARGET_CONFIG: InvalidationTarget = InvalidationTarget {
    group: EventGroup::Config,
    prefix: &["config"],
};
const TARGET_ROUTE_DIAGNOSTICS: InvalidationTarget = InvalidationTarget {
    group: EventGroup::Config,
    prefix: &["routing", "diagnostics"],
};
const TARGET_CALL_LOGS: InvalidationTarget = InvalidationTarget {
    group: EventGroup::CallLogs,
    prefix: &["callLogs"],
};
const TARGET_USAGE: InvalidationTarget = InvalidationTarget {
    group: EventGroup::Usage,
    prefix: &["usage"],
};
const TARGET_GATEWAY_STATUS: InvalidationTarget = InvalidationTarget {
    group: EventGroup::Status,
    prefix: &["status", "gateway"],
};
const TARGET_RUNTIME_CONTROL: InvalidationTarget = InvalidationTarget {
    group: EventGroup::Status,
    prefix: &["status", "runtime-control"],
};

/// 事件类型 → 失效目标（集中管理，移植 `eventInvalidationTargets`）。
pub fn event_invalidation_targets(event_type: &str) -> &'static [InvalidationTarget] {
    match event_type {
        "config-changed" => &[TARGET_CONFIG, TARGET_ROUTE_DIAGNOSTICS],
        "log-appended" | "inflight-changed" => &[TARGET_CALL_LOGS],
        "usage-updated" => &[TARGET_USAGE],
        "gateway-status" => &[TARGET_GATEWAY_STATUS, TARGET_RUNTIME_CONTROL],
        // service-stopping：没有要失效的查询，客户端据此切停机态并停连。
        _ => &[],
    }
}

/// 同组目标去抖 + status 组节流的合并器（纯逻辑；时间由调用方传入，可单测）。
#[derive(Debug, Default)]
pub struct EventInvalidationCoalescer {
    pending: BTreeMap<EventGroup, BTreeSet<&'static [&'static str]>>,
    due: BTreeMap<EventGroup, Instant>,
    last_flush: BTreeMap<EventGroup, Instant>,
    disposed: bool,
}

impl EventInvalidationCoalescer {
    pub fn new() -> Self {
        Self::default()
    }

    /// 注入一个事件；同组已有待触发定时器时只合并目标。
    pub fn add(&mut self, event_type: &str, now: Instant) {
        if self.disposed {
            return;
        }
        for target in event_invalidation_targets(event_type) {
            self.pending
                .entry(target.group)
                .or_default()
                .insert(target.prefix);
            if self.due.contains_key(&target.group) {
                continue;
            }
            let debounce = target.group.debounce();
            let due = match self.last_flush.get(&target.group) {
                None => now + debounce,
                Some(last) => (now + debounce).max(*last + target.group.min_interval()),
            };
            self.due.insert(target.group, due);
        }
    }

    /// 最近一个待触发的到期时刻（调度器写进截止时间表）。
    pub fn next_deadline(&self) -> Option<Instant> {
        self.due.values().min().copied()
    }

    /// 取出并触发所有到期的组；返回 `(分组, 目标前缀)`。
    pub fn flush_due(&mut self, now: Instant) -> Vec<(EventGroup, Vec<&'static [&'static str]>)> {
        let due_groups: Vec<EventGroup> = self
            .due
            .iter()
            .filter(|(_, at)| **at <= now)
            .map(|(group, _)| *group)
            .collect();
        let mut flushed = Vec::new();
        for group in due_groups {
            self.due.remove(&group);
            self.last_flush.insert(group, now);
            if let Some(prefixes) = self.pending.remove(&group)
                && !prefixes.is_empty()
            {
                flushed.push((group, prefixes.into_iter().collect()));
            }
        }
        flushed.sort_by_key(|(group, _)| *group);
        flushed
    }

    /// 丢弃待触发项与定时器（之后 `add` 不再生效）。
    pub fn dispose(&mut self) {
        self.disposed = true;
        self.due.clear();
        self.pending.clear();
    }
}

/// 失效域调度：合并器 + 脏集合 + 可见性门控（S7）。
#[derive(Debug, Default)]
pub struct DomainInvalidator {
    coalescer: EventInvalidationCoalescer,
    dirty: BTreeSet<&'static [&'static str]>,
    visible: bool,
}

impl DomainInvalidator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn add_event(&mut self, event_type: &str, now: Instant) {
        self.coalescer.add(event_type, now);
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.coalescer.next_deadline()
    }

    /// 直接标脏一个前缀（降级轮询等非事件来源用）。
    pub fn mark_dirty(&mut self, prefix: &'static [&'static str]) {
        self.dirty.insert(prefix);
    }

    pub fn is_stale(&self, prefix: &'static [&'static str]) -> bool {
        self.dirty.contains(prefix)
    }

    /// 清除某个前缀的脏标记（视图变为可见并已发起重取时调用）。
    pub fn clear_dirty(&mut self, prefix: &'static [&'static str]) {
        self.dirty.remove(prefix);
    }

    /// 处理到期的失效：总是先标脏；只有视图可见时才交出待重取前缀（并清空脏集合）。
    pub fn take_due(&mut self, now: Instant) -> Vec<&'static [&'static str]> {
        for (_, prefixes) in self.coalescer.flush_due(now) {
            for prefix in prefixes {
                self.dirty.insert(prefix);
            }
        }
        self.take_dirty()
    }

    /// 切换可见性：变为可见时把积压的脏域一次交出。
    pub fn set_visible(&mut self, visible: bool) -> Vec<&'static [&'static str]> {
        self.visible = visible;
        if visible {
            self.take_dirty()
        } else {
            Vec::new()
        }
    }

    fn take_dirty(&mut self) -> Vec<&'static [&'static str]> {
        if self.visible {
            std::mem::take(&mut self.dirty).into_iter().collect()
        } else {
            Vec::new()
        }
    }

    pub fn dispose(&mut self) {
        self.coalescer.dispose();
        self.dirty.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- event_invalidation_targets ----

    #[test]
    fn gateway_status_invalidates_gateway_status_and_runtime_control() {
        assert_eq!(
            event_invalidation_targets("gateway-status"),
            &[
                InvalidationTarget {
                    group: EventGroup::Status,
                    prefix: &["status", "gateway"],
                },
                InvalidationTarget {
                    group: EventGroup::Status,
                    prefix: &["status", "runtime-control"],
                },
            ]
        );
    }

    #[test]
    fn unknown_and_service_stopping_events_have_no_targets() {
        assert!(event_invalidation_targets("service-stopping").is_empty());
        assert!(event_invalidation_targets("whatever").is_empty());
        assert_eq!(
            event_invalidation_targets("log-appended"),
            &[InvalidationTarget {
                group: EventGroup::CallLogs,
                prefix: &["callLogs"],
            }]
        );
        assert_eq!(
            event_invalidation_targets("inflight-changed"),
            &[InvalidationTarget {
                group: EventGroup::CallLogs,
                prefix: &["callLogs"],
            }]
        );
        assert_eq!(event_invalidation_targets("config-changed").len(), 2);
        assert_eq!(
            event_invalidation_targets("usage-updated"),
            &[InvalidationTarget {
                group: EventGroup::Usage,
                prefix: &["usage"],
            }]
        );
    }

    // ---- EventInvalidationCoalescer（对应 gatewayEvents.test.ts 的四条） ----

    #[test]
    fn log_appended_storm_merges_into_one_flush_after_300ms() {
        let base = Instant::now();
        let mut flushed = Vec::new();
        let mut coalescer = EventInvalidationCoalescer::new();
        coalescer.add("log-appended", base);
        coalescer.add("log-appended", base);
        coalescer.add("log-appended", base);
        flushed.extend(coalescer.flush_due(base + Duration::from_millis(299)));
        assert!(flushed.is_empty());
        flushed.extend(coalescer.flush_due(base + Duration::from_millis(300)));
        assert_eq!(flushed.len(), 1);
        assert_eq!(flushed[0].0, EventGroup::CallLogs);
        assert_eq!(flushed[0].1, vec![&["callLogs"][..]]);
    }

    #[test]
    fn gateway_status_heartbeat_is_throttled_to_3s_min_interval() {
        let base = Instant::now();
        let mut coalescer = EventInvalidationCoalescer::new();
        let mut flushes = 0;

        // 首次触达：立即失效（debounce 0）。
        coalescer.add("gateway-status", base);
        assert_eq!(coalescer.next_deadline(), Some(base));
        flushes += coalescer.flush_due(base).len();
        assert_eq!(flushes, 1);

        // 心跳 1/s：t=1s / 2s / 3s / 4s。
        let at = |secs: u64| base + Duration::from_secs(secs);
        coalescer.add("gateway-status", at(1));
        coalescer.add("gateway-status", at(2));
        assert_eq!(coalescer.next_deadline(), Some(at(3)), "节流到下个 3s 窗口");
        assert!(
            coalescer
                .flush_due(at(2) + Duration::from_millis(999))
                .is_empty()
        );
        flushes += coalescer.flush_due(at(3)).len(); // 第二次
        coalescer.add("gateway-status", at(3));
        coalescer.add("gateway-status", at(4));
        assert_eq!(coalescer.next_deadline(), Some(at(6)));
        assert!(coalescer.flush_due(at(5)).is_empty());
        flushes += coalescer.flush_due(at(6)).len(); // 第三次
        assert_eq!(flushes, 3, "1s 心跳不会把状态查询打回 1s 轮询");
    }

    #[test]
    fn different_groups_flush_independently() {
        let base = Instant::now();
        let mut coalescer = EventInvalidationCoalescer::new();
        coalescer.add("config-changed", base);
        coalescer.add("usage-updated", base);
        let flushed = coalescer.flush_due(base + Duration::from_millis(300));
        assert_eq!(flushed.len(), 2);
        assert_eq!(flushed[0].0, EventGroup::Config);
        assert_eq!(flushed[1].0, EventGroup::Usage);
    }

    #[test]
    fn dispose_stops_future_flushes() {
        let base = Instant::now();
        let mut coalescer = EventInvalidationCoalescer::new();
        coalescer.add("log-appended", base);
        coalescer.dispose();
        assert!(coalescer.next_deadline().is_none());
        assert!(
            coalescer
                .flush_due(base + Duration::from_secs(1))
                .is_empty()
        );
        // dispose 之后 add 不再生效。
        coalescer.add("log-appended", base + Duration::from_secs(2));
        assert!(
            coalescer
                .flush_due(base + Duration::from_secs(5))
                .is_empty()
        );
    }

    // ---- S7：不可见只标脏，可见时一次取走 ----

    #[test]
    fn hidden_view_marks_dirty_without_fetching_until_visible() {
        let base = Instant::now();
        let mut invalidator = DomainInvalidator::new();
        assert!(!invalidator.is_visible());
        invalidator.add_event("gateway-status", base);
        // 到期但视图不可见：只标脏，不交出待重取。
        let fetched = invalidator.take_due(base);
        assert!(fetched.is_empty());
        assert!(invalidator.is_stale(&["status", "gateway"]));
        assert!(invalidator.is_stale(&["status", "runtime-control"]));

        // 变为可见：一次取走两个待重取前缀，随后不再是脏的。
        let fetched = invalidator.set_visible(true);
        assert_eq!(
            fetched,
            vec![
                &["status", "gateway"][..],
                &["status", "runtime-control"][..]
            ]
        );
        assert!(!invalidator.is_stale(&["status", "gateway"]));
        assert!(invalidator.set_visible(true).is_empty());
    }

    #[test]
    fn visible_view_fetches_immediately_and_no_fetch_is_dropped() {
        let base = Instant::now();
        let mut invalidator = DomainInvalidator::new();
        assert!(invalidator.set_visible(true).is_empty());
        invalidator.add_event("gateway-status", base);
        let fetched = invalidator.take_due(base);
        assert_eq!(
            fetched,
            vec![
                &["status", "gateway"][..],
                &["status", "runtime-control"][..]
            ]
        );
        // 二次处理同一时刻：没有新的到期项，不重复重取。
        assert!(invalidator.take_due(base).is_empty());
    }

    #[test]
    fn degraded_poll_marks_dirty_through_visibility_gate() {
        let base = Instant::now();
        let mut invalidator = DomainInvalidator::new();
        invalidator.mark_dirty(&["status", "gateway"]);
        assert!(invalidator.take_due(base).is_empty(), "不可见时取不到");
        // 变为可见时一次交出积压的脏域；之后再取不会重复。
        assert_eq!(
            invalidator.set_visible(true),
            vec![&["status", "gateway"][..]]
        );
        assert!(invalidator.take_due(base).is_empty());
    }
}
