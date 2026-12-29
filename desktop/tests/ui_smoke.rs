//! P3 应用框架的 cpui-test 冒烟：侧栏分章与设置模式、自绘标题栏三键、
//! 全局层（失联横幅 / 停机排空 / 后端异常退出弹窗 / 配置加载失败重试）、
//! 键盘快捷键与焦点链、中英文文案。

mod support;

use cpui::{Key, Shortcut};
use cpui_test::Role;

use support::{alert_value, harness, has_label, has_link, ready_state};
use wrouter_desktop::app::{BackendPhase, DesktopApp};
use wrouter_desktop::features::config::ConfigKernel;
use wrouter_desktop::features::shell::{Route, SettingsPage};
use wrouter_desktop::ui::i18n::Lang;

#[test]
fn shell_shows_sidebar_sections_and_quickstart() {
    let h = harness(DesktopApp::for_harness(ready_state(Lang::En)));
    for link in [
        "Quickstart",
        "Usage stats",
        "Model management",
        "Routing Keys",
        "Call Logs",
        "Manage",
    ] {
        assert!(has_link(&h, link), "侧栏应有导航项 {link}");
    }
    assert!(
        has_label(&h, "Local gateway address"),
        "快速开始应显示本地网关地址栏"
    );
    assert!(
        has_label(&h, "External gateway address"),
        "快速开始应显示外部网关地址栏"
    );
    assert!(
        has_label(&h, "http://127.0.0.1:3460"),
        "快速开始应显示展示端点，labels={:?}",
        support::labels(&h)
    );
    assert!(
        h.find(Role::Button, "Manage address").is_some(),
        "三步卡片应有管理地址按钮"
    );
    // 标题栏三键（纯图标按钮的 tooltip 即无障碍名）。
    assert!(h.find(Role::Button, "Minimize").is_some());
    assert!(h.find(Role::Button, "Maximize").is_some());
    assert!(h.find(Role::Button, "Close").is_some());
}

#[test]
fn title_bar_buttons_report_window_actions() {
    let mut h = harness(DesktopApp::for_harness(ready_state(Lang::En)));
    assert!(
        h.click(Role::Button, "Minimize").minimize_window,
        "最小化键应请求最小化窗口"
    );
    assert_eq!(
        h.click(Role::Button, "Maximize").window_maximized,
        Some(true),
        "最大化键应请求最大化窗口（.maximize_button 保留 Snap Layouts）"
    );
    assert!(
        h.click(Role::Button, "Close").request_close,
        "关闭键走 request_close（排空后再关）"
    );
}

#[test]
fn settings_mode_overrides_sidebar_and_back_returns_to_quickstart() {
    let mut h = harness(DesktopApp::for_harness(ready_state(Lang::En)));
    h.click(Role::Link, "Manage");
    assert_eq!(
        h.app.route(),
        &Route::Quickstart,
        "点击管理只打开面板，不直接导航"
    );
    assert!(
        h.find(Role::MenuItem, "Settings").is_some(),
        "管理面板包含完整设置入口"
    );
    h.click(Role::MenuItem, "Settings");
    assert_eq!(
        h.app.route(),
        &Route::Settings(SettingsPage::General),
        "设置默认进入常规页"
    );
    assert!(has_link(&h, "Back to app"), "设置模式顶部显示返回应用");
    assert!(!has_link(&h, "Quickstart"), "设置模式覆盖首页导航");
    assert!(!has_link(&h, "Manage"), "设置模式隐藏左下角管理入口");
    assert!(!has_label(&h, "127.0.0.1:3460"), "设置模式隐藏网关状态行");
    for page in [
        "General",
        "Gateway",
        "Network",
        "Routing & fallback",
        "Call Logs",
        "Data management",
        "About",
    ] {
        assert!(has_link(&h, page), "设置模式应列出子页 {page}");
    }
    assert!(
        !has_link(&h, "Cost display"),
        "费用展示已并入常规，不再单独出现在侧栏"
    );
    // 宽版侧栏：关于在列表最后（「关于」分组标题下），紧跟在数据管理之后而非钉在窗口底部。
    assert!(has_label(&h, "About"), "存在「关于」分组标题");
    let about_rect = h.get(Role::Link, "About").rect();
    let data_rect = h.get(Role::Link, "Data management").rect();
    let general_rect = h.get(Role::Link, "General").rect();
    assert!(about_rect.y > data_rect.y, "关于排在最后");
    assert!(
        about_rect.y - (data_rect.y + data_rect.h) < 40.0,
        "关于紧跟在分组列表末尾，不钉在窗口底部，gap={}",
        about_rect.y - (data_rect.y + data_rect.h)
    );
    assert!(general_rect.y < data_rect.y);
    h.click(Role::Link, "Data management");
    assert_eq!(h.app.route(), &Route::Settings(SettingsPage::Data));
    assert!(
        has_label(&h, "C:/data/config"),
        "数据管理页显示真实配置目录，labels={:?}",
        support::labels(&h)
    );
    assert!(
        !has_label(&h, "later phase"),
        "设置子页已接入，不再显示占位提示"
    );

    h.click(Role::Link, "Back to app");
    assert_eq!(
        h.app.route(),
        &Route::Quickstart,
        "返回应用回到最近首页视图"
    );
    assert!(has_link(&h, "Quickstart"));
    assert!(has_link(&h, "Manage"), "返回应用后恢复管理与网关状态区");
    assert!(!has_link(&h, "Back to app"));
}

#[test]
fn unreachable_shows_fullscreen_page_and_recheck_clears_state() {
    let mut state = ready_state(Lang::En);
    state.unreachable = true;
    let mut h = harness(DesktopApp::for_harness(state));
    assert!(
        has_label(&h, "Backend not responding"),
        "失联态应显示全屏「后端失去响应」页，labels={:?}",
        support::labels(&h)
    );
    assert!(
        has_label(&h, "No events received for 3 seconds"),
        "失联页应给出原因说明"
    );
    assert!(has_label(&h, "C:/logs"), "失联页应显示日志目录");
    assert!(h.find(Role::Button, "Exit app").is_some());
    h.click(Role::Button, "Re-check");
    assert!(!h.app.state.unreachable, "重新检测清除失联态");
    assert!(
        h.find(Role::Button, "Re-check").is_none(),
        "恢复后回到正常界面"
    );
}

#[test]
fn unreachable_exit_app_requests_window_close() {
    let mut state = ready_state(Lang::En);
    state.unreachable = true;
    let mut h = harness(DesktopApp::for_harness(state));
    let output = h.click(Role::Button, "Exit app");
    assert!(output.request_close, "失联页退出应用应请求关闭窗口");
}

#[test]
fn draining_view_shows_stopping_state_and_requests_repaint() {
    let mut state = ready_state(Lang::En);
    state.backend_phase = BackendPhase::Draining;
    let h = harness(DesktopApp::for_harness(state));
    assert!(
        has_label(&h, "Stopping service"),
        "关闭窗口排空期间应显示正在停止"
    );
    assert!(h.output().repaint, "排空期间应持续请求帧（转圈动画）");
}

#[test]
fn abnormal_backend_exit_shows_alert_dialog_and_confirm_quits() {
    let mut state = ready_state(Lang::En);
    state.backend_phase = BackendPhase::Exited;
    state.alert = Some("后端异常结束: boom".to_owned());
    let mut h = harness(DesktopApp::for_harness(state));
    let dialogs = h.all(Role::Dialog);
    assert_eq!(dialogs.len(), 1, "异常退出应弹出提示弹窗");
    assert_eq!(dialogs[0].name(), Some("Service stopped"));
    assert!(
        has_label(&h, "后端异常结束: boom"),
        "弹窗正文应包含退出原因，labels={:?}",
        support::labels(&h)
    );
    assert!(has_label(&h, "Log directory"), "弹窗正文应带日志目录");
    let output = h.click(Role::Button, "Confirm");
    assert!(output.quit, "确认后应退出应用");
}

#[test]
fn gateway_startup_error_banner_opens_gateway_settings() {
    let mut state = ready_state(Lang::En);
    let generation = state.gateway.begin();
    state.gateway.apply(
        generation,
        Ok(wr_viewmodel::dto::GatewayStatus {
            state: "error".to_owned(),
            last_error: Some("port already in use".to_owned()),
            gateway_enabled: true,
            ..Default::default()
        }),
    );
    let mut h = harness(DesktopApp::for_harness(state));
    let detail =
        alert_value(&h, "Service failed to start").expect("应显示网关启动失败横幅（Role::Alert）");
    assert!(
        detail.contains("port already in use"),
        "横幅正文应带启动失败原因，got {detail:?}"
    );
    h.click(Role::Button, "Server");
    assert_eq!(h.app.route(), &Route::Settings(SettingsPage::Gateway));
}

#[test]
fn config_load_failed_shows_retry_and_stays_read_only() {
    let mut state = ready_state(Lang::En);
    state.config = ConfigKernel::new();
    let generation = state.config.begin_load();
    state
        .config
        .apply_loaded(generation, Err("读取配置失败: boom".to_owned()));
    assert!(!state.config.can_edit(), "配置未加载：只读（S3）");
    let mut h = harness(DesktopApp::for_harness(state));
    let detail = alert_value(&h, "Failed to load configuration")
        .expect("应显示配置加载失败横幅（Role::Alert）");
    assert!(
        detail.contains("读取配置失败: boom"),
        "横幅正文应显示失败原因，got {detail:?}"
    );
    assert!(
        has_label(&h, "Failed to load configuration"),
        "快速开始面板提示配置不可用"
    );
    h.click(Role::Button, "Retry");
    assert!(
        matches!(
            h.app.state.config.phase(),
            wrouter_desktop::features::config::ConfigPhase::Loading
        ),
        "点击重试重新加载（未加载前仍不可编辑）"
    );
    assert!(!h.app.state.config.can_edit());
}

#[test]
fn chinese_language_uses_generated_text_keys() {
    let h = harness(DesktopApp::for_harness(ready_state(Lang::Zh)));
    assert!(has_link(&h, "快速开始"));
    assert!(has_link(&h, "路由密钥"));
    assert!(has_label(&h, "本地网关地址"), "中文界面应走 TextKey 文案");
    assert!(has_label(&h, "外部网关地址"));
    assert!(h.find(Role::Button, "管理地址").is_some());
    assert!(h.find(Role::Button, "最大化").is_some(), "窗口控制键随语言");
}

#[test]
fn keyboard_shortcuts_refresh_view_and_request_search_focus() {
    let mut h = harness(DesktopApp::for_harness(ready_state(Lang::En)));
    h.key(Key::F5);
    assert_eq!(h.app.ui_state.refresh_requests, 1, "F5 刷新当前视图");
    h.shortcut(Shortcut::command('r'));
    assert_eq!(h.app.ui_state.refresh_requests, 2, "Ctrl+R 同样刷新");
    h.shortcut(Shortcut::command('f'));
    assert!(
        h.app.ui_state.focus_search_requested,
        "Ctrl+F 发出聚焦搜索框请求"
    );
}

#[test]
fn tab_key_walks_the_focus_chain() {
    let mut h = harness(DesktopApp::for_harness(ready_state(Lang::En)));
    assert!(h.focused().is_none(), "初始无焦点");
    h.key(Key::Tab);
    assert!(h.focused().is_some(), "Tab 应聚焦第一个控件");
    let first = h
        .focused()
        .and_then(|element| element.name().map(str::to_owned));
    h.key(Key::Tab);
    let second = h
        .focused()
        .and_then(|element| element.name().map(str::to_owned));
    assert!(first.is_some() && second.is_some());
    assert_ne!(first, second, "Tab 链应前进到下一个控件");
}
