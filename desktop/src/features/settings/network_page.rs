//! 设置 · 网络子页（方案 §8.1）：默认代理策略 + 命名预设管理 + 检测目标管理。

use std::collections::BTreeMap;

use crate::ui::components::select::UiSelectExt;
use cpui::{Style, Ui};
use wr_viewmodel::dto::config::{ProxyPreset, ProxyUpstreamConfig};

use crate::features::config::ConfigKernel;
use crate::features::settings::model::{
    add_proxy_test_target, check_targets, preset_address, proxy_presets, proxy_reference_counts,
    proxy_upstream, remove_proxy_test_target, set_proxy_upstream, validate_proxy_test_target,
};
use crate::features::settings::proxy_check::{self, ProxyCheckDialogArgs};
use crate::features::settings::proxy_dialog;
use crate::features::settings::state::{ProxyDraftState, SettingsUiState};
use crate::features::settings::widgets;
use crate::features::settings::{SettingsContext, SettingsOutcome};
use crate::ui::components::surface;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

pub fn view(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    kernel: &mut ConfigKernel,
    ctx: &SettingsContext<'_>,
    outcome: &mut SettingsOutcome,
) {
    let lang = ctx.lang;
    let editable = kernel.can_edit();
    let Some(config) = kernel.draft().cloned() else {
        ui.column()
            .w_fill()
            .gap(12.0)
            .children(|ui| widgets::config_missing(ui, lang, kernel.phase()));
        return;
    };
    let presets = proxy_presets(&config);
    let upstream = proxy_upstream(&config);
    let reference_counts = proxy_reference_counts(&config.providers);
    let custom_targets = config.proxy.test_targets.clone().unwrap_or_default();
    let all_targets = check_targets(&config);

    let mut open_check = false;
    ui.column().w_fill().min_w(0.0).gap(12.0).children(|ui| {
        widgets::section_header(ui, t(lang, TextKey::SettingsProxy), None);
        ui.column().w_fill().min_w(0.0).gap(12.0).children(|ui| {
            default_proxy_card(ui, kernel, ctx, editable, &presets, &upstream);
            open_check = custom_proxy_card(ui, state, ctx, editable, &presets, &reference_counts);
            check_targets_card(
                ui,
                state,
                kernel,
                ctx,
                editable,
                &all_targets,
                &custom_targets,
            );
        });
    });
    if open_check {
        let seq = state.next_test_seq();
        let check = &mut state.proxy_check;
        check.open = true;
        check.busy = false;
        check.cancel_requested = false;
        check.selection = presets.iter().map(|preset| preset.id.clone()).collect();
        check.target_selection = all_targets.clone();
        check.results.clear();
        check.queue.clear();
        check.queue_index = 0;
        check.seq = seq;
    }

    proxy_dialog::view(ui, state, kernel, ctx, outcome);
    proxy_check::view(
        ui,
        state,
        ctx,
        outcome,
        &ProxyCheckDialogArgs {
            presets: &presets,
            targets: &all_targets,
        },
    );
}

fn default_proxy_card(
    ui: &mut Ui<'_>,
    kernel: &mut ConfigKernel,
    ctx: &SettingsContext<'_>,
    editable: bool,
    presets: &[ProxyPreset],
    upstream: &ProxyUpstreamConfig,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let selected_preset_id = if presets.iter().any(|preset| preset.id == upstream.preset_id) {
        upstream.preset_id.clone()
    } else {
        String::new()
    };
    surface::card(ui)
        .w_fill()
        .min_w(0.0)
        .p(12.0)
        .children(|ui| {
            ui.row()
                .w_fill()
                .min_w(0.0)
                .items_center()
                .gap(8.0)
                .when(ctx.compact, |style| style.flex_col().items_start())
                .children(|ui| {
                    widgets::icon_tile(ui, "Globe", theme.accent);
                    ui.column().w_fill().min_w(0.0).gap(2.0).children(|ui| {
                        ui.text(t(lang, TextKey::DefaultProxyConfiguration))
                            .text_size(12.5)
                            .font_semibold();
                        ui.text(t(lang, TextKey::ProvidersCanOverrideThisPerProvider))
                            .text_size(11.0)
                            .text_color(theme.muted_foreground);
                    });
                    let mode_options: [(&'static str, String); 2] = [
                        ("none", t(lang, TextKey::DoNotUseProxy).to_owned()),
                        ("preset", t(lang, TextKey::UseCustomProxy).to_owned()),
                    ];
                    let mut selected_mode: &'static str = if upstream.mode == "preset" {
                        "preset"
                    } else {
                        "none"
                    };
                    if ui
                        .select_adaptive(&mut selected_mode, &mode_options)
                        .disabled(!editable)
                        .w(150.0)
                        .aria_label(t(lang, TextKey::DefaultProxyPolicy).to_owned())
                        .changed()
                        && editable
                    {
                        let next_id = if selected_mode == "preset" {
                            if !selected_preset_id.is_empty() {
                                selected_preset_id.clone()
                            } else {
                                presets
                                    .first()
                                    .map(|preset| preset.id.clone())
                                    .unwrap_or_default()
                            }
                        } else {
                            String::new()
                        };
                        kernel.edit_action(|config| {
                            set_proxy_upstream(config, selected_mode, &next_id);
                        });
                    }
                    let mut preset_selected = selected_preset_id.clone();
                    let mut preset_options: Vec<(String, String)> = Vec::new();
                    if selected_preset_id.is_empty() {
                        preset_options.push((
                            String::new(),
                            t(lang, TextKey::NoProxyPresetSelected).to_owned(),
                        ));
                    }
                    for preset in presets {
                        preset_options.push((
                            preset.id.clone(),
                            format!("{} ({})", preset.name, preset_address(preset)),
                        ));
                    }
                    if ui
                        .select_adaptive(&mut preset_selected, &preset_options)
                        .disabled(!editable || upstream.mode != "preset")
                        .w(220.0)
                        .aria_label(t(lang, TextKey::CustomProxies).to_owned())
                        .changed()
                        && editable
                        && !preset_selected.is_empty()
                    {
                        kernel.edit_action(|config| {
                            set_proxy_upstream(config, "preset", &preset_selected);
                        });
                    }
                });
        });
}

/// 自定义代理卡；返回是否请求打开「检测可用性」弹窗。
fn custom_proxy_card(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    ctx: &SettingsContext<'_>,
    editable: bool,
    presets: &[ProxyPreset],
    reference_counts: &BTreeMap<String, usize>,
) -> bool {
    let lang = ctx.lang;
    let theme = ui.theme();
    let mut open_check = false;
    let mut start_add = false;
    let mut start_edit: Option<ProxyPreset> = None;
    let mut start_delete: Option<String> = None;
    surface::card(ui)
        .w_fill()
        .min_w(0.0)
        .p(12.0)
        .gap(10.0)
        .children(|ui| {
            ui.row()
                .w_fill()
                .min_w(0.0)
                .items_center()
                .gap(8.0)
                .flex_wrap()
                .children(|ui| {
                    widgets::icon_tile(ui, "Waypoints", theme.accent);
                    ui.column().w_fill().min_w(140.0).gap(2.0).children(|ui| {
                        ui.text(t(lang, TextKey::CustomProxyManagement))
                            .text_size(12.5)
                            .font_semibold();
                        ui.text(t(
                            lang,
                            TextKey::NamedProxiesReferencedByTheGlobalDefaultOrIndividualProviders,
                        ))
                        .text_size(11.0)
                        .line_height(16.0)
                        .text_color(theme.muted_foreground);
                    });
                    if ui
                        .button(t(lang, TextKey::CheckAvailability))
                        .outline()
                        .small()
                        .icon(icons::icon_source("ShieldCheck", theme.foreground))
                        .disabled(presets.is_empty())
                        .clicked()
                        && !presets.is_empty()
                    {
                        open_check = true;
                    }
                    if ui
                        .button(t(lang, TextKey::AddProxy))
                        .outline()
                        .small()
                        .icon(icons::icon_source("Plus", theme.foreground))
                        .disabled(!editable)
                        .clicked()
                        && editable
                    {
                        start_add = true;
                    }
                });

            if presets.is_empty() && state.proxy_draft.is_none() {
                surface::dashed_box(ui).children(|ui| {
                    icons::draw(ui, "Waypoints", 24.0, theme.muted_foreground.alpha(0.4));
                    ui.text(t(lang, TextKey::NoCustomProxiesYet))
                        .text_size(12.5)
                        .text_color(theme.muted_foreground);
                    if ui
                        .button(t(lang, TextKey::AddProxy))
                        .ghost()
                        .small()
                        .icon(icons::icon_source("Plus", theme.muted_foreground))
                        .disabled(!editable)
                        .clicked()
                        && editable
                    {
                        start_add = true;
                    }
                });
            }

            if !presets.is_empty() {
                ui.column().w_fill().min_w(0.0).gap(8.0).children(|ui| {
                    for preset in presets {
                        let count = reference_counts.get(&preset.id).copied().unwrap_or(0);
                        let action = preset_row(ui, state, ctx, preset, count, editable);
                        if action.edit && editable {
                            start_edit = Some(preset.clone());
                        }
                        if action.delete && editable {
                            start_delete = Some(preset.id.clone());
                        }
                    }
                });
            }
        });
    if start_add {
        let preset = wr_viewmodel::proxy_presets::create_proxy_preset();
        state.proxy_draft = Some(ProxyDraftState::from_preset(&preset, true));
    }
    if let Some(preset) = start_edit {
        state.proxy_draft = Some(ProxyDraftState::from_preset(&preset, false));
    }
    if let Some(id) = start_delete {
        state.proxy_pending_delete = Some(id);
    }
    open_check
}

struct PresetRowAction {
    edit: bool,
    delete: bool,
}

fn preset_row(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    ctx: &SettingsContext<'_>,
    preset: &ProxyPreset,
    count: usize,
    editable: bool,
) -> PresetRowAction {
    let lang = ctx.lang;
    let theme = ui.theme();
    let mut action = PresetRowAction {
        edit: false,
        delete: false,
    };
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .p(10.0)
            .gap(6.0)
            .rounded(theme.radius)
            .border(1.0, crate::ui::theme::tokens(&theme).border_subtle)
            .bg(crate::ui::theme::tokens(&theme).surface_inset),
    )
    .children(|ui| {
        if ctx.compact {
            ui.row()
                .w_fill()
                .min_w(0.0)
                .items_center()
                .gap(6.0)
                .children(|ui| {
                    ui.text(preset.name.clone())
                        .text_size(12.5)
                        .font_semibold()
                        .truncate()
                        .tooltip(preset.name.clone());
                    preset_badge(ui, lang, count);
                    ui.spacer();
                    (action.edit, action.delete) =
                        preset_action_buttons(ui, state, ctx, preset, editable);
                });
            ui.column().w_fill().gap(4.0).children(|ui| {
                compact_kv(
                    ui,
                    lang,
                    t(lang, TextKey::ProxyAddress),
                    &preset_address(preset),
                );
                compact_kv(ui, lang, t(lang, TextKey::Username), &preset.username);
                ui.row().items_center().gap(6.0).children(|ui| {
                    ui.text(t(lang, TextKey::Password))
                        .text_size(11.0)
                        .text_color(theme.muted_foreground);
                    password_chip(ui, state, lang, preset);
                });
            });
        } else {
            ui.row()
                .w_fill()
                .min_w(0.0)
                .items_center()
                .gap(6.0)
                .flex_wrap()
                .children(|ui| {
                    inline_field(ui, lang, t(lang, TextKey::ProxyName), &preset.name, 110.0);
                    inline_field(
                        ui,
                        lang,
                        t(lang, TextKey::ProxyAddress),
                        &preset_address(preset),
                        160.0,
                    );
                    inline_field(ui, lang, t(lang, TextKey::Username), &preset.username, 90.0);
                    ui.text(t(lang, TextKey::Password))
                        .text_size(11.0)
                        .text_color(theme.muted_foreground);
                    password_chip(ui, state, lang, preset);
                    preset_badge(ui, lang, count);
                    ui.spacer();
                    (action.edit, action.delete) =
                        preset_action_buttons(ui, state, ctx, preset, editable);
                });
        }
    });
    action
}

fn preset_badge(ui: &mut Ui<'_>, lang: Lang, count: usize) {
    if count > 0 {
        ui.badge(format!("{count} {}", t(lang, TextKey::Providers)))
            .primary();
    } else {
        ui.badge(t(lang, TextKey::Unused).to_owned());
    }
}

fn preset_action_buttons(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    ctx: &SettingsContext<'_>,
    preset: &ProxyPreset,
    editable: bool,
) -> (bool, bool) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let mut edit = false;
    let mut delete = false;
    if ui
        .button("")
        .icon(icons::icon_source("Pencil", theme.muted_foreground))
        .icon_only()
        .ghost()
        .small()
        .disabled(!editable)
        .tooltip(t(lang, TextKey::EditProxy))
        .aria_label(format!("{}:{}", t(lang, TextKey::EditProxy), preset.id))
        .clicked()
        && editable
    {
        edit = true;
    }
    if ui
        .button("")
        .icon(icons::icon_source("Trash2", theme.muted_foreground))
        .icon_only()
        .ghost()
        .small()
        .disabled(!editable)
        .tooltip(t(lang, TextKey::DeleteProxy))
        .aria_label(format!("{}:{}", t(lang, TextKey::DeleteProxy), preset.id))
        .clicked()
        && editable
    {
        delete = true;
    }
    let _ = state;
    (edit, delete)
}

fn compact_kv(ui: &mut Ui<'_>, _lang: Lang, label: &str, value: &str) {
    let theme = ui.theme();
    ui.row().items_center().gap(6.0).children(|ui| {
        ui.text(label.to_owned())
            .text_size(11.0)
            .text_color(theme.muted_foreground);
        let display = if value.is_empty() {
            "—".to_owned()
        } else {
            value.to_owned()
        };
        ui.text(display)
            .text_size(12.5)
            .font_medium()
            .truncate()
            .w_fill()
            .tooltip(value.to_owned());
    });
}

fn inline_field(ui: &mut Ui<'_>, _lang: Lang, label: &str, value: &str, width: f32) {
    let theme = ui.theme();
    ui.row().items_center().gap(4.0).children(|ui| {
        ui.text(label.to_owned())
            .text_size(11.0)
            .text_color(theme.muted_foreground);
        ui.container(
            Style::row()
                .w(width)
                .h(28.0)
                .px(8.0)
                .items_center()
                .rounded(theme.radius_sm)
                .border(1.0, theme.border.alpha(0.6))
                .bg(theme.surface.alpha(0.7)),
        )
        .children(|ui| {
            ui.text(value.to_owned())
                .text_size(12.5)
                .font_semibold()
                .truncate()
                .tooltip(value.to_owned());
        });
    });
}

fn password_chip(ui: &mut Ui<'_>, state: &mut SettingsUiState, lang: Lang, preset: &ProxyPreset) {
    let theme = ui.theme();
    let revealed = state.revealed_presets.contains(&preset.id);
    ui.container(
        Style::row()
            .w(110.0)
            .h(28.0)
            .px(8.0)
            .gap(4.0)
            .items_center()
            .rounded(theme.radius_sm)
            .border(1.0, theme.border.alpha(0.6))
            .bg(theme.surface.alpha(0.7)),
    )
    .children(|ui| {
        if preset.password.is_empty() {
            return;
        }
        ui.text(if revealed {
            preset.password.clone()
        } else {
            "•••••".to_owned()
        })
        .text_size(12.5)
        .font_semibold()
        .truncate()
        .w_fill()
        .tooltip(if revealed {
            preset.password.clone()
        } else {
            String::new()
        });
        let label = if revealed {
            t(lang, TextKey::Hide)
        } else {
            t(lang, TextKey::Show)
        };
        if ui
            .button("")
            .icon(icons::icon_source(
                if revealed { "EyeOff" } else { "Eye" },
                theme.muted_foreground,
            ))
            .icon_only()
            .ghost()
            .small()
            .tooltip(label)
            .aria_label(label)
            .clicked()
        {
            if revealed {
                state.revealed_presets.remove(&preset.id);
            } else {
                state.revealed_presets.insert(preset.id.clone());
            }
        }
    });
}

fn check_targets_card(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    kernel: &mut ConfigKernel,
    ctx: &SettingsContext<'_>,
    editable: bool,
    all_targets: &[String],
    custom_targets: &[String],
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let mut removed: Option<String> = None;
    let mut submitted = false;
    surface::card(ui)
        .w_fill()
        .min_w(0.0)
        .p(12.0)
        .gap(10.0)
        .children(|ui| {
            let open = state.proxy_targets_open;
            let mut toggle_requested = false;
            let ((), header) = ui
                .row()
                .w_fill()
                .min_w(0.0)
                .items_center()
                .gap(8.0)
                .children_with_response(|ui| {
                    widgets::icon_tile(ui, "ListChecks", theme.accent);
                    ui.column().w_fill().min_w(0.0).gap(2.0).children(|ui| {
                        ui.text(t(lang, TextKey::CheckTargets))
                            .text_size(12.5)
                            .font_semibold();
                        ui.text(t(
                            lang,
                            TextKey::AddressesProbedWhenCheckingProxyAvailabilityCustomTargetsAreSave,
                        ))
                        .text_size(11.0)
                        .line_height(16.0)
                        .text_color(theme.muted_foreground);
                    });
                    let label = if open {
                        t(lang, TextKey::Hide)
                    } else {
                        t(lang, TextKey::Show)
                    };
                    if ui
                        .button("")
                        .icon(icons::icon_source("ChevronDown", theme.muted_foreground))
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip(label)
                        .aria_label(format!(
                            "{} {}",
                            t(lang, TextKey::CheckTargets),
                            label
                        ))
                        .clicked()
                    {
                        toggle_requested = true;
                    }
                });
            if toggle_requested || header.clicked() {
                state.proxy_targets_open = !open;
            }
            if state.proxy_targets_open {
                ui.column().w_fill().gap(6.0).children(|ui| {
                    for url in all_targets {
                        let builtin =
                            wr_viewmodel::proxy_presets::PROXY_TEST_TARGETS.contains(&url.as_str());
                        surface::inset_row(ui)
                            .w_fill()
                            .bg(crate::ui::theme::tokens(&theme).surface_inset)
                            .children(|ui| {
                                ui.text(url.clone())
                                    .mono()
                                    .text_size(11.0)
                                    .truncate()
                                    .w_fill()
                                    .tooltip(url.clone());
                                if builtin {
                                    ui.badge(t(lang, TextKey::BuiltIn).to_owned());
                                } else if ui
                                    .button("")
                                    .icon(icons::icon_source(
                                        "Trash2",
                                        theme.muted_foreground,
                                    ))
                                    .icon_only()
                                    .ghost()
                                    .small()
                                    .disabled(!editable)
                                    .tooltip(t(lang, TextKey::Delete))
                                    .aria_label(format!("{} {}", t(lang, TextKey::Delete), url))
                                    .clicked()
                                    && editable
                                {
                                    removed = Some(url.clone());
                                }
                            });
                    }
                });
                let mut text = state.proxy_target_draft.clone();
                let response = ui
                    .field(t(lang, TextKey::CheckTargets).to_owned())
                    .when_some(
                        state.proxy_target_issue.map(|key| t(lang, key).to_owned()),
                        |field, error| field.error(error),
                    )
                    .children(|ui| {
                        ui.text_input(&mut text)
                            .placeholder("https://api.example.com")
                            .mono()
                            .disabled(!editable)
                            .response()
                    });
                if response.changed() {
                    state.proxy_target_draft = text;
                    state.proxy_target_issue = None;
                }
                if response.submitted() {
                    submitted = true;
                }
                if ui
                    .button(t(lang, TextKey::Add))
                    .outline()
                    .small()
                    .icon(icons::icon_source("Plus", theme.foreground))
                    .disabled(
                        !editable
                            || state.proxy_target_draft.trim().is_empty()
                            || state.proxy_target_issue.is_some(),
                    )
                    .clicked()
                {
                    submitted = true;
                }
            }
        });
    if let Some(url) = removed {
        kernel.edit_action(|config| remove_proxy_test_target(config, &url));
    }
    if submitted && editable {
        match validate_proxy_test_target(
            &state.proxy_target_draft,
            all_targets,
            custom_targets.len(),
        ) {
            Ok(url) => {
                kernel.edit_action(|config| add_proxy_test_target(config, &url));
                state.proxy_target_draft.clear();
                state.proxy_target_issue = None;
            }
            Err(key) => state.proxy_target_issue = Some(key),
        }
    }
}
