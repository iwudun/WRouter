//! 设置 · 日志与数据子页（方案 §8.1）：调用日志、正文捕获与保留天数。
//! 数据目录与导出入口在关于页（L6 / §8.1 调整，见 §16.5 偏差）。

use cpui::Ui;

use crate::features::config::ConfigKernel;
use crate::features::settings::model::{parse_non_negative_int, update_observability};
use crate::features::settings::state::SettingsUiState;
use crate::features::settings::widgets;
use crate::features::settings::{SettingsContext, SettingsOutcome};
use crate::ui::components::surface;
use crate::ui::i18n::{TextKey, t};

pub fn view(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    kernel: &mut ConfigKernel,
    ctx: &SettingsContext<'_>,
    _outcome: &mut SettingsOutcome,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let editable = kernel.can_edit();
    let Some(config) = kernel.draft().cloned() else {
        ui.column()
            .w_fill()
            .gap(12.0)
            .children(|ui| widgets::config_missing(ui, lang, kernel.phase()));
        return;
    };
    let observability = config.observability;
    let call_logs = observability.call_logs.unwrap_or(true);
    let capture_bodies = observability.capture_bodies.unwrap_or(false);
    let retention_days = observability.body_retention_days.unwrap_or(7).max(0);
    state.retention_text.sync(retention_days.to_string());
    let now = ui.elapsed();

    ui.column().w_fill().min_w(0.0).gap(20.0).children(|ui| {
        surface::card(ui)
            .w_fill()
            .min_w(0.0)
            .p(12.0)
            .gap(12.0)
            .children(|ui| {
                let mut call_logs_value = call_logs;
                if widgets::switch_row(
                    ui,
                    &mut call_logs_value,
                    !editable,
                    "Activity",
                    t(lang, TextKey::SettingsCallLogs),
                    t(lang, TextKey::SettingsCallLogsDescription),
                ) && editable
                {
                    kernel.edit_action(|config| {
                        update_observability(config, |obs| {
                            obs.call_logs = Some(call_logs_value);
                        });
                    });
                }
                let mut capture_value = capture_bodies;
                if widgets::switch_row(
                    ui,
                    &mut capture_value,
                    !editable || !call_logs,
                    "FileText",
                    t(lang, TextKey::SettingsCaptureBodies),
                    t(lang, TextKey::SettingsCaptureBodiesDescription),
                ) && editable
                    && call_logs
                {
                    kernel.edit_action(|config| {
                        update_observability(config, |obs| {
                            obs.capture_bodies = Some(capture_value);
                        });
                    });
                }
                if call_logs && capture_bodies {
                    ui.container(
                        cpui::Style::column()
                            .w_fill()
                            .min_w(0.0)
                            .p(12.0)
                            .gap(6.0)
                            .rounded(theme.radius)
                            .border(1.0, theme.border)
                            .bg(theme.muted.alpha(0.25)),
                    )
                    .children(|ui| {
                        ui.column().w(220.0).max_w(220.0).gap(4.0).children(|ui| {
                            if let Some(value) = widgets::numeric_field(
                                ui,
                                lang,
                                t(lang, TextKey::SettingsBodyRetention),
                                &mut state.retention_text,
                                !editable,
                                parse_non_negative_int,
                            ) {
                                kernel.edit_input(now, |config| {
                                    update_observability(config, |obs| {
                                        obs.body_retention_days = Some(value);
                                    });
                                });
                            }
                        });
                        ui.text(t(lang, TextKey::SettingsBodyRetentionDescription))
                            .text_size(11.0)
                            .line_height(16.0)
                            .text_color(theme.muted_foreground);
                    });
                }
            });
    });
}
