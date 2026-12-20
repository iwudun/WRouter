//! 设置 · 关于子页（方案 §8.1 / L6）：版本、数据 / 配置 / 日志目录（真实字段）、
//! 导出数据入口、字体署名；不再展示取不到值的四个数据库文件行与死功能更新区。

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
    let name = info
        .map(|info| info.name.trim())
        .filter(|name| !name.is_empty())
        .unwrap_or("WRouter")
        .to_owned();
    let version = info
        .map(|info| info.version.trim())
        .filter(|version| !version.is_empty())
        .unwrap_or("-")
        .to_owned();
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

    ui.column().w_fill().min_w(0.0).gap(16.0).children(|ui| {
        let columns = if ctx.compact { 1 } else { 2 };
        ui.grid_cols(columns).w_fill().gap(16.0).children(|ui| {
            // ---- 应用信息 ----
            surface::card(ui)
                .w_fill()
                .min_w(0.0)
                .p(16.0)
                .gap(12.0)
                .children(|ui| {
                    ui.row().items_center().gap(12.0).children(|ui| {
                        if let Some(logo) = icons::logo() {
                            ui.image(&logo).size(44.0, 44.0);
                        }
                        ui.column().w_fill().min_w(0.0).gap(2.0).children(|ui| {
                            ui.text(name.clone())
                                .text_size(15.0)
                                .font_semibold()
                                .truncate();
                            ui.text(format!("v{version}"))
                                .text_size(11.0)
                                .text_color(theme.muted_foreground);
                        });
                    });
                    ui.text(t(lang, TextKey::SettingsAboutDescription))
                        .text_size(12.5)
                        .line_height(20.0)
                        .text_color(theme.muted_foreground);
                    ui.separator();
                    ui.text(t(lang, TextKey::FontAttribution))
                        .text_size(11.0)
                        .line_height(16.0)
                        .text_color(theme.muted_foreground);
                });

            // ---- 数据与配置目录 ----
            surface::card(ui)
                .w_fill()
                .min_w(0.0)
                .p(16.0)
                .gap(10.0)
                .children(|ui| {
                    ui.text(t(lang, TextKey::SettingsData))
                        .text_size(12.5)
                        .font_semibold();
                    ui.column().w_fill().min_w(0.0).gap(6.0).children(|ui| {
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
                        widgets::kv_row(
                            ui,
                            ctx.compact,
                            t(lang, TextKey::LogDirectory),
                            log_dir,
                            true,
                        );
                    });
                });
        });

        // ---- 导出数据 ----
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
