//! 截止时间表（方案 §3.2 定时器）。
//!
//! `App::update` 不随 `request_repaint_after` 的定时帧运行（P0 实测①），
//! 所以截止逻辑分两半：状态层在 `update` 里把「什么时刻要做什么」写进本表，
//! 定时线程（[`crate::runtime::threads::TimerWorker`]）等到最近截止时刻后
//! 用 `Waker` 唤醒主线程；主线程 `update` 里用 [`DeadlineTable::drain_due`]
//! 取出到期项。空闲时没有到期项 → 定时线程睡眠 → 不产生帧。

use std::collections::BTreeMap;
use std::time::Instant;

/// 计时键 → 到期时刻表。
#[derive(Debug, Default)]
pub struct DeadlineTable<K: Ord> {
    entries: BTreeMap<K, Instant>,
}

impl<K: Ord> DeadlineTable<K> {
    pub fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
        }
    }

    /// 设置/覆盖某个计时键的到期时刻。
    pub fn set(&mut self, key: K, at: Instant) {
        self.entries.insert(key, at);
    }

    /// 取消某个计时键。
    pub fn clear(&mut self, key: &K) {
        self.entries.remove(key);
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 最近的一个到期时刻（给定时线程/重绘请求用）。
    pub fn next(&self) -> Option<Instant> {
        self.entries.values().min().copied()
    }

    /// 取出所有已到期的键（未到期的不动）。
    pub fn drain_due(&mut self, now: Instant) -> Vec<K>
    where
        K: Clone,
    {
        let due: Vec<K> = self
            .entries
            .iter()
            .filter(|(_, at)| **at <= now)
            .map(|(key, _)| key.clone())
            .collect();
        for key in &due {
            self.entries.remove(key);
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    enum Timer {
        Coalesced,
        DegradedPoll,
        Unreachable,
    }

    #[test]
    fn next_returns_earliest_and_drain_is_idempotent() {
        let base = Instant::now();
        let mut table = DeadlineTable::new();
        assert!(table.next().is_none());
        table.set(Timer::Coalesced, base + Duration::from_millis(300));
        table.set(Timer::Unreachable, base + Duration::from_secs(3));
        assert_eq!(table.next(), Some(base + Duration::from_millis(300)));
        assert_eq!(table.drain_due(base + Duration::from_millis(299)), vec![]);
        assert_eq!(
            table.drain_due(base + Duration::from_millis(300)),
            vec![Timer::Coalesced]
        );
        // 已取出的键不会再次到期。
        assert_eq!(table.drain_due(base + Duration::from_millis(300)), vec![]);
        table.set(Timer::Coalesced, base + Duration::from_millis(250));
        assert_eq!(
            table.next(),
            Some(base + Duration::from_millis(250)),
            "覆盖后取更早的时刻"
        );
        assert_eq!(
            table.drain_due(base + Duration::from_secs(5)),
            vec![Timer::Coalesced, Timer::Unreachable]
        );
        assert!(table.is_empty());
    }

    #[test]
    fn clear_removes_deadline() {
        let base = Instant::now();
        let mut table = DeadlineTable::new();
        table.set(Timer::DegradedPoll, base + Duration::from_secs(5));
        table.clear(&Timer::DegradedPoll);
        assert!(table.next().is_none());
        assert!(table.drain_due(base + Duration::from_secs(10)).is_empty());
    }
}
