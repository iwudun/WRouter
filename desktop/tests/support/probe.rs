//! L3 配置保存内核用例的最小表单（仅测试用；P3 期间在 `features/config/probe.rs`，
//! P4 设置域接入真实配置编辑后移到测试夹具，不再进生产代码）。

use std::time::Duration;

use cpui::Ui;

use wrouter_desktop::features::config::ConfigPhase;
use wrouter_desktop::features::config::buffer::TextEditBuffer;
use wrouter_desktop::features::config::kernel::ConfigKernel;

/// 最小表单的本地状态（编辑缓冲等）。
#[derive(Debug, Default)]
pub struct ProbeState {
    pub name: TextEditBuffer,
}

impl ProbeState {
    pub fn new() -> Self {
        Self::default()
    }
}

/// 渲染最小表单，返回本帧是否点击了「Retry load」。
pub fn form(
    ui: &mut Ui<'_>,
    state: &mut ProbeState,
    kernel: &mut ConfigKernel,
    now: Duration,
) -> bool {
    let mut retry = false;
    let theme = ui.theme();
    let editable = kernel.can_edit();
    let saved_name = kernel
        .draft()
        .map(|config| config.preferred_provider.clone())
        .unwrap_or_default();
    state.name.sync(&saved_name);

    ui.column().w(360.0).p(16.0).gap(10.0).children(|ui| {
        ui.text("Config kernel probe").font_semibold();
        if !editable {
            match kernel.phase() {
                ConfigPhase::Loading => {
                    ui.row().gap(8.0).items_center().children(|ui| {
                        ui.spinner().size(14.0);
                        ui.text("Loading config…").muted();
                    });
                }
                ConfigPhase::Failed(message) => {
                    ui.alert(message.clone())
                        .danger()
                        .title("Config load failed");
                    if ui.button("Retry load").outline().small().clicked() {
                        retry = true;
                    }
                }
                ConfigPhase::Ready => {}
            }
        }

        let mut text = state.name.text.clone();
        let input = ui.field("Preferred provider").children(|ui| {
            ui.text_input(&mut text)
                .placeholder("Preferred provider")
                .disabled(!editable)
                .response()
        });
        if input.changed() {
            state.name.edit(text);
        }
        if (input.submitted() || input.lost_focus())
            && let Some(value) = state.name.take_commit()
        {
            kernel.edit_input(now, |config| config.preferred_provider = value);
        }

        let mut toggle = kernel
            .draft()
            .map(|config| config.launch_at_login)
            .unwrap_or(false);
        if ui
            .switch(&mut toggle, "Launch at login")
            .disabled(!editable)
            .changed()
        {
            kernel.edit_action(|config| config.launch_at_login = toggle);
        }

        if let Some(error) = kernel.error() {
            ui.alert(error.to_owned()).danger().title("Save failed");
        }
        let status = if kernel.has_in_flight_save() {
            "Saving…"
        } else if kernel.is_dirty() {
            "Unsaved changes"
        } else {
            "Saved"
        };
        ui.text(status)
            .text_size(11.0)
            .text_color(theme.muted_foreground);
    });
    retry
}
