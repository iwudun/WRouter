//! 批量「检测可用性」弹窗：勾选代理与目标，按「代理 × 目标」逐个探测，
//! 结果增量上屏；取消/关闭后已完成结果保留在当前弹窗会话里。

use cpui::{Style, Ui};
use wr_viewmodel::dto::config::ProxyPreset;
use wr_viewmodel::proxy_presets::PROXY_TEST_TARGETS;

use crate::features::settings::actions::SettingsAction;
use crate::features::settings::model::preset_address;
use crate::features::settings::state::{ProxyCheckState, SettingsUiState};
use crate::features::settings::{SettingsContext, SettingsOutcome};
use crate::ui::components::dialog::close_dialog_button;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

pub const CHECK_DIALOG_KEY: &str = "settings-proxy-check";

/// 弹窗只读输入（由网络页从当前配置算出）。
pub struct ProxyCheckDialogArgs<'a> {
    pub presets: &'a [ProxyPreset],
    pub targets: &'a [String],
}

pub fn view(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    ctx: &SettingsContext<'_>,
    outcome: &mut SettingsOutcome,
    args: &ProxyCheckDialogArgs<'_>,
) {
    if !state.proxy_check.open {
        return;
    }
    let lang = ctx.lang;
    let theme = ui.theme();
    let candidate_seq = state.next_test_seq.wrapping_add(1);
    let mut start_run = false;
    let mut close_requested = false;

    {
        let check = &mut state.proxy_check;
        ui.open_dialog(CHECK_DIALOG_KEY);
        let _ = ui
            .dialog(CHECK_DIALOG_KEY)
            .title(t(lang, TextKey::CheckAvailability).to_owned())
            .children(|ui| {
                close_requested |= close_dialog_button(ui, lang);
                proxies_box(ui, lang, check, args.presets);
                targets_box(ui, lang, check, args.targets);
                results_panel(ui, lang, check, args.presets);
                ui.row()
                    .w_fill()
                    .flex_wrap()
                    .justify_end()
                    .gap(8.0)
                    .children(|ui| {
                        if check.busy {
                            if ui.button(t(lang, TextKey::Cancel)).outline().clicked() {
                                check.cancel_requested = true;
                            }
                        } else {
                            let label = if check.results.is_empty() {
                                t(lang, TextKey::Cancel)
                            } else {
                                t(lang, TextKey::Close)
                            };
                            if ui.button(label).outline().clicked() {
                                close_requested = true;
                            }
                        }
                        let can_start = !check.busy
                            && !check.selection.is_empty()
                            && !check.target_selection.is_empty();
                        let mut button = ui
                            .button(if check.busy {
                                t(lang, TextKey::Detecting)
                            } else {
                                t(lang, TextKey::StartCheck)
                            })
                            .primary()
                            .disabled(!can_start)
                            .loading(check.busy);
                        if !check.busy {
                            button = button
                                .icon(icons::icon_source("ShieldCheck", theme.accent_foreground));
                        }
                        if button.clicked() && can_start {
                            let mut queue = Vec::new();
                            for preset in args.presets {
                                if check.selection.contains(&preset.id) {
                                    for url in args.targets {
                                        if check.target_selection.contains(url) {
                                            queue.push((preset.id.clone(), url.clone()));
                                        }
                                    }
                                }
                            }
                            if !queue.is_empty() {
                                check.busy = true;
                                check.cancel_requested = false;
                                check.queue = queue;
                                check.queue_index = 0;
                                check.results.clear();
                                check.seq = candidate_seq;
                                start_run = true;
                            }
                        }
                    });
            });
    }

    let dismissed = ui.dialog_dismissed(CHECK_DIALOG_KEY);
    if start_run {
        state.next_test_seq = candidate_seq;
        outcome
            .actions
            .push(SettingsAction::StartProxyCheck { seq: candidate_seq });
    }
    if dismissed || close_requested {
        state.next_test_seq = state.next_test_seq.wrapping_add(1);
        let seq = state.next_test_seq;
        let check = &mut state.proxy_check;
        if check.busy {
            check.cancel_requested = true;
        }
        check.open = false;
        check.busy = false;
        check.seq = seq;
        check.queue.clear();
        check.queue_index = 0;
        check.results.clear();
        if close_requested {
            ui.close_dialog(CHECK_DIALOG_KEY);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn header_row(
    ui: &mut Ui<'_>,
    lang: Lang,
    title: &str,
    busy: bool,
    select_all_disabled: bool,
    clear_all_disabled: bool,
    select_all: &mut bool,
    clear_all: &mut bool,
) {
    *select_all = false;
    *clear_all = false;
    ui.row().w_fill().items_center().gap(6.0).children(|ui| {
        ui.text(title.to_owned()).text_size(12.5).font_semibold();
        ui.spacer();
        if ui
            .button(t(lang, TextKey::SelectAll))
            .outline()
            .small()
            .disabled(busy || select_all_disabled)
            .clicked()
        {
            *select_all = true;
        }
        if ui
            .button(t(lang, TextKey::ClearAll))
            .outline()
            .small()
            .disabled(busy || clear_all_disabled)
            .clicked()
        {
            *clear_all = true;
        }
    });
}

fn proxies_box(ui: &mut Ui<'_>, lang: Lang, check: &mut ProxyCheckState, presets: &[ProxyPreset]) {
    let theme = ui.theme();
    let mut select_all = false;
    let mut clear_all = false;
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .p(8.0)
            .gap(8.0)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(crate::ui::theme::tokens(&theme).surface_inset),
    )
    .children(|ui| {
        header_row(
            ui,
            lang,
            t(lang, TextKey::ProxiesToCheck),
            check.busy,
            presets.is_empty(),
            check.selection.is_empty(),
            &mut select_all,
            &mut clear_all,
        );
        ui.scroll().w_fill().max_h(180.0).children(|ui| {
            ui.column().w_fill().gap(6.0).children(|ui| {
                for preset in presets {
                    let is_checked = check.selection.contains(&preset.id);
                    let mut checked = is_checked;
                    let mut toggled = false;
                    let ((), row_response) = ui
                        .container(
                            Style::row()
                                .w_fill()
                                .min_w(0.0)
                                .min_h(32.0)
                                .px(8.0)
                                .py(4.0)
                                .items_center()
                                .gap(8.0)
                                .rounded(theme.radius_sm)
                                .border(
                                    1.0,
                                    if is_checked {
                                        theme.accent.alpha(0.6)
                                    } else {
                                        theme.border
                                    },
                                )
                                .bg(if is_checked {
                                    crate::ui::theme::accent_soft(&theme)
                                } else {
                                    theme.surface
                                }),
                        )
                        .hover(|style| style.bg(theme.muted.alpha(0.25)))
                        .children_with_response(|ui| {
                            if ui
                                .checkbox(&mut checked, "")
                                .aria_label(preset.name.clone())
                                .disabled(check.busy)
                                .changed()
                                && !check.busy
                            {
                                toggled = true;
                            }
                            ui.text(preset.name.clone())
                                .text_size(12.5)
                                .font_medium()
                                .truncate()
                                .w_fill()
                                .tooltip(preset.name.clone());
                            ui.text(preset_address(preset))
                                .text_size(11.0)
                                .text_color(theme.muted_foreground)
                                .truncate()
                                .tooltip(preset_address(preset));
                        });
                    if !toggled && !check.busy && row_response.clicked() {
                        checked = !is_checked;
                        toggled = true;
                    }
                    if toggled {
                        if checked {
                            if !check.selection.contains(&preset.id) {
                                check.selection.push(preset.id.clone());
                            }
                        } else {
                            check.selection.retain(|id| id != &preset.id);
                        }
                        check.results.remove(&preset.id);
                    }
                }
            });
        });
    });
    if select_all {
        check.selection = presets.iter().map(|preset| preset.id.clone()).collect();
        check.results.clear();
    }
    if clear_all {
        check.selection.clear();
        check.results.clear();
    }
}

fn targets_box(ui: &mut Ui<'_>, lang: Lang, check: &mut ProxyCheckState, targets: &[String]) {
    let theme = ui.theme();
    let mut select_all = false;
    let mut clear_all = false;
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .p(8.0)
            .gap(8.0)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(crate::ui::theme::tokens(&theme).surface_inset),
    )
    .children(|ui| {
        header_row(
            ui,
            lang,
            t(lang, TextKey::TargetsToCheck),
            check.busy,
            targets.is_empty(),
            check.target_selection.is_empty(),
            &mut select_all,
            &mut clear_all,
        );
        ui.scroll().w_fill().max_h(180.0).children(|ui| {
            ui.column().w_fill().gap(6.0).children(|ui| {
                for url in targets {
                    let is_checked = check.target_selection.contains(url);
                    let mut checked = is_checked;
                    let mut toggled = false;
                    let ((), row_response) = ui
                        .container(
                            Style::row()
                                .w_fill()
                                .min_w(0.0)
                                .min_h(32.0)
                                .px(8.0)
                                .py(4.0)
                                .items_center()
                                .gap(8.0)
                                .rounded(theme.radius_sm)
                                .border(
                                    1.0,
                                    if is_checked {
                                        theme.accent.alpha(0.6)
                                    } else {
                                        theme.border
                                    },
                                )
                                .bg(if is_checked {
                                    crate::ui::theme::accent_soft(&theme)
                                } else {
                                    theme.surface
                                }),
                        )
                        .hover(|style| style.bg(theme.muted.alpha(0.25)))
                        .children_with_response(|ui| {
                            if ui
                                .checkbox(&mut checked, "")
                                .aria_label(url.clone())
                                .disabled(check.busy)
                                .changed()
                                && !check.busy
                            {
                                toggled = true;
                            }
                            ui.text(url.clone())
                                .mono()
                                .text_size(11.0)
                                .truncate()
                                .w_fill()
                                .tooltip(url.clone());
                            if PROXY_TEST_TARGETS.contains(&url.as_str()) {
                                ui.badge(t(lang, TextKey::BuiltIn).to_owned());
                            }
                        });
                    if !toggled && !check.busy && row_response.clicked() {
                        checked = !is_checked;
                        toggled = true;
                    }
                    if toggled {
                        if checked {
                            if !check.target_selection.contains(url) {
                                check.target_selection.push(url.clone());
                            }
                        } else {
                            check.target_selection.retain(|item| item != url);
                        }
                        check.results.clear();
                    }
                }
            });
        });
    });
    if select_all {
        check.target_selection = targets.to_vec();
        check.results.clear();
    }
    if clear_all {
        check.target_selection.clear();
        check.results.clear();
    }
}

fn results_panel(ui: &mut Ui<'_>, lang: Lang, check: &ProxyCheckState, presets: &[ProxyPreset]) {
    if check.results.is_empty() {
        return;
    }
    let theme = ui.theme();
    let counted: Vec<&ProxyPreset> = presets
        .iter()
        .filter(|preset| check.results.contains_key(&preset.id))
        .collect();
    let passed = counted
        .iter()
        .filter(|preset| {
            check
                .results
                .get(&preset.id)
                .is_some_and(|rows| rows.iter().all(|row| row.ok))
        })
        .count();
    let failed = counted.len().saturating_sub(passed);

    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.2)),
    )
    .children(|ui| {
        ui.row()
            .w_fill()
            .items_center()
            .gap(6.0)
            .px(12.0)
            .py(8.0)
            .children(|ui| {
                ui.text(t(lang, TextKey::CheckResults))
                    .text_size(12.5)
                    .font_semibold();
                ui.spacer();
                let passed_badge = ui.badge(format!("{passed} {}", t(lang, TextKey::Available)));
                if passed > 0 {
                    drop(passed_badge.success());
                } else {
                    drop(passed_badge);
                }
                let failed_badge = ui.badge(format!("{failed} {}", t(lang, TextKey::Unavailable)));
                if failed > 0 {
                    drop(failed_badge.warning());
                } else {
                    drop(failed_badge);
                }
            });
        ui.separator();
        ui.scroll().w_fill().max_h(240.0).p(8.0).children(|ui| {
            ui.column().w_fill().gap(6.0).children(|ui| {
                for preset in counted {
                    let Some(rows) = check.results.get(&preset.id) else {
                        continue;
                    };
                    let preset_failed = rows.iter().any(|row| !row.ok);
                    ui.container(
                        Style::column()
                            .w_fill()
                            .min_w(0.0)
                            .px(8.0)
                            .py(6.0)
                            .gap(3.0)
                            .rounded(theme.radius_sm)
                            .border(1.0, theme.border)
                            .bg(theme.surface),
                    )
                    .children(|ui| {
                        ui.row().w_fill().gap(6.0).items_center().children(|ui| {
                            ui.text(preset.name.clone())
                                .text_size(11.0)
                                .font_semibold()
                                .truncate()
                                .w_fill()
                                .tooltip(preset.name.clone());
                            if preset_failed {
                                ui.badge(t(lang, TextKey::ProxyTestFailed).to_owned())
                                    .warning();
                            } else {
                                ui.badge(t(lang, TextKey::ProxyIsReachable).to_owned())
                                    .success();
                            }
                        });
                        for row in rows {
                            ui.row().w_fill().min_w(0.0).gap(8.0).children(|ui| {
                                ui.text(row.url.clone())
                                    .text_size(11.0)
                                    .text_color(theme.muted_foreground)
                                    .truncate()
                                    .w_fill()
                                    .tooltip(row.url.clone());
                                if row.ok {
                                    ui.text(format!("{:.0} ms", row.latency_ms.unwrap_or(0.0)))
                                        .text_size(11.0)
                                        .text_color(theme.muted_foreground);
                                } else {
                                    let error = row
                                        .error
                                        .clone()
                                        .filter(|text| !text.trim().is_empty())
                                        .unwrap_or_else(|| {
                                            t(lang, TextKey::ProxyTestFailed).to_owned()
                                        });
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
            });
        });
    });
}
