//! 基础控件与控件截图基线（方案 §7.1）：全部控件预览页（亮 / 暗）+ 交互冒烟。

use cpui::{App, Ui};
use cpui_test::{Harness, Role, Setup};

use wrouter_desktop::ui::components::gallery::{GalleryState, gallery};
use wrouter_desktop::ui::{fonts, theme};

struct GalleryApp {
    state: GalleryState,
}

impl App for GalleryApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        gallery(ui, &mut self.state);
    }
}

fn gallery_harness(dark: bool) -> Harness<GalleryApp> {
    let (theme, _) = theme::theme(dark);
    Harness::with(
        Setup::new()
            .size(1280.0, 900.0)
            .theme(theme)
            .fonts(fonts::font_set()),
        GalleryApp {
            state: GalleryState::default(),
        },
    )
}

#[test]
fn controls_gallery_light_and_dark_match_baseline() {
    let light = gallery_harness(false);
    light.assert_snapshot("controls-light");
    let dark = gallery_harness(true);
    dark.assert_snapshot("controls-dark");
}

#[test]
fn basic_controls_react_to_input() {
    let mut h = gallery_harness(false);
    h.click(Role::Button, "Dialog");
    assert_eq!(h.all(Role::Dialog).len(), 1, "Dialog 打开");
    h.click(Role::Button, "Close");
    assert!(h.all(Role::Dialog).is_empty(), "Dialog 关闭");

    h.click(Role::Button, "Alert dialog");
    assert_eq!(h.all(Role::Dialog).len(), 1, "AlertDialog 打开");
    h.key(cpui::Key::Escape);
    h.frame();
    assert!(h.all(Role::Dialog).is_empty(), "Esc 关闭 AlertDialog");

    h.click(Role::CheckBox, "Checkbox");
    assert!(!h.app.state.checkbox, "Checkbox 切换");
    h.click(Role::Switch, "Switch");
    assert!(!h.app.state.switch, "Switch 切换");

    let overview = h.find(Role::Tab, "Overview");
    assert!(overview.is_some(), "Tabs 渲染可定位");
}
