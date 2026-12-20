//! 版式框架（方案 §3.3 / §7.1）：主内容宽 1500 居中、紧凑断点 720、
//! 侧栏与标题栏宽度等公共尺寸。

use cpui::Ui;

use crate::ui::tokens::{COMPACT_BREAKPOINT, CONTENT_MAX_WIDTH};

/// 紧凑布局判定：窗口可用宽度小于 720。
pub fn is_compact(ui: &mut Ui<'_>) -> bool {
    ui.available_width() < COMPACT_BREAKPOINT
}

/// 页面横向内边距（宽版 20、紧凑 12，对齐现版 `px-5` / `max-[720px]:px-3`）。
pub fn page_padding(compact: bool) -> f32 {
    if compact { 12.0 } else { 20.0 }
}

/// 主内容容器：占满可用宽度、最多 1500 并水平居中；把 `content` 放进滚动区。
pub fn scroll_page<'a, R>(
    ui: &mut Ui<'a>,
    compact: bool,
    content: impl FnOnce(&mut Ui<'a>) -> R,
) -> R {
    let pad = page_padding(compact);
    ui.row().w_fill().h_fill().justify_center().children(|ui| {
        ui.column()
            .w_fill()
            .max_w(CONTENT_MAX_WIDTH)
            .h_fill()
            .px(pad)
            .pt(12.0)
            .pb(if compact { 12.0 } else { 20.0 })
            .children(|ui| ui.scroll().fill().children(content))
    })
}
