//! WRouter 设计 token → CPUI `Theme`（方案 §3.3，取自 `frontend/src/styles/globals.css`
//! 亮、暗两套；P0 已在 `poc/src/theme.rs` 验证映射成立）。

use cpui::{Color, MotionEffects, Theme};

/// 按模型堆叠的柱状图色板（`MODEL_PALETTE`）：CPUI 主题没有图表配色，不进 `Theme`。
pub const MODEL_PALETTE: [u32; 6] = [0xe8944f, 0xd9b04c, 0xcf6f4a, 0x8fae7e, 0x7aa2d6, 0xa3907c];

/// CPUI 主题之外、但界面要用的 token。
#[derive(Clone, Copy)]
pub struct Tokens {
    /// 卡片实色 + 1px 边框 + 圆角 10 的阴影。
    pub card_shadow: Color,
    /// 文字微调用的中间色（`--network-text-muted`）。
    pub text_muted: Color,
    /// 网格线。
    pub chart_grid: Color,
}

struct Palette {
    background: u32,
    foreground: u32,
    surface: u32,
    muted: u32,
    muted_foreground: u32,
    border: u32,
    border_strong: u32,
    accent: u32,
    /// 旧版 `--accent`：选中行的柔和主色底（亮 #eeedfd / 暗 #2b2c47）。
    accent_soft: u32,
    accent_foreground: u32,
    secondary: u32,
    secondary_foreground: u32,
    danger: u32,
    danger_foreground: u32,
    success: u32,
    warning: u32,
    ring: u32,
    tooltip: u32,
    text_muted: u32,
}

const LIGHT: Palette = Palette {
    background: 0xf4f4f6,
    foreground: 0x1c1c21,
    surface: 0xffffff,
    muted: 0xf1f1f4,
    muted_foreground: 0x85858d,
    border: 0xe3e3e8,
    border_strong: 0xd5d5dc,
    accent: 0x4f46e5,
    accent_soft: 0xeeedfd,
    accent_foreground: 0xffffff,
    secondary: 0xf1f1f4,
    secondary_foreground: 0x4b4b53,
    danger: 0xd64545,
    danger_foreground: 0xffffff,
    success: 0x189a58,
    warning: 0xb45309,
    ring: 0x4f46e5,
    tooltip: 0xffffff,
    text_muted: 0x4b4b53,
};

const DARK: Palette = Palette {
    background: 0x1a1a1e,
    foreground: 0xededf1,
    surface: 0x232327,
    muted: 0x2d2d33,
    muted_foreground: 0x8b8b94,
    border: 0x333339,
    border_strong: 0x3f3f46,
    accent: 0xa5b4fc,
    accent_soft: 0x2b2c47,
    accent_foreground: 0x14142a,
    secondary: 0x2d2d33,
    secondary_foreground: 0xb9b9c1,
    danger: 0xf28b82,
    danger_foreground: 0x1a1a1e,
    success: 0x6fd99b,
    warning: 0xf2b544,
    ring: 0xa5b4fc,
    tooltip: 0x26262b,
    text_muted: 0xb9b9c1,
};

/// 亮/暗两套主题；`dark` 为真取暗色。CPUI 主题里没有的 token 一并返回。
pub fn theme(dark: bool) -> (Theme, Tokens) {
    let p = if dark { DARK } else { LIGHT };
    let mut theme = if dark { Theme::dark() } else { Theme::light() };
    theme.background = Color::hex(p.background);
    theme.foreground = Color::hex(p.foreground);
    theme.surface = Color::hex(p.surface);
    theme.muted = Color::hex(p.muted);
    theme.muted_foreground = Color::hex(p.muted_foreground);
    theme.border = Color::hex(p.border);
    theme.border_strong = Color::hex(p.border_strong);
    theme.accent = Color::hex(p.accent);
    theme.accent_hover = theme.accent.mix(theme.foreground, 0.08);
    theme.accent_active = theme.accent.mix(theme.foreground, 0.14);
    theme.accent_foreground = Color::hex(p.accent_foreground);
    theme.secondary = Color::hex(p.secondary);
    theme.secondary_foreground = Color::hex(p.secondary_foreground);
    theme.danger = Color::hex(p.danger);
    theme.danger_hover = theme.danger.mix(theme.foreground, 0.08);
    theme.danger_active = theme.danger.mix(theme.foreground, 0.14);
    theme.danger_foreground = Color::hex(p.danger_foreground);
    theme.success = Color::hex(p.success);
    theme.warning = Color::hex(p.warning);
    // CPUI 的焦点环宽度固定 3px，旧版是 `ring-2 ring-ring/25`（2px / 25%）；
    // 按 3px 宽度折算透明度到 0.16，避免形成过亮的光晕。
    theme.ring = Color::hex(p.ring).alpha(0.16);
    theme.shadow =
        Color::hex(if dark { 0x000000 } else { 0x0f172a }).alpha(if dark { 0.32 } else { 0.12 });
    // 旧版对话框遮罩：`bg-[#1a0f06]/45`。
    theme.scrim = Color::hex(0x1a0f06).alpha(0.45);
    theme.tooltip = Color::hex(p.tooltip);
    theme.tooltip_foreground = theme.foreground;
    // 旧版 `::selection`：主色 28% 透明（实色浅靛蓝几乎看不出来）。
    theme.selection = Color::hex(p.accent).alpha(0.28);
    // 字号：body 12.5、caption 11、标题 15；圆角 6 / 8 / 10。
    theme = theme.with_font_size(12.5);
    theme.font_size_sm = 11.0;
    theme.font_size_heading = 15.0;
    theme.font_size_title = 15.0;
    theme.radius_sm = 6.0;
    theme.radius = 8.0;
    theme.radius_lg = 10.0;

    let tokens = Tokens {
        card_shadow: card_shadow_color(&theme),
        text_muted: Color::hex(p.text_muted),
        chart_grid: theme.border,
    };
    (theme, tokens)
}

/// 旧版语义色（`--tone-*`），用于统计卡片图标等局部着色。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToneColor {
    Blue,
    Green,
    Amber,
    Purple,
    Red,
    Slate,
}

pub fn tone_color(theme: &Theme, tone: ToneColor) -> Color {
    let value = match (is_dark(theme), tone) {
        (false, ToneColor::Blue) => 0x0ea5e9,
        (false, ToneColor::Green) => 0x10b981,
        (false, ToneColor::Amber) => 0xf59e0b,
        (false, ToneColor::Purple) => 0x8b5cf6,
        (false, ToneColor::Red) => 0xd64545,
        (false, ToneColor::Slate) => 0x64748b,
        (true, ToneColor::Blue) => 0x7dd3fc,
        (true, ToneColor::Green) => 0x6ee7b7,
        (true, ToneColor::Amber) => 0xfcd34d,
        (true, ToneColor::Purple) => 0xc4b5fd,
        (true, ToneColor::Red) => 0xf28b82,
        (true, ToneColor::Slate) => 0x94a3b8,
    };
    Color::hex(value)
}

/// 旧版 `--accent` 柔和主色底（选中行 / 选中卡片背景）。
pub fn accent_soft(theme: &Theme) -> Color {
    Color::hex(if is_dark(theme) {
        DARK.accent_soft
    } else {
        LIGHT.accent_soft
    })
}

/// 分段控件作用域主题：对齐旧版 `.overview-segmented`——轨道偏背景色，
/// 深色选中态用卡片 80% + 主色 20% 并以主色柔和描边（否则深色下选中项与卡片同色）。
pub fn segmented_theme(theme: &Theme) -> Theme {
    let mut scoped = *theme;
    scoped.muted = theme.muted.mix(theme.background, 0.12);
    if is_dark(theme) {
        scoped.surface = theme.surface.mix(theme.accent, 0.20);
        scoped.shadow = theme.accent.alpha(0.45);
    }
    scoped
}

/// 侧栏导航项作用域主题：选中底用旧版柔和的 `--accent`（深色 #2b2c47 / 亮色
/// #eeedfd）；非选中项文字与图标回到 muted-foreground（旧版未选中态更克制）；
/// 导航项字号对齐旧版 `text-body-lg`（13.5，与网关状态行一致）。
pub fn sidebar_theme(theme: &Theme, selected: bool) -> Theme {
    let mut scoped = *theme;
    scoped.muted = accent_soft(theme);
    scoped.font_size = 13.5;
    if !selected {
        scoped.foreground = theme.muted_foreground;
    }
    scoped
}

/// 旧版日志条目灰底胶囊：`--network-panel-muted` 底 + `--network-text-muted` 文本
/// （CPUI 中性徽章固定用 muted 底 + foreground 字，这里单独作用域对齐）。
pub fn muted_pill_theme(theme: &Theme) -> Theme {
    let mut scoped = *theme;
    scoped.muted = Color::hex(if is_dark(theme) { 0x2c2c32 } else { 0xececf0 });
    scoped.foreground = Color::hex(if is_dark(theme) { 0xb9b9c1 } else { 0x4b4b53 });
    scoped
}

/// 「减少动效」/ 系统关闭动画效果时：`motion = 0` 并清空各项动效（D16）。
pub fn reduce_motion(theme: &mut Theme) {
    theme.motion = 0.0;
    let mut effects = MotionEffects::all();
    effects.scroll = false;
    effects.reorder = false;
    effects.popup = false;
    effects.feedback = false;
    theme.motion_effects = effects;
}

/// 当前主题是否暗色（按背景亮度判断；CPUI 只在亮/暗两套间切换）。
pub fn is_dark(theme: &Theme) -> bool {
    theme.background.r + theme.background.g + theme.background.b < 1.5
}

/// 卡片 `shadow-card` 的影子颜色（旧版两层极浅黑：`0 1px 2px rgba(0,0,0,.04)`）。
pub fn card_shadow_color(theme: &Theme) -> Color {
    if is_dark(theme) {
        Color::hex(0x000000).alpha(0.12)
    } else {
        Color::hex(0x000000).alpha(0.05)
    }
}

/// 浮层（日历 tooltip 等）投影：对齐旧版 `0 12px 34px rgba(15,23,42,.18)`。
pub fn elevated_shadow_color(theme: &Theme) -> Color {
    if is_dark(theme) {
        Color::hex(0x000000).alpha(0.42)
    } else {
        Color::hex(0x0f172a).alpha(0.18)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_and_dark_are_classified_by_background_luminance() {
        assert!(!is_dark(&theme(false).0));
        assert!(is_dark(&theme(true).0));
    }

    #[test]
    fn ring_and_selection_use_alpha_not_solid_fills() {
        for dark in [false, true] {
            let (theme, _) = theme(dark);
            assert!(
                (theme.ring.a - 0.16).abs() < 0.001,
                "焦点环 3px 需按宽环折算透明度"
            );
            assert!(theme.selection.a <= 0.3, "文本选中底色应是半透明主色");
        }
    }

    #[test]
    fn muted_pill_uses_old_network_muted_tokens() {
        let (light, _) = theme(false);
        let light = muted_pill_theme(&light);
        assert_eq!(light.muted, Color::hex(0xececf0));
        assert_eq!(light.foreground, Color::hex(0x4b4b53));
        let (dark, _) = theme(true);
        let dark = muted_pill_theme(&dark);
        assert_eq!(dark.muted, Color::hex(0x2c2c32));
        assert_eq!(dark.foreground, Color::hex(0xb9b9c1));
    }

    #[test]
    fn palette_selected_and_segmented_follow_old_tokens() {
        let (light, _) = theme(false);
        let (dark, _) = theme(true);
        assert_eq!(accent_soft(&light), Color::hex(0xeeedfd));
        assert_eq!(accent_soft(&dark), Color::hex(0x2b2c47));
        let scoped = segmented_theme(&dark);
        assert_ne!(scoped.surface, dark.surface, "深色选中段需与卡片底区分");
        assert_eq!(scoped.shadow.a, 0.45);
        let sidebar = sidebar_theme(&dark, false);
        assert_eq!(sidebar.foreground, dark.muted_foreground);
        assert_eq!(sidebar.font_size, 13.5, "侧栏字号对齐旧版 text-body-lg");
        let active = sidebar_theme(&dark, true);
        assert_eq!(active.foreground, dark.foreground);
        assert_eq!(active.font_size, 13.5);
    }
}
