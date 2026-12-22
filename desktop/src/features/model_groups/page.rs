//! 聚合模型标签页内容（方案 §9）：分组列表与编辑面板；外层卡片与模型管理
//! 页标签页由 `features::shell::model_management` 提供（P6 起）。

use cpui::{Style, Ui};
use wr_viewmodel::dto::config::{AppConfig, ModelGroupConfig};

use crate::features::config::ConfigKernel;
use crate::features::model_groups::ModelGroupsContext;
use crate::features::model_groups::model::groups_of;
use crate::features::model_groups::panel;
use crate::features::model_groups::state::{ModelGroupsUiState, group_enabled};
use crate::features::settings::widgets;
use crate::ui::ClipboardFn;
use crate::ui::components::surface;
use crate::ui::feedback;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

pub const DELETE_DIALOG_KEY: &str = "model-group-delete";

/// 渲染模型分组标签页内容（主内容滚动区内）。
pub fn view(
    ui: &mut Ui<'_>,
    state: &mut ModelGroupsUiState,
    clipboard: &mut ClipboardFn,
    kernel: &mut ConfigKernel,
    ctx: &ModelGroupsContext,
) {
    let lang = ctx.lang;
    feedback::tick(ui, &mut state.copied);
    let editable = kernel.can_edit();
    if kernel.draft().is_none() {
        ui.column().w_fill().gap(12.0).children(|ui| {
            widgets::config_missing(ui, lang, kernel.phase());
        });
        return;
    }
    state.sync_active(kernel);
    auto_open_first_group(state, kernel);
    let Some(config) = kernel.draft().cloned() else {
        return;
    };
    let groups = groups_of(&config);
    let providers = config.providers.clone();

    if ctx.compact {
        ui.scroll()
            .w_fill()
            .min_w(0.0)
            .fill()
            .min_h(0.0)
            .children(|ui| {
                ui.column().w_fill().min_w(0.0).children(|ui| {
                    list_pane(ui, state, clipboard, kernel, &groups, editable, lang, false);
                    ui.separator();
                    panel::view(ui, state, kernel, &groups, &providers, ctx);
                });
            });
    } else {
        ui.row()
            .w_fill()
            .fill()
            .min_w(0.0)
            .min_h(0.0)
            .items_stretch()
            .children(|ui| {
                ui.column()
                    .w(320.0)
                    .h_fill()
                    .min_h(0.0)
                    .min_w(0.0)
                    .children(|ui| {
                        list_pane(ui, state, clipboard, kernel, &groups, editable, lang, true);
                    });
                ui.container(
                    Style::column()
                        .w(1.0)
                        .h_fill()
                        .bg(ui.theme().border.alpha(0.6)),
                );
                ui.column()
                    .w_fill()
                    .fill()
                    .min_w(0.0)
                    .min_h(0.0)
                    .children(|ui| {
                        panel::view(ui, state, kernel, &groups, &providers, ctx);
                    });
            });
    }
    delete_dialog(ui, state, kernel, ctx);
}

fn auto_open_first_group(state: &mut ModelGroupsUiState, kernel: &mut ConfigKernel) {
    if state.active_group_id.is_some() {
        return;
    }
    let Some(config) = kernel.draft() else {
        return;
    };
    let groups = groups_of(config);
    let Some(first) = groups.first() else {
        return;
    };
    if state.auto_opened.as_deref() == Some(first.id.as_str()) {
        return;
    }
    let id = first.id.clone();
    state.auto_opened = Some(id.clone());
    state.open_group(kernel, &id);
}

#[allow(clippy::too_many_arguments)]
fn list_pane(
    ui: &mut Ui<'_>,
    state: &mut ModelGroupsUiState,
    clipboard: &mut ClipboardFn,
    kernel: &mut ConfigKernel,
    groups: &[ModelGroupConfig],
    editable: bool,
    lang: Lang,
    scroll_list: bool,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let search_label = t(lang, TextKey::SearchModelGroups).to_owned();
    let add_label = t(lang, TextKey::AddModelGroup).to_owned();
    let add_disabled = !editable || kernel.has_in_flight_save();

    let root = ui.column().w_fill().min_w(0.0);
    let root = if scroll_list {
        root.h_fill().min_h(0.0)
    } else {
        root
    };
    root.children(|ui| {
        ui.row()
            .w_fill()
            .min_w(0.0)
            .h(48.0)
            .items_center()
            .gap(8.0)
            .px(12.0)
            .children(|ui| {
                ui.container(Style::row().w_fill().min_w(0.0))
                    .children(|ui| {
                        ui.text_input(&mut state.query)
                            .icon(icons::icon_source("Search", muted))
                            .aria_label(search_label.clone())
                            .placeholder(search_label.clone());
                    });
                if ui
                    .button("")
                    .icon(icons::icon_source("Plus", theme.accent_foreground))
                    .icon_only()
                    .primary()
                    .disabled(add_disabled)
                    .tooltip(add_label.clone())
                    .aria_label(add_label)
                    .clicked()
                {
                    state.query.clear();
                    state.add_model_group(kernel, lang);
                }
            });
        ui.separator();
        if scroll_list {
            ui.scroll()
                .w_fill()
                .min_w(0.0)
                .fill()
                .min_h(0.0)
                .children(|ui| {
                    list_body(ui, state, clipboard, kernel, groups, editable, lang);
                });
        } else {
            list_body(ui, state, clipboard, kernel, groups, editable, lang);
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn list_body(
    ui: &mut Ui<'_>,
    state: &mut ModelGroupsUiState,
    clipboard: &mut ClipboardFn,
    kernel: &mut ConfigKernel,
    groups: &[ModelGroupConfig],
    editable: bool,
    lang: Lang,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let disabled = !editable;

    if groups.is_empty() {
        ui.column().w_fill().p(8.0).children(|ui| {
            surface::dashed_box(ui).children(|ui| {
                icons::draw(ui, "Layers3", 24.0, muted.alpha(0.45));
                ui.text(t(lang, TextKey::NoModelGroupsConfigured).to_owned())
                    .text_size(12.5)
                    .text_color(muted);
                ui.text(
                    t(
                        lang,
                        TextKey::CombineModelsFromMultipleProvidersBehindOneCallableName,
                    )
                    .to_owned(),
                )
                .text_size(11.0)
                .text_color(muted.alpha(0.8));
                if ui
                    .button(t(lang, TextKey::AddModelGroup))
                    .ghost()
                    .small()
                    .icon(icons::icon_source("Plus", theme.foreground))
                    .disabled(disabled)
                    .clicked()
                {
                    state.query.clear();
                    state.add_model_group(kernel, lang);
                }
            });
        });
        return;
    }

    let normalized = state.query.trim().to_lowercase();
    let query_active = !normalized.is_empty();
    let mut visible: Vec<ModelGroupConfig> = groups
        .iter()
        .filter(|group| {
            !query_active
                || group.name.to_lowercase().contains(&normalized)
                || group
                    .targets
                    .iter()
                    .any(|target| target.model.to_lowercase().contains(&normalized))
        })
        .cloned()
        .collect();
    if visible.is_empty() {
        ui.column().w_fill().px(12.0).py(8.0).children(|ui| {
            ui.text(t(lang, TextKey::NoMatchingModelGroups).to_owned())
                .text_size(11.0)
                .text_color(muted);
        });
        return;
    }

    ui.container(Style::column().w_fill().min_w(0.0).p(8.0))
        .children(|ui| {
            if query_active || disabled {
                ui.column().w_fill().min_w(0.0).gap(2.0).children(|ui| {
                    for group in &visible {
                        model_group_row(ui, state, clipboard, kernel, group, disabled, false, lang);
                    }
                });
            } else {
                let moved = ui
                    .reorderable(&mut visible, |group| group.id.clone())
                    .w_fill()
                    .gap(2.0)
                    .show(|ui, group, _| {
                        model_group_row(ui, state, clipboard, kernel, group, disabled, true, lang);
                    });
                if moved.is_some() {
                    let same = visible.len() == groups.len()
                        && visible
                            .iter()
                            .zip(groups.iter())
                            .all(|(left, right)| left.id == right.id);
                    if !same {
                        let next: Vec<ModelGroupConfig> = visible.to_vec();
                        state.reorder_groups(kernel, next);
                    }
                }
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn model_group_row(
    ui: &mut Ui<'_>,
    state: &mut ModelGroupsUiState,
    clipboard: &mut ClipboardFn,
    kernel: &mut ConfigKernel,
    group: &ModelGroupConfig,
    disabled: bool,
    show_handle: bool,
    lang: Lang,
) {
    let theme = ui.theme();
    let selected = state.active_group_id.as_deref() == Some(group.id.as_str());
    let enabled = group_enabled(group);
    let callable = format!("WRouter/{}", group.name);
    let mut row = ui.container(
        Style::row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(2.0)
            .rounded(theme.radius)
            .px(4.0)
            .py(2.0),
    );
    if selected {
        row = row.bg(crate::ui::theme::accent_soft(&theme).alpha(0.6));
    } else {
        row = row.hover(|style| style.bg(theme.muted.alpha(0.6)));
    }
    row.children(|ui| {
        if show_handle {
            ui.container(Style::row().w(16.0).h(24.0).items_center().justify_center())
                .children(|ui| {
                    icons::draw(ui, "GripVertical", 14.0, theme.muted_foreground.alpha(0.5));
                });
        }
        let state_label = if enabled {
            t(lang, TextKey::Enabled)
        } else {
            t(lang, TextKey::Disabled)
        };
        let aria = format!("{callable} · {state_label}");
        let mut button_theme = theme;
        if selected {
            button_theme.foreground = theme.accent;
        }
        let clicked = ui.with_theme(button_theme, |ui| {
            ui.button(callable.clone())
                .icon(icons::icon_source("Blend", theme.accent))
                .ghost()
                .small()
                .aria_label(aria)
                .tooltip(callable.clone())
                .clicked()
        });
        if clicked && !disabled {
            state.open_group(kernel, &group.id);
        }
        let copy_key = format!("group:{}", group.id);
        let copied = feedback::is_copied(&state.copied, &copy_key);
        let copy_aria = if copied {
            t(lang, TextKey::Copied).to_owned()
        } else {
            t(lang, TextKey::Copy).to_owned()
        };
        if feedback::copy_button(ui, lang, copied, false, copy_aria.clone(), copy_aria)
            && feedback::copy_value(ui, &mut state.copied, clipboard, lang, &copy_key, &callable)
        {
            // 复制成功由 copy_button 的对勾反馈表达，无需额外 Toast。
        }
        let toggle_aria = if enabled {
            t(lang, TextKey::Disable).to_owned()
        } else {
            t(lang, TextKey::Enable).to_owned()
        };
        let dot_color = if enabled {
            theme.success
        } else {
            theme.muted_foreground.alpha(0.45)
        };
        if ui
            .button("")
            .icon(icons::icon_source("Power", dot_color))
            .icon_only()
            .ghost()
            .small()
            .disabled(disabled)
            .tooltip(toggle_aria.clone())
            .aria_label(toggle_aria)
            .clicked()
            && !disabled
        {
            state.set_enabled(kernel, &group.id, !enabled);
        }
    });
}

fn delete_dialog(
    ui: &mut Ui<'_>,
    state: &mut ModelGroupsUiState,
    kernel: &mut ConfigKernel,
    ctx: &ModelGroupsContext,
) {
    let Some(group_id) = state.delete_group_id.clone() else {
        return;
    };
    let lang = ctx.lang;
    let Some(config) = kernel.draft().cloned() else {
        state.delete_group_id = None;
        return;
    };
    let Some(group) = find_group(&config, &group_id) else {
        state.delete_group_id = None;
        return;
    };
    let targets = group
        .targets
        .iter()
        .map(|target| format!("{}/{}", target.provider_id, target.model))
        .collect::<Vec<_>>()
        .join(", ");
    let description = format!(
        "{}\n{}: {}\n{}: {}\n{}",
        t(lang, TextKey::DeleteThisModelGroupFromTheConfiguration),
        t(lang, TextKey::Name),
        group.name,
        t(lang, TextKey::Targets),
        targets,
        t(
            lang,
            TextKey::ClientsCallingThisAggregateNameWillStopResolving
        ),
    );
    ui.open_dialog(DELETE_DIALOG_KEY);
    let confirmed = ui
        .alert_dialog(
            DELETE_DIALOG_KEY,
            t(lang, TextKey::DeleteModelGroup).to_owned(),
        )
        .description(description)
        .cancel(t(lang, TextKey::Cancel).to_owned())
        .confirm(t(lang, TextKey::Delete).to_owned())
        .danger()
        .confirmed();
    let dismissed = ui.dialog_dismissed(DELETE_DIALOG_KEY);
    if confirmed {
        state.delete_group_id = None;
        if state.remove_group(kernel, &group_id) {
            state.pending_success = Some(TextKey::ModelGroupDeleted);
        }
    } else if dismissed {
        state.delete_group_id = None;
    }
}

fn find_group(config: &AppConfig, group_id: &str) -> Option<ModelGroupConfig> {
    groups_of(config)
        .into_iter()
        .find(|group| group.id == group_id)
}
