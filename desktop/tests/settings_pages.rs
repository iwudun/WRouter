//! P4 设置六页信息架构用例（L3，移植 `settings-pages.test.tsx` 7 项，
//! 其中日志与数据页 / 关于页按方案 §8.1 的新分工断言并登记偏差）。

mod support;

use cpui_test::{Harness, Role};
use wr_viewmodel::config::normalize_config;
use wr_viewmodel::format::DisplayCurrency;

use support::{client_for, harness, has_label, ready_state, shared_rpc};
use wrouter_desktop::app::{AppState, DesktopApp};
use wrouter_desktop::features::config::ConfigKernel;
use wrouter_desktop::features::shell::SettingsPage;
use wrouter_desktop::ui::i18n::Lang;

fn open(page: SettingsPage) -> Harness<DesktopApp> {
    let state = ready_state(Lang::Zh);
    open_with_state(state, page)
}

fn open_with_state(state: AppState, page: SettingsPage) -> Harness<DesktopApp> {
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.app.ui_state.open_settings(page);
    h.frame();
    h
}

fn exact_label(h: &Harness<DesktopApp>, text: &str) -> bool {
    support::labels(h).iter().any(|label| label == text)
}

fn any_label_contains(h: &Harness<DesktopApp>, needle: &str) -> bool {
    support::labels(h)
        .iter()
        .any(|label| label.contains(needle))
}

#[test]
fn gateway_page_carries_service_control_and_listen_address_only() {
    let h = open(SettingsPage::Gateway);
    assert!(
        exact_label(&h, "服务控制"),
        "labels={:?}",
        support::labels(&h)
    );
    assert!(exact_label(&h, "监听地址"));
    assert!(!exact_label(&h, "代理"));
    assert!(!exact_label(&h, "缓存亲和"));
    assert!(!exact_label(&h, "数据"));
    assert!(
        h.find(Role::Switch, "开机自启").is_some(),
        "桌面形态恒显示开机自启开关（L6）"
    );
}

#[test]
fn network_page_carries_proxy_management() {
    let h = open(SettingsPage::Network);
    assert!(exact_label(&h, "代理"), "labels={:?}", support::labels(&h));
    assert!(exact_label(&h, "默认代理配置"));
    assert!(exact_label(&h, "自定义代理管理"));
    assert!(!exact_label(&h, "监听地址"));
    assert!(!exact_label(&h, "缓存亲和"));
}

#[test]
fn cache_fallback_page_only_shows_affinity_and_fallback() {
    let h = open(SettingsPage::CacheFallback);
    for text in ["缓存亲和", "会话粘性", "前缀钉扎", "失败回退"] {
        assert!(
            exact_label(&h, text),
            "缺 {text}，labels={:?}",
            support::labels(&h)
        );
    }
    assert!(
        h.find(Role::ComboBox, "全局失败回退").is_some(),
        "全局失败回退选择框（Field 标签名）"
    );
    assert!(!any_label_contains(&h, "Token 压缩"), "已退役的压缩不展示");
    assert!(
        !any_label_contains(&h, "响应缓存"),
        "已退役的响应缓存不展示"
    );
}

#[test]
fn logs_data_page_carries_logging_and_about_carries_data_export() {
    let h = open(SettingsPage::LogsData);
    assert!(exact_label(&h, "调用日志"));
    assert!(exact_label(&h, "捕获请求/响应正文"));
    assert!(
        !exact_label(&h, "数据"),
        "数据与导出入口按 §8.1 调整到关于页"
    );
    assert!(!exact_label(&h, "导出数据"));
    assert!(!any_label_contains(&h, "配置数据库"));

    let h = open(SettingsPage::About);
    assert!(exact_label(&h, "数据"), "关于页承载目录信息");
    assert!(exact_label(&h, "导出数据"));
    assert!(exact_label(&h, "数据目录"));
    assert!(exact_label(&h, "配置目录"));
    assert!(exact_label(&h, "日志目录"));
    assert!(has_label(&h, "C:/data/config"), "真实配置目录（L6）");
    assert!(has_label(&h, "C:/logs"), "真实日志目录（L6）");
}

#[test]
fn interface_page_carries_theme_language_units_and_cost() {
    let h = open(SettingsPage::Interface);
    for text in ["主题", "语言", "Token 单位", "费用展示"] {
        assert!(
            exact_label(&h, text),
            "缺 {text}，labels={:?}",
            support::labels(&h)
        );
    }
    assert!(
        h.find(Role::ComboBox, "主题").is_some(),
        "主题下拉应有无障碍名"
    );
    assert!(h.find(Role::ComboBox, "语言").is_some());
    assert!(h.find(Role::ComboBox, "Token 单位").is_some());
}

#[test]
fn capture_bodies_off_hides_retention_days() {
    let mut state = ready_state(Lang::Zh);
    let mut config = support::sample_config();
    config.observability.call_logs = Some(true);
    config.observability.capture_bodies = Some(false);
    config.observability.body_retention_days = Some(7);
    state.config = ConfigKernel::ready(normalize_config(config));
    let h = open_with_state(state, SettingsPage::LogsData);
    assert!(exact_label(&h, "调用日志"));
    assert!(!exact_label(&h, "正文保留天数"));
}

#[test]
fn usd_display_hides_exchange_rate() {
    let mut state = ready_state(Lang::Zh);
    let mut config = support::sample_config();
    config.cost.display_currency = DisplayCurrency::Usd;
    config.cost.usd_cny_rate = 7.2;
    state.config = ConfigKernel::ready(normalize_config(config));
    let h = open_with_state(state, SettingsPage::Interface);
    assert!(exact_label(&h, "费用展示"));
    assert!(!exact_label(&h, "美元兑人民币汇率"));
}
