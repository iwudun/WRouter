//! 快速开始页视觉基线（方案 §7.3）：亮 / 暗 × 中 / 英，外加紧凑布局与
//! 密钥 / 模型面板；基线图用 `CPUI_UPDATE_SNAPSHOTS=1` 录制。

mod support;

use cpui_test::Role;
use support::{app_with_recorder, harness_sized, ready_state};
use wrouter_desktop::ui::i18n::Lang;

fn snapshot(lang: Lang, dark: bool, width: f32, height: f32, name: &str) {
    let (app, _) = app_with_recorder(ready_state(lang));
    let h = harness_sized(app, width, height, dark);
    h.assert_snapshot(name);
}

#[test]
fn quickstart_light_dark_and_languages() {
    snapshot(Lang::Zh, false, 1280.0, 820.0, "quickstart-light-zh");
    snapshot(Lang::Zh, true, 1280.0, 820.0, "quickstart-dark-zh");
    snapshot(Lang::En, false, 1280.0, 820.0, "quickstart-light-en");
    snapshot(Lang::En, true, 1280.0, 820.0, "quickstart-dark-en");
}

#[test]
fn quickstart_compact_layout() {
    snapshot(Lang::Zh, false, 700.0, 820.0, "quickstart-compact-zh");
}

#[test]
fn quickstart_keys_and_models_panels() {
    let (app, _) = app_with_recorder(ready_state(Lang::Zh));
    let mut h = harness_sized(app, 1280.0, 820.0, false);
    h.click(Role::Tab, "2、获取路由密钥");
    h.assert_snapshot("quickstart-keys-zh");

    let (app, _) = app_with_recorder(ready_state(Lang::Zh));
    let mut h = harness_sized(app, 1280.0, 820.0, false);
    h.click(Role::Tab, "3、获取模型");
    h.assert_snapshot("quickstart-models-zh");
}
