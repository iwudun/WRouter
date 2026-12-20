//! 验证项 4：字重阶梯的实际渲染。拉丁走 Inter Variable；汉字在三种字体装配下各档字重是否真的变粗。

mod common;

use cpui::{App, FontWeight, Ui};
use cpui_test::Harness;
use wrouter_poc::theme::{self, FontMode};

const WEIGHTS: [(u16, FontWeight); 5] = [
    (400, FontWeight::NORMAL),
    (500, FontWeight::MEDIUM),
    (600, FontWeight::SEMIBOLD),
    (700, FontWeight::BOLD),
    (800, FontWeight(800)),
];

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

/// 一行文字的「墨量」：与背景色（左上角像素）的差异之和。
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
fn cjk_weight_ladder_in_each_font_mode() {
    let dir = std::env::var_os("WROUTER_POC_FONTS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    // P0 环境的字体在 WROUTER_POC_FONTS（或临时目录）；缺文件时跳过（与快照一致），
    // 不让 `cargo test` 在没有 P0 字体目录的机器/CI 上失败。
    if ![
        "InterVariable.ttf",
        "MiSans-Regular.ttf",
        "MiSans-Semibold.ttf",
    ]
    .iter()
    .all(|name| dir.join(name).is_file())
    {
        eprintln!("[fonts] 跳过：{} 下没有 P0 字体文件", dir.display());
        return;
    }
    // 同族更粗的档位是按「同目录、文件名同前缀、同字族」在磁盘上找的，不看它在不在字体集里：
    // 目录里放不放 Semibold 才是关键。各建一个目录对比。
    let root = std::env::temp_dir().join("wrouter-poc-font-dirs");
    let _ = std::fs::remove_dir_all(&root);
    let (without, with) = (root.join("regular-only"), root.join("with-semibold"));
    std::fs::create_dir_all(&without).unwrap();
    std::fs::create_dir_all(&with).unwrap();
    for name in ["InterVariable.ttf", "MiSans-Regular.ttf"] {
        std::fs::copy(dir.join(name), without.join(name)).unwrap();
        std::fs::copy(dir.join(name), with.join(name)).unwrap();
    }
    std::fs::copy(
        dir.join("MiSans-Semibold.ttf"),
        with.join("MiSans-Semibold.ttf"),
    )
    .unwrap();

    let ladder = |fonts: &std::path::Path| {
        let setup =
            common::setup(1000.0, 220.0, 1.0, false).fonts(theme::font_set(fonts, FontMode::Full));
        let h = Harness::with(setup, Ladder);
        let (mut cjk, mut latin) = (Vec::new(), Vec::new());
        for row in 0..WEIGHTS.len() {
            cjk.push(ink(&h, 10.0, 500.0, row));
            latin.push(ink(&h, 520.0, 990.0, row));
        }
        (cjk, latin)
    };
    let mut outputs = Vec::new();
    for (label, fonts) in [
        ("目录里只有 Regular", without.as_path()),
        ("目录里有 Regular + Semibold", with.as_path()),
    ] {
        let (cjk, latin) = ladder(fonts);
        let ratio = |v: &[u64]| v[3] as f64 / v[0].max(1) as f64;
        eprintln!(
            "[fonts] {label}: 汉字墨量 {cjk:?}（700/400 = {:.2}）；拉丁墨量 {latin:?}（700/400 = {:.2}）",
            ratio(&cjk),
            ratio(&latin)
        );
        outputs.push((label, cjk, latin));
    }
    let (_, regular_only, latin_a) = &outputs[0];
    let (_, with_semibold, latin_b) = &outputs[1];
    assert_ne!(
        regular_only, with_semibold,
        "目录里有 Semibold 时，粗体汉字应换用它的字形"
    );
    assert_eq!(
        latin_a, latin_b,
        "拉丁走 Inter Variable，不受 MiSans 文件影响"
    );
    let growth = |v: &[u64]| v[3] as f64 / v[0].max(1) as f64;
    assert!(
        growth(with_semibold) > 1.2 && growth(latin_b) > 1.2,
        "700 应明显粗于 400"
    );
}
