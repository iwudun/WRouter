//! 验证项 6：替换式二级弹窗与嵌套弹窗（两种声明顺序），结论回写决策点 D17。

mod common;

use cpui::{App, Key, Ui};
use cpui_test::{Harness, Role};
use wrouter_poc::pages::interact::{Interact, Step};

struct Page(Interact);

impl App for Page {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.0.ui(ui);
    }
}

fn harness() -> Harness<Page> {
    Harness::with(
        common::setup(1280.0, 820.0, 1.0, false),
        Page(Interact::new()),
    )
}

fn dialogs(h: &Harness<Page>) -> Vec<Option<String>> {
    h.all(Role::Dialog)
        .iter()
        .map(|dialog| dialog.name().map(str::to_owned))
        .collect()
}

fn noted(page: &Page, text: &str) -> bool {
    page.0.log.iter().any(|line| line == text)
}

fn record(h: &Harness<Page>, name: &str) {
    if common::has_cjk_font() {
        h.assert_snapshot(name);
    }
}

#[test]
fn replace_style_second_step_fits_the_single_modal_slot() {
    let mut h = harness();
    assert!(dialogs(&h).is_empty());
    h.click(Role::Button, "替换式二级弹窗");
    assert_eq!(dialogs(&h), [Some("删除供应商".to_owned())], "第一级打开");
    assert!(h.find(Role::Button, "继续，进入第二级").is_some());
    record(&h, "dialog-replace-step-1");

    h.click(Role::Button, "继续，进入第二级");
    assert!(h.app.0.replace_step == Step::Second);
    assert_eq!(
        dialogs(&h).len(),
        1,
        "第二级是同一个弹窗键：模态槽位只有一个"
    );
    assert!(
        h.find(Role::Button, "继续，进入第二级").is_none(),
        "第一级内容已被替换"
    );
    assert!(
        h.find(Role::TextInput, "名称确认").is_some(),
        "第二级的输入框可点可输"
    );

    // 名称不符：删除不可用。
    h.click(Role::Button, "删除");
    assert_eq!(dialogs(&h).len(), 1, "名称不符时删不了");
    assert!(h.app.0.replace_step == Step::Second);

    h.click(Role::TextInput, "名称确认");
    h.type_text("供应商 A");
    assert_eq!(h.app.0.confirm_name, "供应商 A");
    record(&h, "dialog-replace-step-2");
    h.click(Role::Button, "删除");
    assert!(dialogs(&h).is_empty(), "删除后弹窗关闭");
    assert!(noted(&h.app, "替换式二级弹窗：已删除"), "{:?}", h.app.0.log);

    // 返回：从第二级回到第一级。
    h.click(Role::Button, "替换式二级弹窗");
    h.click(Role::Button, "继续，进入第二级");
    h.click(Role::Button, "返回");
    assert!(h.app.0.replace_step == Step::First);
    assert!(h.find(Role::Button, "继续，进入第二级").is_some());

    // Esc 关闭并被获知。
    h.key(Key::Escape);
    h.settle();
    assert!(dialogs(&h).is_empty(), "Esc 关闭弹窗");
    assert!(
        noted(&h.app, "替换式弹窗被 Esc / 遮罩关闭"),
        "{:?}",
        h.app.0.log
    );
}

#[test]
fn nested_dialog_works_when_the_inner_is_declared_after_the_outer() {
    // 模态槽位只有一个，同时打开几个弹窗时「最后声明的」是活动模态：它在最上面、拿得到焦点和输入，
    // 其余的挡在下面不可交互。内层写在外层之后（比如外层的 children 里），就是正常的层叠。
    let mut h = harness();
    h.click(Role::Button, "嵌套：内层后声明");
    assert_eq!(dialogs(&h), [Some("外层弹窗".to_owned())]);
    record(&h, "dialog-nested-outer");

    h.click(Role::Button, "打开内层弹窗");
    assert_eq!(dialogs(&h), [Some("内层弹窗".to_owned())], "内层盖在外层上");
    assert!(
        h.find(Role::Button, "关闭外层").is_none(),
        "被盖住的外层不响应"
    );
    h.click(Role::TextInput, "内层输入");
    h.type_text("abc");
    assert_eq!(h.app.0.inner_text, "abc", "内层能拿到焦点、能输入");
    record(&h, "dialog-nested-inner");

    // Esc 先关最上面的：外层还在，并且又能操作了。
    h.key(Key::Escape);
    h.settle();
    assert_eq!(dialogs(&h), [Some("外层弹窗".to_owned())]);
    assert!(
        noted(&h.app, "内层弹窗被 Esc / 遮罩关闭"),
        "{:?}",
        h.app.0.log
    );
    h.click(Role::Button, "关闭外层");
    assert!(dialogs(&h).is_empty());
}

#[test]
fn nested_dialog_breaks_when_the_inner_is_declared_before_the_outer() {
    // 反过来声明就是坏的：外层占着槽位时内层打不开；外层被关掉后，之前没打开的内层才冒出来。
    // 这里把实测行为钉住：升级 CPUI 后若变了，要重新评估 D17。
    let mut h = harness();
    h.click(Role::Button, "嵌套：内层先声明");
    assert_eq!(dialogs(&h), [Some("外层弹窗".to_owned())]);
    h.click(Role::Button, "打开内层弹窗");
    assert_eq!(
        dialogs(&h),
        [Some("外层弹窗".to_owned())],
        "内层先于外层声明：打不开"
    );
    assert!(h.find(Role::TextInput, "内层输入").is_none());

    h.key(Key::Escape);
    h.settle();
    assert_eq!(
        dialogs(&h),
        [Some("内层弹窗".to_owned())],
        "外层关掉后内层才冒出来"
    );
    assert!(
        noted(&h.app, "外层弹窗被 Esc / 遮罩关闭"),
        "{:?}",
        h.app.0.log
    );
    h.key(Key::Escape);
    h.settle();
    assert!(dialogs(&h).is_empty());
}
