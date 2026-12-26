//! 调用日志域状态机（P8 方案 §12）：筛选 / 搜索 300ms 防抖 / 分页 / 行展开 /
//! 在途计时时钟 / 复制反馈。异步结果经 app 唯一入口落地（generation 过期丢弃）。

use std::time::Duration;

use serde_json::{Map, Value};
use wr_viewmodel::RequestSource;
use wr_viewmodel::call_logs::{
    CALL_LOG_DEFAULT_PAGE_SIZE, CALL_LOG_SEARCH_DEBOUNCE_MS, empty_call_log_page,
};
use wr_viewmodel::dto::logs::{CallLogEntry, CallLogPage, CallLogStatusCounts};

/// 状态筛选片（`all` + 五档状态）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CallLogStatusFilter {
    #[default]
    All,
    Pending,
    Processing,
    Completed,
    Failed,
    Canceled,
}

impl CallLogStatusFilter {
    pub const ALL: [CallLogStatusFilter; 6] = [
        CallLogStatusFilter::All,
        CallLogStatusFilter::Pending,
        CallLogStatusFilter::Processing,
        CallLogStatusFilter::Completed,
        CallLogStatusFilter::Failed,
        CallLogStatusFilter::Canceled,
    ];

    pub const fn value(self) -> &'static str {
        match self {
            CallLogStatusFilter::All => "all",
            CallLogStatusFilter::Pending => "pending",
            CallLogStatusFilter::Processing => "processing",
            CallLogStatusFilter::Completed => "completed",
            CallLogStatusFilter::Failed => "failed",
            CallLogStatusFilter::Canceled => "canceled",
        }
    }

    pub fn parse(value: &str) -> Self {
        CallLogStatusFilter::ALL
            .into_iter()
            .find(|filter| filter.value() == value.trim())
            .unwrap_or(CallLogStatusFilter::All)
    }

    /// 状态片计数（`all` 取总数，其余取对应档位）。
    pub fn count(self, counts: &CallLogStatusCounts) -> i64 {
        match self {
            CallLogStatusFilter::All => counts.all,
            CallLogStatusFilter::Pending => counts.pending,
            CallLogStatusFilter::Processing => counts.processing,
            CallLogStatusFilter::Completed => counts.completed,
            CallLogStatusFilter::Failed => counts.failed,
            CallLogStatusFilter::Canceled => counts.canceled,
        }
    }
}

/// 调用日志筛选（线格式参数由 [`CallLogsFilter::args`] 构造）。
#[derive(Clone, Debug, PartialEq)]
pub struct CallLogsFilter {
    pub page: i64,
    pub page_size: i64,
    pub status: CallLogStatusFilter,
    pub query: String,
    pub source: Option<RequestSource>,
    pub stream: Option<bool>,
    pub model: Option<String>,
    pub credential: Option<String>,
}

impl Default for CallLogsFilter {
    fn default() -> Self {
        Self {
            page: 1,
            page_size: CALL_LOG_DEFAULT_PAGE_SIZE,
            status: CallLogStatusFilter::All,
            query: String::new(),
            source: None,
            stream: None,
            model: None,
            credential: None,
        }
    }
}

impl CallLogsFilter {
    /// `getCallLogs` 的筛选参数（空值不写键；`status` 恒写）。
    pub fn args(&self) -> Value {
        let mut map = Map::new();
        map.insert("page".to_owned(), Value::from(self.page));
        map.insert("pageSize".to_owned(), Value::from(self.page_size));
        map.insert(
            "status".to_owned(),
            Value::String(self.status.value().to_owned()),
        );
        let query = self.query.trim();
        if !query.is_empty() {
            map.insert("query".to_owned(), Value::String(query.to_owned()));
        }
        if let Some(source) = self.source {
            map.insert(
                "source".to_owned(),
                Value::String(source.as_str().to_owned()),
            );
        }
        if let Some(stream) = self.stream {
            map.insert("stream".to_owned(), Value::Bool(stream));
        }
        if let Some(model) = self.model.as_deref().filter(|value| !value.is_empty()) {
            map.insert("model".to_owned(), Value::String(model.to_owned()));
        }
        if let Some(credential) = self.credential.as_deref().filter(|value| !value.is_empty()) {
            map.insert(
                "credential".to_owned(),
                Value::String(credential.to_owned()),
            );
        }
        Value::Object(map)
    }
}

/// 调用日志页界面状态（挂在 `UiState`）。
#[derive(Debug)]
pub struct CallLogsUiState {
    pub filter: CallLogsFilter,
    pub search_text: String,
    search_deadline: Option<Duration>,
    pub page: CallLogPage,
    pub loading: bool,
    pub manual_loading: bool,
    pub error: Option<String>,
    pub expanded_id: Option<i64>,
    pub copied: Option<crate::ui::feedback::CopiedFeedback>,
    pub refresh_feedback: crate::ui::components::refresh_button::RefreshButtonState,
    seq: u64,
    /// 时钟基准（epoch 毫秒）：默认取首帧系统时间；测试可注入固定基准，
    /// 之后随 `ui.elapsed()` 虚拟时钟推进（在途耗时插值可测、可复现）。
    pub clock_base_ms: Option<i64>,
    clock_anchor_elapsed: Option<Duration>,
}

impl Default for CallLogsUiState {
    fn default() -> Self {
        Self::new()
    }
}

impl CallLogsUiState {
    pub fn new() -> Self {
        let filter = CallLogsFilter::default();
        Self {
            page: empty_call_log_page(filter.page, filter.page_size),
            filter,
            search_text: String::new(),
            search_deadline: None,
            loading: false,
            manual_loading: false,
            error: None,
            expanded_id: None,
            copied: None,
            refresh_feedback: Default::default(),
            seq: 0,
            clock_base_ms: None,
            clock_anchor_elapsed: None,
        }
    }

    /// 当前 `now`（epoch 毫秒）：`clock_base_ms + 自首帧起的虚拟/真实经过时间`。
    pub fn now_ms(&mut self, elapsed: Duration) -> i64 {
        let base = *self.clock_base_ms.get_or_insert_with(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_millis() as i64)
                .unwrap_or(0)
        });
        let anchor = *self.clock_anchor_elapsed.get_or_insert(elapsed);
        base + elapsed.saturating_sub(anchor).as_millis() as i64
    }

    /// 是否在途行（驱动 1s 本地计时器；无在途行不计时、不请求重绘）。
    pub fn has_in_flight(&self) -> bool {
        self.page
            .items
            .iter()
            .any(wr_viewmodel::call_logs::is_in_flight)
    }

    /// 发出一次取数：递增世代并进入加载态（手动刷新才显示旋转反馈）。
    pub fn begin_fetch(&mut self, manual: bool) -> u64 {
        self.seq = self.seq.wrapping_add(1);
        self.loading = true;
        if manual {
            self.manual_loading = true;
        }
        self.seq
    }

    /// 落地 `getCallLogs` 回包；过期世代丢弃。
    pub fn apply_page(&mut self, seq: u64, result: Result<CallLogPage, String>) -> bool {
        if seq != self.seq {
            return false;
        }
        self.loading = false;
        self.manual_loading = false;
        match result {
            Ok(page) => {
                self.error = None;
                let still_on_page = self
                    .expanded_id
                    .is_some_and(|id| page.items.iter().any(|item| item.id == id));
                if !still_on_page {
                    // 行离开当前页即收起（单开手风琴）。
                    self.expanded_id = None;
                }
                self.page = page;
            }
            Err(message) => {
                // 失败保留旧页数据，同时展示错误。
                self.error = Some(message);
            }
        }
        true
    }

    pub fn set_status(&mut self, status: CallLogStatusFilter) -> bool {
        if self.filter.status == status {
            return false;
        }
        self.filter.status = status;
        self.filter.page = 1;
        true
    }

    pub fn set_source(&mut self, source: Option<RequestSource>) -> bool {
        if self.filter.source == source {
            return false;
        }
        self.filter.source = source;
        self.filter.page = 1;
        true
    }

    pub fn set_stream(&mut self, stream: Option<bool>) -> bool {
        if self.filter.stream == stream {
            return false;
        }
        self.filter.stream = stream;
        self.filter.page = 1;
        true
    }

    pub fn set_model(&mut self, model: Option<String>) -> bool {
        let next = model.filter(|value| !value.is_empty());
        if self.filter.model == next {
            return false;
        }
        self.filter.model = next;
        self.filter.page = 1;
        true
    }

    pub fn set_credential(&mut self, credential: Option<String>) -> bool {
        let next = credential.filter(|value| !value.is_empty());
        if self.filter.credential == next {
            return false;
        }
        self.filter.credential = next;
        self.filter.page = 1;
        true
    }

    pub fn set_page_size(&mut self, page_size: i64) -> bool {
        if self.filter.page_size == page_size || page_size <= 0 {
            return false;
        }
        self.filter.page_size = page_size;
        self.filter.page = 1;
        true
    }

    pub fn set_page(&mut self, page: i64) -> bool {
        let page = page.max(1);
        if self.filter.page == page {
            return false;
        }
        self.filter.page = page;
        true
    }

    /// 搜索输入变化：记录防抖截止时间（300ms 后提交）。
    pub fn on_search_changed(&mut self, elapsed: Duration) {
        self.search_deadline = Some(elapsed + Duration::from_millis(CALL_LOG_SEARCH_DEBOUNCE_MS));
    }

    /// 搜索防抖到期：把 `search_text` 提交进筛选（页码归 1）；返回是否需重取。
    pub fn poll_search_debounce(&mut self, elapsed: Duration) -> bool {
        let Some(deadline) = self.search_deadline else {
            return false;
        };
        if elapsed < deadline {
            return false;
        }
        self.search_deadline = None;
        if self.filter.query == self.search_text {
            return false;
        }
        self.filter.query = self.search_text.clone();
        self.filter.page = 1;
        true
    }

    /// 下一次搜索防抖截止时刻（写进 `request_repaint_after`）。
    pub fn search_deadline(&self) -> Option<Duration> {
        self.search_deadline
    }

    /// 行展开：单开手风琴（再点同一条收起）。
    pub fn toggle_expanded(&mut self, id: i64) {
        if self.expanded_id == Some(id) {
            self.expanded_id = None;
        } else {
            self.expanded_id = Some(id);
        }
    }

    pub fn page(&self) -> &CallLogPage {
        &self.page
    }

    pub fn status_counts(&self) -> CallLogStatusCounts {
        self.page.status_counts.clone()
    }

    /// 当前页行（避免在渲染闭包里与 `&mut self` 冲突时取克隆）。
    pub fn items(&self) -> Vec<CallLogEntry> {
        self.page.items.clone()
    }
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod state_tests;

/// 状态筛选项 / 五档状态 → i18n 键（视图层用）。
pub mod status_keys {
    use crate::ui::i18n::TextKey;

    use super::CallLogStatusFilter;

    pub fn chip_label_key(filter: CallLogStatusFilter) -> TextKey {
        match filter {
            CallLogStatusFilter::All => TextKey::AllStatuses,
            CallLogStatusFilter::Pending => TextKey::Pending,
            CallLogStatusFilter::Processing => TextKey::Processing,
            CallLogStatusFilter::Completed => TextKey::Completed,
            CallLogStatusFilter::Failed => TextKey::Failed,
            CallLogStatusFilter::Canceled => TextKey::Canceled,
        }
    }

    pub fn status_label_key(status: wr_viewmodel::call_logs::CallLogStatus) -> TextKey {
        use wr_viewmodel::call_logs::CallLogStatus;
        match status {
            CallLogStatus::Pending => TextKey::Pending,
            CallLogStatus::Processing => TextKey::Processing,
            CallLogStatus::Completed => TextKey::Completed,
            CallLogStatus::Failed => TextKey::Failed,
            CallLogStatus::Canceled => TextKey::Canceled,
        }
    }

    /// 调用日志五档状态的徽章语义色（列表 / 展开区 / 详情概览共用）。
    pub fn status_tone(status: wr_viewmodel::call_logs::CallLogStatus) -> cpui::Tone {
        use cpui::Tone;
        use wr_viewmodel::call_logs::CallLogStatus;
        match status {
            CallLogStatus::Pending => Tone::Warning,
            CallLogStatus::Processing => Tone::Accent,
            CallLogStatus::Completed => Tone::Success,
            CallLogStatus::Failed => Tone::Danger,
            CallLogStatus::Canceled => Tone::Neutral,
        }
    }
}
