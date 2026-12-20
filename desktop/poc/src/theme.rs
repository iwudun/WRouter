//! WRouter 设计 token → CPUI `Theme`。取值来自 `frontend/src/styles/globals.css`
//! （亮、暗两套）；图表配色取自 `usage-stats-charts.tsx` 与 `list-charts.tsx`。

use cpui::{Color, FontSet, FontSpec, Theme};

/// 按模型堆叠的柱状图色板（`MODEL_PALETTE`），图表不进主题。
pub const MODEL_PALETTE: [u32; 6] = [0xe8944f, 0xd9b04c, 0xcf6f4a, 0x8fae7e, 0x7aa2d6, 0xa3907c];

/// CPUI 主题之外、但界面要用的 token。P0 只验证映射是否成立，正式壳 P1 起使用。
#[derive(Clone, Copy)]
#[allow(dead_code)]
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

/// `dark` 为真取暗色。CPUI 主题里没有的 token 一并返回。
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

/// 字体装配方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontMode {
    /// CPUI 默认：系统界面字体。
    System,
    /// Inter + MiSans Regular：粗体只能靠派生。
    RegularOnly,
    /// Inter + MiSans Regular + MiSans Semibold（与现版前端同两档）。
    Full,
}

/// 字体目录里找不到的文件跳过；一个都没有就回落系统字体。
pub fn font_set(dir: &std::path::Path, mode: FontMode) -> FontSet {
    let mut fonts = FontSet::default();
    fonts.cjk_language = Some("zh-CN".to_owned());
    if mode == FontMode::System {
        return fonts;
    }
    let mut names = vec!["InterVariable.ttf", "MiSans-Regular.ttf"];
    if mode == FontMode::Full {
        names.push("MiSans-Semibold.ttf");
    }
    let listed: Vec<FontSpec> = names
        .iter()
        .map(|name| dir.join(name))
        .filter(|path| path.is_file())
        .map(FontSpec::Path)
        .collect();
    if !listed.is_empty() {
        fonts.ui = listed;
    }
    fonts
}
