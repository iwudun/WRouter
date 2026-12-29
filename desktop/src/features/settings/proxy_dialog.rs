//! 代理预设的新增 / 编辑弹窗（含测试代理）与删除确认弹窗。

use cpui::Ui;
use wr_viewmodel::dto::config::ProxyPreset;
use wr_viewmodel::proxy_presets::parse_proxy_preset_target;

use crate::features::config::ConfigKernel;
use crate::features::settings::actions::SettingsAction;
use crate::features::settings::model::{
    delete_proxy_preset, gateway_port, normalize_proxy_draft, preset_address, proxy_draft_issue,
    proxy_issue_key, proxy_presets, proxy_reference_counts, save_proxy_preset,
};
use crate::features::settings::state::{PresetTestState, SettingsUiState};
use crate::features::settings::{SettingsContext, SettingsOutcome};
use crate::ui::components::dialog::close_dialog_button;
use crate::ui::components::dialog::{ConfirmDialogResult, confirm_dialog};
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

pub const EDIT_DIALOG_KEY: &str = "settings-proxy-edit";
pub const DELETE_DIALOG_KEY: &str = "settings-proxy-delete";

pub fn view(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    kernel: &mut ConfigKernel,
    ctx: &SettingsContext<'_>,
    outcome: &mut SettingsOutcome,
) {
    edit_dialog(ui, state, kernel, ctx, outcome);
    delete_dialog(ui, state, kernel, ctx);
}

fn edit_dialog(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    kernel: &mut ConfigKernel,
    ctx: &SettingsContext<'_>,
    outcome: &mut SettingsOutcome,
) {
    let Some(config) = kernel.draft().cloned() else {
        return;
    };
    let presets = proxy_presets(&config);
    let port_limit = gateway_port(&config);
    if state.proxy_draft.is_none() {
        return;
    }
    let lang = ctx.lang;
    let theme = ui.theme();
    let candidate_seq = state.next_test_seq.wrapping_add(1);
    let mut close = false;
    let mut save_request: Option<(ProxyPreset, bool)> = None;
    let mut test_request: Option<ProxyPreset> = None;
    let mut save_clicked = false;

    if let Some(draft) = state.proxy_draft.as_mut() {
        let title = if draft.is_new {
            t(lang, TextKey::AddProxy)
        } else {
            t(lang, TextKey::EditProxy)
        };
        ui.open_dialog(EDIT_DIALOG_KEY);
        let _ = ui
            .dialog(EDIT_DIALOG_KEY)
            .title(title.to_owned())
            .children(|ui| {
                close |= close_dialog_button(ui, lang);
                ui.field(t(lang, TextKey::ProxyName).to_owned())
                    .children(|ui| {
                        ui.text_input(&mut draft.name).placeholder("Clash");
                    });
                let columns = if ui.available_width() < 520.0 { 1 } else { 2 };
                ui.grid_cols(columns).w_fill().gap(12.0).children(|ui| {
                    ui.field(t(lang, TextKey::ProxyServer).to_owned())
                        .children(|ui| {
                            ui.text_input(&mut draft.server).placeholder("127.0.0.1");
                        });
                    ui.field(t(lang, TextKey::Port).to_owned()).children(|ui| {
                        ui.text_input(&mut draft.port_text)
                            .placeholder("7890")
                            .mono();
                    });
                    ui.field(t(lang, TextKey::Username).to_owned())
                        .children(|ui| {
                            ui.text_input(&mut draft.username)
                                .placeholder(t(lang, TextKey::Optional).to_owned());
                        });
                    ui.field(t(lang, TextKey::Password).to_owned())
                        .children(|ui| {
                            ui.text_input(&mut draft.password)
                                .password()
                                .revealable()
                                .placeholder(t(lang, TextKey::Optional).to_owned());
                        });
                });
                let preset_now = draft.to_preset();
                let issue_now = proxy_draft_issue(&preset_now, &presets, port_limit);
                if let Some(issue) = issue_now {
                    ui.row().gap(6.0).items_start().children(|ui| {
                        icons::draw(ui, "CircleAlert", 14.0, theme.danger);
                        ui.text(
                            proxy_issue_key(issue)
                                .map(|key| t(lang, key).to_owned())
                                .unwrap_or_else(|| issue.to_owned()),
                        )
                        .text_size(11.0)
                        .text_color(theme.danger);
                    });
                }
                test_summary(ui, lang, &draft.test);
                ui.row()
                    .w_fill()
                    .flex_wrap()
                    .gap(8.0)
                    .justify_end()
                    .children(|ui| {
                        let can_test =
                            !draft.test.busy && parse_proxy_preset_target(&preset_now).is_some();
                        let test_label = if draft.test.busy {
                            t(lang, TextKey::TestingProxy)
                        } else {
                            t(lang, TextKey::TestProxy)
                        };
                        if ui
                            .button(test_label)
                            .outline()
                            .disabled(!can_test)
                            .loading(draft.test.busy)
                            .clicked()
                            && can_test
                        {
                            draft.test = PresetTestState {
                                seq: candidate_seq,
                                preset_id: preset_now.id.clone(),
                                busy: true,
                                result: None,
                                error: None,
                            };
                            test_request = Some(preset_now.clone());
                        }
                        if ui.button(t(lang, TextKey::Cancel)).ghost().clicked() {
                            close = true;
                        }
                        let can_save = issue_now.is_none();
                        if ui
                            .button(t(lang, TextKey::Save))
                            .primary()
                            .disabled(!can_save)
                            .clicked()
                            && can_save
                            && let Some(normalized) = normalize_proxy_draft(&preset_now)
                        {
                            save_request = Some((normalized, draft.is_new));
                            save_clicked = true;
                            close = true;
                        }
                    });
            });
        let dismissed = ui.dialog_dismissed(EDIT_DIALOG_KEY);
        if dismissed {
            close = true;
        }
    }

    if let Some(preset) = test_request {
        state.next_test_seq = candidate_seq;
        outcome.actions.push(SettingsAction::TestProxyPreset {
            seq: candidate_seq,
            preset,
        });
    }
    if save_clicked && let Some((preset, is_new)) = save_request {
        kernel.edit_action(|config| save_proxy_preset(config, preset, is_new));
    }
    if close {
        state.proxy_draft = None;
        ui.close_dialog(EDIT_DIALOG_KEY);
    }
}

fn test_summary(ui: &mut Ui<'_>, lang: Lang, test: &PresetTestState) {
    let theme = ui.theme();
    if test.busy {
        ui.row().gap(6.0).items_center().children(|ui| {
            ui.spinner().size(14.0);
            ui.text(t(lang, TextKey::TestingProxy).to_owned())
                .text_size(11.0)
                .text_color(theme.muted_foreground);
        });
        return;
    }
    if let Some(error) = test.error.as_deref() {
        ui.text(error.to_owned())
            .text_size(11.0)
            .text_color(theme.danger);
        return;
    }
    let Some(result) = test.result.as_ref() else {
        return;
    };
    ui.column().w_fill().min_w(0.0).gap(4.0).children(|ui| {
        ui.row().gap(4.0).flex_wrap().children(|ui| {
            ui.text(if result.ok {
                t(lang, TextKey::ProxyIsReachable)
            } else {
                t(lang, TextKey::ProxyTestFailed)
            })
            .text_size(11.0)
            .font_medium()
            .text_color(if result.ok {
                theme.foreground
            } else {
                theme.danger
            });
            if !result.proxy.trim().is_empty() {
                ui.text(format!("· {}", result.proxy))
                    .text_size(11.0)
                    .text_color(theme.muted_foreground);
            }
        });
        for target in &result.targets {
            ui.row()
                .w_fill()
                .min_w(0.0)
                .gap(8.0)
                .items_center()
                .children(|ui| {
                    ui.text(target.url.clone())
                        .text_size(11.0)
                        .text_color(theme.muted_foreground)
                        .truncate()
                        .w_fill()
                        .tooltip(target.url.clone());
                    if target.ok {
                        ui.text(format!("{:.0} ms", target.latency_ms.unwrap_or(0.0)))
                            .text_size(11.0)
                            .text_color(theme.muted_foreground);
                    } else {
                        let error = target
                            .error
                            .clone()
                            .filter(|text| !text.trim().is_empty())
                            .unwrap_or_else(|| t(lang, TextKey::ProxyTestFailed).to_owned());
                        ui.text(error.clone())
                            .text_size(11.0)
                            .text_color(theme.danger)
                            .truncate()
                            .tooltip(error);
                    }
                });
        }
    });
}

fn delete_dialog(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    kernel: &mut ConfigKernel,
    ctx: &SettingsContext<'_>,
) {
    let Some(id) = state.proxy_pending_delete.clone() else {
        return;
    };
    let Some(config) = kernel.draft().cloned() else {
        state.proxy_pending_delete = None;
        return;
    };
    let presets = proxy_presets(&config);
    let Some(preset) = presets.iter().find(|preset| preset.id == id).cloned() else {
        state.proxy_pending_delete = None;
        return;
    };
    let lang = ctx.lang;
    let count = proxy_reference_counts(&config.providers)
        .get(&id)
        .copied()
        .unwrap_or(0);
    let mut description = format!(
        "{}\n{}: {}",
        preset.name,
        t(lang, TextKey::ProxyServer),
        preset_address(&preset)
    );
    if count > 0 {
        description.push_str(&format!(
            "\n{count} {} — {}",
            t(lang, TextKey::Providers),
            t(
                lang,
                TextKey::ProvidersUsingThisProxyWillFallBackToTheGlobalDefault
            )
        ));
    }
    match confirm_dialog(
        ui,
        lang,
        DELETE_DIALOG_KEY,
        t(lang, TextKey::DeleteThisProxy).to_owned(),
        description,
        t(lang, TextKey::Cancel).to_owned(),
        t(lang, TextKey::Delete).to_owned(),
        true,
    ) {
        ConfirmDialogResult::Confirmed => {
            kernel.edit_action(|config| delete_proxy_preset(config, &id));
            if state
                .proxy_draft
                .as_ref()
                .is_some_and(|draft| draft.id == id)
            {
                state.proxy_draft = None;
            }
            state.proxy_pending_delete = None;
        }
        ConfirmDialogResult::Canceled => {
            state.proxy_pending_delete = None;
        }
        ConfirmDialogResult::Open => {}
    }
}
