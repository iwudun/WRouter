//! P4 导出数据入口（数据管理页）：RPC 取数 → 保存对话框（测试注入结果）→ 取消 / 成功 / 失败。

mod support;

use std::path::PathBuf;

use cpui_test::Role;

use support::{FakeClient, client_for, harness, has_label, ready_state, shared_rpc};
use wrouter_desktop::app::{DesktopApp, ExportDialogResult, ExportState};
use wrouter_desktop::client::error::ManagementError;
use wrouter_desktop::client::management::ApiMethod;
use wrouter_desktop::features::shell::SettingsPage;
use wrouter_desktop::ui::i18n::Lang;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "wrouter-settings-export-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn open_about(
    state: wrouter_desktop::app::AppState,
    client: std::sync::Arc<FakeClient>,
) -> cpui_test::Harness<DesktopApp> {
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.app.ui_state.open_settings(SettingsPage::Data);
    h.frame();
    h
}

#[test]
fn export_success_writes_payload_and_shows_path() {
    let dir = temp_dir("success");
    let out = dir.join("backup.json");
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = open_about(state, client.clone());

    h.click(Role::Button, "导出");
    h.frame();
    assert_eq!(h.app.state.export, ExportState::Choosing);
    assert_eq!(client.count(ApiMethod::ExportData), 1);
    assert!(
        h.find(Role::Button, "正在导出").is_some(),
        "取数阶段按钮显示正在导出"
    );

    h.app
        .complete_export(ExportDialogResult::Chosen(Some(out.clone())));
    h.frame();
    assert_eq!(
        h.app.state.export,
        ExportState::Written(out.display().to_string())
    );
    let text = std::fs::read_to_string(&out).expect("导出文件已写入");
    assert!(
        text.contains("\"schema\": \"wrouter-export\""),
        "text={text}"
    );
    assert!(
        has_label(&h, "已导出"),
        "成功后显示导出路径，labels={:?}",
        support::labels(&h)
    );
    assert!(has_label(&h, &out.display().to_string()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_cancel_clears_busy_state_without_success_or_error() {
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = open_about(state, client);

    h.click(Role::Button, "导出");
    h.frame();
    assert_eq!(h.app.state.export, ExportState::Choosing);
    h.app.complete_export(ExportDialogResult::Canceled);
    h.frame();
    assert_eq!(h.app.state.export, ExportState::Canceled);
    assert!(!has_label(&h, "已导出"), "取消不显示成功");
    assert!(
        h.find(Role::Button, "导出").is_some(),
        "取消后导出按钮恢复可用"
    );
    let alerts: Vec<String> = h
        .all(Role::Alert)
        .iter()
        .filter_map(|element| element.node.value().map(str::to_owned))
        .collect();
    assert!(alerts.is_empty(), "取消不是错误，alerts={alerts:?}");
}

#[test]
fn export_rpc_failure_shows_reason() {
    let state = ready_state(Lang::Zh);
    let rpc = shared_rpc(&state);
    let fallback = rpc.clone();
    let client = FakeClient::new(move |method, args| {
        if method == ApiMethod::ExportData {
            return Err(ManagementError::Rejected {
                method,
                reason: "boom export".to_owned(),
            });
        }
        fallback
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .handle(method, args)
    });
    let mut h = open_about(state, client);

    h.click(Role::Button, "导出");
    h.frame();
    assert_eq!(
        h.app.state.export,
        ExportState::Failed("boom export".to_owned())
    );
    assert!(
        has_label(&h, "boom export"),
        "导出失败显示原因，labels={:?}",
        support::labels(&h)
    );
    assert!(h.find(Role::Button, "导出").is_some());
}

#[test]
fn export_dialog_unavailable_error_is_localized() {
    let state = ready_state(Lang::En);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = open_about(state, client);

    h.click(Role::Button, "Export");
    h.frame();
    assert_eq!(h.app.state.export, ExportState::Choosing);
    h.app.complete_export(ExportDialogResult::Unavailable);
    h.frame();
    assert_eq!(
        h.app.state.export,
        ExportState::Failed("File dialog unavailable".to_owned())
    );
    assert!(
        has_label(&h, "File dialog unavailable"),
        "英文界面不混入中文错误，labels={:?}",
        support::labels(&h)
    );
}
