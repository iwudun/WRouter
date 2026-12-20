//! 浮层锚定的坐标规则：`response.rect()` 是窗口坐标；place 超出窗口时夹回窗口内
//! （文档行为「stays inside the window」）。锚点滚出视口后浮层不会被裁掉，只会挪到边上。

mod common;

use cpui::{App, Place, Ui};
use cpui_test::{Harness, Role};

struct Page {
    scroll_y: f32,
}

impl App for Page {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.column().fill().children(|ui| {
            let body = ui.scroll().h(300.0).w_fill().children_with_response(|ui| {
                ui.column().h(2000.0).children(|ui| {
                    ui.column().h(1200.0);
                    let anchor = ui.button("锚点").response();
                    ui.overlay_for(&anchor, Place::Below(anchor.rect()))
                        .children(|ui| {
                            ui.text("浮层内容");
                        });
                });
            });
            ui.set_scroll_offset(&body.1, self.scroll_y);
        });
    }
}

#[test]
fn overlay_follows_a_visible_anchor_and_clamps_offscreen_places() {
    let mut h = Harness::with(
        common::setup(400.0, 400.0, 1.0, false),
        Page { scroll_y: 0.0 },
    );
    let rects = |h: &Harness<Page>| {
        let anchor = h.get(Role::Button, "锚点").rect();
        let panel = h.get(Role::Label, "浮层内容").rect();
        (anchor, panel)
    };

    // 锚点在视口内：浮层贴在它下面。
    h.app.scroll_y = 1100.0;
    h.frame();
    h.settle();
    let (anchor, panel) = rects(&h);
    assert!((anchor.y - 100.0).abs() < 1.0, "锚点窗口坐标 {anchor:?}");
    assert!(
        panel.y >= anchor.y + anchor.h - 1.0 && panel.y + panel.h <= 400.0,
        "浮层 {panel:?} 应在锚点下方且不出窗"
    );

    // 锚点滚出视口下方：place 落在窗外，浮层夹回窗口底边，而不是消失或画到内容坐标上。
    h.app.scroll_y = 0.0;
    h.frame();
    h.settle();
    let (anchor, panel) = rects(&h);
    assert!(anchor.y >= 400.0, "锚点应在视口外（窗口坐标 {anchor:?}）");
    assert!(
        panel.y + panel.h <= 400.0,
        "浮层应夹回窗口内，实际 {panel:?}"
    );
}
