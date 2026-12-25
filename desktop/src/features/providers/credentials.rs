//! API 密钥（凭据池）区块（P7 方案 §11）：两模式切换、拖拽排序、行内编辑、
//! 冷却徽标与清除、凭据统计刷新、添加 / 删除弹窗。

use std::time::Duration;

use crate::ui::components::select::UiSelectExt;
use cpui::{Key, Response, Style, Ui, Widget, accesskit::Role};
use wr_viewmodel::dto::providers::{GatewayProviderConfig, ProviderCredentialConfig};
use wr_viewmodel::providers::{
    ProviderKeyMode, format_cooldown_remaining, provider_credential_accounts,
};

use crate::features::config::ConfigKernel;
use crate::features::providers::detail::{AddKeyValidation, InlineKeyField, ProviderDetailState};
use crate::features::providers::state::ProvidersUiState;
use crate::features::providers::{ProvidersContext, ProvidersOutcome, credential_ops};
use crate::ui::components::password_field::password_field;
use crate::ui::format::format_weight;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

pub const ADD_KEY_DIALOG_KEY: &str = "provider-add-key";
pub const DELETE_KEY_DIALOG_KEY: &str = "provider-delete-key";
const ACCOUNT_NAME_WIDTH: f32 = 200.0;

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
    let now = crate::runtime::now_ms() as f64;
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
                        .select_adaptive(&mut mode_value, &mode_options)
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
                        if crate::ui::components::refresh_button::refresh_button(
                            ui,
                            &mut detail.refresh_feedback,
                            detail.stats_loading,
                            refresh_label.clone(),
                            refresh_label,
                        ) && let Some(action) = detail.refresh_stats(provider_id)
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
struct AccountStatus {
    state_kind: &'static str,
    badge_text: String,
    badge_title: String,
}

fn account_status(
    detail: &ProviderDetailState,
    account_id: &str,
    enabled: bool,
    lang: Lang,
) -> AccountStatus {
    let stat = detail.stats.get(account_id).cloned();
    let now = crate::runtime::now_ms() as f64;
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
    AccountStatus {
        state_kind,
        badge_text,
        badge_title,
    }
}

struct AccountRowFlags {
    start_edit: Option<InlineKeyField>,
    save_edit: bool,
    cancel_edit: bool,
    commit_edit: bool,
    lost_focus: bool,
    toggled_reveal: bool,
    clear_clicked: bool,
    remove_clicked: bool,
    toggle_value: bool,
    toggle_changed: bool,
}

impl AccountRowFlags {
    fn new(enabled: bool) -> Self {
        Self {
            start_edit: None,
            save_edit: false,
            cancel_edit: false,
            commit_edit: false,
            lost_focus: false,
            toggled_reveal: false,
            clear_clicked: false,
            remove_clicked: false,
            toggle_value: enabled,
            toggle_changed: false,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn account_name_cell(
    ui: &mut Ui<'_>,
    detail: &mut ProviderDetailState,
    account: &ProviderCredentialConfig,
    account_id: &str,
    editing_field: Option<InlineKeyField>,
    can_save: bool,
    editable: bool,
    lang: Lang,
    flags: &mut AccountRowFlags,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    ui.container(
        Style::row()
            .w(ACCOUNT_NAME_WIDTH)
            .min_w(0.0)
            .items_center()
            .gap(4.0),
    )
    .children(|ui| {
        if editing_field == Some(InlineKeyField::Label) {
            let mut submitted = false;
            if let Some(edit) = detail.inline_key_edit.as_mut() {
                let response = ui
                    .text_input(&mut edit.draft)
                    .w_fill()
                    .small()
                    .autofocus()
                    .aria_label(t(lang, TextKey::KeyName).to_owned())
                    .disabled(!editable)
                    .response();
                if response.submitted() {
                    submitted = true;
                }
                if response.lost_focus() {
                    flags.lost_focus = true;
                }
            }
            if submitted {
                flags.commit_edit = true;
            }
            if row_action_button(
                ui,
                lang,
                "Check",
                theme.success,
                TextKey::Save,
                !can_save || !editable,
            ) {
                flags.save_edit = true;
            }
            if row_action_button(ui, lang, "X", muted, TextKey::Cancel, false) {
                flags.cancel_edit = true;
            }
        } else {
            let label = account
                .label
                .clone()
                .filter(|label| !label.trim().is_empty())
                .unwrap_or_else(|| account_id.to_owned());
            if ui
                .button(label)
                .ghost()
                .small()
                .disabled(!editable)
                .tooltip(t(lang, TextKey::KeyName).to_owned())
                .clicked()
            {
                flags.start_edit = Some(InlineKeyField::Label);
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn account_key_cell(
    ui: &mut Ui<'_>,
    detail: &mut ProviderDetailState,
    account: &ProviderCredentialConfig,
    editing_field: Option<InlineKeyField>,
    editable: bool,
    status: &AccountStatus,
    lang: Lang,
    flags: &mut AccountRowFlags,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    ui.row()
        .w_fill()
        .min_w(0.0)
        .items_center()
        .gap(6.0)
        .children(|ui| {
            if editing_field == Some(InlineKeyField::ApiKey) {
                if let Some(edit) = detail.inline_key_edit.as_mut() {
                    let result = password_field(
                        ui,
                        &mut edit.draft,
                        &mut edit.revealed,
                        lang,
                        t(lang, TextKey::APIKey),
                        t(lang, TextKey::SetKey),
                        !editable,
                        true,
                        true,
                    );
                    if result.submitted {
                        flags.commit_edit = true;
                    }
                    if result.lost_focus {
                        flags.lost_focus = true;
                    }
                    if result.toggled {
                        flags.toggled_reveal = true;
                    }
                }
                if row_action_button(ui, lang, "Check", theme.success, TextKey::Save, !editable) {
                    flags.save_edit = true;
                }
                if row_action_button(ui, lang, "X", muted, TextKey::Cancel, false) {
                    flags.cancel_edit = true;
                }
            } else {
                let masked = credential_ops::masked_api_key(account.api_key.as_deref());
                let label = if masked.is_empty() {
                    t(lang, TextKey::NotSet).to_owned()
                } else {
                    masked
                };
                // 长密钥掩码可能远超列宽：外层容器负责横向裁切，避免把详情面板撑出窗口。
                let (clicked, _) = ui
                    .container(Style::row().w_fill().min_w(0.0).overflow_hidden())
                    .children_with_response(|ui| {
                        ui.add(CredentialKeyDisplay {
                            text: label.clone(),
                        })
                        .disabled(!editable)
                        .aria_role(Role::Button)
                        .aria_label(label.clone())
                        .tooltip(t(lang, TextKey::EditAPIKey).to_owned())
                        .clicked()
                    });
                if clicked {
                    flags.start_edit = Some(InlineKeyField::ApiKey);
                }
            }
            let mut badge = ui.badge(status.badge_text.clone());
            badge = match status.state_kind {
                "ok" => badge.success(),
                "cooling" => badge.warning(),
                _ => badge,
            };
            if !status.badge_title.is_empty() {
                badge = badge.tooltip(status.badge_title.clone());
            }
            let _ = badge;
        });
}

/// 密钥展示（非编辑态）：左对齐等宽文本，整块可点进入编辑。
struct CredentialKeyDisplay {
    text: String,
}

impl Widget for CredentialKeyDisplay {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let theme = ui.theme();
        let color = theme.muted_foreground;
        let ((), response) = ui
            .container(
                Style::row()
                    .w_fill()
                    .min_w(0.0)
                    .items_center()
                    .h(24.0)
                    .px(8.0)
                    .rounded(theme.radius_sm),
            )
            .hover(move |style| style.bg(theme.muted.alpha(0.6)))
            .children_with_response(|ui| {
                ui.text(self.text)
                    .mono()
                    .text_size(12.5)
                    .text_color(color)
                    .truncate()
                    .w_fill();
            });
        response
    }
}

#[allow(clippy::too_many_arguments)]
fn account_weight_cell(
    ui: &mut Ui<'_>,
    detail: &mut ProviderDetailState,
    account: &ProviderCredentialConfig,
    fixed_mode: bool,
    enabled: bool,
    editing_field: Option<InlineKeyField>,
    weight_valid: bool,
    editable: bool,
    lang: Lang,
    flags: &mut AccountRowFlags,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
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
                        .small()
                        .autofocus()
                        .aria_label(t(lang, TextKey::Weight).to_owned())
                        .disabled(!editable)
                        .response();
                    if response.submitted() {
                        submitted = true;
                    }
                    if response.lost_focus() {
                        flags.lost_focus = true;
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
                    flags.save_edit = true;
                }
                if row_action_button(ui, lang, "X", muted, TextKey::Cancel, false) {
                    flags.cancel_edit = true;
                }
            });
        if submitted {
            flags.commit_edit = true;
        }
    } else {
        ui.container(Style::row().w(104.0)).children(|ui| {
            let label = format!(
                "{} {}",
                t(lang, TextKey::Weight),
                format_weight(account.weight.unwrap_or(1.0))
            );
            if ui
                .button(label)
                .ghost()
                .small()
                .disabled(!editable)
                .tooltip(t(lang, TextKey::Weight).to_owned())
                .clicked()
            {
                flags.start_edit = Some(InlineKeyField::Weight);
            }
        });
    }
}

fn account_actions_menu(
    ui: &mut Ui<'_>,
    state_kind: &str,
    clearing: bool,
    editable: bool,
    lang: Lang,
    flags: &mut AccountRowFlags,
) {
    let muted = ui.theme().muted_foreground;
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
                flags.clear_clicked = true;
            }
        }
        let label = t(lang, TextKey::RemoveKey).to_owned();
        if ui.menu_item(label).disabled(!editable).clicked() {
            flags.remove_clicked = true;
        }
    });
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
    let status = account_status(detail, &account_id, enabled, lang);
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
    let mut flags = AccountRowFlags::new(enabled);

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
            account_name_cell(
                ui,
                detail,
                account,
                &account_id,
                editing_field,
                can_save,
                editable,
                lang,
                &mut flags,
            );
            account_key_cell(
                ui,
                detail,
                account,
                editing_field,
                editable,
                &status,
                lang,
                &mut flags,
            );
            account_weight_cell(
                ui,
                detail,
                account,
                fixed_mode,
                enabled,
                editing_field,
                weight_valid,
                editable,
                lang,
                &mut flags,
            );

            // 启用开关。
            let switch_label = t(lang, TextKey::KeyStatus).to_owned();
            if ui
                .switch(&mut flags.toggle_value, "")
                .aria_label(switch_label)
                .disabled(!editable)
                .changed()
            {
                flags.toggle_changed = true;
            }

            // 行尾菜单（清除冷却 / 删除）。
            account_actions_menu(ui, status.state_kind, clearing, editable, lang, &mut flags);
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

    if let Some(field) = flags.start_edit {
        detail.start_inline_key_edit(accounts, &account_id, field);
    }
    if editing.is_some() && editable {
        if flags.cancel_edit || ui.key_pressed(Key::Escape) {
            detail.cancel_inline_key_edit();
        } else if flags.save_edit || flags.commit_edit {
            detail.commit_inline_key_edit(kernel, provider_id, accounts);
        } else if flags.toggled_reveal {
            detail.inline_key_pending_blur = false;
        } else if flags.lost_focus {
            detail.inline_key_pending_blur = true;
        }
        // 失焦提交：等鼠标抬起再提交。点击保存/取消按钮时按下帧会先触发
        // 失焦，若当场切换布局，抬起帧会落到新控件上（L-042）；延迟到释放
        // 帧后按真实动作提交，点击行内其它区域也能像旧版一样自动提交。
        if editing.is_some()
            && detail.inline_key_edit.is_some()
            && detail.inline_key_pending_blur
            && !ui.input().down
            && !flags.save_edit
            && !flags.cancel_edit
            && !flags.commit_edit
            && !flags.toggled_reveal
            && flags.start_edit.is_none()
        {
            detail.commit_inline_key_edit(kernel, provider_id, accounts);
        }
    }
    if flags.toggle_changed {
        detail.toggle_account_enabled(
            kernel,
            provider_id,
            fixed_mode,
            accounts,
            &account_id,
            flags.toggle_value,
        );
    }
    if flags.clear_clicked
        && let Some(action) = detail.start_clear_cooldown(provider_id, &account_id)
    {
        outcome.actions.push(action);
    }
    if flags.remove_clicked {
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
                let _ = password_field(
                    ui,
                    &mut dialog.api_key,
                    &mut dialog.revealed,
                    lang,
                    &key_label,
                    t(lang, TextKey::SetKey),
                    !editable,
                    false,
                    false,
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
