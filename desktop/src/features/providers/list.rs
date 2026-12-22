//! 供应商列表栏：搜索、添加、空态、拖拽排序与行状态摘要。

use cpui::{Response, Style, Ui, Widget, accesskit::Role};
use wr_viewmodel::dto::config::AppConfig;

use crate::features::config::ConfigKernel;
use crate::features::providers::model::ProviderListEntry;
use crate::features::providers::state::ProvidersUiState;
use crate::ui::components::surface;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;
use crate::ui::theme::accent_soft;

pub fn view(
    ui: &mut Ui<'_>,
    state: &mut ProvidersUiState,
    kernel: &mut ConfigKernel,
    config: &AppConfig,
    editable: bool,
    lang: Lang,
    scroll_list: bool,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let search_label = t(lang, TextKey::SearchProvidersAndModels).to_owned();
    let add_label = t(lang, TextKey::AddProvider).to_owned();
    let pending_add = state.pending_created_id.is_some();

    let root = ui.column().w_fill().min_w(0.0);
    let root = if scroll_list {
        root.h_fill().min_h(0.0)
    } else {
        root
    };
    root.children(|ui| {
        ui.row()
            .w_fill()
            .min_w(0.0)
            .h(48.0)
            .items_center()
            .gap(8.0)
            .px(12.0)
            .children(|ui| {
                ui.container(Style::row().w_fill().min_w(0.0))
                    .children(|ui| {
                        ui.text_input(&mut state.query)
                            .icon(icons::icon_source("Search", muted))
                            .aria_label(search_label.clone())
                            .placeholder(search_label.clone());
                    });
                if ui
                    .button("")
                    .icon(icons::icon_source("Plus", theme.accent_foreground))
                    .icon_only()
                    .primary()
                    .disabled(!editable || pending_add)
                    .tooltip(add_label.clone())
                    .aria_label(add_label)
                    .clicked()
                {
                    state.add_provider(kernel, lang);
                }
            });
        ui.separator();

        if scroll_list {
            ui.scroll()
                .w_fill()
                .min_w(0.0)
                .fill()
                .min_h(0.0)
                .children(|ui| {
                    list_content(ui, state, kernel, config, editable, lang);
                });
        } else {
            list_content(ui, state, kernel, config, editable, lang);
        }
    });
}

fn list_content(
    ui: &mut Ui<'_>,
    state: &mut ProvidersUiState,
    kernel: &mut ConfigKernel,
    config: &AppConfig,
    editable: bool,
    lang: Lang,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let query_active = !state.query.trim().is_empty();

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

    ui.container(Style::column().w_fill().min_w(0.0).p(8.0))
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
}

/// 供应商行内容（28 图标块 + 名称 + 模型数徽标 + 代理图标 + 启停点）；
/// 整块作为按钮响应点击，但内容按旧版左对齐。
struct ProviderRowContent {
    name: String,
    model_count: usize,
    count_tip: String,
    proxy_icon: &'static str,
    enabled: bool,
    selected: bool,
}

impl Widget for ProviderRowContent {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let theme = ui.theme();
        let muted = theme.muted_foreground;
        let name_color = if self.selected {
            theme.accent
        } else {
            theme.foreground
        };
        let ((), response) = ui
            .container(
                Style::row()
                    .w_fill()
                    .min_w(0.0)
                    .items_center()
                    .gap(8.0)
                    .px(8.0)
                    .py(8.0)
                    .rounded(theme.radius),
            )
            .children_with_response(|ui| {
                ui.container(
                    Style::row()
                        .w(28.0)
                        .h(28.0)
                        .items_center()
                        .justify_center()
                        .rounded(theme.radius_sm)
                        .border(1.0, theme.border)
                        .bg(theme.muted),
                )
                .children(|ui| {
                    icons::draw(ui, "Box", 14.0, muted);
                });
                ui.text(self.name)
                    .text_size(12.5)
                    .font_medium()
                    .text_color(name_color)
                    .truncate()
                    .w_fill();
                ui.badge(self.model_count.to_string())
                    .tooltip(self.count_tip);
                icons::draw(ui, self.proxy_icon, 14.0, muted);
                let dot_color = if self.enabled {
                    theme.success
                } else {
                    muted.alpha(0.45)
                };
                ui.container(
                    Style::row()
                        .w(14.0)
                        .h(14.0)
                        .items_center()
                        .justify_center()
                        .rounded(7.0)
                        .when(self.enabled, |style| style.bg(theme.success.alpha(0.16))),
                )
                .children(|ui| {
                    ui.container(Style::row().w(8.0).h(8.0).rounded(4.0).bg(dot_color));
                });
            });
        response
    }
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
            .rounded(theme.radius),
    );
    if selected {
        container = container.bg(accent_soft(&theme).alpha(0.6));
    } else {
        container = container.hover(|style| style.bg(theme.muted.alpha(0.6)));
    }
    container.children(|ui| {
        if show_handle {
            ui.container(Style::row().w(16.0).h(24.0).items_center().justify_center())
                .children(|ui| {
                    icons::draw(ui, "GripVertical", 14.0, muted.alpha(0.5));
                });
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
        let count_tip = format!("{} {}", row.model_count, t(lang, TextKey::Models));
        let proxy_icon = if row.proxy_icon == "direct" {
            "Unplug"
        } else {
            "Globe"
        };
        let clicked = ui
            .add(ProviderRowContent {
                name,
                model_count: row.model_count,
                count_tip,
                proxy_icon,
                enabled: row.enabled,
                selected,
            })
            .aria_role(Role::Button)
            .aria_label(aria)
            .tooltip(title)
            .clicked();
        if clicked {
            state.select(&row.key);
        }
    });
}
