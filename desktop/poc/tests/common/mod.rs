//! 测试公用：与窗口程序同一套主题与字体，离屏绘制（同一光栅器，只是不经呈现）。

// 每个测试文件只用到其中几样。
#![allow(dead_code)]

use std::path::PathBuf;
use std::time::Duration;

use cpui::FontSet;
use cpui_test::Setup;
use wrouter_poc::pages::json_tree::{JsonTree, Size};
use wrouter_poc::theme::{self, FontMode};
use wrouter_poc::{Msg, Post};

/// 字体目录：读 `WROUTER_POC_FONTS`；没有就退回临时目录（找不到字体文件即系统字体）。
pub fn fonts() -> FontSet {
    let dir = std::env::var_os("WROUTER_POC_FONTS")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    theme::font_set(&dir, FontMode::Full)
}

/// 字体集里带上了 MiSans：快照断言的前提（汉字不落回系统字体）。
pub fn has_cjk_font() -> bool {
    fonts()
        .ui
        .iter()
        .any(|spec| matches!(spec, cpui::FontSpec::Path(path) if path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("MiSans"))))
}

/// `width` × `height` 逻辑像素、缩放 `scale` 的离屏窗口。
pub fn setup(width: f32, height: f32, scale: f32, dark: bool) -> Setup {
    Setup::new()
        .size(width, height)
        .scale(scale)
        .theme(theme::theme(dark).0)
        .fonts(fonts())
}

/// 加载好文档的 JSON 树。测试里自己当主线程：收下 `Msg::Json` 再喂回页面。
pub fn json_tree(size: Size) -> JsonTree {
    let (tx, rx) = std::sync::mpsc::channel();
    let mut tree = JsonTree::new();
    tree.post = Some(Post::new(tx, cpui::Waker::new(|| {})));
    tree.load(size);
    match rx.recv_timeout(Duration::from_secs(120)) {
        Ok(Msg::Json(loaded)) => tree.on_loaded(loaded),
        Ok(other) => panic!("意料之外的消息 {other:?}"),
        Err(error) => panic!("JSON 文档没在期限内生成：{error}"),
    }
    tree
}
