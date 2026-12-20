//! 验证项 7 的离屏部分：同一光栅器、不经呈现，量每帧的纯 CPU 成本（构建 + 布局 + 绘制）。
//!
//! `Harness::frame()` 的墙钟是一帧从界面重建到像素落位的时间，不含呈现与垂直同步等待，
//! 所以比窗口里的 `FrameTiming.paint`（含呈现等待）更接近真实的 CPU 占用。数字要用 `--release` 量。

mod common;

use std::time::{Duration, Instant};

use cpui::{App, Frame, Rect, Ui};
use cpui_test::Harness;
use wrouter_poc::metrics::{Metrics, Stat, Timings, breakdown_of};
use wrouter_poc::pages::chart::Chart;
use wrouter_poc::pages::json_tree::JsonTree;
use wrouter_poc::pages::json_tree::Size;
use wrouter_poc::pages::markdown::{Markdown, SAMPLE};
use wrouter_poc::pages::render::{Mode, Render};

/// 每个场景量的帧数，之前的 `WARMUP` 帧不计。
const FRAMES: usize = 240;
const WARMUP: usize = 20;

/// 方案里的两个预算点（§4）：每帧 ≤16ms、≤33ms。
const SETUPS: [(&str, f32, f32, f32, f64); 2] = [
    ("1280x820@100%", 1280.0, 820.0, 1.0, 16.0),
    ("2560x1440@150%", 2560.0, 1440.0, 1.5, 33.0),
];

struct ChartPage(pub Chart);

impl App for ChartPage {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.0.ui(ui);
    }

    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        self.0.paint(tag, frame, rect);
    }
}

struct MarkdownPage(pub Markdown);

impl App for MarkdownPage {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.0.ui(ui);
    }
}

struct JsonPage(pub JsonTree);

impl App for JsonPage {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.0.ui(ui);
    }
}

struct RenderPage {
    page: Render,
    metrics: Metrics,
}

impl App for RenderPage {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.page.ui(ui, &self.metrics, "display");
    }
}

/// 每帧先调 `step` 改页面状态，再计一帧的墙钟。
fn measure<P: App>(h: &mut Harness<P>, mut step: impl FnMut(&mut P, usize)) -> Stat {
    for i in 0..WARMUP {
        step(&mut h.app, i);
        h.frame();
    }
    let mut frames = Vec::with_capacity(FRAMES);
    for i in 0..FRAMES {
        step(&mut h.app, i);
        let started = Instant::now();
        h.frame();
        frames.push(Timings {
            input: Duration::ZERO,
            layout: Duration::ZERO,
            paint: Duration::ZERO,
            total: started.elapsed(),
        });
    }
    breakdown_of(&frames).total
}

/// 万行列表连续滚动：每帧跳到一个远处（可见行全部换掉，是最费的一档）。
fn list_scroll(width: f32, height: f32, scale: f32) -> Stat {
    let mut page = Render::new();
    page.mode = Mode::ScrollList;
    let mut h = Harness::with(
        common::setup(width, height, scale, false),
        RenderPage {
            page,
            metrics: Metrics::default(),
        },
    );
    measure(&mut h, |app, i| {
        app.page.scroll_to(24.0 * ((i * 7919) % 9900) as f32)
    })
}

/// 图表：指针每帧换一列，两张图都重画。
fn chart_hover(width: f32, height: f32, scale: f32) -> Stat {
    let mut chart = Chart::new();
    chart.auto_sweep = true;
    let mut h = Harness::with(common::setup(width, height, scale, false), ChartPage(chart));
    measure(&mut h, |_, _| {})
}

/// Markdown：每帧改一处文本（最近点中的链接），其余不动。
fn markdown_tweak(width: f32, height: f32, scale: f32) -> Stat {
    let mut h = Harness::with(
        common::setup(width, height, scale, false),
        MarkdownPage(Markdown::new(SAMPLE)),
    );
    measure(&mut h, |app, i| {
        app.0.last_link = Some(format!("https://example.com/{i}"))
    })
}

/// 4MB 文档全展开后滚动。
fn json_scroll(width: f32, height: f32, scale: f32) -> Stat {
    let mut tree = common::json_tree(Size::M4);
    tree.expand_all();
    let rows = tree.report()["rows"].clone();
    let mut h = Harness::with(common::setup(width, height, scale, false), JsonPage(tree));
    eprintln!("[cost] JSON 4MB 全展开（上限 2000 个容器）后 {rows} 行");
    measure(&mut h, |app, i| {
        app.0.scroll_to = Some(20.0 * ((i * 4909) % 12_000) as f32)
    })
}

#[test]
fn offscreen_frame_cost_at_two_budget_points() {
    type Scenario = (&'static str, fn(f32, f32, f32) -> Stat);
    let scenarios: [Scenario; 4] = [
        ("list-scroll-10k", list_scroll),
        ("chart-hover", chart_hover),
        ("markdown", markdown_tweak),
        ("json-4mb-scroll", json_scroll),
    ];
    let mut worst = 0.0f64;
    for (label, width, height, scale, budget) in SETUPS {
        for (name, scenario) in scenarios {
            let stat = scenario(width, height, scale);
            let ratio = stat.p95_ms / budget;
            eprintln!(
                "[cost] {label} {name}: p50 {:.2} / p95 {:.2} / max {:.2} ms（预算 {budget} ms，p95 占 {:.0}%）",
                stat.p50_ms,
                stat.p95_ms,
                stat.max_ms,
                ratio * 100.0
            );
            worst = worst.max(ratio);
        }
    }
    // 调试构建慢一个数量级，预算只在 release 下判。
    #[cfg(not(debug_assertions))]
    assert!(
        worst <= 1.0,
        "有场景的 p95 超出每帧预算：最高的占到 {}%",
        worst * 100.0
    );
}
