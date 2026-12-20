//! 验证项 6：拖拽排序进行中列表收缩（0.4.0 会 panic）。

mod common;

use cpui::{App, Ui};
use cpui_test::{Harness, Role};
use wrouter_poc::pages::interact::Interact;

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

fn ids(page: &Page) -> Vec<u32> {
    page.0.items.iter().map(|(id, _)| *id).collect()
}

/// 按下第 `index` 项并往下拖 `rows` 行：返回松开时的指针位置。
fn carry(h: &mut Harness<Page>, index: usize, rows: f32) -> (f32, f32) {
    let items = h.all(Role::ListItem);
    assert_eq!(items.len(), 8, "八项都在无障碍树里");
    let (x, y) = items[index].center();
    let row = items[1].center().1 - items[0].center().1;
    h.press_at((x, y));
    // 页面自带「按下 1.5 秒后移除末项」：测试自己控制收缩时机。
    h.app.0.cancel_shrink();
    let to = (x, y + row * rows);
    h.move_to(to);
    h.app.0.cancel_shrink();
    to
}

fn release(h: &mut Harness<Page>, at: (f32, f32)) {
    h.app.0.cancel_shrink();
    h.release_at(at);
    h.settle();
}

#[test]
fn dropping_moves_the_carried_item() {
    // 基线：不收缩时拖拽本身是对的。
    let mut h = harness();
    assert_eq!(ids(&h.app), [1, 2, 3, 4, 5, 6, 7, 8]);
    let at = carry(&mut h, 2, 2.5);
    release(&mut h, at);
    assert_eq!(ids(&h.app), [1, 2, 4, 5, 3, 6, 7, 8]);
    assert!(
        h.app.0.log.iter().any(|line| line == "拖拽排序：2 → 4"),
        "{:?}",
        h.app.0.log
    );
}

#[test]
fn another_item_can_be_removed_while_one_is_carried() {
    let mut h = harness();
    let at = carry(&mut h, 2, 2.5);
    let note = h.app.0.shrink();
    assert!(note.contains("供应商 H"), "{note}");
    h.frame();
    assert_eq!(ids(&h.app), [1, 2, 3, 4, 5, 6, 7]);
    release(&mut h, at);
    // 被拖的项按 id 认，落点按收缩后的列表算。
    assert_eq!(ids(&h.app), [1, 2, 4, 5, 3, 6, 7]);
}

#[test]
fn removing_the_carried_item_ends_the_carry() {
    let mut h = harness();
    let at = carry(&mut h, 2, 2.5);
    assert!(h.app.0.remove_id(3));
    h.frame();
    release(&mut h, at);
    assert_eq!(
        ids(&h.app),
        [1, 2, 4, 5, 6, 7, 8],
        "被拖的项没了：其余顺序不变"
    );
}

#[test]
fn target_slot_shrinks_below_the_drop_index() {
    // 拖到末尾（落点 7），再连删两项：落点要被夹到新的范围内。
    let mut h = harness();
    let at = carry(&mut h, 0, 9.0);
    h.app.0.shrink();
    h.app.0.shrink();
    h.frame();
    assert_eq!(h.app.0.items.len(), 6);
    release(&mut h, at);
    assert_eq!(ids(&h.app), [2, 3, 4, 5, 6, 1]);
}
