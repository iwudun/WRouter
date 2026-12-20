//! L3 cpui-test 冒烟（P1 验收）：最小状态窗口的启动态、排空态与异常退出弹窗。
//!
//! Harness 不调用 `App::update`，所以用 `DesktopApp::for_harness` 同步注入状态；
//! 字体用壳自己的内嵌字体集（Inter + MiSans，中文用例必须加载，见 §3.6）。

use cpui_test::{Harness, Role, Setup};

use wr_viewmodel::dto::{AppInfo, GatewayStatus, RuntimeControl};
use wrouter_desktop::app::{AppState, BackendPhase, ConnectionView, DesktopApp};
use wrouter_desktop::ui::i18n::Lang;
use wrouter_desktop::ui::{fonts, theme};

fn ready_state() -> AppState {
    let mut state = AppState::new("C:/logs".to_owned(), "C:/data".to_owned());
    state.lang = Lang::En;
    let generation = state.gateway.begin();
    state.gateway.apply(
        generation,
        Ok(GatewayStatus {
            name: "WRouter".to_owned(),
            version: "0.2.6".to_owned(),
            endpoint: "http://127.0.0.1:3460".to_owned(),
            state: "running".to_owned(),
            gateway_enabled: true,
            ..Default::default()
        }),
    );
    let generation = state.app_info.begin();
    state.app_info.apply(
        generation,
        Ok(AppInfo {
            name: "WRouter".to_owned(),
            version: "0.2.6".to_owned(),
            data_dir: "C:/data".to_owned(),
            config_dir: "C:/data/config".to_owned(),
            ..Default::default()
        }),
    );
    let generation = state.runtime_control.begin();
    state
        .runtime_control
        .apply(generation, Ok(RuntimeControl::default()));
    state
}

fn harness(app: DesktopApp) -> Harness<DesktopApp> {
    let (light, _) = theme::theme(false);
    Harness::with(
        Setup::new()
            .size(1280.0, 820.0)
            .theme(light)
            .fonts(fonts::font_set()),
        app,
    )
}

fn has_label(h: &Harness<DesktopApp>, needle: &str) -> bool {
    h.all(Role::Label)
        .iter()
        .any(|element| element.name().is_some_and(|name| name.contains(needle)))
}

#[test]
fn startup_view_shows_gateway_status_and_sse_activity() {
    let mut state = ready_state();
    state.connection = ConnectionView::Live;
    state.events_seen = 3;
    state.last_event = Some("gateway-status".to_owned());
    let h = harness(DesktopApp::for_harness(state));
    assert!(has_label(&h, "Gateway status: Running"), "应显示网关运行态");
    assert!(has_label(&h, "http://127.0.0.1:3460"), "应显示网关展示端点");
    assert!(has_label(&h, "SSE Live"), "应显示 SSE 实时状态");
    assert!(
        has_label(&h, "SSE events: 3 (gateway-status)"),
        "应显示 SSE 事件计数与最近事件"
    );
    assert!(has_label(&h, "C:/logs"), "应显示壳日志目录");
    assert!(has_label(&h, "C:/data"), "应显示数据目录");
    assert!(
        has_label(&h, "MiSans"),
        "应包含 MiSans 字体署名（许可条款 1）"
    );
}

#[test]
fn unreachable_view_shows_lost_backend_warning() {
    let mut state = ready_state();
    state.unreachable = true;
    let h = harness(DesktopApp::for_harness(state));
    let alerts = h.all(Role::Alert);
    assert!(
        alerts.iter().any(|alert| alert
            .name()
            .is_some_and(|name| name.contains("Backend not responding"))),
        "失联态应有后端失去响应提示（Role::Alert）"
    );
}

#[test]
fn draining_view_shows_stopping_state_and_spinner_frame() {
    let mut state = ready_state();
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
    let mut state = ready_state();
    state.backend_phase = BackendPhase::Exited;
    state.alert = Some("后端异常结束: boom".to_owned());
    let mut h = harness(DesktopApp::for_harness(state));
    let dialogs = h.all(Role::Dialog);
    assert_eq!(dialogs.len(), 1, "异常退出应弹出提示弹窗");
    assert_eq!(dialogs[0].name(), Some("Service stopped"));
    assert!(
        has_label(&h, "后端异常结束: boom"),
        "弹窗正文应包含退出原因"
    );
    let output = h.click(Role::Button, "Confirm");
    assert!(output.quit, "确认后应退出应用");
}

#[test]
fn chinese_language_uses_generated_text_keys() {
    let mut state = ready_state();
    state.lang = Lang::Zh;
    state.connection = ConnectionView::Live;
    let h = harness(DesktopApp::for_harness(state));
    assert!(
        has_label(&h, "网关状态: 运行中"),
        "中文界面应走 TextKey 文案"
    );
    assert!(has_label(&h, "网关地址: http://127.0.0.1:3460"));
}
