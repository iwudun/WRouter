//! 活跃度热力图（P8 方案 §12.1）：53 周 × 7 天（周一起始）+ 星期 / 月份
//! 标签 + 单浮层 tooltip + 点击当日弹窗。
//!
//! 每个可交互格子是独立 canvas（`Role::Button` + 无障碍名 = 日期与用量），
//! 不依赖业务 DTO；文案与数值格式化由调用方准备好。

use cpui::accesskit::Role;
use cpui::{Color, Place, Rect, Style, Ui};

const LABEL_WIDTH: f32 = 20.0;
const CELL_GAP: f32 = 3.0;
const TOOLTIP_WIDTH: f32 = 190.0;
/// 月份标签最小占位宽度；不足时跳过标签，避免相邻月份文字叠在一起。
const MIN_MONTH_LABEL_WIDTH: f32 = 24.0;

/// 月份标签（`TokenActivityMonthLabel`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarMonthLabel {
    pub label: String,
    pub week_index: u32,
    pub last_week_index: u32,
}

/// 单个日期格子。
#[derive(Clone, Debug, PartialEq)]
pub struct CalendarCell {
    pub date_key: String,
    pub day_index: u32,
    pub week_index: u32,
    /// 强度 0..4。
    pub intensity: u8,
    pub in_observed_range: bool,
    pub has_point: bool,
    pub aria_label: String,
    pub tooltip_title: String,
    pub tooltip_rows: Vec<(String, String)>,
}

/// 热力图数据（feature 层从 `TokenActivitySummary` 投影）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CalendarData {
    pub week_count: u32,
    pub cells: Vec<CalendarCell>,
    pub months: Vec<CalendarMonthLabel>,
    pub total_tokens: i64,
    /// 七行星期标签（周一..周日）。
    pub day_labels: Vec<String>,
    pub less_label: String,
    pub more_label: String,
}

/// 产物：被点击的日期键（`Some` 时由调用方打开当日明细弹窗）。
fn calendar_month_row(ui: &mut Ui<'_>, data: &CalendarData, cell: f32) {
    let theme = ui.theme();
    // 月份标签行：标签列 + 每个月按其跨周宽度占位。
    ui.row().w_fill().min_w(0.0).gap(0.0).children(|ui| {
        ui.container(Style::row().w(LABEL_WIDTH + CELL_GAP).h(16.0));
        let mut last_end: i32 = -1;
        for (index, month) in data.months.iter().enumerate() {
            let start = month.week_index as i32;
            let gap_weeks = (start - last_end - 1).max(0) as f32;
            if gap_weeks > 0.0 {
                ui.container(Style::row().w(gap_weeks * (cell + CELL_GAP)).h(16.0));
            }
            let end = month.last_week_index.max(month.week_index);
            let span = (end as i32 - start + 1).max(1) as f32;
            last_end = end as i32;
            let is_last = index + 1 == data.months.len();
            let label_width = span * (cell + CELL_GAP) - CELL_GAP;
            let mut style = Style::row().w(label_width).h(16.0).items_center();
            if is_last {
                style = style.justify_end();
            }
            ui.container(style).children(|ui| {
                if label_width >= MIN_MONTH_LABEL_WIDTH {
                    ui.text(month.label.clone())
                        .text_size(11.0)
                        .text_color(theme.muted_foreground)
                        .truncate();
                }
            });
        }
    });
}

fn calendar_grid(
    ui: &mut Ui<'_>,
    data: &CalendarData,
    cell: f32,
    clicked: &mut Option<String>,
    hovered: &mut Option<(usize, Rect)>,
) {
    let theme = ui.theme();
    // 日期网格：左侧星期标签列 + 每週一列。
    ui.row()
        .w_fill()
        .min_w(0.0)
        .gap(CELL_GAP)
        .items_start()
        .children(|ui| {
            ui.column()
                .w(LABEL_WIDTH - CELL_GAP)
                .gap(CELL_GAP)
                .children(|ui| {
                    for day in 0..7 {
                        ui.container(
                            Style::row()
                                .w(LABEL_WIDTH - CELL_GAP)
                                .h(cell)
                                .items_center(),
                        )
                        .children(|ui| {
                            let label = data.day_labels.get(day).cloned().unwrap_or_default();
                            ui.text(label)
                                .text_size(11.0)
                                .text_color(theme.muted_foreground);
                        });
                    }
                });
            for week in 0..data.week_count {
                ui.column().gap(CELL_GAP).children(|ui| {
                    for day in 0..7u32 {
                        let index = data
                            .cells
                            .iter()
                            .position(|cell| cell.week_index == week && cell.day_index == day);
                        match index {
                            Some(cell_index) => {
                                let cell_data = &data.cells[cell_index];
                                let color = activity_color(
                                    cell_data.intensity,
                                    cell_data.in_observed_range,
                                );
                                if cell_data.has_point {
                                    let response = ui
                                        .canvas(cell, cell)
                                        .rounded(4.0)
                                        .aria_role(Role::Button)
                                        .aria_label(cell_data.aria_label.clone())
                                        .track_pointer()
                                        .paint(move |p| {
                                            p.rounded(Rect::new(0.0, 0.0, cell, cell), 4.0, color);
                                        });
                                    if response.hovered() {
                                        *hovered = Some((cell_index, response.rect()));
                                    }
                                    if response.clicked() {
                                        *clicked = Some(cell_data.date_key.clone());
                                    }
                                } else {
                                    ui.canvas(cell, cell).paint(move |p| {
                                        p.rounded(Rect::new(0.0, 0.0, cell, cell), 4.0, color);
                                    });
                                }
                            }
                            None => {
                                ui.container(Style::row().w(cell).h(cell));
                            }
                        }
                    }
                });
            }
        });
}

fn calendar_legend(ui: &mut Ui<'_>, data: &CalendarData) {
    let theme = ui.theme();
    // 图例：Less [5 swatches] More。
    ui.row().items_center().gap(6.0).children(|ui| {
        ui.text(data.less_label.clone())
            .text_size(11.0)
            .text_color(theme.muted_foreground);
        for intensity in 0..=4u8 {
            let color = activity_color(intensity, true);
            ui.canvas(12.0, 12.0).paint(move |p| {
                p.rounded(Rect::new(0.0, 0.0, 12.0, 12.0), 3.0, color);
            });
        }
        ui.text(data.more_label.clone())
            .text_size(11.0)
            .text_color(theme.muted_foreground);
    });
}

fn calendar_tooltip(ui: &mut Ui<'_>, data: &CalendarData, hovered: Option<(usize, Rect)>) {
    // 单浮层 tooltip：贴近悬停格子；首行（周一 / 周二）放下方，其余翻到上方。
    if let Some((index, rect)) = hovered
        && let Some(cell_data) = data.cells.get(index)
    {
        let window_w = ui.window_size().0;
        let left = if cell_data.week_index <= 1 {
            rect.x
        } else if cell_data.week_index + 2 >= data.week_count {
            rect.right() - TOOLTIP_WIDTH
        } else {
            rect.x + rect.w / 2.0 - TOOLTIP_WIDTH / 2.0
        };
        let left = left.clamp(8.0, (window_w - TOOLTIP_WIDTH - 8.0).max(8.0));
        let estimated_height = 30.0 + cell_data.tooltip_rows.len() as f32 * 18.0 + 8.0;
        let top = if cell_data.day_index <= 1 {
            rect.bottom() + 6.0
        } else {
            rect.y - 6.0 - estimated_height
        };
        ui.overlay(Place::At(left, top)).children(|ui| {
            let theme = ui.theme();
            ui.container(
                Style::column()
                    .w(TOOLTIP_WIDTH)
                    .gap(3.0)
                    .px(8.0)
                    .py(6.0)
                    .rounded(6.0)
                    .border(1.0, theme.border)
                    .bg(theme.surface)
                    .shadow(16.0, 4.0, crate::ui::theme::elevated_shadow_color(&theme)),
            )
            .children(|ui| {
                ui.text(cell_data.tooltip_title.clone())
                    .text_size(11.0)
                    .font_semibold()
                    .w_fill();
                for (label, value) in &cell_data.tooltip_rows {
                    ui.row()
                        .w_fill()
                        .items_center()
                        .justify_between()
                        .gap(8.0)
                        .children(|ui| {
                            ui.text(label.clone())
                                .text_size(11.0)
                                .text_color(theme.muted_foreground);
                            ui.text(value.clone()).text_size(11.0).font_medium();
                        });
                }
            });
        });
    }
}

pub fn view(ui: &mut Ui<'_>, data: &CalendarData, empty_label: &str) -> Option<String> {
    let theme = ui.theme();
    if data.total_tokens <= 0 || data.week_count == 0 {
        ui.container(
            Style::row()
                .w_fill()
                .min_h(160.0)
                .items_center()
                .justify_center(),
        )
        .children(|ui| {
            ui.text(empty_label.to_owned())
                .text_size(12.0)
                .text_color(theme.muted_foreground);
        });
        return None;
    }
    let avail = ui.available_width();
    let weeks = data.week_count as f32;
    let cell = ((avail - LABEL_WIDTH - CELL_GAP * (weeks - 1.0)) / weeks)
        .floor()
        .clamp(4.0, 24.0);

    let mut clicked: Option<String> = None;
    let mut hovered: Option<(usize, Rect)> = None;

    ui.column().w_fill().min_w(0.0).gap(10.0).children(|ui| {
        calendar_month_row(ui, data, cell);
        calendar_grid(ui, data, cell, &mut clicked, &mut hovered);
        calendar_legend(ui, data);
    });

    calendar_tooltip(ui, data, hovered);
    clicked
}

/// 与概览页同色阶：观测区间外用极淡底，区间内按强度递增（旧版同款蓝色阶）。
pub fn activity_color(intensity: u8, in_range: bool) -> Color {
    let blue = Color::hex(0x007aff);
    if !in_range {
        return blue.alpha(0.05);
    }
    match intensity {
        0 => blue.alpha(0.12),
        1 => blue.alpha(0.30),
        2 => blue.alpha(0.50),
        3 => blue.alpha(0.72),
        _ => blue.alpha(0.94),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_colors_follow_intensity_scale() {
        let low = activity_color(0, true);
        let high = activity_color(4, true);
        assert_ne!(high, low);
        assert_ne!(activity_color(2, false), activity_color(2, true));
        assert_eq!(activity_color(2, false), Color::hex(0x007aff).alpha(0.05));
    }
}
