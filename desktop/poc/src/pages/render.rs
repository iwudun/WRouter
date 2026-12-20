//! 验证项 7（闸门）：Windows 渲染质量。
//!
//! 两种压力：整窗每帧重绘的动画（每帧改动尽量多的像素），和万行列表的连续滚动。
//! 撕裂要靠眼睛看（0.4.1 在 Windows 上走 DXGI flip-model，0.4.0 是 GDI）；
//! 帧耗时、缩放比例、显示器信息摆在页面里。

use std::time::Instant;

use cpui::{Color, Rect, Sizing, Ui};

use crate::metrics::{Breakdown, Metrics};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Bars,
    ScrollList,
}

const MODES: [(Mode, &str); 2] = [(Mode::Bars, "整窗动画"), (Mode::ScrollList, "万行滚动")];
const BARS: usize = 240;
const ROWS: usize = 10_000;

pub struct Render {
    pub mode: Mode,
    pub auto: bool,
    pub started: Option<Instant>,
    scroll_y: f32,
    frame: u64,
    /// 测试用：外部指定滚动位置时每帧都写进去。
    forced: bool,
    pub last: Breakdown,
}

impl Default for Render {
    fn default() -> Self {
        Self::new()
    }
}

impl Render {
    pub fn new() -> Render {
        Render {
            mode: Mode::Bars,
            auto: false,
            started: None,
            scroll_y: 0.0,
            frame: 0,
            forced: false,
            last: Breakdown::default(),
        }
    }

    /// 测试用：把列表滚到 `y`，之后每帧都生效。
    pub fn scroll_to(&mut self, y: f32) {
        self.scroll_y = y;
        self.forced = true;
    }

    pub fn ui(&mut self, ui: &mut Ui<'_>, metrics: &Metrics, display: &str) {
        let theme = ui.theme();
        let (width, height) = ui.window_size();
        ui.column().fill().p(12.0).gap(8.0).children(|ui| {
            ui.row().gap(8.0).items_center().flex_wrap().children(|ui| {
                ui.text("渲染压力").font_semibold();
                if ui
                    .segmented(&mut self.mode)
                    .small()
                    .children(|ui| {
                        for (mode, label) in MODES {
                            ui.item(mode, label);
                        }
                    })
                {
                    self.scroll_y = 0.0;
                }
                if !self.auto && ui.button("连续滚动 5 秒").small().clicked() {
                    self.auto = true;
                    self.started = Some(Instant::now());
                    self.scroll_y = 0.0;
                }
                ui.text(format_args!(
                    "窗口 {width:.0}×{height:.0}　缩放 {:.0}%　{}",
                    ui.scale_factor() * 100.0,
                    display
                ))
                .muted();
            });
            self.last = metrics.recent(120);
            let stats = &self.last;
            ui.text(format_args!(
                "最近 {} 帧：界面线程工作 p50 {:.2} / p95 {:.2} / 最大 {:.2} ms；整帧 p95 {:.2} ms；超 16.7ms {} 帧，超 33.3ms {} 帧",
                stats.frames, stats.work.p50_ms, stats.work.p95_ms, stats.work.max_ms, stats.total.p95_ms, stats.total.over_16_ms, stats.total.over_33_ms
            ));
            match self.mode {
                Mode::Bars => {
                    // 整窗动画：每根柱子的高度、颜色每帧都变。
                    let start = Instant::now();
                    ui.canvas(Sizing::FILL, Sizing::FILL).paint(move |p| {
                        let (w, h) = p.size();
                        let t = start.elapsed().as_secs_f64();
                        p.rect(Rect::new(0.0, 0.0, w, h), Color::hex(0x101418));
                        p.opaque();
                        let bar = w / BARS as f32;
                        for i in 0..BARS {
                            let phase = i as f32 * 0.35;
                            let level = 0.5 + 0.45 * ((t * 2.2) as f32 + phase).sin() * ((t * 0.7) as f32 + phase * 0.5).cos();
                            let hue = i as f32 / BARS as f32;
                            let color = Color { r: 0.25 + 0.6 * hue, g: 0.55, b: 0.95 - 0.5 * hue, a: 1.0 };
                            let height = level * h * 0.85;
                            p.rounded(Rect::new(i as f32 * bar + 2.0, h - height, bar - 4.0, height), 3.0, color);
                        }
                        // 撕裂指示条：一条竖直的白条从左到右扫过，断了就是撕裂。
                        let x = ((t * 1.5) % 1.0) as f32 * w;
                        p.rect(Rect::new(x, 0.0, 6.0, h), Color::hex(0xffffff));
                    });
                    ui.request_repaint();
                }
                Mode::ScrollList => {
                    let stripe = theme.background.mix(theme.foreground, 0.035);
                    let accent = theme.accent;
                    let list = ui.list(ROWS).row_height(24.0).fill().show(move |ui, index| {
                        let background = if index % 2 == 1 { stripe } else { theme.background };
                        ui.row().fill().px(16.0).gap(12.0).bg(background).items_center().children(|ui| {
                            ui.text(index + 1).muted().w(60.0).text_align(cpui::Align::End);
                            if index % 50 == 0 {
                                ui.badge("重点").primary();
                            }
                            ui.text(format_args!("第 {} 行：模型聚合网关把多家供应商统一成同一种调用方式，只有可见行会被排版与绘制", index + 1))
                                .w_fill();
                            ui.text(format_args!("{} ms", 200 + index * 7 % 9000)).text_color(accent).w(80.0);
                            ui.text("2026-12-20").muted().mono().text_size(11.0).w(120.0);
                        });
                    });
                    // 匀速滚动，每 90 帧跳一大段（模拟滚轮）。
                    self.frame += 1;
                    if self.forced {
                        ui.set_scroll_offset(&list, self.scroll_y);
                    }
                    if self.auto {
                        self.scroll_y += if self.frame.is_multiple_of(90) { 600.0 } else { 4.0 };
                        ui.set_scroll_offset(&list, self.scroll_y);
                        ui.request_repaint();
                        if let Some(started) = self.started
                            && started.elapsed().as_secs_f64() >= 5.0
                        {
                            self.auto = false;
                            self.started = None;
                        }
                    }
                }
            }
        });
    }
}
