//! 八项验证各占一页。第 8 项（安装冒烟）不在窗口里，见 `packaging/`。

pub mod chart;
pub mod ime_font;
pub mod interact;
pub mod json_tree;
pub mod markdown;
pub mod render;
pub mod sse;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Chart,
    Markdown,
    JsonTree,
    ImeFont,
    Sse,
    Interact,
    Render,
}

/// 顺序即导航顺序：序号、页面、标题。
pub const PAGES: [(&str, Page, &str); 7] = [
    ("1", Page::Chart, "图表"),
    ("2", Page::Markdown, "Markdown"),
    ("3", Page::JsonTree, "JSON 树与过滤"),
    ("4", Page::ImeFont, "中文输入法、字体与主题"),
    ("5", Page::Sse, "SSE 与壳生命周期"),
    ("6", Page::Interact, "交互与布局"),
    ("7", Page::Render, "Windows 渲染质量"),
];
