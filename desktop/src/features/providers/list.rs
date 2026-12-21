//! 供应商列表栏：搜索、添加、空态、拖拽排序与行状态摘要。

use cpui::{Style, Ui};
use wr_viewmodel::dto::config::AppConfig;

use crate::features::config::ConfigKernel;
use crate::features::providers::model::ProviderListEntry;
use crate::features::providers::state::ProvidersUiState;
use crate::ui::components::surface;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

pub fn view(
    ui: &mut Ui<'_>,
    state: &mut ProvidersUiState,
    kernel: &mut ConfigKernel,
    config: &AppConfig,
    editable: bool,
    lang: Lang,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let search_label = t(lang, TextKey::SearchProvidersAndModels).to_owned();
    let add_label = t(lang, TextKey::AddProvider).to_owned();
    let pending_add = state.pending_created_id.is_some();
    let query_active = !state.query.trim().is_empty();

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
                    .disabled(!editable || pending_add)
                    .tooltip(add_label.clone())
                    .aria_label(add_label)
                    .clicked()
                {
                    state.add_provider(kernel, lang);
                }
            });
        ui.separator();

        if config.providers.is_empty() {
            ui.column().w_fill().p(8.0).children(|ui| {
                surface::dashed_box(ui).children(|ui| {
                    icons::draw(ui, "Server", 26.0, muted.alpha(0.45));
                    ui.text(t(lang, TextKey::NoProvidersConfigured).to_owned())
                        .text_size(12.5)
                        .text_color(muted);
                    ui.text(t(lang, TextKey::ClickAddToCreateOne).to_owned())
                        .text_size(11.0)
                        .text_color(muted.alpha(0.8));
                });
            });
            return;
        }

        let rows = state.rows().to_vec();
        if rows.is_empty() {
            ui.column().w_fill().p(8.0).children(|ui| {
                surface::dashed_box(ui).children(|ui| {
                    ui.text(t(lang, TextKey::NoMatchingProvidersAndModels).to_owned())
                        .text_size(12.0)
                        .text_color(muted);
                });
            });
            return;
        }

        ui.container(Style::column().w_fill().min_w(0.0).p(6.0))
            .children(|ui| {
                if query_active || !editable {
                    ui.column().w_fill().min_w(0.0).gap(2.0).children(|ui| {
                        for row in &rows {
                            provider_row(ui, state, row, lang, false);
                        }
                    });
                } else {
                    let mut rows = rows;
                    let moved = ui
                        .reorderable(&mut rows, |row: &ProviderListEntry| row.key.clone())
                        .w_fill()
                        .gap(2.0)
                        .show(|ui, row, _| {
                            provider_row(ui, state, row, lang, true);
                        });
                    if moved.is_some() {
                        let keys: Vec<String> = rows.iter().map(|row| row.key.clone()).collect();
                        state.reorder_providers(kernel, &keys);
                    }
                }
            });
    });
}

fn provider_row(
    ui: &mut Ui<'_>,
    state: &mut ProvidersUiState,
    row: &ProviderListEntry,
    lang: Lang,
    show_handle: bool,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let selected = state.selected_id.as_deref() == Some(row.key.as_str());
    let mut container = ui.container(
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
        container = container.bg(theme.accent.alpha(0.14));
    } else {
        container = container.hover(|style| style.bg(theme.muted.alpha(0.4)));
    }
    container.children(|ui| {
        if show_handle {
            icons::draw(ui, "GripVertical", 14.0, muted.alpha(0.55));
        }
        let name = if row.name.trim().is_empty() {
            t(lang, TextKey::Unnamed).to_owned()
        } else {
            row.name.clone()
        };
        let status = if row.enabled {
            t(lang, TextKey::Enabled)
        } else {
            t(lang, TextKey::Disabled)
        };
        let aria = format!("{name} · {status}");
        let base_url = if row.base_url.trim().is_empty() {
            t(lang, TextKey::NotSet).to_owned()
        } else {
            row.base_url.clone()
        };
        let title = format!(
            "{name} · {base_url} · {}: {}",
            t(lang, TextKey::NetworkProxy),
            row.proxy_label
        );
        if ui
            .button(name)
            .icon(icons::icon_source("Box", theme.accent))
            .ghost()
            .small()
            .w_fill()
            .aria_label(aria)
            .tooltip(title)
            .clicked()
        {
            state.select(&row.key);
        }
        ui.badge(row.model_count.to_string()).tooltip(format!(
            "{} {}",
            row.model_count,
            t(lang, TextKey::Models)
        ));
        let icon_name = if row.proxy_icon == "direct" {
            "Unplug"
        } else {
            "Globe"
        };
        icons::draw(ui, icon_name, 14.0, muted);
        let dot = if row.enabled {
            theme.success
        } else {
            muted.alpha(0.45)
        };
        ui.container(Style::row().w(8.0).h(8.0).rounded(4.0).bg(dot));
    });
}
