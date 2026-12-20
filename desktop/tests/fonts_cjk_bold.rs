//! 内嵌字体集（`FontSpec::Bytes`）的字重链验证（D6 / P0 字体拍板）。
//!
//! P0 的结论是「Semibold 必须与 Regular 同目录」——那是 `FontSpec::Path` 的行为。
//! 写成 `Bytes` 后，CPUI 在**已登记的内嵌字体**里找同族 600–800 档位，所以
//! 壳的 `FontSet::ui` 必须同时列出 MiSans Regular 与 Semibold。本用例用墨量
//! 证明 700 的汉字确实换了 Semibold 字形、拉丁走 Inter Variable。

use cpui::{App, FontWeight, Ui};
use cpui_test::{Harness, Setup};

use wrouter_desktop::ui::{fonts, theme};

const WEIGHTS: [(u16, FontWeight); 2] = [(400, FontWeight::NORMAL), (700, FontWeight::BOLD)];

struct Ladder;

impl App for Ladder {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        for (index, (_, weight)) in WEIGHTS.iter().enumerate() {
            let y = 10.0 + index as f32 * 40.0;
            ui.overlay(cpui::Place::At(10.0, y)).children(|ui| {
                ui.text("中文字重测试模型聚合网关")
                    .font_weight(*weight)
                    .text_size(24.0);
            });
            ui.overlay(cpui::Place::At(520.0, y)).children(|ui| {
                ui.text("Sphinx of black quartz")
                    .font_weight(*weight)
                    .text_size(24.0);
            });
        }
    }
}

/// 一行文字的墨量：与背景色（左上角像素）的差异之和。
fn ink(h: &Harness<Ladder>, x0: f32, x1: f32, row: usize) -> u64 {
    let snapshot = h.snapshot();
    let (x0, x1) = (x0 as u32, x1 as u32);
    let (y0, y1) = (
        (10.0 + row as f32 * 40.0) as u32,
        (10.0 + row as f32 * 40.0 + 30.0) as u32,
    );
    let corner = snapshot.pixels[0];
    let channel = |pixel: u32, shift: u32| ((pixel >> shift) & 0xff) as i64;
    let mut total = 0u64;
    for y in y0..y1.min(snapshot.height) {
        for x in x0..x1.min(snapshot.width) {
            let pixel = snapshot.pixels[(y * snapshot.width + x) as usize];
            let difference: i64 = (0..3)
                .map(|c| (channel(pixel, c * 8) - channel(corner, c * 8)).abs())
                .sum();
            total += difference as u64;
        }
    }
    total
}

#[test]
fn embedded_font_set_renders_bold_cjk_with_semibold_and_bold_latin_with_inter() {
    let (light, _) = theme::theme(false);
    let h = Harness::with(
        Setup::new()
            .size(1000.0, 120.0)
            .theme(light)
            .fonts(fonts::font_set()),
        Ladder,
    );
    let cjk_regular = ink(&h, 10.0, 500.0, 0);
    let cjk_bold = ink(&h, 10.0, 500.0, 1);
    let latin_regular = ink(&h, 520.0, 990.0, 0);
    let latin_bold = ink(&h, 520.0, 990.0, 1);
    let cjk_ratio = cjk_bold as f64 / cjk_regular.max(1) as f64;
    let latin_ratio = latin_bold as f64 / latin_regular.max(1) as f64;
    assert!(
        cjk_ratio > 1.2,
        "汉字 700 应明显粗于 400（MiSans Semibold 生效）：{cjk_regular} -> {cjk_bold}（×{cjk_ratio:.2}）"
    );
    assert!(
        latin_ratio > 1.2,
        "拉丁 700 应明显粗于 400（Inter Variable 生效）：{latin_regular} -> {latin_bold}（×{latin_ratio:.2}）"
    );
}
