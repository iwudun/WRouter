//! 版式框架（方案 §3.3 / §7.1）：主内容宽 1500 居中、紧凑断点 720、
//! 侧栏与标题栏宽度等公共尺寸。

use cpui::Ui;

use crate::ui::tokens::{COMPACT_BREAKPOINT, CONTENT_MAX_WIDTH};

/// 紧凑布局判定：窗口可用宽度不超过 720（对齐旧版 `max-width: 720px`）。
pub fn is_compact(ui: &mut Ui<'_>) -> bool {
    ui.available_width() <= COMPACT_BREAKPOINT
}

/// 页面横向内边距（宽版 20、紧凑 12，对齐现版 `px-5` / `max-[720px]:px-3`）。
pub fn page_padding(compact: bool) -> f32 {
    if compact { 12.0 } else { 20.0 }
}

/// 主内容框架：占满可用宽度、最多 1500 并水平居中，**不包滚动区**。
/// 需要「工具栏固定 + 内容区自滚动」的页面（调用日志 / 使用统计）用它，
/// 由页面自己决定哪部分滚动。
pub fn page_frame<'a, R>(
    ui: &mut Ui<'a>,
    compact: bool,
    content: impl FnOnce(&mut Ui<'a>) -> R,
) -> R {
    let pad = page_padding(compact);
    ui.row()
        .w_fill()
        .h_fill()
        .min_w(0.0)
        .justify_center()
        .children(|ui| {
            ui.column()
                .w_fill()
                .max_w(CONTENT_MAX_WIDTH)
                .h_fill()
                .min_w(0.0)
                .px(pad)
                .pt(12.0)
                .pb(if compact { 12.0 } else { 20.0 })
                .children(content)
        })
}

/// 主内容列内的可用内宽（宽内容页面用固定宽度，避免内容最小宽度把主内容
/// 列横向撑出视口）：窗口宽 − 侧栏（紧凑态无侧栏）− 页面左右内边距。
pub fn inner_width(ui: &mut Ui<'_>, compact: bool) -> f32 {
    let pad = page_padding(compact);
    let reserved = if compact {
        0.0
    } else {
        crate::ui::tokens::SIDEBAR_WIDTH
    };
    (ui.window_size().0 - reserved - pad * 2.0)
        .min(CONTENT_MAX_WIDTH - pad * 2.0)
        .max(240.0)
}

/// 主内容容器：占满可用宽度、最多 1500 并水平居中；把 `content` 放进滚动区。
pub fn scroll_page<'a, R>(
    ui: &mut Ui<'a>,
    compact: bool,
    content: impl FnOnce(&mut Ui<'a>) -> R,
) -> R {
    page_frame(ui, compact, |ui| ui.scroll().fill().children(content))
}
