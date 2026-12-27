//! 设置 · 数据管理子页：目录信息与数据导出。

use cpui::Ui;

use crate::features::settings::actions::SettingsAction;
use crate::features::settings::state::{ExportState, SettingsUiState};
use crate::features::settings::widgets;
use crate::features::settings::{SettingsContext, SettingsOutcome};
use crate::ui::components::surface;
use crate::ui::i18n::{TextKey, t};
use crate::ui::icons;

pub fn view(
    ui: &mut Ui<'_>,
    _state: &mut SettingsUiState,
    ctx: &SettingsContext<'_>,
    outcome: &mut SettingsOutcome,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let info = ctx.app_info.data();
    let data_dir = info
        .map(|info| info.data_dir.trim())
        .filter(|dir| !dir.is_empty())
        .unwrap_or(ctx.data_dir_hint);
    let config_dir = info
        .map(|info| info.config_dir.trim())
        .filter(|dir| !dir.is_empty())
        .unwrap_or("-");
    let log_dir = if ctx.log_dir.trim().is_empty() {
        "-"
    } else {
        ctx.log_dir
    };

    ui.column().w_fill().min_w(0.0).gap(20.0).children(|ui| {
        widgets::section_header(ui, t(lang, TextKey::SettingsData), None);
        surface::card(ui)
            .w_fill()
            .min_w(0.0)
            .p(12.0)
            .gap(8.0)
            .children(|ui| {
                widgets::kv_row(
                    ui,
                    ctx.compact,
                    t(lang, TextKey::DataDirectory),
                    data_dir,
                    true,
                );
                widgets::kv_row(
                    ui,
                    ctx.compact,
                    t(lang, TextKey::ConfigDirectory),
                    config_dir,
                    true,
                );
                widgets::kv_row(ui, ctx.compact, t(lang, TextKey::LogDirectory), log_dir, true);
            });

        let exporting = matches!(
            ctx.export,
            ExportState::Fetching | ExportState::Choosing
        );
        surface::card(ui)
            .w_fill()
            .min_w(0.0)
            .p(12.0)
            .gap(10.0)
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .min_w(0.0)
                    .items_start()
                    .gap(12.0)
                    .children(|ui| {
                        widgets::icon_tile(ui, "Database", theme.accent);
                        ui.column().w_fill().min_w(0.0).gap(2.0).children(|ui| {
                            ui.text(t(lang, TextKey::ExportData))
                                .text_size(13.5)
                                .font_semibold();
                            ui.text(t(
                                lang,
                                TextKey::ExportCurrentConfigurationAndSQLiteDataIntoASingleJSONBackupFile,
                            ))
                            .text_size(11.0)
                            .line_height(16.0)
                            .text_color(theme.muted_foreground);
                        });
                        let mut button = ui
                            .button(if exporting {
                                t(lang, TextKey::Exporting)
                            } else {
                                t(lang, TextKey::Export)
                            })
                            .primary()
                            .small()
                            .disabled(exporting)
                            .loading(exporting);
                        if !exporting {
                            button = button.icon(icons::icon_source(
                                "Database",
                                theme.accent_foreground,
                            ));
                        }
                        if button.clicked() && !exporting {
                            outcome.actions.push(SettingsAction::StartExport);
                        }
                    });
                match ctx.export {
                    ExportState::Written(path) => {
                        widgets::success_box(
                            ui,
                            &format!("{}: {path}", t(lang, TextKey::Exported)),
                        );
                    }
                    ExportState::Failed(message) => widgets::danger_box(ui, message),
                    ExportState::Idle
                    | ExportState::Fetching
                    | ExportState::Choosing
                    | ExportState::Canceled => {}
                }
            });
    });
}
