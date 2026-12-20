//! P4 服务控制与停机 / 失联态用例（L3，移植 `service-control.test.tsx` 9 项，
//! 并按桌面语义改写：内嵌形态退出应用 = 关窗；失联全屏页；L13 文案回归）。

mod support;

use std::sync::Arc;

use cpui_test::{Harness, Role};
use serde_json::json;
use wr_viewmodel::dto::RuntimeControl;

use support::{
    FakeClient, app_with_recorder, client_for, harness, has_label, ready_state,
    set_runtime_control, shared_rpc,
};
use wrouter_desktop::app::{AppState, BackendPhase, DesktopApp};
use wrouter_desktop::client::error::ManagementError;
use wrouter_desktop::client::management::ApiMethod;
use wrouter_desktop::features::shell::SettingsPage;
use wrouter_desktop::ui::i18n::Lang;

fn systemd_control() -> RuntimeControl {
    RuntimeControl {
        ok: true,
        managed_by: "systemd".to_owned(),
        can_pause: true,
        can_exit: true,
        exit_action: "stopService".to_owned(),
        restart_hint: "systemctl --user start wrouter.service".to_owned(),
        gateway_state: "running".to_owned(),
        gateway_enabled: true,
        gateway_endpoint: "http://127.0.0.1:3460".to_owned(),
        gateway_bind_host: "127.0.0.1".to_owned(),
        management_endpoint: "http://127.0.0.1:3462".to_owned(),
        gateway_address_source: "config".to_owned(),
        ..Default::default()
    }
}

fn embedded_control() -> RuntimeControl {
    RuntimeControl {
        ok: true,
        managed_by: "embedded".to_owned(),
        can_pause: true,
        can_exit: false,
        exit_action: "exitApp".to_owned(),
        gateway_state: "running".to_owned(),
        gateway_enabled: true,
        gateway_endpoint: "http://127.0.0.1:3460".to_owned(),
        gateway_bind_host: "127.0.0.1".to_owned(),
        management_endpoint: "http://127.0.0.1:3462".to_owned(),
        gateway_address_source: "config".to_owned(),
        ..Default::default()
    }
}

fn state_with(control: RuntimeControl) -> AppState {
    let mut state = ready_state(Lang::Zh);
    set_runtime_control(&mut state, control);
    state
}

fn gateway_harness(state: AppState, client: Arc<FakeClient>) -> Harness<DesktopApp> {
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.app.ui_state.open_settings(SettingsPage::Gateway);
    h.frame();
    h
}

fn all_labels(h: &Harness<DesktopApp>) -> Vec<String> {
    support::labels(h)
}

#[test]
fn shows_gateway_status_gateway_and_management_addresses() {
    let state = state_with(systemd_control());
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let h = gateway_harness(state, client);

    assert!(has_label(&h, "服务控制"));
    assert!(has_label(&h, "运行中"), "网关状态");
    assert!(has_label(&h, "http://127.0.0.1:3460"), "网关地址");
    assert!(has_label(&h, "http://127.0.0.1:3462"), "管理面地址");
    assert!(has_label(&h, "已保存配置"), "地址来源");
    assert!(h.find(Role::Button, "暂停网关转发").is_some());
}

#[test]
fn paused_gateway_shows_resume_service_and_paused() {
    let mut control = systemd_control();
    control.gateway_enabled = false;
    control.gateway_state = "stopped".to_owned();
    let state = state_with(control);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let h = gateway_harness(state, client);

    assert!(has_label(&h, "已暂停"));
    assert!(h.find(Role::Button, "恢复网关转发").is_some());
    assert!(h.find(Role::Button, "暂停网关转发").is_none());
}

#[test]
fn click_pause_calls_set_gateway_enabled_false_and_refreshes() {
    let state = state_with(systemd_control());
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = gateway_harness(state, client.clone());

    h.click(Role::Button, "暂停网关转发");
    h.frame();
    assert_eq!(
        client.args(ApiMethod::SetGatewayEnabled),
        vec![vec![json!(false)]]
    );
    assert_eq!(client.count(ApiMethod::GetRuntimeControl), 1);
    assert_eq!(client.count(ApiMethod::GetGatewayStatus), 1);
    assert!(has_label(&h, "已暂停"), "刷新后状态变为已暂停");
    assert!(h.find(Role::Button, "恢复网关转发").is_some());
}

#[test]
fn systemd_managed_shows_stop_service_instead_of_exit_app() {
    let state = state_with(systemd_control());
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let h = gateway_harness(state, client);

    assert!(h.find(Role::Button, "停止服务").is_some());
    assert!(h.find(Role::Button, "退出应用").is_none());
}

#[test]
fn embedded_managed_shows_exit_app_instead_of_stop_service() {
    let state = state_with(embedded_control());
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let h = gateway_harness(state, client);

    assert!(h.find(Role::Button, "退出应用").is_some());
    assert!(h.find(Role::Button, "停止服务").is_none());
}

#[test]
fn embedded_exit_app_requires_confirm_then_requests_window_close() {
    let state = state_with(embedded_control());
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = gateway_harness(state, client.clone());

    h.click(Role::Button, "退出应用");
    // 未确认前不得调用后端 / 关窗。
    assert_eq!(h.all(Role::Dialog).len(), 1, "退出应用需二次确认弹窗");
    assert!(has_label(&h, "关闭窗口会同时停止后端服务。"));
    assert_eq!(client.count(ApiMethod::StopService), 0);

    let output = h.click(Role::Button, "确认");
    assert!(output.request_close, "内嵌形态确认退出 = 请求关闭窗口");
    assert_eq!(
        client.count(ApiMethod::StopService),
        0,
        "内嵌形态不得调用 stopService（后端随壳退出）"
    );
    assert!(!h.app.ui_state.settings.exit_confirm_open);
}

#[test]
fn stop_service_requires_confirm_and_enters_stopping_screen() {
    let state = state_with(systemd_control());
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = gateway_harness(state, client.clone());

    h.click(Role::Button, "停止服务");
    assert_eq!(h.all(Role::Dialog).len(), 1);
    assert!(has_label(&h, "systemctl --user start wrouter.service"));
    assert_eq!(client.count(ApiMethod::StopService), 0, "确认前不调用后端");

    h.click(Role::Button, "确认");
    assert_eq!(client.count(ApiMethod::StopService), 1);
    assert_eq!(
        h.app.state.backend_phase,
        BackendPhase::Draining,
        "受理后进入停机态（受理 ≠ 已退出）"
    );
    assert!(h.app.state.service_stopping);
    h.frame();
    assert!(has_label(&h, "正在停止服务"));
    assert!(
        has_label(&h, "停机请求已被受理,正在等待进程退出。"),
        "停机页说明文案"
    );
    assert!(
        h.find(Role::Button, "重新检测").is_none(),
        "正在停止阶段不提供重新检测"
    );
}

#[test]
fn stop_service_failure_shows_error_and_does_not_enter_stopping_state() {
    let state = state_with(systemd_control());
    let rpc = shared_rpc(&state);
    let fallback = rpc.clone();
    let client = FakeClient::new(move |method, args| {
        if method == ApiMethod::StopService {
            return Err(ManagementError::Rejected {
                method,
                reason: "boom".to_owned(),
            });
        }
        fallback
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .handle(method, args)
    });
    let mut h = gateway_harness(state, client);

    h.click(Role::Button, "停止服务");
    h.click(Role::Button, "确认");
    h.frame();
    assert!(
        has_label(&h, "boom"),
        "停止服务失败应提示原因（U5），labels={:?}",
        all_labels(&h)
    );
    assert_eq!(h.app.state.backend_phase, BackendPhase::Running);
    assert!(!h.app.state.service_stopping);
    assert!(!has_label(&h, "正在停止服务"), "失败不切停止态");
    assert_eq!(
        h.app.state.gateway_control.exit_error.as_deref(),
        Some("boom")
    );
}

#[test]
fn drain_timeout_shows_exit_failure_hint() {
    // U5：退出 / 停止服务后后端超时未退出，停止页给出可观测提示与日志目录。
    let mut state = ready_state(Lang::Zh);
    state.backend_phase = BackendPhase::Draining;
    state.drain_started = Some(std::time::Instant::now());
    state.drain_timed_out = true;
    let h = harness(DesktopApp::for_harness(state));
    assert!(
        has_label(
            &h,
            "后端未在预期时间内退出，可能仍在排空或已卡住。请查看日志目录。"
        ),
        "超时提示文案，labels={:?}",
        all_labels(&h)
    );
    assert!(has_label(&h, "C:/logs"), "超时提示带日志目录");
}

#[test]
fn draining_and_unreachable_use_desktop_copy_without_browser_hint() {
    // L13：桌面内嵌形态不再出现面向浏览器的停机页文案；失联是全屏页。
    let mut state = ready_state(Lang::Zh);
    state.backend_phase = BackendPhase::Draining;
    state.drain_started = Some(std::time::Instant::now());
    let h = harness(DesktopApp::for_harness(state));
    let draining_labels = all_labels(&h);
    assert!(
        draining_labels
            .iter()
            .any(|text| text.contains("正在停止服务"))
    );
    assert!(
        !draining_labels
            .iter()
            .any(|text| text.contains("浏览器") || text.to_lowercase().contains("browser")),
        "停机全屏态不得出现浏览器文案，labels={draining_labels:?}"
    );
    assert!(h.find(Role::Button, "重新检测").is_none());

    let mut state = ready_state(Lang::Zh);
    state.unreachable = true;
    let (app, _) = app_with_recorder(state);
    let h = harness(app);
    let unreachable_labels = all_labels(&h);
    assert!(
        unreachable_labels
            .iter()
            .any(|text| text.contains("后端失去响应")),
        "失联全屏页标题"
    );
    assert!(
        unreachable_labels
            .iter()
            .any(|text| text.contains("C:/logs"))
    );
    assert!(
        !unreachable_labels
            .iter()
            .any(|text| text.contains("浏览器") || text.to_lowercase().contains("browser")),
        "失联页不得出现浏览器文案，labels={unreachable_labels:?}"
    );
    assert!(h.find(Role::Button, "重新检测").is_some());
    assert!(h.find(Role::Button, "退出应用").is_some());
}
