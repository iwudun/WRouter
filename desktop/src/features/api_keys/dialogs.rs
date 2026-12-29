//! 路由密钥弹窗（方案 §9.1 / §9.2）：新建、编辑、创建成功展示、删除确认。
//!
//! - 没有「启用」「无限额度」开关，也没有速率限制（额度两项都留空 = 不限额）；
//! - 说明只放在问号提示（`FieldLabelHint`）里，不占正文高度；
//! - 表单就地校验：名称必填、自定义过期必填、额度 0 / 负数就地报错（U2）。

use std::collections::HashSet;

use crate::ui::components::select::UiSelectExt;
use cpui::{Style, Ui};
use wr_viewmodel::RequestSource;
use wr_viewmodel::api_keys::{
    AddApiKeyDraft, ApiKeyExpirationPreset, QuotaWindowChoice, create_api_key_list,
    format_quota_window_duration,
};
use wr_viewmodel::dto::AppConfig;
use wr_viewmodel::format::DisplayCurrency;

use crate::features::api_keys::state::{
    ApiKeysUiState, DraftIssues, key_id_of, switch_cost_currency,
};
use crate::features::api_keys::view::{ApiKeysAction, ApiKeysContext, ApiKeysOutcome};
use crate::features::config::ConfigKernel;
use crate::ui::ClipboardFn;
use crate::ui::components::dialog::close_dialog_button;
use crate::ui::components::dialog::{ConfirmDialogResult, confirm_dialog};
use crate::ui::components::field::field_label_hint;
use crate::ui::feedback;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

pub const ADD_DIALOG_KEY: &str = "api-key-add";
pub const EDIT_DIALOG_KEY: &str = "api-key-edit";
pub const CREATED_DIALOG_KEY: &str = "api-key-created";
pub const DELETE_DIALOG_KEY: &str = "api-key-delete";

/// 新建成功弹窗里复制反馈的键。
const CREATED_COPY_KEY: &str = "api-key-created-copy";

pub fn view(
    ui: &mut Ui<'_>,
    state: &mut ApiKeysUiState,
    clipboard: &mut ClipboardFn,
    kernel: &mut ConfigKernel,
    ctx: &ApiKeysContext,
    outcome: &mut ApiKeysOutcome,
) {
    add_dialog(ui, state, kernel, ctx, outcome);
    edit_dialog(ui, state, kernel, ctx, outcome);
    created_dialog(ui, state, clipboard, ctx);
    delete_dialog(ui, state, kernel, ctx, outcome);
}

fn model_options(config: Option<&AppConfig>) -> Vec<String> {
    let Some(config) = config else {
        return Vec::new();
    };
    let mut result: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut push = |value: String| {
        let trimmed = value.trim().to_owned();
        let key = trimmed.to_lowercase();
        if !trimmed.is_empty() && seen.insert(key) {
            result.push(trimmed);
        }
    };
    for provider in &config.providers {
        let Some(name) = provider
            .name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        for model in provider.models_slice() {
            let model = model.trim();
            if !model.is_empty() {
                push(format!("{name}/{model}"));
            }
        }
    }
    for group in &config.model_groups {
        if group.enabled != Some(false)
            && !group.name.trim().is_empty()
            && !group.targets.is_empty()
        {
            push(format!("wrouter/{}", group.name.trim()));
        }
    }
    result
}

fn add_dialog(
    ui: &mut Ui<'_>,
    state: &mut ApiKeysUiState,
    kernel: &mut ConfigKernel,
    ctx: &ApiKeysContext,
    outcome: &mut ApiKeysOutcome,
) {
    if !state.add_open {
        return;
    }
    let lang = ctx.lang;
    let theme = ui.theme();
    let editable = kernel.can_edit();
    let usd_rate = kernel.draft().map(|c| c.cost.usd_cny_rate).unwrap_or(7.2);
    let options = model_options(kernel.draft());
    let mut issues = state.add_issues();
    if !state.add_name_touched {
        issues.name = None;
    }
    let saving = state.saving;
    let disabled = !editable || saving;
    let can_submit = state.can_submit_add() && !disabled;
    let error_text = state.error.clone();
    let mut submit = false;
    let mut close = false;

    ui.open_dialog(ADD_DIALOG_KEY);
    {
        let ApiKeysUiState {
            add_draft,
            add_name_touched,
            add_models_open,
            add_model_query,
            ..
        } = state;
        let _ = ui
            .dialog(ADD_DIALOG_KEY)
            .title(t(lang, TextKey::AddRoutingKey).to_owned())
            .children(|ui| {
                close |= close_dialog_button(ui, lang);
                form_fields(
                    ui,
                    lang,
                    ctx.compact,
                    add_draft,
                    add_name_touched,
                    issues,
                    &options,
                    add_models_open,
                    add_model_query,
                    usd_rate,
                    disabled,
                );
                if let Some(error) = error_text.as_deref() {
                    error_line(ui, error);
                }
                ui.row()
                    .w_fill()
                    .flex_wrap()
                    .gap(8.0)
                    .justify_end()
                    .children(|ui| {
                        if ui.button(t(lang, TextKey::Cancel)).outline().clicked() {
                            close = true;
                        }
                        if ui
                            .button(t(lang, TextKey::Add))
                            .primary()
                            .icon(icons::icon_source("Plus", theme.accent_foreground))
                            .disabled(!can_submit)
                            .loading(saving)
                            .clicked()
                        {
                            submit = true;
                        }
                    });
            });
    }
    if ui.dialog_dismissed(ADD_DIALOG_KEY) {
        close = true;
    }
    if submit && let Some(request) = state.submit_add(kernel) {
        outcome
            .actions
            .push(ApiKeysAction::SaveKeys(Box::new(request)));
    }
    if close {
        state.close_add_dialog();
        ui.close_dialog(ADD_DIALOG_KEY);
    }
}

fn edit_dialog(
    ui: &mut Ui<'_>,
    state: &mut ApiKeysUiState,
    kernel: &mut ConfigKernel,
    ctx: &ApiKeysContext,
    outcome: &mut ApiKeysOutcome,
) {
    if state.edit_target.is_none() {
        return;
    }
    let lang = ctx.lang;
    let theme = ui.theme();
    let editable = kernel.can_edit();
    let usd_rate = kernel.draft().map(|c| c.cost.usd_cny_rate).unwrap_or(7.2);
    let options = model_options(kernel.draft());
    let issues = state.edit_issues();
    let saving = state.saving;
    let disabled = !editable || saving;
    let can_submit = state.can_submit_edit() && !disabled;
    let error_text = state.error.clone();
    let mut submit = false;
    let mut close = false;
    let mut edit_name_touched = false;

    ui.open_dialog(EDIT_DIALOG_KEY);
    {
        let ApiKeysUiState {
            edit_draft,
            edit_models_open,
            edit_model_query,
            ..
        } = state;
        let _ = ui
            .dialog(EDIT_DIALOG_KEY)
            .title(t(lang, TextKey::EditRoutingKey).to_owned())
            .children(|ui| {
                close |= close_dialog_button(ui, lang);
                form_fields(
                    ui,
                    lang,
                    ctx.compact,
                    edit_draft,
                    &mut edit_name_touched,
                    issues,
                    &options,
                    edit_models_open,
                    edit_model_query,
                    usd_rate,
                    disabled,
                );
                if let Some(error) = error_text.as_deref() {
                    error_line(ui, error);
                }
                ui.row()
                    .w_fill()
                    .flex_wrap()
                    .gap(8.0)
                    .justify_end()
                    .children(|ui| {
                        if ui.button(t(lang, TextKey::Cancel)).outline().clicked() {
                            close = true;
                        }
                        if ui
                            .button(t(lang, TextKey::Save))
                            .primary()
                            .icon(icons::icon_source("Check", theme.accent_foreground))
                            .disabled(!can_submit)
                            .loading(saving)
                            .clicked()
                        {
                            submit = true;
                        }
                    });
            });
    }
    if ui.dialog_dismissed(EDIT_DIALOG_KEY) {
        close = true;
    }
    if submit && let Some(request) = state.submit_edit(kernel) {
        outcome
            .actions
            .push(ApiKeysAction::SaveKeys(Box::new(request)));
    }
    if close {
        state.close_edit_dialog();
        ui.close_dialog(EDIT_DIALOG_KEY);
    }
}

fn created_dialog(
    ui: &mut Ui<'_>,
    state: &mut ApiKeysUiState,
    clipboard: &mut ClipboardFn,
    ctx: &ApiKeysContext,
) {
    let Some(created) = state.created.clone() else {
        return;
    };
    let lang = ctx.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let name = if created.name.trim().is_empty() {
        t(lang, TextKey::RoutingKey).to_owned()
    } else {
        created.name.clone()
    };
    let mut close = false;
    let copied = feedback::is_copied(&state.copied, CREATED_COPY_KEY);
    let copy_label = if copied {
        t(lang, TextKey::Copied).to_owned()
    } else {
        t(lang, TextKey::Copy).to_owned()
    };
    let copy_aria = if copied {
        t(lang, TextKey::Copied).to_owned()
    } else {
        t(lang, TextKey::CopyRoutingKey).to_owned()
    };
    ui.open_dialog(CREATED_DIALOG_KEY);
    let _ = ui
        .dialog(CREATED_DIALOG_KEY)
        .title(t(lang, TextKey::RoutingKeyCreated).to_owned())
        .children(|ui| {
            close |= close_dialog_button(ui, lang);
            // 文案与实际一致：密钥明文随时可在列表里查看 / 复制，不是一次性展示。
            ui.text(t(lang, TextKey::YouCanViewOrCopyThisKeyAnytimeFromTheList).to_owned())
                .text_size(12.0)
                .text_color(muted);
            ui.text(name.to_uppercase())
                .text_size(11.0)
                .font_medium()
                .text_color(muted);
            ui.container(
                Style::row()
                    .w_fill()
                    .min_w(0.0)
                    .items_center()
                    .gap(8.0)
                    .p(8.0)
                    .rounded(theme.radius)
                    .border(1.0, theme.border)
                    .bg(theme.muted.alpha(0.3)),
            )
            .children(|ui| {
                ui.text(created.value.clone())
                    .mono()
                    .text_size(12.5)
                    .w_fill()
                    .truncate()
                    .tooltip(created.value.clone());
                let mut button = ui
                    .button(copy_label)
                    .icon(icons::icon_source(
                        if copied { "Check" } else { "Copy" },
                        if copied {
                            theme.success
                        } else {
                            theme.accent_foreground
                        },
                    ))
                    .aria_label(copy_aria);
                button = if copied {
                    button.outline()
                } else {
                    button.primary()
                };
                if button.clicked() {
                    feedback::copy_value(
                        ui,
                        &mut state.copied,
                        clipboard,
                        lang,
                        CREATED_COPY_KEY,
                        &created.value,
                    );
                }
            });
            ui.row().w_fill().justify_end().children(|ui| {
                if ui.button(t(lang, TextKey::Done)).primary().clicked() {
                    close = true;
                }
            });
        });
    if ui.dialog_dismissed(CREATED_DIALOG_KEY) {
        close = true;
    }
    if close {
        state.close_created();
        ui.close_dialog(CREATED_DIALOG_KEY);
    }
}

fn delete_dialog(
    ui: &mut Ui<'_>,
    state: &mut ApiKeysUiState,
    kernel: &mut ConfigKernel,
    ctx: &ApiKeysContext,
    outcome: &mut ApiKeysOutcome,
) {
    let Some(target_id) = state.delete_target.clone() else {
        return;
    };
    let lang = ctx.lang;
    let Some(config) = kernel.draft().cloned() else {
        state.delete_target = None;
        return;
    };
    let Some(item) = create_api_key_list(&config)
        .into_iter()
        .find(|item| key_id_of(item) == target_id)
    else {
        state.delete_target = None;
        return;
    };
    let description = format!(
        "{}\n{}: {}\n{}: {}",
        t(
            lang,
            TextKey::DeleteThisRoutingKeyClientsUsingItWillImmediatelyLoseAccess
        ),
        t(lang, TextKey::Name),
        item.name,
        t(lang, TextKey::Secret),
        item.masked,
    );
    match confirm_dialog(
        ui,
        lang,
        DELETE_DIALOG_KEY,
        t(lang, TextKey::DeleteRoutingKey).to_owned(),
        description,
        t(lang, TextKey::Cancel).to_owned(),
        t(lang, TextKey::Delete).to_owned(),
        true,
    ) {
        ConfirmDialogResult::Confirmed => {
            state.delete_target = None;
            if let Some(request) = state.remove_key(kernel, &target_id) {
                outcome
                    .actions
                    .push(ApiKeysAction::SaveKeys(Box::new(request)));
            }
        }
        ConfirmDialogResult::Canceled => {
            state.delete_target = None;
        }
        ConfirmDialogResult::Open => {}
    }
}

fn error_line(ui: &mut Ui<'_>, text: &str) {
    let theme = ui.theme();
    ui.row().items_start().gap(6.0).children(|ui| {
        icons::draw(ui, "CircleAlert", 14.0, theme.danger);
        ui.text(text.to_owned())
            .text_size(11.0)
            .line_height(16.0)
            .text_color(theme.danger);
    });
}

fn section_title(ui: &mut Ui<'_>, lang: Lang, title: TextKey, hint: Option<TextKey>) {
    ui.row().items_center().gap(4.0).children(|ui| {
        ui.text(t(lang, title).to_owned())
            .text_size(12.5)
            .font_medium();
        if let Some(hint) = hint {
            field_label_hint(ui, t(lang, hint));
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn api_key_basic_info(
    ui: &mut Ui<'_>,
    lang: Lang,
    draft: &mut AddApiKeyDraft,
    name_touched: &mut bool,
    issues: DraftIssues,
    disabled: bool,
) {
    // 基本信息。
    ui.column().w_fill().gap(6.0).children(|ui| {
        section_title(ui, lang, TextKey::BasicInfo, None);
        let name_error = issues.name.map(|key| t(lang, key).to_owned());
        ui.field(t(lang, TextKey::Name).to_owned())
            .when_some(name_error, |field, error| field.error(error))
            .children(|ui| {
                let response = {
                    ui.text_input(&mut draft.name)
                        .autofocus()
                        .disabled(disabled)
                        .placeholder(t(lang, TextKey::EnterANameForThisRoutingKey).to_owned())
                        .response()
                };
                if response.changed() {
                    *name_touched = true;
                }
            });
    });
}

fn api_key_expiration(
    ui: &mut Ui<'_>,
    lang: Lang,
    draft: &mut AddApiKeyDraft,
    issues: DraftIssues,
    disabled: bool,
) {
    // 有效期。
    ui.column().w_fill().gap(6.0).children(|ui| {
        section_title(
            ui,
            lang,
            TextKey::Expiration,
            Some(TextKey::PresetsCountFromCreationTheKeyStopsWorkingAtTheExpiryTime),
        );
        let mut preset = draft.expiration_preset;
        let changed = ui.with_theme(crate::ui::theme::segmented_theme(&ui.theme()), |ui| {
            ui.segmented(&mut preset)
                .aria_label(t(lang, TextKey::Expiration))
                .children(|group| {
                    for (value, label) in [
                        (ApiKeyExpirationPreset::Never, TextKey::Never),
                        (ApiKeyExpirationPreset::Days7, TextKey::K7Days),
                        (ApiKeyExpirationPreset::Days30, TextKey::K30Days),
                        (ApiKeyExpirationPreset::Days90, TextKey::K90Days),
                        (ApiKeyExpirationPreset::Custom, TextKey::Custom),
                    ] {
                        group.item(value, t(lang, label));
                    }
                })
        });
        if changed {
            draft.expiration_preset = preset;
        }
        if draft.expiration_preset == ApiKeyExpirationPreset::Custom {
            ui.field(t(lang, TextKey::ExpiresAt).to_owned())
                .children(|ui| {
                    ui.text_input(&mut draft.expires_at)
                        .disabled(disabled)
                        .mono()
                        .placeholder("2027-01-02T03:04");
                });
        }
        if let Some(key) = issues.expiration {
            error_line(ui, t(lang, key));
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn api_key_quota(
    ui: &mut Ui<'_>,
    lang: Lang,
    compact: bool,
    draft: &mut AddApiKeyDraft,
    issues: DraftIssues,
    usd_cny_rate: f64,
    disabled: bool,
) {
    // 额度设置。
    ui.column().w_fill().gap(6.0).children(|ui| {
        section_title(
            ui,
            lang,
            TextKey::QuotaSettings,
            Some(TextKey::LeaveBothEmptyForUnlimitedQuotaCostAndAllTimeTokenQuotasAreEnfor),
        );
        let columns = if compact { 1 } else { 3 };
        ui.grid_cols(columns)
            .w_fill()
            .min_w(0.0)
            .gap(10.0)
            .children(|ui| {
                // 统计窗口。
                let mut window_value = draft.quota_window.as_str().to_owned();
                let mut window_options: Vec<(String, String)> = vec![
                    ("total".to_owned(), t(lang, TextKey::AllTime).to_owned()),
                    (
                        QuotaWindowChoice::Preset(
                            wr_viewmodel::api_keys::QuotaWindowPreset::Minute,
                        )
                        .as_str()
                        .to_owned(),
                        t(lang, TextKey::PerMinute).to_owned(),
                    ),
                    (
                        QuotaWindowChoice::Preset(wr_viewmodel::api_keys::QuotaWindowPreset::Hour)
                            .as_str()
                            .to_owned(),
                        t(lang, TextKey::PerHour).to_owned(),
                    ),
                    (
                        QuotaWindowChoice::Preset(wr_viewmodel::api_keys::QuotaWindowPreset::Day)
                            .as_str()
                            .to_owned(),
                        t(lang, TextKey::PerDay).to_owned(),
                    ),
                    (
                        QuotaWindowChoice::Preset(wr_viewmodel::api_keys::QuotaWindowPreset::Week)
                            .as_str()
                            .to_owned(),
                        t(lang, TextKey::PerWeek).to_owned(),
                    ),
                    (
                        QuotaWindowChoice::Preset(wr_viewmodel::api_keys::QuotaWindowPreset::Month)
                            .as_str()
                            .to_owned(),
                        t(lang, TextKey::PerMonth).to_owned(),
                    ),
                ];
                if draft.quota_window == QuotaWindowChoice::Custom {
                    window_options.push((
                        "custom".to_owned(),
                        format!(
                            "{} ({})",
                            t(lang, TextKey::Custom),
                            format_quota_window_duration(draft.quota_window_custom_ms)
                        ),
                    ));
                }
                let window_label = t(lang, TextKey::StatisticsWindow).to_owned();
                let window_changed = ui.field(window_label.clone()).children(|ui| {
                    ui.select_adaptive(&mut window_value, &window_options)
                        .w_fill()
                        .disabled(disabled)
                        .aria_label(window_label)
                        .changed()
                });
                if window_changed && let Some(choice) = QuotaWindowChoice::parse(&window_value) {
                    if choice != QuotaWindowChoice::Custom {
                        draft.quota_window_custom_ms = None;
                    }
                    draft.quota_window = choice;
                }

                // 金额限额（与 Token 共用统计窗口）；币种切换收进字段标题行。
                let cost_error = issues.quota_cost.map(|key| t(lang, key).to_owned());
                let cost_label = t(lang, TextKey::CostQuota).to_owned();
                ui.column().w_fill().min_w(0.0).gap(6.0).children(|ui| {
                    ui.row()
                        .w_fill()
                        .min_w(0.0)
                        .items_center()
                        .gap(8.0)
                        .children(|ui| {
                            ui.text(cost_label.clone()).font_medium();
                            let mut currency = draft.quota_cost_currency;
                            let currency_changed = ui.with_theme(
                                crate::ui::theme::inline_segmented_theme(&ui.theme()),
                                |ui| {
                                    ui.segmented(&mut currency)
                                        .small()
                                        .aria_label(t(lang, TextKey::Currency))
                                        .children(|group| {
                                            group.item(DisplayCurrency::Cny, "CNY");
                                            group.item(DisplayCurrency::Usd, "USD");
                                        })
                                },
                            );
                            if currency_changed && !disabled {
                                switch_cost_currency(draft, currency, usd_cny_rate);
                            }
                        });
                    let mut input_theme = ui.theme();
                    if cost_error.is_some() {
                        input_theme.border = input_theme.danger;
                        input_theme.ring = input_theme.danger;
                    }
                    ui.with_theme(input_theme, |ui| {
                        ui.text_input(&mut draft.quota_cost)
                            .w_fill()
                            .disabled(disabled)
                            .aria_label(cost_label.clone())
                            .placeholder(t(lang, TextKey::Unlimited).to_owned());
                    });
                    if let Some(error) = cost_error {
                        let danger = ui.theme().danger;
                        ui.text(error).text_size(11.0).text_color(danger);
                    }
                });

                // Token 限额。
                let token_error = issues.quota_tokens.map(|key| t(lang, key).to_owned());
                ui.field(t(lang, TextKey::TokenQuota).to_owned())
                    .when_some(token_error, |field, error| field.error(error))
                    .children(|ui| {
                        ui.text_input(&mut draft.quota_tokens)
                            .w_fill()
                            .disabled(disabled)
                            .mono()
                            .placeholder(t(lang, TextKey::Unlimited).to_owned());
                    });
            });
    });
}

#[allow(clippy::too_many_arguments)]
fn api_key_model_restrictions(
    ui: &mut Ui<'_>,
    lang: Lang,
    draft: &mut AddApiKeyDraft,
    model_options: &[String],
    models_open: &mut bool,
    model_query: &mut String,
    disabled: bool,
) {
    let theme = ui.theme();
    // 模型限制（轻量折叠：标题行 + 问号提示 + 展开区）。
    ui.column().w_fill().gap(6.0).children(|ui| {
        ui.row().items_center().gap(6.0).children(|ui| {
            let chevron = if *models_open {
                "ChevronDown"
            } else {
                "ChevronRight"
            };
            let label = t(lang, TextKey::ModelRestrictions).to_owned();
            if ui
                .button(label.clone())
                .icon(icons::icon_source(chevron, theme.muted_foreground))
                .ghost()
                .small()
                .aria_label(label)
                .clicked()
            {
                *models_open = !*models_open;
            }
            field_label_hint(ui, t(lang, TextKey::LeaveEmptyToAllowAllModels));
            if !draft.models.is_empty() {
                ui.spacer();
                let count = draft.models.len();
                let key = if count == 1 {
                    TextKey::ModelCountSingular
                } else {
                    TextKey::ModelCountPlural
                };
                ui.text(format!("{count} {}", t(lang, key)))
                    .text_size(11.0)
                    .text_color(theme.muted_foreground);
            }
        });
        if !*models_open {
            return;
        }
        ui.container(
            Style::column()
                .w_fill()
                .min_w(0.0)
                .gap(6.0)
                .p(10.0)
                .rounded(theme.radius)
                .border(1.0, theme.border)
                .bg(crate::ui::theme::tokens(&theme).surface_inset),
        )
        .children(|ui| {
            if model_options.len() > 8 {
                let search_label = t(lang, TextKey::SearchModels).to_owned();
                ui.text_input(model_query)
                    .small()
                    .disabled(disabled)
                    .icon(icons::icon_source("Search", theme.muted_foreground))
                    .aria_label(search_label.clone())
                    .placeholder(search_label);
            }
            if !draft.models.is_empty() {
                ui.row().w_fill().justify_end().children(|ui| {
                    if ui
                        .button(t(lang, TextKey::ClearSelection))
                        .ghost()
                        .small()
                        .disabled(disabled)
                        .clicked()
                    {
                        draft.models.clear();
                    }
                });
            }
            let normalized_query = model_query.trim().to_lowercase();
            let orphaned: Vec<String> = draft
                .models
                .iter()
                .filter(|model| !model_options.contains(model))
                .cloned()
                .collect();
            let filtered: Vec<&String> = model_options
                .iter()
                .filter(|model| {
                    normalized_query.is_empty() || model.to_lowercase().contains(&normalized_query)
                })
                .collect();
            ui.scroll().w_fill().max_h(176.0).children(|ui| {
                ui.column().w_fill().gap(4.0).children(|ui| {
                    for id in &orphaned {
                        let mut checked = true;
                        let label = format!("{id} · {}", t(lang, TextKey::NoLongerExists));
                        if ui
                            .checkbox(&mut checked, label)
                            .disabled(disabled)
                            .changed()
                            && !checked
                        {
                            draft.models.retain(|model| model != id);
                        }
                    }
                    for id in &filtered {
                        let mut checked = draft.models.contains(*id);
                        if ui
                            .checkbox(&mut checked, (*id).clone())
                            .disabled(disabled)
                            .changed()
                        {
                            if checked {
                                draft.models.push((*id).clone());
                            } else {
                                draft.models.retain(|model| model != *id);
                            }
                        }
                    }
                    if filtered.is_empty() && orphaned.is_empty() {
                        let key = if model_options.is_empty() {
                            TextKey::NoModelsAvailable
                        } else {
                            TextKey::NoMatchingModels
                        };
                        ui.text(t(lang, key).to_owned())
                            .text_size(11.0)
                            .text_color(theme.muted_foreground);
                    }
                });
            });
        });
    });
}

fn api_key_source_scope(
    ui: &mut Ui<'_>,
    lang: Lang,
    draft: &mut AddApiKeyDraft,
    issues: DraftIssues,
    disabled: bool,
) {
    ui.column().w_fill().gap(6.0).children(|ui| {
        section_title(
            ui,
            lang,
            TextKey::RequestSource,
            Some(TextKey::RequestSourceHint),
        );
        let mut scope = draft.allowed_source;
        let changed = ui.with_theme(crate::ui::theme::segmented_theme(&ui.theme()), |ui| {
            ui.segmented(&mut scope)
                .aria_label(t(lang, TextKey::RequestSource).to_owned())
                .children(|group| {
                    group.item(None, t(lang, TextKey::All));
                    group.item(Some(RequestSource::Local), t(lang, TextKey::LocalOnly));
                    group.item(
                        Some(RequestSource::External),
                        t(lang, TextKey::ExternalOnly),
                    );
                })
        });
        if changed {
            draft.allowed_source = scope;
        }
        section_title(ui, lang, TextKey::AllowedIps, Some(TextKey::AllowedIpsHint));
        ui.text_input(&mut draft.allowed_ips)
            .disabled(disabled)
            .aria_label(t(lang, TextKey::AllowedIps).to_owned())
            .placeholder("192.168.1.7, 10.118.0.0/16");
        if let Some(key) = issues.allowed_ips {
            error_line(ui, t(lang, key));
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn form_fields(
    ui: &mut Ui<'_>,
    lang: Lang,
    compact: bool,
    draft: &mut AddApiKeyDraft,
    name_touched: &mut bool,
    issues: DraftIssues,
    model_options: &[String],
    models_open: &mut bool,
    model_query: &mut String,
    usd_cny_rate: f64,
    disabled: bool,
) {
    api_key_basic_info(ui, lang, draft, name_touched, issues, disabled);
    api_key_source_scope(ui, lang, draft, issues, disabled);
    api_key_expiration(ui, lang, draft, issues, disabled);
    api_key_quota(ui, lang, compact, draft, issues, usd_cny_rate, disabled);
    api_key_model_restrictions(
        ui,
        lang,
        draft,
        model_options,
        models_open,
        model_query,
        disabled,
    );
}
