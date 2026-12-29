//! 端点测速弹窗（P7 方案 §11，「管理与测速」）：对当前基础 URL 与临时添加的
//! 对比地址测网络往返延迟（轻量匿名 GET、不带 Key、不计费）；会话级候选，
//! 不持久化；结果按延迟升序（未测 / 失败排最后），可自动选中或手动选用。

use cpui::{Style, Ui};
use wr_viewmodel::dto::config::AppConfig;
use wr_viewmodel::dto::providers::GatewayProviderConfig;

use crate::features::config::ConfigKernel;
use crate::features::providers::detail::{ProviderDetailState, SpeedEntry, SpeedTestState};
use crate::features::providers::{ProvidersContext, ProvidersOutcome, advanced_ops};
use crate::ui::components::dialog::close_dialog_button;
use crate::ui::feedback;
use crate::ui::format::number_text;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

pub const SPEED_TEST_DIALOG_KEY: &str = "provider-speed-test";

fn latency_color(theme: &cpui::Theme, latency: f64) -> cpui::Color {
    if latency < 300.0 {
        theme.success
    } else if latency < 800.0 {
        theme.warning
    } else {
        theme.danger
    }
}

#[allow(clippy::too_many_arguments)]
struct SpeedTestFlags {
    close: bool,
    apply: bool,
    run_test: bool,
    add_entry: bool,
    remove_id: Option<u64>,
}

fn speedtest_tip(ui: &mut Ui<'_>, lang: Lang) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    ui.container(
        Style::row()
            .w_fill()
            .px(10.0)
            .py(8.0)
            .rounded(theme.radius)
            .bg(theme.muted.alpha(0.3)),
    )
    .children(|ui| {
        ui.text(
            t(
                lang,
                TextKey::SpeedTestSendsALightweightRequestAndDoesNotConsumeBalance,
            )
            .to_owned(),
        )
        .text_size(11.0)
        .text_color(muted);
    });
}

fn speedtest_toolbar(
    ui: &mut Ui<'_>,
    dialog: &mut SpeedTestState,
    editable: bool,
    lang: Lang,
    flags: &mut SpeedTestFlags,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let testing = dialog.testing;
    ui.row()
        .w_fill()
        .min_w(0.0)
        .items_center()
        .justify_between()
        .gap(8.0)
        .children(|ui| {
            ui.text(format!(
                "{} {}",
                dialog.entries.len(),
                t(lang, TextKey::Endpoints)
            ))
            .text_size(11.0)
            .text_color(muted);
            ui.row().items_center().gap(8.0).children(|ui| {
                let mut auto = dialog.auto_select;
                if ui
                    .checkbox(&mut auto, t(lang, TextKey::AutoSelectFastest))
                    .disabled(testing || !editable)
                    .changed()
                {
                    dialog.auto_select = auto;
                }
                let label = if testing {
                    t(lang, TextKey::TestingSpeed).to_owned()
                } else {
                    t(lang, TextKey::SpeedTest).to_owned()
                };
                let mut button = ui
                    .button(label)
                    .outline()
                    .small()
                    .disabled(dialog.entries.is_empty() || !editable)
                    .loading(testing);
                if !testing {
                    button = button.icon(icons::icon_source("Zap", muted));
                }
                if button.clicked() {
                    flags.run_test = true;
                }
            });
        });
}

fn speedtest_add_row(
    ui: &mut Ui<'_>,
    dialog: &mut SpeedTestState,
    editable: bool,
    lang: Lang,
    flags: &mut SpeedTestFlags,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    ui.column().w_fill().min_w(0.0).gap(4.0).children(|ui| {
        let placeholder = t(lang, TextKey::AddEndpointToCompare).to_owned();
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(6.0)
            .children(|ui| {
                let response = ui
                    .text_input(&mut dialog.custom_url)
                    .w_fill()
                    .disabled(!editable)
                    .aria_label(placeholder.clone())
                    .placeholder(placeholder)
                    .response();
                if response.submitted() {
                    flags.add_entry = true;
                }
                let add_label = t(lang, TextKey::Add).to_owned();
                if ui
                    .button("")
                    .icon(icons::icon_source("Plus", muted))
                    .icon_only()
                    .outline()
                    .small()
                    .disabled(!editable)
                    .tooltip(add_label.clone())
                    .aria_label(add_label)
                    .clicked()
                {
                    flags.add_entry = true;
                }
            });
        if let Some(key) = dialog.add_error {
            ui.text(t(lang, key).to_owned())
                .text_size(10.5)
                .text_color(theme.danger);
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn speedtest_entry_row(
    ui: &mut Ui<'_>,
    dialog: &mut SpeedTestState,
    entry: &SpeedEntry,
    fastest: Option<&str>,
    editable: bool,
    lang: Lang,
    testing: bool,
    flags: &mut SpeedTestFlags,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let result = dialog.results.get(&entry.url).cloned();
    let latency = result.as_ref().and_then(|result| result.latency);
    let is_selected = dialog.selected == entry.url;
    let is_fastest = fastest == Some(entry.url.as_str()) && latency.is_some();
    let border = if is_selected {
        theme.accent
    } else {
        theme.border.alpha(0.6)
    };
    let background = if is_selected {
        crate::ui::theme::accent_soft(&theme)
    } else {
        theme.background.alpha(0.6)
    };
    ui.container(
        Style::row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .justify_between()
            .gap(8.0)
            .px(10.0)
            .py(6.0)
            .rounded(theme.radius)
            .border(1.0, border)
            .bg(background),
    )
    .children(|ui| {
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(6.0)
            .children(|ui| {
                let dot = if is_selected {
                    theme.accent
                } else {
                    muted.alpha(0.4)
                };
                ui.container(Style::row().w(6.0).h(6.0).rounded(3.0).bg(dot));
                let select_label = t(lang, TextKey::UseThisURL).to_owned();
                let url_text = entry.url.clone();
                if ui
                    .button(url_text.clone())
                    .ghost()
                    .small()
                    .w_fill()
                    .disabled(!editable)
                    .aria_label(format!("{select_label} {url_text}"))
                    .tooltip(url_text.clone())
                    .clicked()
                {
                    dialog.selected = entry.url.clone();
                }
                if is_fastest {
                    ui.badge(t(lang, TextKey::Fastest)).primary();
                }
            });
        ui.row().items_center().gap(6.0).children(|ui| {
            if let Some(latency) = latency {
                ui.text(format!("{}ms", number_text(latency)))
                    .text_size(11.5)
                    .font_medium()
                    .text_color(latency_color(&theme, latency));
            } else if testing {
                ui.spinner().size(14.0);
            } else if let Some(error) = result.as_ref().and_then(|result| result.error.clone()) {
                ui.text(t(lang, TextKey::Failed).to_owned())
                    .text_size(10.5)
                    .text_color(muted)
                    .tooltip(error);
            } else {
                ui.text("—").text_size(11.0).text_color(muted);
            }
            let remove_label = format!("{} {}", t(lang, TextKey::Remove), entry.url);
            if ui
                .button("")
                .icon(icons::icon_source("X", muted))
                .icon_only()
                .ghost()
                .small()
                .disabled(!editable || testing)
                .tooltip(t(lang, TextKey::Remove).to_owned())
                .aria_label(remove_label)
                .clicked()
            {
                flags.remove_id = Some(entry.id);
            }
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn speedtest_entries(
    ui: &mut Ui<'_>,
    dialog: &mut SpeedTestState,
    sorted: &[SpeedEntry],
    fastest: Option<&str>,
    editable: bool,
    lang: Lang,
    testing: bool,
    flags: &mut SpeedTestFlags,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    if sorted.is_empty() {
        ui.container(
            Style::row()
                .w_fill()
                .items_center()
                .justify_center()
                .px(12.0)
                .py(18.0)
                .rounded(theme.radius)
                .border(1.0, theme.border.alpha(0.6))
                .bg(theme.muted.alpha(0.2)),
        )
        .children(|ui| {
            ui.text(t(lang, TextKey::NoEndpointsYet).to_owned())
                .text_size(12.0)
                .text_color(muted);
        });
    } else {
        ui.column().w_fill().min_w(0.0).gap(6.0).children(|ui| {
            for entry in sorted {
                speedtest_entry_row(ui, dialog, entry, fastest, editable, lang, testing, flags);
            }
        });
    }
}

fn speedtest_footer(
    ui: &mut Ui<'_>,
    dialog: &SpeedTestState,
    editable: bool,
    lang: Lang,
    testing: bool,
    flags: &mut SpeedTestFlags,
) {
    ui.row().w_fill().justify_end().gap(8.0).children(|ui| {
        if ui
            .button(t(lang, TextKey::Close))
            .outline()
            .disabled(testing)
            .clicked()
        {
            flags.close = true;
        }
        if ui
            .button(t(lang, TextKey::UseThisURL))
            .primary()
            .disabled(dialog.selected.is_empty() || testing || !editable)
            .clicked()
        {
            flags.apply = true;
        }
    });
}

#[allow(clippy::too_many_arguments)]
pub fn view(
    ui: &mut Ui<'_>,
    state: &mut ProviderDetailState,
    kernel: &mut ConfigKernel,
    config: &AppConfig,
    provider: &GatewayProviderConfig,
    provider_id: &str,
    editable: bool,
    ctx: &ProvidersContext,
    outcome: &mut ProvidersOutcome,
) {
    if state.speed_test.is_none() {
        if ui.is_dialog_open(SPEED_TEST_DIALOG_KEY) {
            ui.close_dialog(SPEED_TEST_DIALOG_KEY);
        }
        return;
    }
    let lang = ctx.lang;
    let presets = advanced_ops::provider_presets(config);
    let sorted = state.speed_entries_sorted();
    let fastest = state.speed_fastest_url();
    let mut flags = SpeedTestFlags {
        close: false,
        apply: false,
        run_test: false,
        add_entry: false,
        remove_id: None,
    };

    ui.open_dialog(SPEED_TEST_DIALOG_KEY);
    let _ = ui
        .dialog(SPEED_TEST_DIALOG_KEY)
        .title(t(lang, TextKey::ManageSpeedTest).to_owned())
        .children(|ui| {
            let Some(dialog) = state.speed_test.as_mut() else {
                return;
            };
            let testing = dialog.testing;
            if !testing && close_dialog_button(ui, lang) {
                flags.close = true;
            }
            speedtest_tip(ui, lang);
            speedtest_toolbar(ui, dialog, editable, lang, &mut flags);
            speedtest_add_row(ui, dialog, editable, lang, &mut flags);
            speedtest_entries(
                ui,
                dialog,
                &sorted,
                fastest.as_deref(),
                editable,
                lang,
                testing,
                &mut flags,
            );
            if let Some(error) = dialog.last_error.clone() {
                let danger = ui.theme().danger;
                ui.text(error).text_size(10.5).text_color(danger);
            }
            speedtest_footer(ui, dialog, editable, lang, testing, &mut flags);
        });
    if ui.dialog_dismissed(SPEED_TEST_DIALOG_KEY)
        && state
            .speed_test
            .as_ref()
            .is_some_and(|dialog| !dialog.testing)
    {
        flags.close = true;
    }
    if flags.close {
        state.close_speed_test();
        ui.close_dialog(SPEED_TEST_DIALOG_KEY);
    } else if let Some(id) = flags.remove_id {
        state.remove_speed_entry(id);
    } else if flags.add_entry {
        state.add_speed_entry();
    } else if flags.run_test {
        if let Some(action) = state.run_speed_test(provider_id, provider, &presets, lang) {
            outcome.actions.push(action);
        }
    } else if flags.apply
        && let Some(key) = state.apply_speed_test(kernel)
    {
        ui.toast(t(lang, key))
            .danger()
            .duration(feedback::TOAST_DURATION);
    }
}
