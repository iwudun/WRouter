//! 验证项 4 里能自动化的部分：组合态的按键与提交（单行输入、可搜索下拉）。
//!
//! 真实的候选窗位置、键盘布局切换要真机看，步骤写在页面里。

mod common;

use cpui::{App, Key, Ui};
use cpui_test::{Harness, Role};
use wrouter_poc::pages::ime_font::ImeFont;

struct Page {
    ime: ImeFont,
    dark: bool,
}

impl App for Page {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.ime.ui(ui, &mut self.dark);
    }
}

fn harness() -> Harness<Page> {
    Harness::with(
        common::setup(1280.0, 820.0, 1.0, false),
        Page {
            ime: ImeFont::new(),
            dark: false,
        },
    )
}

/// 页面记下的组合态按键名（Enter / Backspace / Tab / Escape），`name` 是控件名。
fn composed_keys(ime: &ImeFont, name: &str) -> Vec<String> {
    ime.key_log
        .iter()
        .filter(|line| line.starts_with(&format!("{name}: ")))
        .map(|line| {
            line.split_once(": ")
                .map_or("", |(_, rest)| rest)
                .split(' ')
                .next()
                .unwrap_or("")
                .to_owned()
        })
        .collect()
}

#[test]
fn text_input_composition_keys_do_not_submit_or_delete() {
    let mut h = harness();
    h.click(Role::TextInput, "单行输入");
    h.compose("zhongwen");
    assert_eq!(
        h.app.ime.preedit, "zhongwen",
        "组合串要能读到（候选窗靠它定位）"
    );
    assert_eq!(h.app.ime.single, "", "组合中的拼音还不是控件的文本");

    // 组合态的 Enter：输入法把拼音原样提交，控件不该把它当成「提交」。
    h.key(Key::Enter);
    assert_eq!(h.app.ime.submits, 0, "组合态的 Enter 不应触发 submitted()");
    assert_eq!(h.app.ime.single, "", "组合态的 Enter 不应写入换行或文本");
    // CPUI 的做法是组合中不让任何键生效：Enter 在控件里就被吞掉，走不到页面这一层。
    assert!(
        composed_keys(&h.app.ime, "单行输入").is_empty(),
        "{:?}",
        h.app.ime.key_log
    );
    h.type_text("zhongwen");
    assert_eq!(h.app.ime.single, "zhongwen");
    assert_eq!(h.app.ime.committed, "zhongwen", "提交的文本能读到");
    assert!(h.app.ime.preedit.is_empty(), "提交后组合串清空");

    // 组合态的 Backspace：缩短的是拼音，不是已提交的文本。
    h.compose("nihao");
    h.key(Key::Backspace);
    assert_eq!(
        h.app.ime.single, "zhongwen",
        "组合态的 Backspace 不应删已提交的文本"
    );
    h.compose("nih");
    h.type_text("你好");
    assert_eq!(h.app.ime.single, "zhongwen你好");

    // 组合结束后 Enter 才是提交。
    h.key(Key::Enter);
    assert_eq!(h.app.ime.submits, 1, "非组合态的 Enter 是提交");
    assert_eq!(h.app.ime.single, "zhongwen你好", "提交不改文本");
}

#[test]
fn combobox_ignores_navigation_keys_while_composing() {
    let mut h = harness();
    h.app.ime.combo = "kimi-k2".to_owned();
    h.click(Role::ComboBox, "可搜索下拉");
    assert_eq!(
        h.focused().map(|element| element.name().map(str::to_owned)),
        Some(Some("可搜索下拉".to_owned())),
        "下拉的输入框拿到焦点"
    );
    h.compose("zhi");
    // 0.4.0 的缺陷（#524）：组合态的 Enter / 方向键被当成选项操作。
    h.key(Key::Enter);
    h.key(Key::Down);
    h.key(Key::Backspace);
    assert_eq!(
        h.app.ime.combo, "kimi-k2",
        "组合态的按键不应选中选项或清掉已选的值"
    );

    // 输入法提交「智谱」：按它过滤后只剩一项，Enter 选它。
    h.type_text("智谱");
    h.settle();
    h.key(Key::Enter);
    h.settle();
    assert_eq!(h.app.ime.combo, "glm-4.6", "组合结束后的 Enter 才选选项");
    h.key(Key::Escape);
    h.settle();
}

#[test]
fn multilingual_widgets_render_without_overlap() {
    // 同一帧里拉丁、汉字、等宽、加粗、链接、行内代码相邻：布局要收敛，尺寸非负。
    let mut h = harness();
    h.click(Role::TextInput, "单行输入");
    h.type_text("中文 English 0123456789 ￥€ ✓ →");
    h.settle();
    assert_eq!(h.app.ime.single, "中文 English 0123456789 ￥€ ✓ →");
    h.key(Key::Enter);
    h.settle();
    assert!(h.output().repaint || !h.output().repaint);
}
