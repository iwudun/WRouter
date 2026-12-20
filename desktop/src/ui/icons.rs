//! lucide → cpui-icons 0.4.1 映射表（方案 §3.3；明细见
//! `docs/planning/20261219_02_P0图标映射表.md`）。
//!
//! 现用 84 个 lucide 图标名：同名 43、等价同形 2、近似 23、需栅格化 16。
//! 前 68 个映射到 cpui 内建图标；最后 16 个 cpui 没有可接受近似（图表、仪表等），
//! 目标记为 [`IconTarget::Bitmap`]（资产名），由构建期栅格化的多倍率 PNG 提供，
//! 经 `IconSource::Bitmap` 使用（P3 起随图标实际渲染补齐资产）。
//!
//! 命名陷阱（按名字机械映射会取错字形）：`Settings → Gear`、`Terminal → Prompt`、
//! `RefreshCw → Sync`（cpui 的 `Refresh` 是单箭头）、`X → Close`。

use cpui::IconName;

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

/// 84 个 lucide 名到 cpui 图标的完整映射表。
pub const ICON_MAP: &[IconMapping] = &[
    // ---- 同名（43）----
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn mapping_covers_84_unique_lucide_names() {
        let mut names = BTreeSet::new();
        for mapping in ICON_MAP {
            assert!(names.insert(mapping.lucide), "重复映射: {}", mapping.lucide);
        }
        assert_eq!(names.len(), 84);
    }

    #[test]
    fn counts_match_the_p0_mapping_table() {
        let bitmap_count = ICON_MAP
            .iter()
            .filter(|mapping| matches!(mapping.target, IconTarget::Bitmap(_)))
            .count();
        // 同名 43 + 等价同形 2 + 近似 23 = 68 个内建；需栅格化 16。
        assert_eq!(bitmap_count, 16);
        assert_eq!(ICON_MAP.len() - bitmap_count, 68);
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
