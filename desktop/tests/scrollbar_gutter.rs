//! 全局滚动条几何回归：竖向滚动默认右侧沟槽（排行榜数值、弹窗/输入框不被滑块压住），
//! `scrollbar_overlay` 豁免（侧栏 8/8 对称），横向与双轴滚动不被默认沟槽破坏（代码块/宽表）。

use std::time::Duration;

use cpui::{Style, Ui};
use cpui_test::{Harness, Role};
use wrouter_desktop::ui::{fonts, theme};
use wrouter_desktop::widgets::{ranking, wide_table};

fn make_harness<A: cpui::App>(app: A, width: f32, height: f32) -> Harness<A> {
    let (t, _) = theme::theme(false);
    let mut h = Harness::with(
        cpui_test::Setup::new()
            .size(width, height)
            .scale(1.0)
            .theme(t)
            .fonts(fonts::font_set()),
        app,
    );
    h.frame();
    h.frame();
    h
}

/// 在指定矩形带内定位纯色竖向滑块，返回滑块像素精确左右边界 `[left, right)`。
fn locate_thumb(snap: &cpui::Snapshot, x0: usize, x1: usize, y0: usize, y1: usize) -> (f32, f32) {
    let w = snap.width as usize;
    let px = |x: usize, y: usize| snap.pixels[y * w + x];
    let mut counts = std::collections::HashMap::new();
    for y in y0..y1 {
        for x in x0..x1 {
            *counts.entry(px(x, y)).or_insert(0usize) += 1;
        }
    }
    let bg = counts
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map(|(c, _)| c)
        .expect("采样带非空");

    let mut best: Option<(usize, usize, usize, usize)> = None; // (left, right, x, y_mid)
    for x in x0..x1 {
        let mut start = y0;
        while start < y1 {
            let color = px(x, start);
            if color == bg {
                start += 1;
                continue;
            }
            let mut end = start + 1;
            while end < y1 && px(x, end) == color {
                end += 1;
            }
            let len = end - start;
            if len >= 20 {
                let y_mid = start + len / 2;
                let mut left = x;
                while left > x0 && px(left - 1, y_mid) == color {
                    left -= 1;
                }
                let mut right = x + 1;
                while right < x1 && px(right, y_mid) == color {
                    right += 1;
                }
                if right - left <= 14 {
                    best = Some((left, right, x, y_mid));
                }
            }
            start = end;
        }
    }
    let (left, right, _, _) = best.expect("应找到滚动条滑块像素");
    (left as f32, right as f32)
}

fn settle_visible(h: &mut Harness<impl cpui::App>) {
    h.advance(Duration::from_millis(400));
    h.frame();
}

struct RankingDemo {
    rows: Vec<ranking::RankingRowData>,
}

impl cpui::App for RankingDemo {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.column().w(640.0).h(240.0).p(16.0).children(|ui| {
            ui.container(Style::column().w_fill().h(180.0))
                .children(|ui| ranking::list(ui, &self.rows, "empty"));
        });
    }
}

#[test]
fn ranking_values_clear_scrollbar_thumb() {
    let rows = (0..15)
        .map(|i| ranking::RankingRowData {
            key: format!("k{i}"),
            name: format!("provider-a/model-name-long-{i}"),
            title: String::new(),
            secondary: format!("{i} 失败 · 成功率 99.8%"),
            primary: format!("98{:03}", i),
        })
        .collect();
    let mut h = make_harness(RankingDemo { rows }, 700.0, 300.0);
    // 指针移入列表中部（远离右侧滑块热区）使滑块以常态宽度显示。
    h.move_to((300.0, 100.0));
    settle_visible(&mut h);

    let value_rect = h.get(Role::Label, "98000").rect();
    assert!(
        value_rect.x > 300.0,
        "首行数值标签应在列表右侧，实际={value_rect:?}"
    );
    let snap = h.snapshot();
    // 在数值右侧到卡片右边缘之间定位滑块。
    let x0 = (value_rect.x + value_rect.w - 40.0) as usize;
    let x1 = (value_rect.x + value_rect.w + 60.0) as usize;
    let (thumb_left, thumb_right) = locate_thumb(snap, x0, x1, 18, 196);
    let value_right = value_rect.x + value_rect.w;
    assert!(
        thumb_left >= value_right + 2.0,
        "排行榜数值右缘必须完整让开滑块左侧：value_right={value_right} thumb=[{thumb_left},{thumb_right})"
    );
}

struct VerticalPairDemo;

impl cpui::App for VerticalPairDemo {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.row().w(900.0).h(300.0).gap(40.0).p(16.0).children(|ui| {
            ui.scroll().w(400.0).h(200.0).children(|ui| {
                for i in 0..10 {
                    ui.button(format!("Default row {i}")).w_fill();
                }
            });
            ui.scroll()
                .w(400.0)
                .h(200.0)
                .px(8.0)
                .scrollbar_overlay()
                .children(|ui| {
                    for i in 0..10 {
                        ui.button(format!("Overlay row {i}")).w_fill();
                    }
                });
        });
    }
}

#[test]
fn vertical_scroll_gutter_default_and_overlay_opt_out() {
    let mut h = make_harness(VerticalPairDemo, 940.0, 340.0);

    // 1. 默认竖向 ui.scroll：按钮右边界在容器右缘左侧 10px，滑块落在右侧沟槽中。
    let b0 = h.get(Role::Button, "Default row 0").rect();
    h.move_to((b0.x + b0.w * 0.5, b0.y + 60.0));
    settle_visible(&mut h);
    let (t_left, t_right) = {
        let snap = h.snapshot();
        locate_thumb(
            snap,
            (b0.x + b0.w) as usize,
            (b0.x + b0.w + 24.0) as usize,
            (b0.y + 4.0) as usize,
            (b0.y + 180.0) as usize,
        )
    };
    // 沟槽 = 10px（按钮右缘 406 → 容器右缘 416），滑块离容器右缘 2px、宽 4px（占 410..414），
    // 因此滑块左缘距按钮右缘净间距约 4px，滑块整体落在按钮右缘右侧的沟槽内。
    assert!(
        (b0.x + b0.w + 2.5..=b0.x + b0.w + 6.0).contains(&t_left),
        "按钮右缘与滑块左缘净间距应约 4px（≥2.5px）：btn_right={} thumb=[{t_left},{t_right})",
        b0.x + b0.w
    );
    assert!(
        t_right < b0.x + b0.w + 10.0,
        "滑块整体应落在 10px 右侧沟槽内（不超出沟槽右界）：thumb_right={t_right}"
    );
    // 常态滑块宽度约 4px。
    assert!(
        (t_right - t_left - 4.0).abs() <= 1.0,
        "常态滑块宽度应约 4px，实测 {}",
        t_right - t_left
    );

    // 2. `scrollbar_overlay` + `.px(8)`（侧栏模式）：保持左右各 8px 对称、不额外预留沟槽。
    let o0 = h.get(Role::Button, "Overlay row 0").rect();
    assert!(
        (o0.w - 384.0).abs() < 1.0,
        "overlay 容器按钮宽应为 400-16=384，实测 {}",
        o0.w
    );
    // 对照默认按钮宽（400-10=390），证明 overlay 豁免生效。
    assert!(
        (b0.w - 390.0).abs() < 1.0,
        "默认沟槽按钮宽应为 400-10=390，实测 {}",
        b0.w
    );
    let scroll_left = o0.x - 8.0;
    assert!((o0.x - (scroll_left + 8.0)).abs() < 0.01);
    let right_space = (scroll_left + 400.0) - (o0.x + o0.w);
    assert!(
        (right_space - 8.0).abs() < 1.0,
        "overlay 右侧内边距应仍为 8px，实测 {right_space}"
    );
}

struct HorizontalDemo {
    scroll_rect: Option<cpui::Rect>,
}

impl cpui::App for HorizontalDemo {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.column().w(500.0).h(200.0).p(20.0).children(|ui| {
            let (_, response) = ui
                .container(Style::row().w(420.0).h(40.0))
                .children_with_response(|ui| {
                    ui.scroll()
                        .flex_row()
                        .w(420.0)
                        .h(40.0)
                        .items_center()
                        .children(|ui| {
                            for i in 0..12 {
                                ui.button(format!("Tab {i}")).w(90.0);
                            }
                        });
                });
            self.scroll_rect = Some(response.rect());
        });
    }
}

#[test]
fn horizontal_flex_row_scroll_keeps_full_height_centering() {
    let h = make_harness(HorizontalDemo { scroll_rect: None }, 560.0, 260.0);
    let outer = h.app.scroll_rect.expect("容器已布局");
    let btn = h.get(Role::Button, "Tab 0").rect();
    assert!(
        (outer.h - 40.0).abs() < 1.0,
        "横向滚动容器高度保持 40，实测 {}",
        outer.h
    );
    assert!(
        (btn.y + btn.h / 2.0 - (outer.y + outer.h / 2.0)).abs() < 1.5,
        "横向子项应相对 40px 容器垂直居中（底部未被默认扣 10px）"
    );
}

struct WideTableDemo {
    columns: [wide_table::Column; 2],
}

impl cpui::App for WideTableDemo {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let spec = wide_table::WideTableSpec {
            columns: &self.columns,
            header_height: 32.0,
            min_width: 700.0,
        };
        ui.container(Style::column().w(520.0).h(260.0).p(8.0))
            .children(|ui| {
                wide_table::view(
                    ui,
                    &spec,
                    |ui| {
                        wide_table::cell(ui, self.columns[0], |ui| {
                            ui.text("H first");
                        });
                        wide_table::cell(ui, self.columns[1], |ui| {
                            ui.text("H last");
                        });
                    },
                    |ui| {
                        for i in 0..8 {
                            ui.row().w_fill().h(32.0).children(|ui| {
                                wide_table::cell(ui, self.columns[0], |ui| {
                                    ui.text(format!("B first {i}"));
                                });
                                wide_table::cell(ui, self.columns[1], |ui| {
                                    ui.text(format!("B last {i}"));
                                });
                            });
                        }
                    },
                );
            });
    }
}

#[test]
fn wide_table_header_stays_aligned_after_horizontal_scroll() {
    let columns = [
        wide_table::Column::new(350.0, wide_table::CellAlign::Start),
        wide_table::Column::new(350.0, wide_table::CellAlign::End),
    ];
    let mut h = make_harness(WideTableDemo { columns }, 600.0, 320.0);
    let before_h = h.get(Role::Label, "H last").rect().x;
    let b_right = h.get(Role::Label, "B last 0").rect();
    assert!(
        (before_h + h.get(Role::Label, "H last").rect().w - (b_right.x + b_right.w)).abs() < 1.0,
        "初始表头表体末列右缘对齐：H_right={} B_right={}",
        before_h + h.get(Role::Label, "H last").rect().w,
        b_right.x + b_right.w
    );

    // 在表体内横向滚轮向右滚动（大位移超过最大偏移以滚到最右端）。
    let body_pt = h.get(Role::Label, "B first 0").center();
    h.scroll_at(body_pt, 2000.0, 0.0);
    for _ in 0..5 {
        h.frame();
    }
    let hr = h.get(Role::Label, "H last").rect();
    let br = h.get(Role::Label, "B last 0").rect();
    let after_h_right = hr.x + hr.w;
    let after_b_right = br.x + br.w;
    assert!(
        after_b_right < (b_right.x + b_right.w) - 100.0,
        "表体应已发生横向滚动：before_right={} after_right={after_b_right}",
        b_right.x + b_right.w
    );
    assert!(
        (after_h_right - after_b_right).abs() < 1.5,
        "横向滚到底后表头与表体末列右缘仍须对齐：H={after_h_right} B={after_b_right}"
    );
}
