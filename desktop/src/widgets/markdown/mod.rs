//! Markdown 渲染（P9 方案 §13.1）：`pulldown-cmark` 解析为块级结构，再映射为
//! CPUI 控件（移植 P0 预研验证件 `poc/src/pages/markdown.rs`）。
//!
//! 口径：
//! - 标题 / 段落 / 链接 / 行内 code / 代码块 / 引用 / 列表 / 表格 / 图片 /
//!   hr 全部块级映射；
//! - 图片只显示替代文本（`[alt]`），不加载任何远程资源（旧版生产 CSP 也不放行）；
//! - 长尾不支持项（内联 HTML、脚注、公式）降级为原文文本，不丢内容；
//! - 代码块与表格横向滚动；解析只做一次（进派生缓存），渲染帧不重复解析。

use cpui::{FontWeight, RichTextUi, Style, Ui};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser as Md, Tag, TagEnd};

const MONO_ASCII_W: f32 = 7.0;
const MONO_WIDE_W: f32 = 12.2;
const TABLE_CELL_PAD: f32 = 20.0;
const TABLE_MIN_COL: f32 = 96.0;
const TABLE_MAX_COL: f32 = 320.0;

mod parse;
mod render;
#[cfg(test)]
mod tests;

use parse::*;
use render::*;

pub use render::view;

#[derive(Clone, Debug)]
enum Inline {
    Text(String),
    Code(String),
    Strong(Vec<Inline>),
    Emphasis(Vec<Inline>),
    Strike(Vec<Inline>),
    Link { text: String, url: String },
    Task(bool),
    Image { alt: String },
}

#[derive(Clone, Debug)]
enum Block {
    Heading(u8, Vec<Inline>),
    Para(Vec<Inline>),
    Code {
        info: String,
        text: String,
    },
    Quote(Vec<Block>),
    List {
        ordered: bool,
        items: Vec<Vec<Block>>,
    },
    Table {
        head: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
    Rule,
    /// 不支持的长尾块（HTML 块等）降级为原文展示。
    Raw(String),
}

/// 解析后的 Markdown 文档（可缓存，渲染只读）。
#[derive(Clone, Debug, Default)]
pub struct MarkdownDoc {
    blocks: Vec<Block>,
}

impl MarkdownDoc {
    pub fn parse(source: &str) -> Self {
        Self {
            blocks: parse(source),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// 渲染文档；返回本帧被点击的链接 URL（调用方负责白名单校验）。
    pub fn view(&self, ui: &mut Ui<'_>) -> Option<String> {
        let mut clicked = None;
        blocks_out(ui, &self.blocks, &mut clicked);
        clicked
    }
}
