//! 验证项 1：图表。`ui.custom_area` + `App::paint` + `Frame::within` 复刻用量趋势：
//! 堆叠柱（仅顶层圆角）、面积、虚线网格、刻度抽稀、多列 tooltip、hover 命中。

use std::time::Instant;

use cpui::{Color, Corners, FillRule, Font, Frame, Path, Rect, Sizing, StrokeStyle, Theme, Ui};

use crate::theme::MODEL_PALETTE;

pub const TAG_BARS: u32 = 1;
pub const TAG_AREA: u32 = 2;

const DAYS: usize = 30;
const SERIES: [&str; 4] = ["claude-sonnet", "gpt-5", "deepseek-chat", "gemini-pro"];
const PAD_L: f32 = 46.0;
const PAD_R: f32 = 12.0;
const PAD_T: f32 = 12.0;
const PAD_B: f32 = 26.0;

#[derive(Clone, Copy)]
struct Colors {
    surface: Color,
    border: Color,
    foreground: Color,
    muted_foreground: Color,
    accent: Color,
    grid: Color,
}

impl Colors {
    fn of(theme: &Theme) -> Colors {
        Colors {
            surface: theme.surface,
            border: theme.border,
            foreground: theme.foreground,
            muted_foreground: theme.muted_foreground,
            accent: theme.accent,
            grid: theme.border,
        }
    }
}

pub struct Chart {
    /// 每天各模型的 Token 用量（百万）。
    data: Vec<[f32; 4]>,
    max_total: f32,
    hover: Option<usize>,
    area_hover: Option<usize>,
    rect: Rect,
    area_rect: Rect,
    revision: u64,
    colors: Colors,
    /// 自动场景：每帧改修订号，强制重绘。
    pub force_repaint: bool,
    /// 自动场景：指针在绘图区来回扫，每帧换一列（tooltip 跟着重画，图表最费的情形）。
    pub auto_sweep: bool,
    /// 测试用：状态行不显示耗时与次数（快照要逐像素稳定）。
    pub stable_text: bool,
    sweep_t: f32,
    pub paint_max_us: u128,
    pub paint_count: u64,
}

/// 确定性的伪随机数，免得为一个示例引入 rand。
fn day(i: usize) -> [f32; 4] {
    let mut state = (i as u64 + 7)
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    let mut noise = move || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (state >> 33) as f32 / u32::MAX as f32
    };
    let mut wave = |phase: f32, base: f32, amp: f32| {
        (base + amp * ((i as f32) * 0.21 + phase).sin() + amp * 0.6 * noise()).max(0.05)
    };
    [
        wave(0.0, 1.2, 0.6),
        wave(1.3, 0.9, 0.4),
        wave(2.1, 0.6, 0.3),
        wave(3.4, 0.35, 0.25),
    ]
}

fn plot(rect: Rect) -> Rect {
    Rect::new(
        rect.x + PAD_L,
        rect.y + PAD_T,
        rect.w - PAD_L - PAD_R,
        rect.h - PAD_T - PAD_B,
    )
}

/// 自动场景的指针位置：绘图区横向 `phase`、纵向居中；不在扫描时返回 `None`。
fn sweep(rect: Rect, phase: f32) -> Option<usize> {
    if phase.is_nan() {
        return None;
    }
    let plot = plot(rect);
    hit(rect, (plot.x + plot.w * phase, plot.y + plot.h * 0.5))
}

fn hit(rect: Rect, point: (f32, f32)) -> Option<usize> {
    let plot = plot(rect);
    if !plot.contains(point.0, point.1) {
        return None;
    }
    let index = ((point.0 - plot.x) / (plot.w / DAYS as f32)) as usize;
    (index < DAYS).then_some(index)
}

impl Default for Chart {
    fn default() -> Self {
        Self::new()
    }
}

impl Chart {
    pub fn new() -> Chart {
        let data: Vec<[f32; 4]> = (0..DAYS).map(day).collect();
        let max_total = data
            .iter()
            .map(|d| d.iter().sum::<f32>())
            .fold(0.0, f32::max)
            * 1.1;
        Chart {
            data,
            max_total,
            hover: None,
            area_hover: None,
            rect: Rect::default(),
            area_rect: Rect::default(),
            revision: 0,
            colors: Colors::of(&Theme::light()),
            force_repaint: false,
            auto_sweep: false,
            stable_text: false,
            sweep_t: 0.0,
            paint_max_us: 0,
            paint_count: 0,
        }
    }

    pub fn ui(&mut self, ui: &mut Ui<'_>) {
        self.colors = Colors::of(&ui.theme());
        let phase = if self.auto_sweep {
            self.sweep_t = (self.sweep_t + 1.0) % 1000.0;
            let t = (self.sweep_t * 0.045) % 2.0;
            if t < 1.0 { t } else { 2.0 - t }
        } else {
            f32::NAN
        };
        ui.scroll().fill().p(16.0).gap(16.0).children(|ui| {
            ui.text("用量趋势：按模型堆叠的柱状图（复刻 usage-stats-charts）")
                .font_semibold()
                .w_fill();
            ui.card().p(16.0).gap(12.0).children(|ui| {
                ui.row().gap(14.0).children(|ui| {
                    for (index, name) in SERIES.iter().enumerate() {
                        ui.row().gap(6.0).items_center().children(|ui| {
                            let color = Color::hex(MODEL_PALETTE[index]);
                            ui.canvas(10.0, 10.0).paint(move |p| {
                                p.rounded(Rect::new(0.0, 0.0, 10.0, 10.0), 2.0, color);
                            });
                            ui.text(*name).muted();
                        });
                    }
                });
                if self.force_repaint {
                    self.revision += 1;
                }
                let hover = sweep(self.rect, phase)
                    .or_else(|| ui.pointer().and_then(|point| hit(self.rect, point)));
                if hover != self.hover {
                    self.hover = hover;
                    self.revision += 1;
                }
                let response = ui
                    .custom_area(TAG_BARS, Sizing::FILL, 260.0)
                    .revision(self.revision)
                    .response();
                self.rect = response.rect();
            });
            ui.text("面积图：每日总用量").font_semibold().w_fill();
            ui.card().p(16.0).gap(12.0).children(|ui| {
                if self.force_repaint {
                    self.revision += 1;
                }
                let hover = sweep(self.area_rect, phase)
                    .or_else(|| ui.pointer().and_then(|point| hit(self.area_rect, point)));
                if hover != self.area_hover {
                    self.area_hover = hover;
                    self.revision += 1;
                }
                let response = ui
                    .custom_area(TAG_AREA, Sizing::FILL, 200.0)
                    .revision(self.revision)
                    .response();
                self.area_rect = response.rect();
            });
            if self.stable_text {
                ui.text("（快照模式：省略随机器波动的绘制计数）").muted();
            } else {
                ui.text(format_args!(
                    "绘制次数 {}，单次最大 {} µs；revision {}",
                    self.paint_count, self.paint_max_us, self.revision
                ))
                .muted();
            }
        });
        if self.force_repaint {
            ui.request_repaint();
        }
    }

    pub fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        let started = Instant::now();
        match tag {
            TAG_BARS => self.paint_bars(frame, rect),
            TAG_AREA => self.paint_area(frame, rect),
            _ => {}
        }
        self.paint_max_us = self.paint_max_us.max(started.elapsed().as_micros());
        self.paint_count += 1;
    }

    fn paint_bars(&mut self, frame: &mut Frame<'_>, rect: Rect) {
        let colors = self.colors;
        let label = Font::ui(10.0);
        let ascent = frame.metrics(label).ascent;
        let plot = plot(rect);
        let step = plot.w / DAYS as f32;
        let bar_width = (step - 8.0).max(6.0);
        frame.within(rect, |frame| {
            // hover 高亮先画，垫在网格与柱子下面。
            if let Some(index) = self.hover {
                let column = Rect::new(plot.x + index as f32 * step, plot.y, step, plot.h);
                frame.rect(column, colors.accent.alpha(0.08));
                let dashes = [3.0, 3.0];
                let mut guide = Path::new();
                let center = column.x + step / 2.0;
                guide.move_to(center, plot.y);
                guide.line_to(center, plot.bottom());
                frame.stroke_path(
                    &guide,
                    StrokeStyle::new(1.0).dash(&dashes, 0.0),
                    colors.muted_foreground,
                    rect,
                );
            }
            // 虚线网格 + 纵轴刻度（5 档）。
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
                let text = format!("{:.1}M", self.max_total * tick as f32 / 4.0);
                let width = frame.measure(label, &text);
                frame.text(
                    label,
                    (plot.x - 8.0 - width, y + ascent - 3.5),
                    &text,
                    colors.muted_foreground,
                    rect,
                );
            }
            // 堆叠柱：自下而上，只有最上面一段有圆角。
            for (index, day) in self.data.iter().enumerate() {
                let top = day.iter().rposition(|value| *value > 0.005);
                let mut y = plot.bottom();
                let x = plot.x + index as f32 * step + (step - bar_width) / 2.0;
                for (series, value) in day.iter().enumerate() {
                    let height = value / self.max_total * plot.h;
                    if *value <= 0.005 {
                        continue;
                    }
                    y -= height;
                    let segment = Rect::new(x, y, bar_width, height);
                    let color = Color::hex(MODEL_PALETTE[series]);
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
            // 横轴刻度：标签之间至少隔 44px，不够就抽稀。
            let thin = ((44.0 / step).ceil() as usize).max(1);
            for index in (0..DAYS).step_by(thin) {
                let text = format!("12/{:02}", index + 1);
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
            // 多列 tooltip：日期一行，每个模型一行（名称列右对齐数值列），末行合计。
            if let Some(index) = self.hover {
                let center = plot.x + (index as f32 + 0.5) * step;
                let mut rows: Vec<(String, String)> = self.data[index]
                    .iter()
                    .enumerate()
                    .map(|(series, value)| (SERIES[series].to_owned(), format!("{:.2}M", value)))
                    .collect();
                let total: f32 = self.data[index].iter().sum();
                rows.push(("合计".to_owned(), format!("{:.2}M", total)));
                tooltip(
                    frame,
                    rect,
                    (center, plot.y + 8.0),
                    &format!("12月{}日", index + 1),
                    &rows,
                    colors,
                );
            }
        });
    }

    fn paint_area(&mut self, frame: &mut Frame<'_>, rect: Rect) {
        let colors = self.colors;
        let label = Font::ui(10.0);
        let ascent = frame.metrics(label).ascent;
        let plot = plot(rect);
        let step = plot.w / DAYS as f32;
        let totals: Vec<f32> = self.data.iter().map(|day| day.iter().sum()).collect();
        let max = totals.iter().copied().fold(0.0, f32::max) * 1.1;
        let point = |index: usize| -> (f32, f32) {
            (
                plot.x + (index as f32 + 0.5) * step,
                plot.bottom() - totals[index] / max * plot.h,
            )
        };
        frame.within(rect, |frame| {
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
                let text = format!("{:.1}M", max * tick as f32 / 4.0);
                let width = frame.measure(label, &text);
                frame.text(
                    label,
                    (plot.x - 8.0 - width, y + ascent - 3.5),
                    &text,
                    colors.muted_foreground,
                    rect,
                );
            }
            // 面积：折线闭合到底边后填充，再描一条实线。
            let mut area = Path::new();
            area.move_to(point(0).0, plot.bottom());
            for index in 0..DAYS {
                let (x, y) = point(index);
                area.line_to(x, y);
            }
            area.line_to(point(DAYS - 1).0, plot.bottom());
            area.close();
            frame.within(plot, |frame| {
                frame.fill_path(&area, FillRule::NonZero, colors.accent.alpha(0.18), plot);
            });
            let mut line = Path::new();
            let (x, y) = point(0);
            line.move_to(x, y);
            for index in 1..DAYS {
                let (x, y) = point(index);
                line.line_to(x, y);
            }
            frame.within(plot, |frame| {
                frame.stroke_path(&line, StrokeStyle::new(1.5), colors.accent, plot);
            });
            let thin = ((44.0 / step).ceil() as usize).max(1);
            for index in (0..DAYS).step_by(thin) {
                let text = format!("12/{:02}", index + 1);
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
            if let Some(index) = self.area_hover {
                let (x, y) = point(index);
                frame.rounded(Rect::new(x - 4.0, y - 4.0, 8.0, 8.0), 4.0, colors.accent);
                frame.rounded(Rect::new(x - 1.5, y - 1.5, 3.0, 3.0), 1.5, colors.surface);
                tooltip(
                    frame,
                    rect,
                    (x, y - 8.0),
                    &format!("12月{}日", index + 1),
                    &[("总用量".to_owned(), format!("{:.2}M", totals[index]))],
                    colors,
                );
            }
        });
    }
}

/// 两列（名称 / 数值）的提示框：优先画在锚点右侧，放不下就翻到左侧。
fn tooltip(
    frame: &mut Frame<'_>,
    bounds: Rect,
    anchor: (f32, f32),
    title: &str,
    rows: &[(String, String)],
    colors: Colors,
) {
    let text = Font::ui(10.5);
    let ascent = frame.metrics(text).ascent;
    let name_width = rows
        .iter()
        .map(|(name, _)| frame.measure(text, name))
        .fold(0.0, f32::max);
    let value_width = rows
        .iter()
        .map(|(_, value)| frame.measure(text, value))
        .fold(0.0, f32::max);
    let title_width = frame.measure(text, title);
    let padding = 10.0;
    let gap = 28.0;
    let line = 17.0;
    let width = padding * 2.0 + name_width.max(title_width) + gap + value_width;
    let height = padding * 2.0 + line * (rows.len() + 1) as f32;
    let mut x = anchor.0 + 12.0;
    if x + width > bounds.right() {
        x = anchor.0 - 12.0 - width;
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
        frame.rounded(box_rect, 6.0, colors.surface);
        frame.stroke_rounded(box_rect, 6.0, StrokeStyle::new(1.0), colors.border, bounds);
        frame.text(
            Font::ui(10.5).weight(cpui::FontWeight::SEMIBOLD),
            (box_rect.x + padding, box_rect.y + padding + ascent),
            title,
            colors.foreground,
            bounds,
        );
        for (index, (name, value)) in rows.iter().enumerate() {
            let baseline = box_rect.y + padding + line * (index + 1) as f32 + ascent;
            let color = if index + 1 == rows.len() {
                colors.foreground
            } else {
                colors.muted_foreground
            };
            frame.text(text, (box_rect.x + padding, baseline), name, color, bounds);
            let value_x = box_rect.x + width - padding - value_width;
            frame.text(text, (value_x, baseline), value, colors.foreground, bounds);
        }
    });
}
