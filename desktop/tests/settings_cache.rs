//! P4 缓存与回退页用例（L3，移植 `settings-cache.test.tsx` 2 项）。

mod support;

use cpui::accesskit::Toggled;
use cpui_test::{Harness, Role};
use serde_json::json;

use support::{client_for, harness, ready_state, shared_rpc};
use wrouter_desktop::app::DesktopApp;
use wrouter_desktop::client::management::ApiMethod;
use wrouter_desktop::features::shell::SettingsPage;
use wrouter_desktop::ui::i18n::Lang;

fn open_cache_page() -> (Harness<DesktopApp>, std::sync::Arc<support::FakeClient>) {
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client.clone()));
    h.app.ui_state.open_settings(SettingsPage::RoutingFallback);
    h.frame();
    (h, client)
}

#[test]
fn cache_page_shows_only_affinity_and_global_fallback() {
    let (h, _) = open_cache_page();
    let labels = support::labels(&h);
    for text in ["缓存亲和", "会话粘性", "前缀钉扎", "失败回退"] {
        assert!(
            labels.iter().any(|label| label == text),
            "缺 {text}，labels={labels:?}"
        );
    }
    assert!(
        h.find(Role::ComboBox, "全局失败回退").is_some(),
        "全局失败回退选择框（Field 标签名）"
    );
    assert!(
        !labels.iter().any(|label| label.contains("Token 压缩")),
        "已退役的压缩不展示"
    );
    assert!(
        !labels.iter().any(|label| label.contains("响应缓存")),
        "已退役的响应缓存不展示"
    );
}

#[test]
fn sticky_switch_writes_back_config_with_single_save() {
    let (mut h, client) = open_cache_page();
    assert_eq!(
        h.get(Role::Switch, "会话粘性").node.toggled(),
        Some(Toggled::False)
    );
    h.click(Role::Switch, "会话粘性");
    h.frame();

    assert_eq!(client.count(ApiMethod::SaveConfig), 1, "一次交互一个保存");
    let saved = h.app.state.config.saved().expect("配置已就绪");
    assert!(saved.savings.sticky.enabled, "粘性开关写回配置");
    assert!(!saved.savings.prefix_pin.enabled, "前缀钉扎保持不变");
    let payload = &client.args(ApiMethod::SaveConfig)[0][0];
    assert_eq!(payload["savings"]["sticky"]["enabled"], json!(true));
    assert_eq!(
        h.get(Role::Switch, "会话粘性").node.toggled(),
        Some(Toggled::True)
    );
    // 打开后展示粘性 TTL 数值输入。
    assert!(h.find(Role::TextInput, "粘性有效期(秒)").is_some());
}
