//! API 密钥（凭据池）区块（P7 方案 §11）：两模式切换、拖拽排序、行内编辑、
//! 冷却徽标与清除、凭据统计刷新、添加 / 删除弹窗。

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use cpui::{Key, Style, Ui};
use wr_viewmodel::dto::providers::{GatewayProviderConfig, ProviderCredentialConfig};
use wr_viewmodel::providers::{
    ProviderKeyMode, format_cooldown_remaining, provider_credential_accounts,
};

use crate::features::config::ConfigKernel;
use crate::features::providers::detail_state::{
    AddKeyValidation, InlineKeyField, ProviderDetailState,
};
use crate::features::providers::state::ProvidersUiState;
use crate::features::providers::{ProvidersContext, ProvidersOutcome, credential_ops};
use crate::ui::components::password_field::password_field;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

pub const ADD_KEY_DIALOG_KEY: &str = "provider-add-key";
pub const DELETE_KEY_DIALOG_KEY: &str = "provider-delete-key";

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as f64)
        .unwrap_or(0.0)
}

#[derive(Clone, Debug, PartialEq)]
struct AccountRow {
    id: String,
    account: ProviderCredentialConfig,
}

#[allow(clippy::too_many_arguments)]
pub fn view(
    ui: &mut Ui<'_>,
    state: &mut ProvidersUiState,
    kernel: &mut ConfigKernel,
    provider: &GatewayProviderConfig,
    provider_id: &str,
    editable: bool,
    ctx: &ProvidersContext,
    outcome: &mut ProvidersOutcome,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let detail = &mut state.detail;
    let accounts = provider_credential_accounts(Some(provider));
    let fixed_mode = credential_ops::key_mode(provider) == ProviderKeyMode::Fixed;
    let mode = credential_ops::key_mode(provider);

    // 存在冷却账号时按秒重绘倒计时（无冷却时保持 0 帧）。
    let now = now_ms();
    let any_cooling = accounts.iter().any(|account| {
        account
            .id
            .as_deref()
            .and_then(|id| detail.stats.get(id))
            .is_some_and(|stat| credential_ops::is_cooling(stat, detail.stats_fetched_at_ms, now))
    });
    if any_cooling {
        ui.request_repaint_after(Duration::from_millis(500));
    }

    ui.column().w_fill().min_w(0.0).gap(8.0).children(|ui| {
        // 标题行：API key + 计数 + 策略切换 + 添加 + 刷新。
        ui.row()
            .w_fill()
            .min_w(0.0)
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(8.0)
            .children(|ui| {
                ui.row().items_center().gap(6.0).children(|ui| {
                    ui.text(t(lang, TextKey::APIKey).to_owned())
                        .text_size(12.5)
                        .font_medium();
                    ui.badge(format!("{}", accounts.len()));
                });
                ui.row().items_center().gap(6.0).children(|ui| {
                    let mut mode_value = mode.as_str().to_owned();
                    let mode_options = vec![
                        ("fixed".to_owned(), t(lang, TextKey::FixedKey).to_owned()),
                        (
                            "balanced".to_owned(),
                            t(lang, TextKey::LoadBalancing).to_owned(),
                        ),
                    ];
                    let strategy_label = t(lang, TextKey::KeyStrategy).to_owned();
                    if ui
                        .select(&mut mode_value, &mode_options)
                        .w(132.0)
                        .disabled(!editable)
                        .aria_label(strategy_label)
                        .changed()
                    {
                        let next = if mode_value == "balanced" {
                            ProviderKeyMode::Balanced
                        } else {
                            ProviderKeyMode::Fixed
                        };
                        detail.set_credential_mode(kernel, provider_id, next);
                    }
                    let add_label = t(lang, TextKey::AddKey).to_owned();
                    if ui
                        .button(add_label)
                        .outline()
                        .small()
                        .icon(icons::icon_source("Plus", muted))
                        .disabled(!editable)
                        .clicked()
                    {
                        detail.open_add_key_dialog(provider_id, &accounts, lang);
                    }
                    if !accounts.is_empty() {
                        let refresh_label = t(lang, TextKey::RefreshKeyStatus).to_owned();
                        let loading = detail.stats_loading;
                        if ui
                            .button("")
                            .icon(icons::icon_source(
                                if loading { "LoaderCircle" } else { "RefreshCw" },
                                muted,
                            ))
                            .icon_only()
                            .ghost()
                            .small()
                            .disabled(loading)
                            .tooltip(refresh_label.clone())
                            .aria_label(refresh_label)
                            .clicked()
                            && let Some(action) = detail.refresh_stats(provider_id)
                        {
                            outcome.actions.push(action);
                        }
                    }
                });
            });

        if let Some(error) = detail.stats_error.clone() {
            ui.text(error).text_size(11.0).text_color(theme.danger);
        }

        if accounts.is_empty() {
            ui.container(
                Style::row()
                    .w_fill()
                    .items_center()
                    .justify_center()
                    .px(12.0)
                    .py(14.0)
                    .rounded(theme.radius)
                    .border(1.0, theme.border.alpha(0.6))
                    .bg(theme.muted.alpha(0.2)),
            )
            .children(|ui| {
                ui.text(t(lang, TextKey::NoAPIKeysYetClickAddKeyToAddOne).to_owned())
                    .text_size(12.0)
                    .text_color(muted);
            });
        } else {
            ui.container(
                Style::column()
                    .w_fill()
                    .min_w(0.0)
                    .rounded(theme.radius)
                    .border(1.0, theme.border.alpha(0.6)),
            )
            .children(|ui| {
                let mut rows: Vec<AccountRow> = accounts
                    .iter()
                    .map(|account| AccountRow {
                        id: account.id.clone().unwrap_or_default(),
                        account: account.clone(),
                    })
                    .collect();
                let moved = ui
                    .reorderable(&mut rows, |row| row.id.clone())
                    .w_fill()
                    .gap(0.0)
                    .show(|ui, row, _| {
                        account_row(
                            ui,
                            detail,
                            kernel,
                            provider_id,
                            &accounts,
                            &row.account,
                            fixed_mode,
                            editable,
                            lang,
                            outcome,
                        );
                    });
                if moved.is_some()
                    && editable
                    && let Some(next) = credential_ops::reorder_accounts(
                        &accounts,
                        &rows.iter().map(|row| row.id.clone()).collect::<Vec<_>>(),
                    )
                {
                    let mut applied = false;
                    kernel.edit_action(|config| {
                        applied = credential_ops::set_provider_accounts(
                            config,
                            provider_id,
                            next.clone(),
                        );
                    });
                    if applied {
                        detail.cancel_inline_key_edit();
                    }
                }
            });
        }
    });

    add_key_dialog(
        ui,
        detail,
        kernel,
        provider_id,
        &accounts,
        fixed_mode,
        editable,
        lang,
    );
    delete_key_dialog(ui, detail, kernel, provider_id, &accounts, editable, lang);
}

#[allow(clippy::too_many_arguments)]
fn account_row(
    ui: &mut Ui<'_>,
    detail: &mut ProviderDetailState,
    kernel: &mut ConfigKernel,
    provider_id: &str,
    accounts: &[ProviderCredentialConfig],
    account: &ProviderCredentialConfig,
    fixed_mode: bool,
    editable: bool,
    lang: Lang,
    outcome: &mut ProvidersOutcome,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let account_id = account.id.clone().unwrap_or_default();
    let enabled = account.enabled != Some(false);
    let stat = detail.stats.get(&account_id).cloned();
    let now = now_ms();
    let cooling = stat
        .as_ref()
        .is_some_and(|stat| credential_ops::is_cooling(stat, detail.stats_fetched_at_ms, now));
    let remaining = if cooling {
        stat.as_ref()
            .map(|stat| {
                credential_ops::cooldown_remaining_ms(
                    stat.cooldown_remaining_ms,
                    detail.stats_fetched_at_ms,
                    now,
                )
            })
            .unwrap_or(0.0)
    } else {
        0.0
    };
    let state_kind = if !enabled {
        "disabled"
    } else if cooling {
        "cooling"
    } else if stat.is_some() {
        "ok"
    } else {
        "unknown"
    };
    let badge_label = match state_kind {
        "disabled" => t(lang, TextKey::Disabled).to_owned(),
        "cooling" => t(lang, TextKey::CoolingDown).to_owned(),
        "ok" => t(lang, TextKey::Healthy).to_owned(),
        _ => t(lang, TextKey::NotChecked).to_owned(),
    };
    let badge_text = if state_kind == "cooling" {
        format!("{badge_label} {}", format_cooldown_remaining(remaining))
    } else {
        badge_label
    };
    let badge_title = [
        stat.as_ref().and_then(|stat| stat.cooldown_reason.clone()),
        stat.as_ref()
            .and_then(|stat| stat.last_status_code.map(|code| format!("HTTP {code}"))),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");

    let editing = detail
        .inline_key_edit
        .as_ref()
        .filter(|edit| edit.account_id == account_id)
        .cloned();
    let editing_field = editing.as_ref().map(|edit| edit.field);
    let duplicate_label = detail.inline_edit_duplicate_label(accounts);
    let weight_valid = detail.inline_edit_weight_valid();
    let can_save = detail.inline_edit_can_save(accounts);
    let clearing = detail.clearing_account.as_deref() == Some(account_id.as_str());
    let clear_error = detail
        .clear_cooldown_error
        .as_ref()
        .filter(|(id, _)| id == &account_id)
        .map(|(_, message)| message.clone());

    let mut start_edit: Option<InlineKeyField> = None;
    let mut save_edit = false;
    let mut cancel_edit = false;
    let mut commit_edit = false;
    let mut clear_clicked = false;
    let mut remove_clicked = false;
    let mut toggle_value = enabled;
    let mut toggle_changed = false;

    ui.column().w_fill().min_w(0.0).children(|ui| {
        ui.container(
            Style::row()
                .w_fill()
                .min_w(0.0)
                .items_center()
                .gap(8.0)
                .px(10.0)
                .py(4.0),
        )
        .hover(move |style| style.bg(theme.muted.alpha(0.2)))
        .children(|ui| {
            // 拖拽手柄。
            ui.container(Style::row().w(14.0).items_center().justify_center())
                .children(|ui| {
                    icons::draw(ui, "GripVertical", 14.0, muted.alpha(0.55));
                });

            // 名称列（136）。
            ui.container(Style::row().w(136.0).min_w(0.0).items_center().gap(4.0))
                .children(|ui| {
                    if editing_field == Some(InlineKeyField::Label) {
                        let mut submitted = false;
                        if let Some(edit) = detail.inline_key_edit.as_mut() {
                            let response = ui
                                .text_input(&mut edit.draft)
                                .w_fill()
                                .aria_label(t(lang, TextKey::KeyName).to_owned())
                                .disabled(!editable)
                                .response();
                            if response.submitted() {
                                submitted = true;
                            }
                        }
                        if submitted {
                            commit_edit = true;
                        }
                        if row_action_button(
                            ui,
                            lang,
                            "Check",
                            theme.success,
                            TextKey::Save,
                            !can_save || !editable,
                        ) {
                            save_edit = true;
                        }
                        if row_action_button(ui, lang, "X", muted, TextKey::Cancel, false) {
                            cancel_edit = true;
                        }
                    } else {
                        let label = account
                            .label
                            .clone()
                            .filter(|label| !label.trim().is_empty())
                            .unwrap_or_else(|| account_id.clone());
                        if ui
                            .button(label)
                            .ghost()
                            .small()
                            .disabled(!editable)
                            .tooltip(t(lang, TextKey::KeyName).to_owned())
                            .clicked()
                        {
                            start_edit = Some(InlineKeyField::Label);
                        }
                    }
                });

            // 密钥列（弹性）+ 状态徽标。
            ui.row()
                .w_fill()
                .min_w(0.0)
                .items_center()
                .gap(6.0)
                .children(|ui| {
                    if editing_field == Some(InlineKeyField::ApiKey) {
                        if let Some(edit) = detail.inline_key_edit.as_mut() {
                            let submitted = password_field(
                                ui,
                                &mut edit.draft,
                                &mut edit.revealed,
                                lang,
                                t(lang, TextKey::APIKey),
                                t(lang, TextKey::SetKey),
                                !editable,
                            );
                            if submitted {
                                commit_edit = true;
                            }
                        }
                        if row_action_button(
                            ui,
                            lang,
                            "Check",
                            theme.success,
                            TextKey::Save,
                            !editable,
                        ) {
                            save_edit = true;
                        }
                        if row_action_button(ui, lang, "X", muted, TextKey::Cancel, false) {
                            cancel_edit = true;
                        }
                    } else {
                        let masked = credential_ops::masked_api_key(account.api_key.as_deref());
                        let label = if masked.is_empty() {
                            t(lang, TextKey::NotSet).to_owned()
                        } else {
                            masked
                        };
                        if ui
                            .button(label)
                            .ghost()
                            .small()
                            .w_fill()
                            .disabled(!editable)
                            .tooltip(t(lang, TextKey::EditAPIKey).to_owned())
                            .clicked()
                        {
                            start_edit = Some(InlineKeyField::ApiKey);
                        }
                    }
                    let mut badge = ui.badge(badge_text);
                    badge = match state_kind {
                        "ok" => badge.success(),
                        "cooling" => badge.warning(),
                        _ => badge,
                    };
                    if !badge_title.is_empty() {
                        badge = badge.tooltip(badge_title);
                    }
                    let _ = badge;
                });

            // 固定密钥徽标 / 负载均衡权重。
            if fixed_mode {
                if enabled {
                    ui.badge(t(lang, TextKey::CurrentFixed));
                }
            } else if editing_field == Some(InlineKeyField::Weight) {
                let mut submitted = false;
                ui.container(Style::row().w(104.0).items_center().gap(4.0))
                    .children(|ui| {
                        if let Some(edit) = detail.inline_key_edit.as_mut() {
                            let response = ui
                                .text_input(&mut edit.draft)
                                .w(60.0)
                                .aria_label(t(lang, TextKey::Weight).to_owned())
                                .disabled(!editable)
                                .response();
                            if response.submitted() {
                                submitted = true;
                            }
                        }
                        if row_action_button(
                            ui,
                            lang,
                            "Check",
                            theme.success,
                            TextKey::Save,
                            !weight_valid || !editable,
                        ) {
                            save_edit = true;
                        }
                        if row_action_button(ui, lang, "X", muted, TextKey::Cancel, false) {
                            cancel_edit = true;
                        }
                    });
                if submitted {
                    commit_edit = true;
                }
            } else {
                ui.container(Style::row().w(104.0)).children(|ui| {
                    let label = format!(
                        "{} {}",
                        t(lang, TextKey::Weight),
                        crate::features::providers::detail_state::format_weight(
                            account.weight.unwrap_or(1.0)
                        )
                    );
                    if ui
                        .button(label)
                        .ghost()
                        .small()
                        .disabled(!editable)
                        .tooltip(t(lang, TextKey::Weight).to_owned())
                        .clicked()
                    {
                        start_edit = Some(InlineKeyField::Weight);
                    }
                });
            }

            // 启用开关。
            let switch_label = t(lang, TextKey::KeyStatus).to_owned();
            if ui
                .switch(&mut toggle_value, "")
                .aria_label(switch_label)
                .disabled(!editable)
                .changed()
            {
                toggle_changed = true;
            }

            // 行尾菜单（清除冷却 / 删除）。
            let actions_label = t(lang, TextKey::APIKeyActions).to_owned();
            let trigger = ui
                .button("")
                .icon(icons::icon_source("Trash2", muted))
                .icon_only()
                .ghost()
                .small()
                .tooltip(actions_label.clone())
                .aria_label(actions_label)
                .response();
            ui.dropdown_menu(&trigger).children(|ui| {
                if state_kind == "cooling" {
                    let label = t(lang, TextKey::ClearCooldown).to_owned();
                    if ui
                        .menu_item(label)
                        .disabled(!editable || clearing)
                        .clicked()
                    {
                        clear_clicked = true;
                    }
                }
                let label = t(lang, TextKey::RemoveKey).to_owned();
                if ui.menu_item(label).disabled(!editable).clicked() {
                    remove_clicked = true;
                }
            });
        });

        if editing_field == Some(InlineKeyField::Weight) && !weight_valid {
            ui.container(Style::row().w_fill().px(10.0)).children(|ui| {
                ui.text(t(lang, TextKey::WeightMustBeAPositiveWholeNumber).to_owned())
                    .text_size(10.5)
                    .text_color(theme.danger);
            });
        }
        if editing_field == Some(InlineKeyField::Label) && duplicate_label {
            ui.container(Style::row().w_fill().px(10.0)).children(|ui| {
                ui.text(t(lang, TextKey::KeyNameAlreadyExists).to_owned())
                    .text_size(10.5)
                    .text_color(theme.danger);
            });
        }
        if let Some(message) = clear_error {
            ui.container(Style::row().w_fill().px(10.0)).children(|ui| {
                ui.text(message).text_size(10.5).text_color(theme.danger);
            });
        }
    });

    if let Some(field) = start_edit {
        detail.start_inline_key_edit(accounts, &account_id, field);
    }
    if editing.is_some() && editable {
        if cancel_edit || ui.key_pressed(Key::Escape) {
            detail.cancel_inline_key_edit();
        } else if save_edit || commit_edit {
            detail.commit_inline_key_edit(kernel, provider_id, accounts);
        }
    }
    if toggle_changed {
        detail.toggle_account_enabled(
            kernel,
            provider_id,
            fixed_mode,
            accounts,
            &account_id,
            toggle_value,
        );
    }
    if clear_clicked && let Some(action) = detail.start_clear_cooldown(provider_id, &account_id) {
        outcome.actions.push(action);
    }
    if remove_clicked {
        detail.request_delete_key(&account_id);
    }
}

/// 行内提交按钮（图标 + 无障碍名 + 提示）。
fn row_action_button(
    ui: &mut Ui<'_>,
    lang: Lang,
    icon: &'static str,
    color: cpui::Color,
    label: TextKey,
    disabled: bool,
) -> bool {
    let text = t(lang, label).to_owned();
    ui.button("")
        .icon(icons::icon_source(icon, color))
        .icon_only()
        .ghost()
        .small()
        .disabled(disabled)
        .tooltip(text.clone())
        .aria_label(text)
        .clicked()
}

#[allow(clippy::too_many_arguments)]
fn add_key_dialog(
    ui: &mut Ui<'_>,
    detail: &mut ProviderDetailState,
    kernel: &mut ConfigKernel,
    provider_id: &str,
    accounts: &[ProviderCredentialConfig],
    fixed_mode: bool,
    editable: bool,
    lang: Lang,
) {
    if detail.add_key_dialog.is_none() {
        if ui.is_dialog_open(ADD_KEY_DIALOG_KEY) {
            ui.close_dialog(ADD_KEY_DIALOG_KEY);
        }
        return;
    }
    let validation = detail
        .add_key_validation(accounts, fixed_mode)
        .unwrap_or(AddKeyValidation {
            duplicate_label: false,
            missing_key: true,
            weight_invalid: false,
            can_save: false,
        });
    let mut close = false;
    let mut save = false;
    ui.open_dialog(ADD_KEY_DIALOG_KEY);
    let _ = ui
        .dialog(ADD_KEY_DIALOG_KEY)
        .title(t(lang, TextKey::AddAPIKey).to_owned())
        .children(|ui| {
            let Some(dialog) = detail.add_key_dialog.as_mut() else {
                return;
            };
            let name_label = t(lang, TextKey::KeyName).to_owned();
            let name_error = validation
                .duplicate_label
                .then(|| t(lang, TextKey::KeyNameAlreadyExists).to_owned());
            ui.field(name_label.clone())
                .when_some(name_error, |field, error| field.error(error))
                .children(|ui| {
                    ui.text_input(&mut dialog.label)
                        .w_fill()
                        .disabled(!editable)
                        .aria_label(name_label.clone())
                        .placeholder(name_label)
                        .response();
                });
            let key_label = t(lang, TextKey::APIKey).to_owned();
            ui.field(key_label.clone()).children(|ui| {
                password_field(
                    ui,
                    &mut dialog.api_key,
                    &mut dialog.revealed,
                    lang,
                    &key_label,
                    t(lang, TextKey::SetKey),
                    !editable,
                );
            });
            if !fixed_mode {
                let weight_label = t(lang, TextKey::Weight).to_owned();
                let weight_error = validation
                    .weight_invalid
                    .then(|| t(lang, TextKey::WeightMustBeAPositiveWholeNumber).to_owned());
                ui.field(weight_label.clone())
                    .when_some(weight_error, |field, error| field.error(error))
                    .children(|ui| {
                        ui.text_input(&mut dialog.weight)
                            .w(112.0)
                            .disabled(!editable)
                            .aria_label(weight_label)
                            .response();
                    });
            }
            ui.row().w_fill().justify_end().gap(8.0).children(|ui| {
                if ui.button(t(lang, TextKey::Cancel)).outline().clicked() {
                    close = true;
                }
                if ui
                    .button(t(lang, TextKey::Save))
                    .primary()
                    .disabled(!validation.can_save || !editable)
                    .clicked()
                {
                    save = true;
                }
            });
        });
    if ui.dialog_dismissed(ADD_KEY_DIALOG_KEY) {
        close = true;
    }
    if close {
        detail.close_add_key_dialog();
        ui.close_dialog(ADD_KEY_DIALOG_KEY);
    } else if save {
        detail.confirm_add_key(kernel, provider_id, accounts, fixed_mode, lang);
    }
}

fn delete_key_dialog(
    ui: &mut Ui<'_>,
    detail: &mut ProviderDetailState,
    kernel: &mut ConfigKernel,
    provider_id: &str,
    accounts: &[ProviderCredentialConfig],
    editable: bool,
    lang: Lang,
) {
    let Some(account_id) = detail.delete_key_id.clone() else {
        if ui.is_dialog_open(DELETE_KEY_DIALOG_KEY) {
            ui.close_dialog(DELETE_KEY_DIALOG_KEY);
        }
        return;
    };
    let Some(account) = accounts
        .iter()
        .find(|account| account.id.as_deref() == Some(account_id.as_str()))
        .cloned()
    else {
        detail.cancel_delete_key();
        return;
    };
    let label = account
        .label
        .clone()
        .filter(|label| !label.trim().is_empty())
        .unwrap_or(account_id);
    let description = format!(
        "{}\n{}: {}\n{}",
        t(lang, TextKey::DeleteThisAPIKeyFromTheProvider),
        t(lang, TextKey::KeyName),
        label,
        t(
            lang,
            TextKey::ThisActionIsAppliedImmediatelyToTheDraftConfigAndWillAutoSaveWit
        ),
    );
    ui.open_dialog(DELETE_KEY_DIALOG_KEY);
    let confirmed = ui
        .alert_dialog(
            DELETE_KEY_DIALOG_KEY,
            t(lang, TextKey::DeleteAPIKey).to_owned(),
        )
        .description(description)
        .cancel(t(lang, TextKey::Cancel).to_owned())
        .confirm(t(lang, TextKey::Delete).to_owned())
        .danger()
        .confirmed();
    if confirmed {
        if !editable || detail.confirm_delete_key(kernel, provider_id, accounts, lang) {
            ui.close_dialog(DELETE_KEY_DIALOG_KEY);
        }
    } else if ui.dialog_dismissed(DELETE_KEY_DIALOG_KEY) {
        detail.cancel_delete_key();
    }
}
