//! 用量趋势自绘图表（方案 §12.1）：`ui.custom_area` + `App::paint`。
//!
//! 复刻旧版 `usage-stats-charts`：按模型堆叠柱状图（仅顶层圆角）或按模型
//! 面积图（各自从零基线起）、虚线网格、刻度抽稀、多列 tooltip（数值降序、
//! 每列至多 6 行、末行合计）。图表只接收基础类型（系列名 / 色板下标 / 列
//! 标签 / 数值），不依赖业务 DTO。

use cpui::{
    Color, Corners, FillRule, Font, FontWeight, Frame, Path, Rect, Response, Sizing, StrokeStyle,
    Ui,
};
use wr_viewmodel::format::{NumberUnitLocale, format_compact_number};

use crate::ui::theme::MODEL_PALETTE;

/// `App::paint` 分派用的 tag（唯一）。
pub const TREND_CHART_TAG: u32 = 0x50_01;

/// tooltip 每列最多行数（超过则分列，全部模型可见且高度有界）。
const TOOLTIP_MAX_ROWS_PER_COLUMN: usize = 6;

const PAD_L: f32 = 46.0;
const PAD_R: f32 = 12.0;
const PAD_T: f32 = 12.0;
const PAD_B: f32 = 26.0;

/// 图表形态。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChartKind {
    #[default]
    Area,
    Bar,
}

/// 一条堆叠 / 叠加系列。
#[derive(Clone, Debug, PartialEq)]
pub struct ChartSeries {
    pub name: String,
    /// `MODEL_PALETTE` 下标。
    pub color_index: usize,
}

/// 一列（一个时间桶）的各系列数值（与 `series` 等长）。
#[derive(Clone, Debug, PartialEq)]
pub struct ChartColumn {
    pub label: String,
    pub values: Vec<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChartData {
    pub series: Vec<ChartSeries>,
    pub columns: Vec<ChartColumn>,
}

/// 图表状态（挂在 `UsageStatsUiState`，`App::paint` 读取）。
#[derive(Debug)]
pub struct TrendChartState {
    data: ChartData,
    kind: ChartKind,
    value_locale: NumberUnitLocale,
    metric_label: String,
    total_label: String,
    hover: Option<usize>,
    chart_rect: Rect,
    colors: ChartColors,
    revision: u64,
}

impl Default for TrendChartState {
    fn default() -> Self {
        Self {
            data: ChartData::default(),
            kind: ChartKind::Area,
            value_locale: NumberUnitLocale::ZhCn,
            metric_label: String::new(),
            total_label: String::new(),
            hover: None,
            chart_rect: Rect::default(),
            colors: ChartColors::of(&cpui::Theme::light()),
            revision: 0,
        }
    }
}

impl TrendChartState {
    /// 更新图表内容；任何变化都推进 revision（`custom_area` 只在 revision 或
    /// 位置变化时重绘）。
    pub fn set_content(
        &mut self,
        data: ChartData,
        kind: ChartKind,
        value_locale: NumberUnitLocale,
        metric_label: String,
        total_label: String,
    ) {
        if self.data != data
            || self.kind != kind
            || self.value_locale != value_locale
            || self.metric_label != metric_label
            || self.total_label != total_label
        {
            self.data = data;
            self.kind = kind;
            self.value_locale = value_locale;
            self.metric_label = metric_label;
            self.total_label = total_label;
            self.hover = None;
            self.revision = self.revision.wrapping_add(1);
        }
    }

    fn set_hover(&mut self, hover: Option<usize>) {
        if self.hover != hover {
            self.hover = hover;
            self.revision = self.revision.wrapping_add(1);
        }
    }

    /// 当前鼠标悬停的时间桶下标（随鼠标移动更新，无需点击）。
    pub fn hovered_column(&self) -> Option<usize> {
        self.hover
    }

    /// 在 `ui` 阶段声明自绘区域并更新 hover（pointer 坐标 → 列下标）。
    pub fn view(&mut self, ui: &mut Ui<'_>, height: f32, aria_label: &str) -> Response {
        self.colors = ChartColors::of(&ui.theme());
        let count = self.data.columns.len();
        let hover = ui
            .pointer()
            .and_then(|point| hit_column(self.chart_rect, point, count));
        self.set_hover(hover);
        let response = ui
            .custom_area(TREND_CHART_TAG, Sizing::FILL, height)
            .revision(self.revision)
            .track_pointer()
            .aria_label(aria_label.to_owned())
            .response();
        self.chart_rect = response.rect();
        response
    }

    /// `App::paint` 分派：绘制趋势图。
    pub fn paint(&self, frame: &mut Frame<'_>, rect: Rect) {
        if self.data.columns.is_empty() || self.data.series.is_empty() {
            return;
        }
        match self.kind {
            ChartKind::Bar => self.paint_bars(frame, rect),
            ChartKind::Area => self.paint_area(frame, rect),
        }
    }

    fn max_value(&self) -> f64 {
        let raw = match self.kind {
            ChartKind::Bar => self
                .data
                .columns
                .iter()
                .map(|column| column.values.iter().sum::<f64>())
                .fold(0.0_f64, f64::max),
            ChartKind::Area => self
                .data
                .columns
                .iter()
                .flat_map(|column| column.values.iter().copied())
                .fold(0.0_f64, f64::max),
        };
        (raw * 1.1).max(1.0)
    }

    fn paint_grid(
        &self,
        frame: &mut Frame<'_>,
        rect: Rect,
        plot: Rect,
        max_value: f64,
        colors: &ChartColors,
    ) {
        let label = Font::ui(10.0);
        let ascent = frame.metrics(label).ascent;
        let dashes = [2.0, 5.0];
        for tick in 0..=4 {
            let y = plot.bottom() - plot.h * tick as f32 / 4.0;
            let mut line = Path::new();
            line.move_to(plot.x, y);
            line.line_to(plot.right(), y);
            frame.stroke_path(
                &line,
                StrokeStyle::new(1.0).dash(&dashes, 0.0),
                colors.grid,
                rect,
            );
            let text = format_compact_number(max_value * tick as f64 / 4.0, self.value_locale);
            let width = frame.measure(label, &text);
            frame.text(
                label,
                (plot.x - 8.0 - width, y + ascent - 3.5),
                &text,
                colors.muted_foreground,
                rect,
            );
        }
    }

    fn paint_x_labels(&self, frame: &mut Frame<'_>, rect: Rect, plot: Rect, colors: &ChartColors) {
        let count = self.data.columns.len();
        let label = Font::ui(10.0);
        let ascent = frame.metrics(label).ascent;
        let step = plot.w / count as f32;
        let thin = ((44.0 / step).ceil() as usize).max(1);
        for index in (0..count).step_by(thin) {
            let text = self.data.columns[index].label.clone();
            let width = frame.measure(label, &text);
            let center = plot.x + (index as f32 + 0.5) * step;
            frame.text(
                label,
                (center - width / 2.0, plot.bottom() + 6.0 + ascent),
                &text,
                colors.muted_foreground,
                rect,
            );
        }
    }

    fn paint_bars(&self, frame: &mut Frame<'_>, rect: Rect) {
        let colors = self.colors;
        let plot = plot(rect);
        let count = self.data.columns.len();
        let step = plot.w / count as f32;
        let bar_width = (step - 8.0).max(4.0);
        let max_value = self.max_value();
        frame.within(rect, |frame| {
            if let Some(index) = self.hover {
                let column = Rect::new(plot.x + index as f32 * step, plot.y, step, plot.h);
                frame.rect(column, colors.accent.alpha(0.08));
            }
            self.paint_grid(frame, rect, plot, max_value, &colors);
            for (index, column) in self.data.columns.iter().enumerate() {
                let top = column.values.iter().rposition(|value| *value > 0.005);
                let mut y = plot.bottom();
                let x = plot.x + index as f32 * step + (step - bar_width) / 2.0;
                for (series, value) in column.values.iter().enumerate() {
                    if *value <= 0.005 {
                        continue;
                    }
                    let height = (*value / max_value * plot.h as f64) as f32;
                    y -= height;
                    let segment = Rect::new(x, y, bar_width, height);
                    let color = series_color(series);
                    if top == Some(series) {
                        let mut radius = Corners::all(0.0);
                        radius.top_left = 3.0;
                        radius.top_right = 3.0;
                        frame.rounded(segment, radius, color);
                    } else {
                        frame.rect(segment, color);
                    }
                }
            }
            self.paint_x_labels(frame, rect, plot, &colors);
            if let Some(index) = self.hover {
                let center = plot.x + (index as f32 + 0.5) * step;
                self.paint_tooltip(frame, rect, (center, plot.y + 8.0), index, &colors);
            }
        });
    }

    fn paint_area(&self, frame: &mut Frame<'_>, rect: Rect) {
        let colors = self.colors;
        let plot = plot(rect);
        let count = self.data.columns.len();
        let step = plot.w / count as f32;
        let max_value = self.max_value();
        frame.within(rect, |frame| {
            self.paint_grid(frame, rect, plot, max_value, &colors);
            let point = |value: f64, index: usize| -> (f32, f32) {
                (
                    plot.x + (index as f32 + 0.5) * step,
                    plot.bottom() - (value / max_value * plot.h as f64) as f32,
                )
            };
            for (series_index, series) in self.data.series.iter().enumerate() {
                if count == 0 {
                    break;
                }
                let color = series_color(series.color_index);
                let points: Vec<(f32, f32)> = self
                    .data
                    .columns
                    .iter()
                    .enumerate()
                    .map(|(index, column)| {
                        point(
                            column.values.get(series_index).copied().unwrap_or(0.0),
                            index,
                        )
                    })
                    .collect();
                // 面积：单调三次曲线（对齐旧版 recharts `type="monotone"`）闭合到底边后
                // 填充（透明度 0.16），再描 2px 实线。
                let (first_x, first_y) = points[0];
                let mut area = Path::new();
                area.move_to(first_x, plot.bottom());
                area.line_to(first_x, first_y);
                append_monotone(&mut area, &points);
                let (last_x, _) = points[count - 1];
                area.line_to(last_x, plot.bottom());
                area.close();
                frame.within(plot, |frame| {
                    frame.fill_path(&area, FillRule::NonZero, color.alpha(0.16), plot);
                });
                let mut line = Path::new();
                line.move_to(first_x, first_y);
                append_monotone(&mut line, &points);
                frame.within(plot, |frame| {
                    frame.stroke_path(&line, StrokeStyle::new(2.0), color, plot);
                });
            }
            if let Some(index) = self.hover {
                let center = plot.x + (index as f32 + 0.5) * step;
                // 虚线准线 + 各系列圆点。
                let dashes = [3.0, 3.0];
                let mut guide = Path::new();
                guide.move_to(center, plot.y);
                guide.line_to(center, plot.bottom());
                frame.stroke_path(
                    &guide,
                    StrokeStyle::new(1.0).dash(&dashes, 0.0),
                    colors.muted_foreground.alpha(0.5),
                    rect,
                );
                if let Some(column) = self.data.columns.get(index) {
                    for (series_index, series) in self.data.series.iter().enumerate() {
                        let value = column.values.get(series_index).copied().unwrap_or(0.0);
                        let (x, y) = point(value, index);
                        frame.rounded(
                            Rect::new(x - 3.5, y - 3.5, 7.0, 7.0),
                            3.5,
                            series_color(series.color_index),
                        );
                    }
                }
            }
            self.paint_x_labels(frame, rect, plot, &colors);
            if let Some(index) = self.hover {
                let center = plot.x + (index as f32 + 0.5) * step;
                self.paint_tooltip(frame, rect, (center, plot.y + 8.0), index, &colors);
            }
        });
    }

    /// 多列 tooltip：标题（桶标签）+ 数值降序的系列条目（每列至多 6 行）+
    /// 多系列时的合计行。
    fn paint_tooltip(
        &self,
        frame: &mut Frame<'_>,
        bounds: Rect,
        anchor: (f32, f32),
        column_index: usize,
        colors: &ChartColors,
    ) {
        let Some(column) = self.data.columns.get(column_index) else {
            return;
        };
        let mut entries: Vec<(usize, &str, f64)> = self
            .data
            .series
            .iter()
            .enumerate()
            .map(|(index, series)| {
                (
                    index,
                    series.name.as_str(),
                    column.values.get(index).copied().unwrap_or(0.0),
                )
            })
            .filter(|(_, _, value)| *value > 0.0)
            .collect();
        if entries.is_empty() {
            return;
        }
        entries.sort_by(|a, b| b.2.total_cmp(&a.2));
        let total: f64 = column.values.iter().sum();
        let text = Font::ui(10.5);
        let bold = text.weight(FontWeight::SEMIBOLD);
        let ascent = frame.metrics(text).ascent;
        let padding = 10.0;
        let line = 17.0;
        let dot = 8.0;
        let column_count = if entries.len() <= TOOLTIP_MAX_ROWS_PER_COLUMN {
            1
        } else {
            (entries.len().div_ceil(TOOLTIP_MAX_ROWS_PER_COLUMN)).min(3)
        };
        let rows_per_column = entries.len().div_ceil(column_count);
        let value_texts: Vec<String> = entries
            .iter()
            .map(|(_, _, value)| format_compact_number(*value, self.value_locale))
            .collect();
        let name_width = entries
            .iter()
            .map(|(_, name, _)| frame.measure(text, name))
            .fold(0.0_f32, f32::max)
            .max(frame.measure(bold, &column.label));
        let value_width = value_texts
            .iter()
            .map(|value| frame.measure(text, value))
            .fold(0.0_f32, f32::max);
        let total_text = format_compact_number(total, self.value_locale);
        let total_label = format!("{} {}", self.total_label, self.metric_label);
        let total_row_width =
            frame.measure(text, &total_label) + 20.0 + frame.measure(text, &total_text);
        let column_width = dot + 6.0 + name_width + 18.0 + value_width;
        let total_width = column_width * column_count as f32 + 14.0 * (column_count as f32 - 1.0);
        let show_total = self.data.series.len() > 1;
        let width = (padding * 2.0 + total_width.max(total_row_width)).max(120.0);
        let body_rows = rows_per_column;
        let mut height = padding * 2.0 + line * (1.0 + body_rows as f32);
        if show_total {
            height += line + 4.0;
        }
        let mut x = anchor.0 + 14.0;
        if x + width > bounds.right() {
            x = anchor.0 - 14.0 - width;
        }
        let x = x.clamp(
            bounds.x + 2.0,
            (bounds.right() - width - 2.0).max(bounds.x + 2.0),
        );
        let y = anchor.1.clamp(
            bounds.y + 2.0,
            (bounds.bottom() - height - 2.0).max(bounds.y + 2.0),
        );
        let box_rect = Rect::new(x, y, width, height);
        frame.within(bounds, |frame| {
            frame.rounded(box_rect, 8.0, colors.surface);
            frame.stroke_rounded(box_rect, 8.0, StrokeStyle::new(1.0), colors.border, bounds);
            frame.text(
                bold,
                (box_rect.x + padding, box_rect.y + padding + ascent),
                &column.label,
                colors.foreground,
                bounds,
            );
            for (entry_index, ((series_index, name, _), value_text)) in
                entries.iter().zip(value_texts.iter()).enumerate()
            {
                let col = entry_index / rows_per_column;
                let row = entry_index % rows_per_column;
                let col_x = box_rect.x + padding + col as f32 * (column_width + 14.0);
                let baseline = box_rect.y + padding + line * (1 + row) as f32 + ascent;
                let dot_color = series_color(*series_index);
                frame.rounded(
                    Rect::new(col_x, baseline - ascent + 3.0, dot, dot),
                    dot / 2.0,
                    dot_color,
                );
                frame.text(
                    text,
                    (col_x + dot + 6.0, baseline),
                    name,
                    colors.muted_foreground,
                    bounds,
                );
                let value_x = col_x + column_width - frame.measure(text, value_text);
                let _ = self.data.series.get(*series_index);
                frame.text(
                    text,
                    (value_x, baseline),
                    value_text,
                    colors.foreground,
                    bounds,
                );
            }
            if show_total {
                let baseline = box_rect.y + padding + line * (1 + body_rows) as f32 + 4.0 + ascent;
                let sep_y = baseline - ascent - 4.0;
                let mut sep = Path::new();
                sep.move_to(box_rect.x + padding, sep_y);
                sep.line_to(box_rect.right() - padding, sep_y);
                frame.stroke_path(&sep, StrokeStyle::new(1.0), colors.border, bounds);
                frame.text(
                    text,
                    (box_rect.x + padding, baseline),
                    &total_label,
                    colors.muted_foreground,
                    bounds,
                );
                let total_x = box_rect.right() - padding - frame.measure(text, &total_text);
                frame.text(
                    text,
                    (total_x, baseline),
                    &total_text,
                    colors.foreground,
                    bounds,
                );
            }
        });
    }
}

fn hit_column(rect: Rect, point: (f32, f32), count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let plot = plot(rect);
    if !plot.contains(point.0, point.1) {
        return None;
    }
    let index = ((point.0 - plot.x) / (plot.w / count as f32)) as usize;
    (index < count).then_some(index)
}

fn plot(rect: Rect) -> Rect {
    Rect::new(
        rect.x + PAD_L,
        rect.y + PAD_T,
        (rect.w - PAD_L - PAD_R).max(1.0),
        (rect.h - PAD_T - PAD_B).max(1.0),
    )
}

fn series_color(index: usize) -> Color {
    Color::hex(MODEL_PALETTE[index % MODEL_PALETTE.len()])
}

/// 单调三次插值的节点切线（Fritsch–Carlson 形式，对齐 d3 `curveMonotoneX`）：
/// 斜率同号时取相邻斜率与均值三者绝对值的最小值，异号或为零时置 0，避免过冲。
fn monotone_tangents(points: &[(f32, f32)]) -> Vec<f64> {
    let count = points.len();
    if count < 2 {
        return vec![0.0; count];
    }
    let slopes: Vec<f64> = points
        .windows(2)
        .map(|pair| {
            let dx = f64::from(pair[1].0 - pair[0].0);
            if dx.abs() < f64::EPSILON {
                0.0
            } else {
                f64::from(pair[1].1 - pair[0].1) / dx
            }
        })
        .collect();
    let mut tangents = vec![0.0; count];
    tangents[0] = slopes[0];
    tangents[count - 1] = slopes[count - 2];
    for index in 1..count - 1 {
        let previous = slopes[index - 1];
        let next = slopes[index];
        let average = (previous + next) * 0.5;
        let sign = |value: f64| {
            if value > 0.0 {
                1.0
            } else if value < 0.0 {
                -1.0
            } else {
                0.0
            }
        };
        tangents[index] =
            (sign(previous) + sign(next)) * previous.abs().min(next.abs()).min(0.5 * average.abs());
    }
    tangents
}

/// 从首点之后追加平滑的三次贝塞尔段（调用方先 `move_to`/`line_to` 到首点）。
fn append_monotone(path: &mut Path, points: &[(f32, f32)]) {
    if points.len() < 2 {
        return;
    }
    let tangents = monotone_tangents(points);
    for index in 0..points.len() - 1 {
        let (x0, y0) = points[index];
        let (x1, y1) = points[index + 1];
        let dx = (x1 - x0) / 3.0;
        let t0 = tangents[index] as f32;
        let t1 = tangents[index + 1] as f32;
        path.cubic_to(x0 + dx, y0 + dx * t0, x1 - dx, y1 - dx * t1, x1, y1);
    }
}

#[derive(Clone, Copy, Debug)]
struct ChartColors {
    surface: Color,
    border: Color,
    foreground: Color,
    muted_foreground: Color,
    accent: Color,
    grid: Color,
}

impl ChartColors {
    fn of(theme: &cpui::Theme) -> Self {
        Self {
            surface: theme.surface,
            border: theme.border,
            foreground: theme.foreground,
            muted_foreground: theme.muted_foreground,
            accent: theme.accent,
            grid: theme.border,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monotone_tangents_stay_flat_and_do_not_overshoot() {
        let flat = monotone_tangents(&[(0.0, 10.0), (10.0, 10.0), (20.0, 10.0)]);
        assert!(flat.iter().all(|tangent| tangent.abs() < 1e-9));
        let rising = monotone_tangents(&[(0.0, 30.0), (10.0, 20.0), (20.0, 0.0)]);
        assert!(
            rising
                .iter()
                .all(|tangent| *tangent <= 0.0 && tangent.is_finite())
        );
        let turning = monotone_tangents(&[(0.0, 0.0), (10.0, 10.0), (20.0, 0.0)]);
        assert_eq!(turning[1], 0.0, "峰顶切线为 0，曲线不过冲");
    }

    #[test]
    fn hit_column_maps_pointer_to_column_inside_plot() {
        let rect = Rect::new(0.0, 0.0, 120.0, 100.0);
        let plot = plot(rect);
        let step = plot.w / 4.0;
        assert_eq!(
            hit_column(rect, (plot.x + step * 0.5, plot.y + 10.0), 4),
            Some(0)
        );
        assert_eq!(
            hit_column(rect, (plot.x + step * 3.5, plot.y + 10.0), 4),
            Some(3)
        );
        assert!(hit_column(rect, (1.0, 1.0), 4).is_none());
        assert!(hit_column(rect, (plot.x + 10.0, plot.y + 10.0), 0).is_none());
    }

    #[test]
    fn content_change_bumps_revision_once() {
        let mut state = TrendChartState::default();
        let base = state.revision;
        let data = ChartData {
            series: vec![ChartSeries {
                name: "m1".to_owned(),
                color_index: 0,
            }],
            columns: vec![ChartColumn {
                label: "12/20".to_owned(),
                values: vec![10.0],
            }],
        };
        state.set_content(
            data.clone(),
            ChartKind::Area,
            NumberUnitLocale::ZhCn,
            "Token".to_owned(),
            "总计".to_owned(),
        );
        assert_eq!(state.revision, base + 1);
        // 相同内容不重绘。
        state.set_content(
            data,
            ChartKind::Area,
            NumberUnitLocale::ZhCn,
            "Token".to_owned(),
            "总计".to_owned(),
        );
        assert_eq!(state.revision, base + 1);
        // 切换形态重绘。
        state.set_content(
            ChartData::default(),
            ChartKind::Bar,
            NumberUnitLocale::ZhCn,
            "Token".to_owned(),
            "总计".to_owned(),
        );
        assert_eq!(state.revision, base + 2);
    }
}
