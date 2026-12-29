//! 设置八页信息架构与管理面板用例。

mod support;

use cpui_test::{Harness, Role};
use wr_viewmodel::config::normalize_config;
use wr_viewmodel::format::DisplayCurrency;

use support::{client_for, harness, has_label, ready_state, shared_rpc};
use wrouter_desktop::app::{AppState, DesktopApp};
use wrouter_desktop::features::config::ConfigKernel;
use wrouter_desktop::features::prefs::ThemePreference;
use wrouter_desktop::features::shell::{Route, SettingsPage};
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
fn gateway_page_carries_service_control_listen_address_and_ip_blacklist() {
    let h = open(SettingsPage::Gateway);
    assert!(
        exact_label(&h, "服务控制"),
        "labels={:?}",
        support::labels(&h)
    );
    assert!(exact_label(&h, "监听地址"));
    assert!(exact_label(&h, "IP 黑名单"));
    assert!(!exact_label(&h, "代理"));
    assert!(!exact_label(&h, "缓存亲和"));
    assert!(!exact_label(&h, "数据"));
    assert!(
        h.find(Role::Switch, "开机自启").is_none(),
        "开机自启已移到常规页"
    );
}

#[test]
fn network_page_carries_proxy_management() {
    let h = open(SettingsPage::Network);
    assert!(exact_label(&h, "代理"), "labels={:?}", support::labels(&h));
    assert!(exact_label(&h, "默认代理配置"));
    assert!(exact_label(&h, "自定义代理管理"));
    assert!(!exact_label(&h, "监听地址"));
    assert!(!exact_label(&h, "IP 黑名单"));
    assert!(!exact_label(&h, "缓存亲和"));
}

#[test]
fn routing_page_only_shows_affinity_and_fallback() {
    let h = open(SettingsPage::RoutingFallback);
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
fn call_logs_and_data_management_are_separate_pages() {
    let h = open(SettingsPage::CallLogs);
    assert!(exact_label(&h, "调用日志"));
    assert!(exact_label(&h, "捕获请求/响应正文"));
    assert!(!exact_label(&h, "导出数据"));
    assert!(!any_label_contains(&h, "配置目录"));

    let h = open(SettingsPage::Data);
    assert!(exact_label(&h, "数据"));
    assert!(exact_label(&h, "导出数据"));
    assert!(exact_label(&h, "数据目录"));
    assert!(exact_label(&h, "配置目录"));
    assert!(exact_label(&h, "日志目录"));
    assert!(has_label(&h, "C:/data/config"), "真实配置目录");
    assert!(has_label(&h, "C:/logs"), "真实日志目录");
}

#[test]
fn about_page_only_carries_app_info_and_font_attribution() {
    let h = open(SettingsPage::About);
    assert!(any_label_contains(&h, "多模型统一网关"));
    assert!(any_label_contains(&h, "界面字体"));
    assert!(!exact_label(&h, "数据"));
    assert!(!exact_label(&h, "导出数据"));
    assert!(!any_label_contains(&h, "C:/data/config"));
}

#[test]
fn general_page_carries_preferences_and_launch_at_login() {
    let h = open(SettingsPage::General);
    for text in ["主题", "语言", "Token 单位"] {
        assert!(
            exact_label(&h, text),
            "缺 {text}，labels={:?}",
            support::labels(&h)
        );
    }
    assert!(
        h.find(Role::Switch, "开机自启").is_some(),
        "开机自启归入常规页"
    );
    assert!(h.find(Role::ComboBox, "主题").is_some());
    assert!(h.find(Role::ComboBox, "语言").is_some());
    assert!(h.find(Role::ComboBox, "Token 单位").is_some());
    assert!(!exact_label(&h, "费用展示"));
    assert!(h.find(Role::ComboBox, "展示币种").is_none());
}

#[test]
fn cost_page_carries_currency_and_exchange_rate() {
    let h = open(SettingsPage::Cost);
    assert!(exact_label(&h, "费用展示"));
    assert!(h.find(Role::ComboBox, "展示币种").is_some());
    assert!(h.find(Role::TextInput, "美元兑人民币汇率").is_some());
    assert!(!exact_label(&h, "主题"));
}

#[test]
fn capture_bodies_off_hides_retention_days() {
    let mut state = ready_state(Lang::Zh);
    let mut config = support::sample_config();
    config.observability.call_logs = Some(true);
    config.observability.capture_bodies = Some(false);
    config.observability.body_retention_days = Some(7);
    state.config = ConfigKernel::ready(normalize_config(config));
    let h = open_with_state(state, SettingsPage::CallLogs);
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
    let h = open_with_state(state, SettingsPage::Cost);
    assert!(exact_label(&h, "费用展示"));
    assert!(!exact_label(&h, "美元兑人民币汇率"));
}

#[test]
fn manage_panel_quick_theme_applies_without_leaving_page() {
    let state = ready_state(Lang::En);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.click(Role::Link, "Manage");
    h.frame();
    assert!(h.find(Role::MenuItem, "Settings").is_some());
    assert!(h.find(Role::MenuItem, "Appearance & display").is_some());
    assert!(h.find(Role::MenuItem, "About WRouter").is_some());
    assert!(
        !has_label(&h, "Theme"),
        "顶层面板不再平铺快捷设置，保持紧凑"
    );
    h.click(Role::MenuItem, "Appearance & display");
    h.frame();
    for label in ["Theme", "Language", "Display currency", "Token units"] {
        assert!(has_label(&h, label), "二级面板应显示快捷项 {label}");
    }
    assert!(h.find(Role::RadioButton, "Dark").is_some());
    assert!(h.find(Role::RadioButton, "Chinese").is_some());
    assert!(h.find(Role::RadioButton, "CNY").is_some());
    assert!(h.find(Role::RadioButton, "万/亿").is_some());

    h.click(Role::RadioButton, "万/亿");
    h.frame();
    assert_eq!(
        h.app.state.prefs.number_units,
        wrouter_desktop::features::prefs::UnitPreference::Zh
    );
    assert!(
        h.find(Role::RadioButton, "Dark").is_some(),
        "修改 Token 单位后二级面板保持打开"
    );

    h.click(Role::RadioButton, "Dark");
    h.frame();
    assert_eq!(h.app.state.prefs.theme, ThemePreference::Dark);
    assert_eq!(h.app.route(), &Route::Quickstart, "快捷设置不触发导航");
    assert!(
        h.find(Role::RadioButton, "Dark").is_some(),
        "切换主题后二级面板保持打开"
    );
    assert!(
        h.find(Role::MenuItem, "Settings").is_some(),
        "顶层管理面板保持打开"
    );
}

#[test]
fn manage_panel_currency_updates_config_draft() {
    let state = ready_state(Lang::En);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.click(Role::Link, "Manage");
    h.frame();
    h.click(Role::MenuItem, "Appearance & display");
    h.frame();
    h.click(Role::RadioButton, "USD");
    h.frame();
    assert_eq!(
        h.app
            .state
            .config
            .draft()
            .expect("配置已就绪")
            .cost
            .display_currency,
        DisplayCurrency::Usd
    );
    assert!(
        h.find(Role::RadioButton, "CNY").is_some(),
        "切换展示币种后面板保持打开"
    );
}

#[test]
fn manage_panel_opens_settings_and_about() {
    let mut h = harness(DesktopApp::for_harness(ready_state(Lang::Zh)));
    h.click(Role::Link, "管理");
    h.frame();
    h.click(Role::MenuItem, "设置");
    h.frame();
    assert_eq!(
        h.app.route(),
        &Route::Settings(SettingsPage::General),
        "首次进入设置默认常规页"
    );
    assert!(
        h.find(Role::Link, "管理").is_none(),
        "设置模式隐藏左下角管理入口"
    );
    h.click(Role::Link, "返回应用");
    h.frame();
    assert_eq!(h.app.route(), &Route::Quickstart);
    h.click(Role::Link, "管理");
    h.frame();
    h.click(Role::MenuItem, "关于 WRouter");
    h.frame();
    assert_eq!(h.app.route(), &Route::Settings(SettingsPage::About));
    assert!(h.find(Role::Link, "管理").is_none(), "关于页同样不显示底栏");
}
