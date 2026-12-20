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
    accent_foreground: u32,
    secondary: u32,
    secondary_foreground: u32,
    danger: u32,
    danger_foreground: u32,
    success: u32,
    warning: u32,
    ring: u32,
    tooltip: u32,
    selection: u32,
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
    accent_foreground: 0xffffff,
    secondary: 0xf1f1f4,
    secondary_foreground: 0x4b4b53,
    danger: 0xd64545,
    danger_foreground: 0xffffff,
    success: 0x189a58,
    warning: 0xb45309,
    ring: 0x4f46e5,
    tooltip: 0xffffff,
    selection: 0xeeedfd,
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
    accent_foreground: 0x14142a,
    secondary: 0x2d2d33,
    secondary_foreground: 0xb9b9c1,
    danger: 0xf28b82,
    danger_foreground: 0x1a1a1e,
    success: 0x6fd99b,
    warning: 0xf2b544,
    ring: 0xa5b4fc,
    tooltip: 0x26262b,
    selection: 0x2b2c47,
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
    theme.ring = Color::hex(p.ring);
    theme.tooltip = Color::hex(p.tooltip);
    theme.tooltip_foreground = theme.foreground;
    theme.selection = Color::hex(p.selection);
    // 字号：body 12.5、caption 11、标题 15；圆角 6 / 8 / 10。
    theme = theme.with_font_size(12.5);
    theme.font_size_sm = 11.0;
    theme.font_size_heading = 15.0;
    theme.font_size_title = 15.0;
    theme.radius_sm = 6.0;
    theme.radius = 8.0;
    theme.radius_lg = 10.0;

    let tokens = Tokens {
        card_shadow: Color::hex(if dark { 0x000000 } else { 0x0f172a }).alpha(if dark {
            0.22
        } else {
            0.10
        }),
        text_muted: Color::hex(p.text_muted),
        chart_grid: theme.border,
    };
    (theme, tokens)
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

/// 卡片 `shadow-card` 的影子颜色（亮暗两套，取自 P0 token 映射）。
pub fn card_shadow_color(theme: &Theme) -> Color {
    if is_dark(theme) {
        Color::hex(0x000000).alpha(0.22)
    } else {
        Color::hex(0x0f172a).alpha(0.10)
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
}
