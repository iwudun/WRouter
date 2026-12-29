//! 聚合模型编辑面板（方案 §9.1 / §9.2，对齐 `model-group-panel.tsx`）：
//! 头部（调用名 / 启用开关 / 删除）+ 聚合名 / 路由策略 / 目标模型池（拖拽排序、
//! 快捷添加弹窗、自定义添加草稿行）+ L5 供应商变更草稿行。

use crate::ui::components::select::UiSelectExt;
use cpui::{Color, Style, Ui};
use wr_viewmodel::dto::config::ModelGroupConfig;
use wr_viewmodel::dto::providers::GatewayProviderConfig;
use wr_viewmodel::model_groups::{
    distinct_provider_model_names, model_group_name_conflict, model_group_target_weight,
    providers_serving_model,
};

use crate::features::config::ConfigKernel;
use crate::features::model_groups::ModelGroupsContext;
use crate::features::model_groups::model::TargetIdentity;
use crate::features::model_groups::state::{
    ModelGroupsUiState, TargetRow, group_enabled, provider_key, target_availability, target_rows,
};
use crate::ui::components::dialog::close_dialog_button;
use crate::ui::components::field::field_label_hint;
use crate::ui::format::format_weight;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

pub const QUICK_ADD_DIALOG_KEY: &str = "model-group-quick-add";

const STRATEGY_LABELS: [(&str, TextKey); 3] = [
    ("first", TextKey::PrimaryBackup),
    ("weighted", TextKey::LoadBalancing),
    ("sticky", TextKey::SessionSticky),
];

fn strategy_hint_key(strategy: &str) -> TextKey {
    match strategy {
        "weighted" => TextKey::PickATargetAtRandomByWeightAcrossAllEnabledTargets,
        "sticky" => TextKey::KeepTheLastSuccessfulTargetForTheSameSessionRePickWhenItGoesUnhe,
        _ => TextKey::TryTargetsInListOrderTopFirstFallToTheNextOnFailure,
    }
}

/// 权重输入提交：空 = 0；有限数 ≥ 0 保留，负数按 0（对齐 `onWeightCommit`）。
fn parse_weight(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Some(0.0);
    }
    trimmed
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
        .map(|value| if value >= 0.0 { value } else { 0.0 })
}

fn provider_label(provider: &GatewayProviderConfig, lang: Lang) -> String {
    if let Some(name) = provider
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        return name.to_owned();
    }
    if let Some(id) = provider
        .id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        return id.to_owned();
    }
    t(lang, TextKey::Unnamed).to_owned()
}

fn provider_options(providers: &[GatewayProviderConfig], lang: Lang) -> Vec<(String, String)> {
    providers
        .iter()
        .map(|provider| (provider_key(provider), provider_label(provider, lang)))
        .filter(|(value, _)| !value.is_empty())
        .collect()
}

fn models_for_provider(providers: &[GatewayProviderConfig], provider_id: &str) -> Vec<String> {
    providers
        .iter()
        .find(|provider| provider_key(provider) == provider_id.trim())
        .map(|provider| {
            provider
                .models_slice()
                .iter()
                .map(|model| model.trim().to_owned())
                .filter(|model| !model.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn occupied_key(provider_id: &str, model: &str) -> String {
    format!("{}|{}", provider_id.trim(), model.trim().to_lowercase())
}

fn occupied_keys(
    group: &ModelGroupConfig,
    state: &ModelGroupsUiState,
    skip_draft: Option<u64>,
) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for target in &group.targets {
        if !target.provider_id.is_empty() && !target.model.is_empty() {
            keys.push(occupied_key(&target.provider_id, &target.model));
        }
    }
    for draft in &state.drafts {
        if skip_draft == Some(draft.key) {
            continue;
        }
        if !draft.provider_id.is_empty() && !draft.model.is_empty() {
            keys.push(occupied_key(&draft.provider_id, &draft.model));
        }
    }
    keys
}

fn formal_index(group: &ModelGroupConfig, identity: &TargetIdentity) -> Option<usize> {
    group
        .targets
        .iter()
        .position(|target| identity.matches(target))
}

fn section_label(ui: &mut Ui<'_>, lang: Lang, label: TextKey, hint: Option<TextKey>) {
    ui.row().items_center().gap(4.0).children(|ui| {
        ui.text(t(lang, label).to_owned())
            .text_size(12.5)
            .font_medium();
        if let Some(hint) = hint {
            field_label_hint(ui, t(lang, hint));
        }
    });
}

/// 渲染当前激活分组的编辑面板（未选中时显示空态提示）。
pub fn view(
    ui: &mut Ui<'_>,
    state: &mut ModelGroupsUiState,
    kernel: &mut ConfigKernel,
    groups: &[ModelGroupConfig],
    providers: &[GatewayProviderConfig],
    ctx: &ModelGroupsContext,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let Some(group) = state.active_group(kernel) else {
        ui.column()
            .w_fill()
            .fill()
            .min_w(0.0)
            .min_h(0.0)
            .items_center()
            .justify_center()
            .gap(8.0)
            .children(|ui| {
                icons::draw(ui, "Layers3", 32.0, theme.muted_foreground.alpha(0.45));
                ui.text(t(lang, TextKey::SelectAModelGroupToViewDetails).to_owned())
                    .text_size(13.0)
                    .text_color(theme.muted_foreground);
            });
        return;
    };
    let editable = kernel.can_edit();
    let disabled = !editable;
    if state.name_owner_id.as_deref() != Some(group.id.as_str()) {
        state.name_owner_id = Some(group.id.clone());
        state.name_draft = group.name.clone();
    }

    let panel_error = state
        .group_error
        .map(|key| t(lang, key).to_owned())
        .or_else(|| kernel.error().map(str::to_owned));

    ui.column()
        .w_fill()
        .fill()
        .min_w(0.0)
        .min_h(0.0)
        .children(|ui| {
            panel_header(ui, state, kernel, &group, disabled, lang);
            ui.separator();
            let mut body = |ui: &mut Ui<'_>| {
                ui.column()
                    .w_fill()
                    .min_w(0.0)
                    .gap(14.0)
                    .p(16.0)
                    .children(|ui| {
                        if let Some(error) = panel_error.as_deref() {
                            ui.alert(error.to_owned()).danger();
                        }

                        // ---- 聚合名：只读 WRouter 前缀 + 可输入名称（失焦 / 回车提交） ----
                        ui.column().w_fill().min_w(0.0).gap(6.0).children(|ui| {
                            section_label(
                    ui,
                    lang,
                    TextKey::GroupName,
                    Some(TextKey::ClientsCallThisAggregateAsWRouterNameItResolvesToTheTargetModels),
                );
                            ui.row()
                                .w_fill()
                                .min_w(0.0)
                                .items_center()
                                .gap(8.0)
                                .children(|ui| {
                                    ui.container(
                                        Style::row()
                                            .w(92.0)
                                            .h(30.0)
                                            .items_center()
                                            .justify_center()
                                            .rounded(theme.radius)
                                            .border(1.0, theme.border)
                                            .bg(theme.muted.alpha(0.5)),
                                    )
                                    .children(|ui| {
                                        ui.text("WRouter")
                                            .text_size(12.5)
                                            .text_color(theme.muted_foreground);
                                    });
                                    ui.text("/")
                                        .text_size(12.5)
                                        .text_color(theme.muted_foreground);
                                    let response = {
                                        ui.text_input(&mut state.name_draft)
                                            .w_fill()
                                            .disabled(disabled)
                                            .aria_label(t(lang, TextKey::GroupName).to_owned())
                                            .placeholder(t(lang, TextKey::EGSmartRouter).to_owned())
                                            .response()
                                    };
                                    if !disabled && (response.submitted() || response.lost_focus())
                                    {
                                        let value = state.name_draft.clone();
                                        state.rename_active(kernel, &value);
                                    }
                                });
                            if model_group_name_conflict(&state.name_draft, groups, Some(&group.id))
                                .is_some()
                            {
                                ui.row().items_center().gap(6.0).children(|ui| {
                                    icons::draw(ui, "TriangleAlert", 14.0, theme.danger);
                                    ui.text(
                                        t(lang, TextKey::ModelGroupNameAlreadyExists).to_owned(),
                                    )
                                    .text_size(11.0)
                                    .text_color(theme.danger);
                                });
                            }
                        });

                        // ---- 路由策略 ----
                        let strategy = group
                            .strategy
                            .as_deref()
                            .filter(|value| matches!(*value, "first" | "weighted" | "sticky"))
                            .unwrap_or("first");
                        ui.column().w_fill().min_w(0.0).gap(6.0).children(|ui| {
                            section_label(
                                ui,
                                lang,
                                TextKey::RoutingStrategy,
                                Some(strategy_hint_key(strategy)),
                            );
                            let options: Vec<(String, String)> = STRATEGY_LABELS
                                .iter()
                                .map(|(value, label)| {
                                    ((*value).to_owned(), t(lang, *label).to_owned())
                                })
                                .collect();
                            let mut selected = strategy.to_owned();
                            let changed = ui
                                .select_adaptive(&mut selected, &options)
                                .w(240.0)
                                .disabled(disabled)
                                .aria_label(t(lang, TextKey::RoutingStrategy).to_owned())
                                .changed();
                            if changed && !disabled {
                                state.set_strategy(kernel, &selected);
                            }
                        });

                        // ---- 目标模型池 ----
                        target_pool(ui, state, kernel, &group, groups, providers, disabled, ctx);
                    });
            };
            if ctx.compact {
                body(ui);
            } else {
                ui.scroll()
                    .w_fill()
                    .min_w(0.0)
                    .fill()
                    .min_h(0.0)
                    .children(|ui| body(ui));
            }
        });

    quick_add_dialog(ui, state, kernel, providers, ctx);
}

fn panel_header(
    ui: &mut Ui<'_>,
    state: &mut ModelGroupsUiState,
    kernel: &mut ConfigKernel,
    group: &ModelGroupConfig,
    disabled: bool,
    lang: Lang,
) {
    let theme = ui.theme();
    let title = if group.name.trim().is_empty() {
        t(lang, TextKey::ModelGroup).to_owned()
    } else {
        format!("WRouter/{}", group.name.trim())
    };
    ui.container(
        Style::row()
            .w_fill()
            .min_w(0.0)
            .h(48.0)
            .px(16.0)
            .items_center()
            .gap(8.0),
    )
    .children(|ui| {
        ui.container(
            Style::row()
                .w(30.0)
                .h(30.0)
                .items_center()
                .justify_center()
                .rounded(theme.radius)
                .bg(theme.accent.alpha(0.12)),
        )
        .children(|ui| {
            icons::draw(ui, "Blend", 16.0, theme.accent);
        });
        ui.text(title)
            .text_size(14.0)
            .font_semibold()
            .truncate()
            .tooltip(format!("WRouter/{}", group.name.trim()));
        ui.badge(t(lang, TextKey::AggregateModel))
            .primary()
            .tooltip(t(lang, TextKey::AggregateModel).to_owned());
        ui.spacer();
        let enabled = group_enabled(group);
        if let Some(next) =
            crate::ui::components::enabled_toggle::enabled_toggle(ui, enabled, disabled, lang)
        {
            state.set_enabled(kernel, &group.id, next);
        }
        let delete_label = t(lang, TextKey::DeleteModelGroup).to_owned();
        if ui
            .button("")
            .icon(icons::icon_source("Trash2", theme.foreground.alpha(0.85)))
            .icon_only()
            .ghost()
            .small()
            .disabled(disabled)
            .tooltip(delete_label.clone())
            .aria_label(delete_label)
            .clicked()
        {
            state.delete_group_id = Some(group.id.clone());
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn target_pool(
    ui: &mut Ui<'_>,
    state: &mut ModelGroupsUiState,
    kernel: &mut ConfigKernel,
    group: &ModelGroupConfig,
    groups: &[ModelGroupConfig],
    providers: &[GatewayProviderConfig],
    disabled: bool,
    ctx: &ModelGroupsContext,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let _ = groups;

    ui.column().w_fill().min_w(0.0).gap(6.0).children(|ui| {
        ui.row()
            .w_fill()
            .min_w(0.0)
            .flex_wrap()
            .items_center()
            .gap(6.0)
            .children(|ui| {
                section_label(
                    ui,
                    lang,
                    TextKey::TargetModelPool,
                    Some(TextKey::PriorityFollowsListOrderTheHigherUpTheEarlierItIsTried),
                );
                ui.spacer();
                if ui
                    .button(t(lang, TextKey::QuickAdd))
                    .outline()
                    .small()
                    .icon(icons::icon_source("Wand2", theme.foreground))
                    .disabled(disabled)
                    .clicked()
                {
                    state.open_quick_add();
                }
                if ui
                    .button(t(lang, TextKey::CustomAdd))
                    .outline()
                    .small()
                    .icon(icons::icon_source("Plus", theme.foreground))
                    .disabled(disabled)
                    .clicked()
                {
                    state.add_pending_target();
                }
            });

        ui.container(
            Style::column()
                .w_fill()
                .min_w(0.0)
                .gap(6.0)
                .p(8.0)
                .rounded(theme.radius)
                .border(1.0, theme.border)
                .bg(theme.muted.alpha(0.2)),
        )
        .children(|ui| {
            let mut rows = target_rows(group, &state.drafts);
            if rows.is_empty() {
                ui.column().w_fill().items_center().py(16.0).children(|ui| {
                    ui.text(t(lang, TextKey::NoTargetModelsYet).to_owned())
                        .text_size(12.5)
                        .text_color(theme.muted_foreground);
                });
            }
            let moved = ui
                .reorderable(&mut rows, |row| row.key())
                .w_fill()
                .gap(6.0)
                .show(|ui, row, _| {
                    render_target_row(ui, state, kernel, group, providers, disabled, ctx, row);
                });
            if moved.is_some()
                && !disabled
                && state.commit_row_order(kernel, &rows)
                && let Some(active) = state.active_group(kernel)
            {
                // 提交后组快照由下一帧刷新；这里保持本帧其余 UI 使用原快照。
                let _ = active;
            }

            if group.strategy.as_deref() == Some("weighted") && !group.targets.is_empty() {
                ui.separator();
                let total: f64 = group.targets.iter().map(model_group_target_weight).sum();
                ui.row().items_center().gap(6.0).children(|ui| {
                    ui.text(format!("{}:", t(lang, TextKey::TotalWeight)))
                        .text_size(11.0)
                        .text_color(theme.muted_foreground);
                    ui.badge(format_weight(total));
                });
            }
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn target_provider_select(
    ui: &mut Ui<'_>,
    state: &mut ModelGroupsUiState,
    kernel: &mut ConfigKernel,
    group: &ModelGroupConfig,
    row: &mut TargetRow,
    provider_missing: bool,
    provider_value: &str,
    provider_opts: &[(String, String)],
    provider_label_text: &str,
    disabled: bool,
) -> String {
    // ---- 供应商选择 ----
    let mut provider_select = if provider_missing {
        vec![(provider_value.to_owned(), provider_value.to_owned())]
    } else {
        Vec::new()
    };
    provider_select.extend(provider_opts.iter().cloned());
    let mut provider_now = provider_value.to_owned();
    let provider_changed = {
        let mut select = ui
            .select_adaptive(&mut provider_now, &provider_select)
            .w(160.0)
            .small()
            .disabled(disabled)
            .aria_label(provider_label_text);
        if provider_missing {
            select = select.aria_label(provider_label_text);
        }
        select.changed()
    };
    if provider_changed && !disabled {
        match row {
            TargetRow::Formal { .. } => {
                let identity = TargetIdentity::of(match row {
                    TargetRow::Formal { target } => target,
                    _ => unreachable!(),
                });
                if let Some(index) = formal_index(group, &identity)
                    && state.begin_target_provider_change(kernel, index, &provider_now)
                {
                    // 行进入未选齐草稿态（不落库）。
                }
            }
            TargetRow::Draft { key, .. } => {
                state.update_draft_provider(*key, &provider_now);
            }
        }
    }
    provider_now
}

#[allow(clippy::too_many_arguments)]
fn target_model_select(
    ui: &mut Ui<'_>,
    state: &mut ModelGroupsUiState,
    kernel: &mut ConfigKernel,
    group: &ModelGroupConfig,
    row: &mut TargetRow,
    providers: &[GatewayProviderConfig],
    provider_now: &str,
    model_missing: bool,
    model_value: &str,
    model_label_text: &str,
    lang: Lang,
    disabled: bool,
) {
    // ---- 模型选择 ----
    let models = models_for_provider(providers, provider_now);
    let skip_draft = match row {
        TargetRow::Draft { key, .. } => Some(*key),
        TargetRow::Formal { .. } => None,
    };
    let occupied = occupied_keys(group, state, skip_draft);
    let own_model_lower = model_value.trim().to_lowercase();
    let mut options: Vec<(String, String)> =
        vec![(String::new(), t(lang, TextKey::SelectModel).to_owned())];
    if model_missing && !model_value.trim().is_empty() {
        options.push((model_value.to_owned(), model_value.to_owned()));
    }
    let mut disabled_values: Vec<String> = Vec::new();
    for model in &models {
        options.push((model.clone(), model.clone()));
        let is_own = model.trim().to_lowercase() == own_model_lower;
        if !is_own
            && occupied.contains(&occupied_key(provider_now, model))
            && !matches!(row, TargetRow::Formal { .. } if false)
        {
            disabled_values.push(model.clone());
        }
    }
    // 正式行：自身当前模型不禁用（即使与自身相同，occupied 里仅自身一条）；
    // 上面已排除 own_model_lower。草稿行同理。
    let _ = &mut disabled_values;
    let mut model_now = model_value.to_owned();
    let model_disabled = disabled || provider_now.trim().is_empty();
    let model_changed = ui
        .select_adaptive(&mut model_now, &options)
        .w(200.0)
        .small()
        .disabled(model_disabled)
        .disabled_options(&disabled_values)
        .aria_label(model_label_text)
        .changed();
    if model_changed && !model_disabled {
        match row {
            TargetRow::Formal { target } => {
                let identity = TargetIdentity::of(target);
                if let Some(index) = formal_index(group, &identity) {
                    state.update_target_model(kernel, index, &model_now);
                }
            }
            TargetRow::Draft { key, .. } => {
                let key = *key;
                state.update_draft_model(kernel, key, &model_now);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn target_weight_and_status(
    ui: &mut Ui<'_>,
    state: &mut ModelGroupsUiState,
    kernel: &mut ConfigKernel,
    group: &ModelGroupConfig,
    row: &mut TargetRow,
    provider_missing: bool,
    model_missing: bool,
    weight_label_text: &str,
    remove_label: &str,
    disabled: bool,
    lang: Lang,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    // ---- 权重 / 状态点 / 移除 ----
    match row {
        TargetRow::Formal { target } => {
            let identity = TargetIdentity::of(target);
            let index = formal_index(group, &identity);
            ui.text(weight_label_text).text_size(11.0).text_color(muted);
            let weight_key = TargetRow::Formal {
                target: target.clone(),
            }
            .key();
            let current_weight = model_group_target_weight(target);
            let mut text = state
                .weight_drafts
                .get(&weight_key)
                .cloned()
                .unwrap_or_else(|| format_weight(current_weight));
            let response = {
                ui.text_input(&mut text)
                    .mono()
                    .small()
                    .w(64.0)
                    .disabled(disabled)
                    .aria_label(weight_label_text)
                    .response()
            };
            if response.changed() && !disabled {
                state.weight_drafts.insert(weight_key.clone(), text.clone());
            }
            if (response.submitted() || response.lost_focus()) && !disabled {
                state.weight_drafts.remove(&weight_key);
                if let Some(weight) = parse_weight(&text)
                    && let Some(index) = index
                {
                    state.update_target_weight(kernel, index, weight);
                }
            }
            let missing = provider_missing || model_missing;
            let missing_title = if provider_missing {
                t(lang, TextKey::ProviderHasBeenRemoved).to_owned()
            } else {
                t(lang, TextKey::ModelHasBeenRemovedFromTheProvider).to_owned()
            };
            let dot_color = if missing {
                theme.warning
            } else {
                theme.success
            };
            status_dot(ui, dot_color, missing, &missing_title, lang);
            if ui
                .button("")
                .icon(icons::icon_source("Trash2", muted))
                .icon_only()
                .ghost()
                .small()
                .disabled(disabled)
                .tooltip(remove_label)
                .aria_label(remove_label)
                .clicked()
                && let Some(index) = index
                && !disabled
            {
                state.remove_target(kernel, index);
            }
        }
        TargetRow::Draft { key, replaces, .. } => {
            if let Some(replaces) = replaces.as_ref() {
                let original = group.targets.iter().find(|target| replaces.matches(target));
                let weight = original.map(model_group_target_weight).unwrap_or(1.0);
                ui.text(format_weight(weight))
                    .mono()
                    .text_size(11.0)
                    .text_color(muted);
            }
            let draft_key = *key;
            if ui
                .button("")
                .icon(icons::icon_source("Trash2", muted))
                .icon_only()
                .ghost()
                .small()
                .disabled(disabled)
                .tooltip(remove_label)
                .aria_label(remove_label)
                .clicked()
                && !disabled
            {
                state.remove_draft(draft_key);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_target_row(
    ui: &mut Ui<'_>,
    state: &mut ModelGroupsUiState,
    kernel: &mut ConfigKernel,
    group: &ModelGroupConfig,
    providers: &[GatewayProviderConfig],
    disabled: bool,
    ctx: &ModelGroupsContext,
    row: &mut TargetRow,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let provider_opts = provider_options(providers, lang);
    let provider_label_text = t(lang, TextKey::Provider).to_owned();
    let model_label_text = t(lang, TextKey::Model).to_owned();
    let weight_label_text = t(lang, TextKey::LoadBalancingWeight).to_owned();
    let remove_label = t(lang, TextKey::RemoveTarget).to_owned();

    let (is_draft, provider_value, model_value, provider_missing, model_missing, row_key) =
        match row {
            TargetRow::Formal { target } => {
                let identity = TargetIdentity::of(target);
                let (provider_missing, model_missing) = target_availability(target, providers);
                (
                    false,
                    target.provider_id.clone(),
                    target.model.clone(),
                    provider_missing,
                    model_missing,
                    identity,
                )
            }
            TargetRow::Draft {
                key: _,
                provider_id,
                model,
                ..
            } => (
                true,
                provider_id.clone(),
                model.clone(),
                false,
                false,
                TargetIdentity {
                    provider_id: provider_id.trim().to_owned(),
                    model: model.trim().to_lowercase(),
                },
            ),
        };
    let _ = row_key;

    let row_style = if is_draft {
        Style::row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(6.0)
            .px(6.0)
            .py(4.0)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .border_dashed()
            .bg(theme.surface)
    } else {
        Style::row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(6.0)
            .px(6.0)
            .py(4.0)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(theme.surface)
    };

    ui.container(row_style).children(|ui| {
        icons::draw(ui, "GripVertical", 14.0, muted.alpha(0.55));
        let provider_now = target_provider_select(
            ui,
            state,
            kernel,
            group,
            row,
            provider_missing,
            &provider_value,
            &provider_opts,
            &provider_label_text,
            disabled,
        );
        target_model_select(
            ui,
            state,
            kernel,
            group,
            row,
            providers,
            &provider_now,
            model_missing,
            &model_value,
            &model_label_text,
            lang,
            disabled,
        );
        target_weight_and_status(
            ui,
            state,
            kernel,
            group,
            row,
            provider_missing,
            model_missing,
            &weight_label_text,
            &remove_label,
            disabled,
            lang,
        );
    });
}

fn status_dot(ui: &mut Ui<'_>, dot_color: Color, missing: bool, missing_title: &str, lang: Lang) {
    ui.container(Style::row().w(8.0).h(8.0).rounded(4.0).bg(dot_color));
    if missing {
        ui.badge(t(lang, TextKey::Warning))
            .warning()
            .tooltip(missing_title.to_owned());
    }
}

fn quick_add_dialog(
    ui: &mut Ui<'_>,
    state: &mut ModelGroupsUiState,
    kernel: &mut ConfigKernel,
    providers: &[GatewayProviderConfig],
    ctx: &ModelGroupsContext,
) {
    if !state.quick_add_open {
        return;
    }
    let lang = ctx.lang;
    let theme = ui.theme();
    let mut close = false;
    let mut confirm = false;
    let model_names = distinct_provider_model_names(providers);
    let mut model_options: Vec<(String, String)> =
        vec![(String::new(), t(lang, TextKey::SelectModel).to_owned())];
    model_options.extend(model_names.iter().map(|name| (name.clone(), name.clone())));

    ui.open_dialog(QUICK_ADD_DIALOG_KEY);
    {
        let mut quick_model = state.quick_model.clone();
        let mut quick_selected = state.quick_selected.clone();
        let _ = ui
            .dialog(QUICK_ADD_DIALOG_KEY)
            .title(t(lang, TextKey::QuickAddTargetModels).to_owned())
            .children(|ui| {
                close |= close_dialog_button(ui, lang);
                ui.text(
                    t(
                        lang,
                        TextKey::PickAModelNameAndCheckTheProvidersToAddOneTargetWillBeAddedPerCh,
                    )
                    .to_owned(),
                )
                .text_size(11.0)
                .text_color(theme.muted_foreground);
                let select_label = t(lang, TextKey::SelectModel).to_owned();
                let changed = ui.field(t(lang, TextKey::Model).to_owned()).children(|ui| {
                    ui.select_adaptive(&mut quick_model, &model_options)
                        .w_fill()
                        .aria_label(select_label)
                        .changed()
                });
                if changed {
                    state.pick_quick_model(providers, &quick_model);
                    quick_model = state.quick_model.clone();
                    quick_selected = state.quick_selected.clone();
                }
                if !quick_model.is_empty() {
                    let quick_providers = providers_serving_model(providers, &quick_model);
                    if quick_providers.is_empty() {
                        ui.text(t(lang, TextKey::NoProviderServesThisModel).to_owned())
                            .text_size(11.0)
                            .text_color(theme.muted_foreground);
                    } else {
                        ui.column().w_fill().min_w(0.0).gap(6.0).children(|ui| {
                            ui.row().w_fill().items_center().children(|ui| {
                                ui.text(t(lang, TextKey::Providers).to_uppercase())
                                    .text_size(11.0)
                                    .font_medium()
                                    .text_color(theme.muted_foreground);
                                ui.spacer();
                                if ui
                                    .button(t(lang, TextKey::SelectAll))
                                    .ghost()
                                    .small()
                                    .clicked()
                                {
                                    quick_selected = quick_providers
                                        .iter()
                                        .map(|provider| provider_key(provider))
                                        .collect();
                                }
                                if ui
                                    .button(t(lang, TextKey::ClearAll))
                                    .ghost()
                                    .small()
                                    .clicked()
                                {
                                    quick_selected.clear();
                                }
                            });
                            ui.column().w_fill().min_w(0.0).gap(4.0).children(|ui| {
                                for provider in &quick_providers {
                                    let key = provider_key(provider);
                                    let mut checked = quick_selected.contains(&key);
                                    let label = provider_label(provider, lang);
                                    if ui.checkbox(&mut checked, label).changed() {
                                        if checked {
                                            quick_selected.push(key);
                                        } else {
                                            quick_selected.retain(|item| item != &key);
                                        }
                                    }
                                }
                            });
                        });
                    }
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
                            .icon(icons::icon_source("Wand2", theme.accent_foreground))
                            .disabled(quick_selected.is_empty())
                            .clicked()
                        {
                            confirm = true;
                        }
                    });
            });
        if changed_quick_selection(&state.quick_selected, &quick_selected) {
            state.quick_selected = quick_selected;
        }
    }
    if ui.dialog_dismissed(QUICK_ADD_DIALOG_KEY) {
        close = true;
    }
    if confirm {
        state.confirm_quick_add(kernel, providers);
        ui.close_dialog(QUICK_ADD_DIALOG_KEY);
    } else if close {
        state.close_quick_add();
        ui.close_dialog(QUICK_ADD_DIALOG_KEY);
    }
}

fn changed_quick_selection(current: &[String], next: &[String]) -> bool {
    current != next
}
