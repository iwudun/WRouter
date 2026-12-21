//! 模型管理页（方案 §9）：P5 先接入「模型分组」标签页（列表 + 编辑面板）；
//! 「供应商」标签页保持占位，由 P6 补齐。

use cpui::{Style, Ui, accesskit::Role};
use wr_viewmodel::dto::config::{AppConfig, ModelGroupConfig};

use crate::features::config::ConfigKernel;
use crate::features::model_groups::ModelGroupsContext;
use crate::features::model_groups::model::groups_of;
use crate::features::model_groups::panel;
use crate::features::model_groups::state::{ModelGroupsUiState, ProvidersTab, group_enabled};
use crate::features::settings::widgets;
use crate::ui::ClipboardFn;
use crate::ui::components::surface;
use crate::ui::feedback;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

pub const DELETE_DIALOG_KEY: &str = "model-group-delete";

/// 渲染模型管理页（主内容滚动区内）。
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

    surface::card(ui).w_fill().min_w(0.0).children(|ui| {
        tab_bar(ui, state, kernel, &groups, &providers, editable, lang);
        ui.separator();
        match state.tab {
            ProvidersTab::Providers => {
                providers_placeholder(ui, lang);
            }
            ProvidersTab::ModelGroups => {
                if ctx.compact {
                    ui.column().w_fill().min_w(0.0).children(|ui| {
                        list_pane(ui, state, clipboard, kernel, &groups, editable, lang);
                        ui.separator();
                        panel::view(ui, state, kernel, &groups, &providers, ctx);
                    });
                } else {
                    ui.row().w_fill().min_w(0.0).items_stretch().children(|ui| {
                        ui.column().w(320.0).min_w(0.0).children(|ui| {
                            list_pane(ui, state, clipboard, kernel, &groups, editable, lang);
                        });
                        ui.container(
                            Style::column()
                                .w(1.0)
                                .h_fill()
                                .bg(ui.theme().border.alpha(0.6)),
                        );
                        ui.column().w_fill().min_w(0.0).children(|ui| {
                            panel::view(ui, state, kernel, &groups, &providers, ctx);
                        });
                    });
                }
            }
        }
    });
    delete_dialog(ui, state, kernel, ctx);
}

fn auto_open_first_group(state: &mut ModelGroupsUiState, kernel: &mut ConfigKernel) {
    if state.tab != ProvidersTab::ModelGroups || state.active_group_id.is_some() {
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

fn tab_bar(
    ui: &mut Ui<'_>,
    state: &mut ModelGroupsUiState,
    kernel: &mut ConfigKernel,
    groups: &[ModelGroupConfig],
    providers: &[wr_viewmodel::dto::providers::GatewayProviderConfig],
    editable: bool,
    lang: Lang,
) {
    let tabs = [
        (ProvidersTab::Providers, TextKey::Providers, providers.len()),
        (
            ProvidersTab::ModelGroups,
            TextKey::ModelGroups,
            groups.len(),
        ),
    ];
    ui.row()
        .w_fill()
        .h(40.0)
        .items_center()
        .gap(4.0)
        .px(8.0)
        .children(|ui| {
            for (tab, label, count) in tabs {
                let active = state.tab == tab;
                let title = format!("{} {}", t(lang, label), count);
                let mut button = ui
                    .button(title)
                    .small()
                    .aria_role(Role::Tab)
                    .aria_label(format!("{} {count}", t(lang, label)));
                button = if active {
                    button.outline()
                } else {
                    button.ghost()
                };
                if button.clicked() && !active {
                    state.tab = tab;
                    state.query.clear();
                    if tab == ProvidersTab::ModelGroups && state.active_group_id.is_none() {
                        let first = groups.first().map(|group| group.id.clone());
                        if let Some(id) = first {
                            state.auto_opened = Some(id.clone());
                            state.open_group(kernel, &id);
                        }
                    }
                }
            }
            let _ = editable;
        });
}

fn providers_placeholder(ui: &mut Ui<'_>, lang: Lang) {
    let theme = ui.theme();
    ui.column()
        .w_fill()
        .min_h(280.0)
        .items_center()
        .justify_center()
        .gap(8.0)
        .children(|ui| {
            icons::draw(ui, "Server", 32.0, theme.muted_foreground.alpha(0.45));
            ui.text(t(lang, TextKey::PlaceholderViewPending).to_owned())
                .text_size(13.0)
                .text_color(theme.muted_foreground);
        });
}

fn list_pane(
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
    let search_label = t(lang, TextKey::SearchModelGroups).to_owned();
    let add_label = t(lang, TextKey::AddModelGroup).to_owned();
    let disabled = !editable;

    ui.column().w_fill().min_w(0.0).children(|ui| {
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(6.0)
            .p(8.0)
            .children(|ui| {
                ui.container(Style::row().w_fill().min_w(0.0))
                    .children(|ui| {
                        ui.text_input(&mut state.query)
                            .small()
                            .icon(icons::icon_source("Search", muted))
                            .aria_label(search_label.clone())
                            .placeholder(search_label.clone());
                    });
                if ui
                    .button("")
                    .icon(icons::icon_source("Plus", theme.accent_foreground))
                    .icon_only()
                    .primary()
                    .small()
                    .disabled(disabled)
                    .tooltip(add_label.clone())
                    .aria_label(add_label)
                    .clicked()
                {
                    state.query.clear();
                    state.add_model_group(kernel, lang);
                }
            });
        ui.separator();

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

        ui.container(Style::column().w_fill().min_w(0.0).p(6.0))
            .children(|ui| {
                let moved = ui
                    .reorderable(&mut visible, |group| group.id.clone())
                    .w_fill()
                    .gap(2.0)
                    .show(|ui, group, _| {
                        model_group_row(ui, state, clipboard, kernel, group, disabled, lang);
                    });
                if moved.is_some() && !query_active && !disabled {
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
            });
    });
}

fn model_group_row(
    ui: &mut Ui<'_>,
    state: &mut ModelGroupsUiState,
    clipboard: &mut ClipboardFn,
    kernel: &mut ConfigKernel,
    group: &ModelGroupConfig,
    disabled: bool,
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
        row = row.bg(theme.accent.alpha(0.14));
    } else {
        row = row.hover(|style| style.bg(theme.muted.alpha(0.4)));
    }
    row.children(|ui| {
        icons::draw(ui, "GripVertical", 14.0, theme.muted_foreground.alpha(0.55));
        let state_label = if enabled {
            t(lang, TextKey::Enabled)
        } else {
            t(lang, TextKey::Disabled)
        };
        let aria = format!("{callable} · {state_label}");
        let clicked = {
            ui.button(callable.clone())
                .icon(icons::icon_source("Blend", theme.accent))
                .ghost()
                .small()
                .aria_label(aria)
                .tooltip(callable.clone())
                .clicked()
        };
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
            ui.toast(t(lang, TextKey::ModelGroupDeleted))
                .success()
                .duration(feedback::TOAST_DURATION);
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
