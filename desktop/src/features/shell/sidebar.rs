//! 侧栏（方案 §7.1 / 设计语言）：分章导航 + 左下设置区与网关状态行；
//! 设置模式覆盖侧栏并显示「返回应用」；紧凑布局（<720）横排。

use cpui::{Response, Style, Ui};

use crate::features::shell::route::{NavId, Route, SettingsPage};
use crate::features::shell::state::UiState;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;
use crate::ui::theme::sidebar_theme;
use crate::ui::tokens::SIDEBAR_WIDTH;

/// 侧栏左下角网关状态行用的连接态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarConnection {
    Connecting,
    Live,
    Reconnecting,
    Stopped,
}

pub struct SidebarProps<'a> {
    pub lang: Lang,
    pub gateway_address: &'a str,
    pub connection: SidebarConnection,
    pub compact: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SidebarEntry {
    Home(NavId),
    Settings(SettingsPage),
    Back,
    Manage,
}

/// 宽版侧栏（248px 固定列，右侧由外壳补 1px 分隔线）。
pub fn wide(ui: &mut Ui<'_>, props: &SidebarProps<'_>, state: &mut UiState) -> Option<Response> {
    let theme = ui.theme();
    let lang = props.lang;
    let settings_mode = state.route.is_settings();
    let initial = current_entry(state);
    let mut active = initial;
    let mut clicked: Option<SidebarEntry> = None;
    let mut manage_trigger = None;

    ui.column().w(SIDEBAR_WIDTH).h_fill().children(|ui| {
        if settings_mode {
            ui.column().w_fill().px(8.0).pt(8.0).children(|ui| {
                let back_clicked =
                    ui.with_theme(sidebar_theme(&theme, active == SidebarEntry::Back), |ui| {
                        ui.sidebar_item(
                            &mut active,
                            SidebarEntry::Back,
                            t(lang, TextKey::BackToApp),
                        )
                        .icon(icons::icon_source("ArrowLeft", theme.muted_foreground))
                        .response()
                        .clicked()
                    });
                if back_clicked {
                    clicked = Some(SidebarEntry::Back);
                }
            });
        } else {
            ui.column()
                .px(12.0)
                .pt(8.0)
                .pb(4.0)
                .children(|ui| brand_row(ui, lang));
        }

        // 侧栏自带左右 8px 内边距，滑块落在右边距内不遮导航项；显式保持 overlay 以维持左右 8px 对称。
        ui.scroll()
            .fill()
            .px(8.0)
            .scrollbar_overlay()
            .pt(4.0)
            .gap(1.0)
            .children(|ui| {
                if settings_mode {
                    for group in &SettingsPage::GROUPS {
                        ui.sidebar_label(t(lang, group.label_key));
                        for page in group.pages {
                            let page_clicked = ui.with_theme(
                                sidebar_theme(&theme, active == SidebarEntry::Settings(*page)),
                                |ui| {
                                    ui.sidebar_item(
                                        &mut active,
                                        SidebarEntry::Settings(*page),
                                        t(lang, page.title_key()),
                                    )
                                    .icon(icons::icon_source(page.icon(), theme.muted_foreground))
                                    .response()
                                    .clicked()
                                },
                            );
                            if page_clicked {
                                clicked = Some(SidebarEntry::Settings(*page));
                            }
                        }
                    }
                } else {
                    for group in &NavId::GROUPS {
                        ui.sidebar_label(t(lang, group.label_key));
                        for item in group.items {
                            let item_clicked = ui.with_theme(
                                sidebar_theme(&theme, active == SidebarEntry::Home(*item)),
                                |ui| {
                                    ui.sidebar_item(
                                        &mut active,
                                        SidebarEntry::Home(*item),
                                        t(lang, item.title_key()),
                                    )
                                    .icon(icons::icon_source(item.icon(), theme.muted_foreground))
                                    .response()
                                    .clicked()
                                },
                            );
                            if item_clicked {
                                clicked = Some(SidebarEntry::Home(*item));
                            }
                        }
                    }
                }
            });

        if !settings_mode {
            ui.separator();
            ui.column()
                .w_fill()
                .px(8.0)
                .pt(8.0)
                .pb(12.0)
                .gap(2.0)
                .children(|ui| {
                    let trigger = ui.with_theme(sidebar_theme(&theme, false), |ui| {
                        ui.sidebar_item(
                            &mut active,
                            SidebarEntry::Manage,
                            t(lang, TextKey::NavManage),
                        )
                        .icon(icons::icon_source("Settings", theme.muted_foreground))
                        .response()
                    });
                    if trigger.clicked() {
                        clicked = Some(SidebarEntry::Manage);
                    }
                    manage_trigger = Some(trigger);
                    gateway_row(ui, props);
                });
        }
    });

    // 详情路由也高亮「调用日志」，但点击该高亮项仍需回到列表（旧版行为）：
    // 以显式点击为准，其次处理键盘激活导致的选中值变化。
    if let Some(entry) = clicked {
        apply_selection(state, entry);
    } else if active != initial {
        apply_selection(state, active);
    }
    manage_trigger
}

/// 紧凑侧栏（顶部横排，内容区在下方）。
pub fn compact(ui: &mut Ui<'_>, props: &SidebarProps<'_>, state: &mut UiState) -> Option<Response> {
    let theme = ui.theme();
    let lang = props.lang;
    let settings_mode = state.route.is_settings();
    let mut manage_trigger = None;

    ui.column().w_fill().children(|ui| {
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(8.0)
            .px(12.0)
            .pt(8.0)
            .pb(4.0)
            .children(|ui| {
                if settings_mode {
                    if ui
                        .button(t(lang, TextKey::BackToApp))
                        .icon(icons::icon_source("ArrowLeft", theme.muted_foreground))
                        .ghost()
                        .small()
                        .clicked()
                    {
                        state.exit_settings();
                    }
                } else {
                    brand_row(ui, lang);
                }
                if !settings_mode {
                    ui.spacer();
                    gateway_row(ui, props);
                }
            });

        ui.scroll()
            .flex_row()
            .w_fill()
            .h(36.0)
            .items_center()
            .px(8.0)
            .gap(4.0)
            .children(|ui| {
                if settings_mode {
                    for (group_index, group) in SettingsPage::GROUPS.iter().enumerate() {
                        if group_index > 0 {
                            ui.separator();
                        }
                        for page in group.pages {
                            let active = state.route == Route::Settings(*page);
                            let button = ui
                                .button(t(lang, page.title_key()))
                                .small()
                                .icon(icons::icon_source(
                                    page.icon(),
                                    if active {
                                        theme.accent
                                    } else {
                                        theme.muted_foreground
                                    },
                                ))
                                .when(active, |b| b.outline())
                                .when(!active, |b| b.ghost());
                            if button.clicked() {
                                state.open_settings(*page);
                            }
                        }
                    }
                } else {
                    for group in &NavId::GROUPS {
                        for item in group.items {
                            let active = state.route.active_nav() == Some(*item);
                            let button = ui
                                .button(t(lang, item.title_key()))
                                .small()
                                .icon(icons::icon_source(
                                    item.icon(),
                                    if active {
                                        theme.accent
                                    } else {
                                        theme.muted_foreground
                                    },
                                ))
                                .when(active, |b| b.outline())
                                .when(!active, |b| b.ghost());
                            if button.clicked() {
                                state.navigate(item.route());
                            }
                        }
                    }
                }
            });

        if !settings_mode {
            ui.row().w_fill().px(8.0).pb(8.0).children(|ui| {
                manage_trigger = Some(
                    ui.button(t(lang, TextKey::NavManage))
                        .ghost()
                        .small()
                        .icon(icons::icon_source("Settings", theme.muted_foreground))
                        .response(),
                );
            });
        }
    });
    manage_trigger
}

fn current_entry(state: &UiState) -> SidebarEntry {
    match &state.route {
        Route::Settings(page) => SidebarEntry::Settings(*page),
        route => route
            .active_nav()
            .map(SidebarEntry::Home)
            .unwrap_or(SidebarEntry::Home(NavId::Quickstart)),
    }
}

fn apply_selection(state: &mut UiState, entry: SidebarEntry) {
    match entry {
        SidebarEntry::Home(id) => state.navigate(id.route()),
        SidebarEntry::Settings(page) => state.open_settings(page),
        SidebarEntry::Back => state.exit_settings(),
        SidebarEntry::Manage => {}
    }
}

fn brand_row(ui: &mut Ui<'_>, lang: Lang) {
    ui.row().min_w(0.0).items_center().gap(10.0).children(|ui| {
        if let Some(logo) = icons::logo() {
            ui.image(&logo).size(28.0, 28.0);
        }
        ui.text("WRouter")
            .text_size(15.0)
            .font_semibold()
            .truncate();
        if cfg!(debug_assertions) {
            ui.badge(t(lang, TextKey::Development)).warning().tooltip(t(
                lang,
                TextKey::DevBuildDataComesFromTheRepositoryDevDirectory,
            ));
        }
    });
}

fn gateway_row(ui: &mut Ui<'_>, props: &SidebarProps<'_>) {
    let theme = ui.theme();
    let lang = props.lang;
    let (dot_color, tooltip) = match props.connection {
        SidebarConnection::Live => (theme.success, t(lang, TextKey::RealtimeUpdatesConnected)),
        SidebarConnection::Connecting | SidebarConnection::Reconnecting => (
            theme.warning,
            t(lang, TextKey::ReconnectingToRealtimeUpdates),
        ),
        SidebarConnection::Stopped => (
            theme.muted_foreground.alpha(0.45),
            t(lang, TextKey::Stopped),
        ),
    };
    let (_, row) = ui
        .row()
        .h(28.0)
        .min_w(0.0)
        .px(8.0)
        .gap(6.0)
        .items_center()
        .children_with_response(|ui| {
            ui.container(Style::row().w(6.0).h(6.0).rounded(3.0).bg(dot_color));
            ui.text(t(lang, TextKey::Gateway))
                .text_size(13.5)
                .text_color(theme.muted_foreground);
            ui.row().w_fill().min_w(0.0).children(|ui| {
                if !props.gateway_address.is_empty() {
                    ui.text(props.gateway_address.to_owned())
                        .mono()
                        .text_size(11.0)
                        .text_color(theme.muted_foreground)
                        .truncate()
                        .tooltip(props.gateway_address.to_owned());
                }
            });
        });
    ui.tooltip(&row, tooltip);
}
