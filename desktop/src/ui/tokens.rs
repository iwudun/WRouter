//! 版式与常量 token（方案 §3.3）。

/// 主内容最大宽度（`max-w-[1500px]`）。
pub const CONTENT_MAX_WIDTH: f32 = 1500.0;
/// 紧凑布局断点（`available_width() <= 720`，对齐旧版 `max-width: 720px`）。
pub const COMPACT_BREAKPOINT: f32 = 720.0;
/// 统计面板高度（`USAGE_PANEL_HEIGHT_PX = 284`）。
pub const USAGE_PANEL_HEIGHT: f32 = 284.0;

/// 自绘标题栏高度（对齐现版 `h-7` = 28px，与窗口控制键同高）。
pub const TITLE_BAR_HEIGHT: f32 = 28.0;
/// 侧边栏宽度（对齐现版 248px）。
pub const SIDEBAR_WIDTH: f32 = 248.0;

/// 字号（逻辑像素）/ 行高常量表。
pub mod text {
    pub const MICRO_SIZE: f32 = 9.5;
    pub const MICRO_LINE: f32 = 13.5;
    pub const CAPTION_SIZE: f32 = 11.0;
    pub const CAPTION_LINE: f32 = 16.0;
    pub const BODY_SIZE: f32 = 12.5;
    pub const BODY_LINE: f32 = 18.5;
    pub const BODY_LG_SIZE: f32 = 13.5;
    pub const BODY_LG_LINE: f32 = 19.5;
    pub const DATA_SIZE: f32 = 14.0;
    pub const DATA_LINE: f32 = 20.0;
    pub const TITLE_SIZE: f32 = 15.0;
    pub const TITLE_LINE: f32 = 21.0;
    pub const DISPLAY_SIZE: f32 = 24.0;
    pub const DISPLAY_LINE: f32 = 30.0;
    pub const DISPLAY_LG_SIZE: f32 = 28.0;
    pub const DISPLAY_LG_LINE: f32 = 34.0;
}

/// 动效时长（D16：视图切换淡入淡出 160ms、Toast 160ms）。
pub mod motion {
    pub const VIEW_TRANSITION_MS: u64 = 160;
    pub const TOAST_MS: u64 = 160;
    /// Toast 停留时长（§3.2）。
    pub const TOAST_DURATION_MS: u64 = 1800;
}
