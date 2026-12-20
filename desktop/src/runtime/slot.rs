//! 取数槽（方案 §3.2）：「空闲 / 加载 / 就绪 / 失败」+ generation。
//!
//! - 刷新期间保留旧数据（`keepPreviousData`）——切换筛选或手动刷新不闪空页；
//! - 每次 `begin` 递增 generation，过期结果被 [`FetchSlot::apply`] 丢弃
//!   （修 S6 一类串结果的根因）；
//! - 失败保留旧数据并记录原因（界面可同时展示旧内容与错误）。

/// 取数槽的四个基本状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotState {
    Idle,
    Loading,
    Ready,
    Failed(String),
}

/// 单份数据的取数槽。
#[derive(Debug)]
pub struct FetchSlot<T> {
    state: SlotState,
    data: Option<T>,
    generation: u64,
}

impl<T> Default for FetchSlot<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> FetchSlot<T> {
    pub fn new() -> Self {
        Self {
            state: SlotState::Idle,
            data: None,
            generation: 0,
        }
    }

    pub fn state(&self) -> &SlotState {
        &self.state
    }

    /// 最近一次成功的数据（加载中/失败时仍保留上一次成功值）。
    pub fn data(&self) -> Option<&T> {
        self.data.as_ref()
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn is_loading(&self) -> bool {
        matches!(self.state, SlotState::Loading)
    }

    /// 刷新期间保留旧数据：加载中且已有数据。
    pub fn is_reloading(&self) -> bool {
        self.is_loading() && self.data.is_some()
    }

    pub fn is_ready(&self) -> bool {
        matches!(self.state, SlotState::Ready)
    }

    pub fn is_failed(&self) -> bool {
        matches!(self.state, SlotState::Failed(_))
    }

    pub fn error(&self) -> Option<&str> {
        match &self.state {
            SlotState::Failed(message) => Some(message),
            _ => None,
        }
    }

    /// 开始一次取数，返回本次 generation；`data` 保留旧值。
    pub fn begin(&mut self) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        self.state = SlotState::Loading;
        self.generation
    }

    /// 落地结果。generation 已过期返回 `false` 且不改任何状态。
    pub fn apply(&mut self, generation: u64, result: Result<T, String>) -> bool {
        if generation != self.generation {
            return false;
        }
        match result {
            Ok(value) => {
                self.data = Some(value);
                self.state = SlotState::Ready;
            }
            Err(message) => {
                self.state = SlotState::Failed(message);
            }
        }
        true
    }

    /// 直接替换为新值（静默刷新结果）：完成态，并使更早的在途结果作废。
    pub fn replace(&mut self, value: T) {
        self.generation = self.generation.wrapping_add(1);
        self.data = Some(value);
        self.state = SlotState::Ready;
    }

    /// 作废当前在途结果（例如切换目标）：generation 前进，旧结果全部被丢弃。
    pub fn cancel(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        if self.is_loading() {
            self.state = if self.data.is_some() {
                SlotState::Ready
            } else {
                SlotState::Idle
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 对应 `tests/hooks/queryState.test.tsx` 的 keepPreviousData 向量：
    /// 切换筛选时保留上一页数据，不闪空页。
    #[test]
    fn filter_switch_keeps_previous_page_visible_while_loading() {
        let mut slot: FetchSlot<u32> = FetchSlot::new();
        let first = slot.begin();
        assert!(slot.apply(first, Ok(1)));
        assert!(slot.is_ready());
        assert_eq!(slot.data(), Some(&1));

        // 筛选切换：发起新取数；旧页仍在。
        let second = slot.begin();
        assert!(slot.is_loading());
        assert!(slot.is_reloading());
        assert_eq!(slot.data(), Some(&1), "在途期间旧页保持可见");
        assert_eq!(slot.state(), &SlotState::Loading);

        // 新结果落地。
        assert!(slot.apply(second, Ok(2)));
        assert!(slot.is_ready());
        assert_eq!(slot.data(), Some(&2));
    }

    /// 对应“手动刷新驱动 loading”。
    #[test]
    fn manual_refresh_drives_loading_state() {
        let mut slot: FetchSlot<u32> = FetchSlot::new();
        let first = slot.begin();
        assert!(slot.apply(first, Ok(1)));
        let refresh = slot.begin();
        assert!(slot.is_loading(), "手动刷新期间进入加载态");
        assert!(slot.apply(refresh, Ok(1)));
        assert!(!slot.is_loading());
        assert!(slot.is_ready());
    }

    #[test]
    fn stale_generation_result_is_discarded() {
        let mut slot: FetchSlot<u32> = FetchSlot::new();
        let stale = slot.begin();
        let fresh = slot.begin();
        assert!(!slot.apply(stale, Ok(999)), "过期结果被丢弃");
        assert!(slot.is_loading());
        assert_eq!(slot.data(), None);
        assert!(slot.apply(fresh, Ok(7)));
        assert_eq!(slot.data(), Some(&7));
    }

    #[test]
    fn failure_keeps_previous_data_and_records_reason() {
        let mut slot: FetchSlot<u32> = FetchSlot::new();
        let first = slot.begin();
        assert!(slot.apply(first, Ok(5)));
        let retry = slot.begin();
        assert!(slot.apply(retry, Err("backoff".to_owned())));
        assert!(slot.is_failed());
        assert_eq!(slot.error(), Some("backoff"));
        assert_eq!(slot.data(), Some(&5), "失败时旧数据不丢");
    }

    #[test]
    fn replace_sets_ready_and_invalidates_in_flight() {
        let mut slot: FetchSlot<u32> = FetchSlot::new();
        let in_flight = slot.begin();
        slot.replace(42);
        assert!(slot.is_ready());
        assert_eq!(slot.data(), Some(&42));
        assert!(!slot.apply(in_flight, Ok(1)), "静默替换后旧在途结果作废");
        assert_eq!(slot.data(), Some(&42));
    }

    #[test]
    fn cancel_invalidates_in_flight_result() {
        let mut slot: FetchSlot<u32> = FetchSlot::new();
        let first = slot.begin();
        assert!(slot.apply(first, Ok(1)));
        let in_flight = slot.begin();
        slot.cancel();
        assert!(!slot.apply(in_flight, Ok(2)), "切走目标后旧结果作废");
        assert!(slot.is_ready());
        assert_eq!(slot.data(), Some(&1));
    }
}
