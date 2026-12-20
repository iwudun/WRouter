//! 各页的离屏快照：同一光栅器画出来的样子（验证不了呈现、撕裂与真实输入法）。
//!
//! `CPUI_UPDATE_SNAPSHOTS=1` 记录基准图；没有 MiSans（`WROUTER_POC_FONTS`）时跳过。

mod common;

use cpui::{App, Frame, Key, Rect, Ui};
use cpui_test::{Harness, Role};
use wrouter_poc::metrics::Metrics;
use wrouter_poc::pages::chart::Chart;
use wrouter_poc::pages::ime_font::ImeFont;
use wrouter_poc::pages::interact::Interact;
use wrouter_poc::pages::json_tree::JsonTree;
use wrouter_poc::pages::json_tree::Size;
use wrouter_poc::pages::markdown::{Markdown, SAMPLE};
use wrouter_poc::pages::render::{Mode, Render};

fn record(h: &Harness<impl App>, name: &str) {
    if common::has_cjk_font() {
        h.assert_snapshot(name);
    } else {
        eprintln!("[snapshot] 没有 MiSans，跳过 {name}");
    }
}

struct ChartPage(pub Chart);

impl App for ChartPage {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.0.stable_text = true;
        self.0.ui(ui);
    }

    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        self.0.paint(tag, frame, rect);
    }
}

struct ImePage {
    ime: ImeFont,
    dark: bool,
}

impl App for ImePage {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.ime.ui(ui, &mut self.dark);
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
        self.0.stable_text = true;
        self.0.ui(ui);
    }
}

struct InteractPage(pub Interact);

impl App for InteractPage {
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
        self.page
            .ui(ui, &self.metrics, "NVIDIA GeForce RTX 4070 2560x1440@165Hz");
    }
}

#[test]
fn chart_light_and_dark() {
    // 指针停在柱状图中间一列上：悬停高亮与 tooltip。
    let mut h = Harness::with(
        common::setup(1280.0, 820.0, 1.0, false),
        ChartPage(Chart::new()),
    );
    h.move_to((600.0, 200.0));
    record(&h, "chart-light");
    let mut dark = Harness::with(
        common::setup(1280.0, 820.0, 1.0, true),
        ChartPage(Chart::new()),
    );
    dark.move_to((600.0, 200.0));
    record(&dark, "chart-dark");
}

#[test]
fn markdown_light_and_dark() {
    let h = Harness::with(
        common::setup(1280.0, 820.0, 1.0, false),
        MarkdownPage(Markdown::new(SAMPLE)),
    );
    record(&h, "markdown-light");
    let dark = Harness::with(
        common::setup(1280.0, 820.0, 1.0, true),
        MarkdownPage(Markdown::new(SAMPLE)),
    );
    record(&dark, "markdown-dark");
}

#[test]
fn ime_font_light_and_dark() {
    let mut h = Harness::with(
        common::setup(1280.0, 820.0, 1.0, false),
        ImePage {
            ime: ImeFont::new(),
            dark: false,
        },
    );
    h.click(Role::TextInput, "单行输入");
    h.type_text("模型聚合网关 English 0123");
    h.compose("zhongwen");
    record(&h, "ime-font-light");

    // 暗色：已提交一段中文，再滚到字重阶梯与富文本。
    let mut dark = Harness::with(
        common::setup(1280.0, 820.0, 1.0, true),
        ImePage {
            ime: ImeFont::new(),
            dark: true,
        },
    );
    dark.click(Role::TextInput, "单行输入");
    dark.type_text("模型聚合网关 English 0123");
    dark.key(Key::Escape);
    record(&dark, "ime-font-dark");
    dark.scroll_at((640.0, 500.0), 0.0, 520.0);
    record(&dark, "ime-font-dark-scrolled");
}

#[test]
fn json_tree_512k() {
    let mut h = Harness::with(
        common::setup(1280.0, 820.0, 1.0, false),
        JsonPage(common::json_tree(Size::K512)),
    );
    record(&h, "json-tree-light");
    h.app.0.scroll_to = Some(2400.0);
    h.frame();
    record(&h, "json-tree-scrolled");
}

#[test]
fn interact_page() {
    let h = Harness::with(
        common::setup(1280.0, 820.0, 1.0, false),
        InteractPage(Interact::new()),
    );
    record(&h, "interact-light");
}

#[test]
fn render_list() {
    let mut page = Render::new();
    page.mode = Mode::ScrollList;
    page.scroll_to(24.0 * 4321.0);
    let mut h = Harness::with(
        common::setup(1280.0, 820.0, 1.0, false),
        RenderPage {
            page,
            metrics: Metrics::default(),
        },
    );
    h.frame();
    record(&h, "render-list-light");
}
