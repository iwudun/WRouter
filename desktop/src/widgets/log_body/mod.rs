//! 日志正文查看器（P9 方案 §13.1，`LogJsonPanel`）：
//! - 后台解析服务：常驻线程 + 通道 + `Waker` 替代 Web Worker（测试夹具用同步模式）；
//! - 树 / 全文切换、全文过滤（最多 2000 行，L3 修正）与命中高亮；
//! - 全部展开（容器上限 2000）/ 全部折叠；
//! - 长字符串 240 截断与展开（上限 1Mi 字符，经后台取回）；
//! - 每批 80 条懒加载 + 可点「加载更多」（U7）；
//! - 整块复制（`view.text`）、全屏查看器。
//!
//! 正文捕获的「另存」在各 tab 工具栏（导出原始 `body.text`，不在本组件内）。

use std::collections::{BTreeSet, HashMap};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use cpui::{FontWeight, Key, Place, RichTextUi, Style, Ui, Waker};
use wr_viewmodel::call_log_detail::log_body_cache_key;
use wr_viewmodel::dto::logs::RequestLogBody;
use wr_viewmodel::format::{NumberUnitLocale, format_bytes, format_compact_number};
use wr_viewmodel::logs::{
    LOG_BODY_CHILD_ENTRY_LIMIT, LogBodyCache, LogBodyChildrenBatch, LogBodyExpandAllResult,
    LogBodyFilterResult, LogBodyNodeEntry, LogBodyPrimitiveInfo, LogBodyPrimitiveKind,
    LogBodyStringResult, LogBodyValueDescriptor, LogBodyViewMeta,
};

use crate::ui::ClipboardFn;
use crate::ui::feedback::{self, CopiedFeedback};
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

mod rows;
mod service;
mod state;
#[cfg(test)]
mod tests;
mod view;

pub use service::LogBodyService;
pub use state::LogBodyPanelState;
pub use view::LogBodyProps;

/// 全文过滤防抖（`120ms`）。
pub const LOG_BODY_FILTER_DEBOUNCE: Duration = Duration::from_millis(120);
