//! lucide → cpui-icons 0.4.1 映射表（方案 §3.3；明细见
//! `docs/planning/20261219_02_P0图标映射表.md`）。
//!
//! 现用 85 个 lucide 图标名：同名 44、等价同形 2、近似 23、需栅格化 16。
//! 前 68 个映射到 cpui 内建图标；最后 16 个 cpui 没有可接受近似（图表、仪表等），
//! 目标记为 [`IconTarget::Bitmap`]（资产名），由构建期栅格化的多倍率 PNG 提供，
//! 经 `IconSource::Bitmap` 使用（P3 起随图标实际渲染补齐资产）。
//!
//! 命名陷阱（按名字机械映射会取错字形）：`Settings → Gear`、`Terminal → Prompt`、
//! `RefreshCw → Sync`（cpui 的 `Refresh` 是单箭头）、`X → Close`。
//!
//! 位图资产由 `scripts/build-icon-assets.mjs` 从 lucide 源码栅格化（白色描边 +
//! 透明底的 alpha 蒙版，96×96），提交在 `assets/icons/lucide/`；运行时按主题色
//! 着色并缓存。只有 `IconSource` 接受位图（CPUI 单独画的 `ui.icon` 只收内建名）。

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use cpui::{Bitmap, Color, IconName, IconSource, Response, Ui, Widget};

/// 映射目标。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconTarget {
    /// cpui 内建图标。
    BuiltIn(IconName),
    /// 需栅格化的位图资产（`assets/icons/lucide/<name>.png`，多倍率）。
    Bitmap(&'static str),
}

/// 一条映射：lucide 图标名 → 目标。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IconMapping {
    pub lucide: &'static str,
    pub target: IconTarget,
}

const fn builtin(lucide: &'static str, icon: IconName) -> IconMapping {
    IconMapping {
        lucide,
        target: IconTarget::BuiltIn(icon),
    }
}

const fn bitmap(lucide: &'static str, asset: &'static str) -> IconMapping {
    IconMapping {
        lucide,
        target: IconTarget::Bitmap(asset),
    }
}

/// 85 个 lucide 名到 cpui 图标的完整映射表。
pub const ICON_MAP: &[IconMapping] = &[
    // ---- 同名（44）----
    builtin("ArrowLeft", IconName::ArrowLeft),
    builtin("ArrowRight", IconName::ArrowRight),
    builtin("ArrowUp", IconName::ArrowUp),
    builtin("ArrowUpRight", IconName::ArrowUpRight),
    builtin("Braces", IconName::Braces),
    builtin("Check", IconName::Check),
    builtin("ChevronDown", IconName::ChevronDown),
    builtin("ChevronLeft", IconName::ChevronLeft),
    builtin("ChevronRight", IconName::ChevronRight),
    builtin("ChevronsLeft", IconName::ChevronsLeft),
    builtin("ChevronsRight", IconName::ChevronsRight),
    builtin("Copy", IconName::Copy),
    builtin("Database", IconName::Database),
    builtin("DollarSign", IconName::DollarSign),
    builtin("Download", IconName::Download),
    builtin("Eye", IconName::Eye),
    builtin("EyeOff", IconName::EyeOff),
    builtin("FileText", IconName::FileText),
    builtin("Globe", IconName::Globe),
    builtin("GripVertical", IconName::GripVertical),
    builtin("Image", IconName::Image),
    builtin("Inbox", IconName::Inbox),
    builtin("Info", IconName::Info),
    builtin("Layers", IconName::Layers),
    builtin("Layers3", IconName::Layers),
    builtin("ListTree", IconName::ListTree),
    builtin("Lock", IconName::Lock),
    builtin("LogOut", IconName::LogOut),
    builtin("Minus", IconName::Minus),
    builtin("Palette", IconName::Palette),
    builtin("Pause", IconName::Pause),
    builtin("Pin", IconName::Pin),
    builtin("Play", IconName::Play),
    builtin("Plus", IconName::Plus),
    builtin("Power", IconName::Power),
    builtin("Rocket", IconName::Rocket),
    builtin("RotateCcw", IconName::RotateCcw),
    builtin("Search", IconName::Search),
    builtin("Server", IconName::Server),
    builtin("ShieldCheck", IconName::ShieldCheck),
    builtin("Type", IconName::Type),
    builtin("Video", IconName::Video),
    builtin("Wrench", IconName::Wrench),
    builtin("Zap", IconName::Zap),
    // ---- 等价同形（异名，2）----
    builtin("RefreshCw", IconName::Sync),
    builtin("X", IconName::Close),
    // ---- 近似（23）----
    builtin("Box", IconName::Cube),
    builtin("CalendarDays", IconName::Calendar),
    builtin("CheckCircle2", IconName::Success),
    builtin("ChevronsUpDown", IconName::ChevronUpDown),
    builtin("CircleAlert", IconName::Alert),
    builtin("CircleHelp", IconName::Help),
    builtin("KeyRound", IconName::Key),
    builtin("LayoutDashboard", IconName::Modules),
    builtin("ListChecks", IconName::Checklist),
    builtin("LoaderCircle", IconName::Loader),
    builtin("Maximize2", IconName::Expand),
    builtin("MoreHorizontal", IconName::More),
    builtin("Pencil", IconName::Edit),
    builtin("ScrollText", IconName::Receipt),
    builtin("Settings", IconName::Gear),
    builtin("Square", IconName::WindowMaximize),
    builtin("SquareArrowOutUpRight", IconName::ExternalLink),
    builtin("Terminal", IconName::Prompt),
    builtin("Trash2", IconName::Trash),
    builtin("TriangleAlert", IconName::Warning),
    builtin("Trophy", IconName::Award),
    builtin("Unplug", IconName::Unlink),
    builtin("Wand2", IconName::Sparkle),
    // ---- 需栅格化（16）----
    bitmap("Activity", "activity"),
    bitmap("Anchor", "anchor"),
    bitmap("AudioLines", "audio-lines"),
    bitmap("BarChart3", "chart-column"),
    bitmap("Blend", "blend"),
    bitmap("Brain", "brain"),
    bitmap("ChartArea", "chart-area"),
    bitmap("ChartColumn", "chart-column"),
    bitmap("ChartNoAxesCombined", "chart-no-axes-combined"),
    bitmap("ChevronsDownUp", "chevrons-down-up"),
    bitmap("CopyX", "copy-x"),
    bitmap("Gauge", "gauge"),
    bitmap("ListPlus", "list-plus"),
    bitmap("Network", "network"),
    bitmap("ServerCrash", "server-crash"),
    bitmap("Waypoints", "waypoints"),
];

/// 按 lucide 名查映射目标。
pub fn target_for(lucide: &str) -> Option<IconTarget> {
    ICON_MAP
        .iter()
        .find(|mapping| mapping.lucide == lucide)
        .map(|mapping| mapping.target)
}

/// 按 lucide 名取内建图标（位图项返回 `None`，需走栅格化资产）。
pub fn builtin_for(lucide: &str) -> Option<IconName> {
    match target_for(lucide) {
        Some(IconTarget::BuiltIn(icon)) => Some(icon),
        _ => None,
    }
}

const BITMAP_ASSETS: &[(&str, &[u8])] = &[
    (
        "activity",
        include_bytes!("../../assets/icons/lucide/activity.png"),
    ),
    (
        "anchor",
        include_bytes!("../../assets/icons/lucide/anchor.png"),
    ),
    (
        "audio-lines",
        include_bytes!("../../assets/icons/lucide/audio-lines.png"),
    ),
    (
        "blend",
        include_bytes!("../../assets/icons/lucide/blend.png"),
    ),
    (
        "brain",
        include_bytes!("../../assets/icons/lucide/brain.png"),
    ),
    (
        "chart-area",
        include_bytes!("../../assets/icons/lucide/chart-area.png"),
    ),
    (
        "chart-column",
        include_bytes!("../../assets/icons/lucide/chart-column.png"),
    ),
    (
        "chart-no-axes-combined",
        include_bytes!("../../assets/icons/lucide/chart-no-axes-combined.png"),
    ),
    (
        "chevrons-down-up",
        include_bytes!("../../assets/icons/lucide/chevrons-down-up.png"),
    ),
    (
        "copy-x",
        include_bytes!("../../assets/icons/lucide/copy-x.png"),
    ),
    (
        "gauge",
        include_bytes!("../../assets/icons/lucide/gauge.png"),
    ),
    (
        "list-plus",
        include_bytes!("../../assets/icons/lucide/list-plus.png"),
    ),
    (
        "network",
        include_bytes!("../../assets/icons/lucide/network.png"),
    ),
    (
        "server-crash",
        include_bytes!("../../assets/icons/lucide/server-crash.png"),
    ),
    (
        "waypoints",
        include_bytes!("../../assets/icons/lucide/waypoints.png"),
    ),
];

/// 解码后的蒙版位图（白色描边，只取 alpha 通道用作着色）。
fn decoded_masks() -> &'static Vec<(&'static str, Option<Bitmap>)> {
    static MASKS: OnceLock<Vec<(&'static str, Option<Bitmap>)>> = OnceLock::new();
    MASKS.get_or_init(|| {
        BITMAP_ASSETS
            .iter()
            .map(|(name, bytes)| (*name, Bitmap::from_png(bytes).ok()))
            .collect()
    })
}

/// 取位图图标的原始蒙版（未着色）；不存在或解码失败返回 `None`。
pub fn bitmap_asset(name: &'static str) -> Option<Bitmap> {
    decoded_masks()
        .iter()
        .find(|(key, _)| *key == name)
        .and_then(|(_, bitmap)| bitmap.clone())
}

/// 按主题色着色的位图图标（alpha 蒙版着色，按「资产 + 颜色」缓存）。
pub fn tinted_bitmap(name: &'static str, color: Color) -> Option<Bitmap> {
    let mask = decoded_masks()
        .iter()
        .find(|(key, _)| *key == name)
        .and_then(|(_, bitmap)| bitmap.as_ref())?;
    let (width, height) = mask.size();
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let (red, green, blue, alpha) = (
        channel(color.r),
        channel(color.g),
        channel(color.b),
        channel(color.a),
    );
    let key = (u32::from(red) << 24)
        | (u32::from(green) << 16)
        | (u32::from(blue) << 8)
        | u32::from(alpha);
    static CACHE: OnceLock<Mutex<HashMap<(&'static str, u32), Bitmap>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(bitmap) = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&(name, key))
    {
        return Some(bitmap.clone());
    }
    let source = mask.rgba();
    let mut pixels = Vec::with_capacity(source.len());
    for pixel in source.as_chunks::<4>().0 {
        let alpha = ((u32::from(pixel[3]) * u32::from(alpha) + 127) / 255) as u8;
        pixels.extend_from_slice(&[red, green, blue, alpha]);
    }
    let bitmap = Bitmap::from_rgba(width, height, pixels)?;
    cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert((name, key), bitmap.clone());
    Some(bitmap)
}

/// lucide 名 → CPUI 图标源（位图按 `color` 着色）；未知名字回落 Info。
pub fn icon_source(lucide: &'static str, color: Color) -> IconSource {
    match target_for(lucide) {
        Some(IconTarget::BuiltIn(icon)) => IconSource::Named(icon),
        Some(IconTarget::Bitmap(asset)) => tinted_bitmap(asset, color)
            .map(IconSource::Bitmap)
            .unwrap_or(IconSource::Named(IconName::Info)),
        None => IconSource::Named(IconName::Info),
    }
}

/// 单独绘制的 lucide 图标（内建走 `ui.icon`，位图走着色后的 `ui.image`）。
pub struct LucideIcon {
    pub name: &'static str,
    pub size: f32,
    pub color: Color,
}

impl Widget for LucideIcon {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        match target_for(self.name) {
            Some(IconTarget::BuiltIn(icon)) => ui
                .icon(icon)
                .size(self.size)
                .text_color(self.color)
                .response(),
            Some(IconTarget::Bitmap(asset)) => match tinted_bitmap(asset, self.color) {
                Some(bitmap) => ui.image(&bitmap).size(self.size, self.size).response(),
                None => ui
                    .icon(IconName::Info)
                    .size(self.size)
                    .text_color(self.color)
                    .response(),
            },
            None => ui
                .icon(IconName::Info)
                .size(self.size)
                .text_color(self.color)
                .response(),
        }
    }
}

/// 画一个 lucide 图标（装饰性；不接收指针）。
pub fn draw(ui: &mut Ui<'_>, name: &'static str, size: f32, color: Color) -> Response {
    ui.add(LucideIcon { name, size, color }).response()
}

/// 侧栏品牌 logo（32×32 应用图标，原色渲染）。
pub fn logo() -> Option<Bitmap> {
    static LOGO: OnceLock<Option<Bitmap>> = OnceLock::new();
    LOGO.get_or_init(|| Bitmap::from_png(include_bytes!("../../assets/icons/32x32.png")).ok())
        .clone()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn mapping_covers_85_unique_lucide_names() {
        let mut names = BTreeSet::new();
        for mapping in ICON_MAP {
            assert!(names.insert(mapping.lucide), "重复映射: {}", mapping.lucide);
        }
        assert_eq!(names.len(), 85);
    }

    #[test]
    fn counts_match_the_p0_mapping_table() {
        let bitmap_count = ICON_MAP
            .iter()
            .filter(|mapping| matches!(mapping.target, IconTarget::Bitmap(_)))
            .count();
        // 同名 44 + 等价同形 2 + 近似 23 = 69 个内建；需栅格化 16。
        assert_eq!(bitmap_count, 16);
        assert_eq!(ICON_MAP.len() - bitmap_count, 69);
    }

    #[test]
    fn every_bitmap_target_has_an_embedded_asset() {
        let mut assets = BTreeSet::new();
        for mapping in ICON_MAP {
            if let IconTarget::Bitmap(asset) = mapping.target {
                assets.insert(asset);
                let mask = bitmap_asset(asset);
                assert!(mask.is_some(), "缺少位图资产或解码失败: {asset}");
                let (width, height) = mask.unwrap().size();
                assert_eq!((width, height), (96, 96), "位图图标应为 96×96 蒙版");
            }
        }
        assert!(assets.len() >= 15, "至少有 15 个不同位图资产");
        assert!(logo().is_some(), "侧栏 logo 应可解码");
    }

    #[test]
    fn tinted_bitmap_replaces_rgb_and_keeps_alpha_shape() {
        let color = Color::hex(0x4f46e5);
        let tinted = tinted_bitmap("gauge", color).expect("gauge 位图存在");
        let mask = bitmap_asset("gauge").unwrap();
        assert_eq!(tinted.size(), mask.size());
        let mut opaque = 0usize;
        for (out, source) in tinted
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .zip(mask.rgba().as_chunks::<4>().0)
        {
            assert_eq!(out[3], source[3], "alpha 形状不变");
            if out[3] > 0 {
                opaque += 1;
                assert_eq!(out[0], 0x4f, "着色后 RGB 取主题色");
                assert_eq!(out[1], 0x46);
                assert_eq!(out[2], 0xe5);
            }
        }
        assert!(opaque > 0, "图标应含可见像素");
        // 同一颜色命中缓存。
        let again = tinted_bitmap("gauge", color).unwrap();
        assert_eq!(again.rgba(), tinted.rgba());
    }

    #[test]
    fn naming_traps_map_to_the_right_glyphs() {
        assert_eq!(builtin_for("Settings"), Some(IconName::Gear));
        assert_eq!(builtin_for("Terminal"), Some(IconName::Prompt));
        assert_eq!(builtin_for("RefreshCw"), Some(IconName::Sync));
        assert_eq!(builtin_for("X"), Some(IconName::Close));
        assert_eq!(builtin_for("Layers3"), Some(IconName::Layers));
        // 需栅格化的项不走内建名。
        assert_eq!(builtin_for("Gauge"), None);
        assert_eq!(target_for("Gauge"), Some(IconTarget::Bitmap("gauge")));
        assert_eq!(target_for("NotAnIcon"), None);
    }
}
