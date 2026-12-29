//! 设置 · 关于子页：应用信息、更新检查与字体署名。

use cpui::Ui;
use wr_viewmodel::update_check::is_checkable_version;

use crate::features::settings::actions::SettingsAction;
use crate::features::settings::state::SettingsUiState;
use crate::features::settings::update::UpdateCheckPhase;
use crate::features::settings::{SettingsContext, SettingsOutcome};
use crate::ui::components::surface;
use crate::ui::i18n::{TextKey, t};
use crate::ui::icons;

pub fn view(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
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
    let checkable = info.is_some() && is_checkable_version(&version);
    let checking = state.update_check.phase == UpdateCheckPhase::Checking;
    let mut start_check = false;
    let mut open_url: Option<String> = None;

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
                    ui.text(name).text_size(15.0).font_semibold().truncate();
                    ui.text(format!("v{version}"))
                        .text_size(11.0)
                        .text_color(theme.muted_foreground);
                });
                if checkable {
                    let label = if checking {
                        t(lang, TextKey::CheckingForUpdates)
                    } else {
                        t(lang, TextKey::CheckForUpdates)
                    };
                    let button = ui
                        .button(label)
                        .outline()
                        .small()
                        .loading(checking)
                        .disabled(checking);
                    if button.clicked() {
                        start_check = true;
                    }
                }
            });
            match &state.update_check.phase {
                UpdateCheckPhase::Idle | UpdateCheckPhase::Checking => {}
                UpdateCheckPhase::UpToDate { .. } => {
                    ui.text(t(lang, TextKey::UpToDate))
                        .text_size(11.5)
                        .text_color(theme.muted_foreground);
                }
                UpdateCheckPhase::Available { latest, url } => {
                    ui.row()
                        .w_fill()
                        .min_w(0.0)
                        .items_center()
                        .gap(8.0)
                        .children(|ui| {
                            ui.text(format!(
                                "{} {latest}",
                                t(lang, TextKey::NewVersionAvailable)
                            ))
                            .text_size(12.0)
                            .font_semibold();
                            ui.spacer();
                            if ui
                                .button(t(lang, TextKey::GoToDownload))
                                .primary()
                                .small()
                                .clicked()
                            {
                                open_url = Some(url.clone());
                            }
                        });
                }
                UpdateCheckPhase::Failed { reason } => {
                    ui.text(t(lang, TextKey::UpdateCheckFailed))
                        .text_size(11.5)
                        .text_color(theme.danger)
                        .tooltip(reason.clone());
                }
            }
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

    if start_check {
        let seq = state.update_check.begin();
        outcome.actions.push(SettingsAction::CheckUpdate { seq });
    }
    if let Some(url) = open_url {
        outcome
            .actions
            .push(SettingsAction::OpenReleasePage { url });
    }
}
