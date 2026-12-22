use super::*;

pub(super) fn toolbar(
    ui: &mut Ui<'_>,
    state: &mut ApiKeysUiState,
    counts: &StatusCounts,
    editable: bool,
    ctx: &ApiKeysContext,
    outcome: &mut ApiKeysOutcome,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let query_note = t(lang, TextKey::SearchRoutingKeys).to_owned();

    ui.row()
        .w_fill()
        .min_w(0.0)
        .flex_wrap()
        .items_center()
        .gap(8.0)
        .children(|ui| {
            ui.container(Style::row().w_fill().min_w(180.0))
                .children(|ui| {
                    ui.text_input(&mut state.query)
                        .icon(icons::icon_source("Search", muted))
                        .placeholder(query_note.clone())
                        .aria_label(query_note.clone());
                });

            let mut filter = state.status_filter;
            let changed = ui.with_theme(crate::ui::theme::segmented_theme(&ui.theme()), |ui| {
                ui.segmented(&mut filter)
                    .aria_label(t(lang, TextKey::Status))
                    .children(|group| {
                        for value in ApiKeyStatusFilter::ALL {
                            group
                                .item(value, t(lang, value.label_key()))
                                .badge(counts.of(value));
                        }
                    })
            });
            if changed {
                state.status_filter = filter;
            }

            let refresh_aria = t(lang, TextKey::RefreshUsage).to_owned();
            if ui
                .button("")
                .icon(icons::icon_source("RefreshCw", muted))
                .icon_only()
                .outline()
                .small()
                .disabled(state.usage_loading)
                .loading(state.usage_loading)
                .tooltip(refresh_aria.clone())
                .aria_label(refresh_aria)
                .clicked()
            {
                outcome
                    .actions
                    .push(ApiKeysAction::FetchUsage { manual: true });
            }

            if ui
                .button(t(lang, TextKey::Add))
                .primary()
                .small()
                .icon(icons::icon_source("Plus", theme.accent_foreground))
                .disabled(!editable || state.saving)
                .clicked()
            {
                state.open_add_dialog();
            }
        });
}
