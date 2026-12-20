//! 应用框架主视图（方案 §7.1）：自绘标题栏、侧栏、全局横幅、路由分发
//! 与占位页；未迁移视图在 P4~P9 逐个替换。

use cpui::{Edges, Key, Shortcut, Style, ToastPosition, Ui};
use wr_viewmodel::common::normalize_display_endpoint;
use wr_viewmodel::dto::GatewayNetworkEndpoint;
use wr_viewmodel::format::{NumberUnitLocale, NumberUnitPreference, resolve_number_unit_locale};

use crate::app::{AppState, BackendPhase, ConnectionView};
use crate::features::config::ConfigPhase;
use crate::features::quickstart::{self, QuickstartInput};
use crate::features::shell::banners;
use crate::features::shell::route::Route;
use crate::features::shell::sidebar::{self, SidebarConnection, SidebarProps};
use crate::features::shell::state::UiState;
use crate::features::shell::title_bar;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;
use crate::ui::layout;
use crate::ui::tokens::TITLE_BAR_HEIGHT;

/// 后端异常退出提示弹窗的键（单模态，D17）。
pub const ALERT_DIALOG_KEY: &str = "backend-exit";

/// 主视图交给应用执行的意图（在 `ui` 之后由 `DesktopApp` 处理）。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ShellActions {
    pub recheck: bool,
    pub retry_config: bool,
    pub dismiss_config_error: bool,
    pub open_settings_gateway: bool,
    pub refresh_view: bool,
}

fn number_locale(lang: Lang) -> NumberUnitLocale {
    resolve_number_unit_locale(NumberUnitPreference::System, lang.is_zh())
}

fn sidebar_connection(connection: ConnectionView) -> SidebarConnection {
    match connection {
        ConnectionView::Connecting => SidebarConnection::Connecting,
        ConnectionView::Live => SidebarConnection::Live,
        ConnectionView::Reconnecting => SidebarConnection::Reconnecting,
        ConnectionView::Stopped => SidebarConnection::Stopped,
    }
}

fn display_endpoint(app: &AppState) -> String {
    let raw = app
        .gateway
        .data()
        .map(|status| status.endpoint.as_str())
        .filter(|endpoint| !endpoint.trim().is_empty())
        .or_else(|| {
            app.config
                .draft()
                .and_then(|config| config.router_endpoint.as_deref())
        })
        .unwrap_or("");
    normalize_display_endpoint(raw.trim())
}

fn translate_gateway_error(lang: Lang, raw: Option<&str>) -> String {
    let text = raw
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("Service did not start.");
    let target = if lang.is_zh() {
        wr_viewmodel::Lang::Zh
    } else {
        wr_viewmodel::Lang::En
    };
    wr_viewmodel::error_i18n::translate_error_message(target, text)
}

/// 渲染整个应用框架。
pub fn view(ui: &mut Ui<'_>, app: &AppState, ui_state: &mut UiState) -> ShellActions {
    let mut actions = ShellActions::default();
    let lang = app.lang;
    let theme = ui.theme();
    let compact = layout::is_compact(ui);

    ui.set_toast_position(ToastPosition::TopCenter);
    ui.set_toast_insets(Edges {
        top: TITLE_BAR_HEIGHT + 12.0,
        ..Edges::default()
    });

    // 全局快捷键：F5 / Ctrl+R 刷新当前视图；Ctrl+F 聚焦搜索框（快捷键表 §7.1）。
    if ui.key_pressed(Key::F5) || ui.shortcut_pressed(Shortcut::command('r')) {
        ui_state.refresh_requests = ui_state.refresh_requests.wrapping_add(1);
        actions.refresh_view = true;
    }
    if ui.shortcut_pressed(Shortcut::command('f')) {
        ui_state.focus_search_requested = true;
    }

    title_bar::title_bar(ui, lang);

    // 关窗排空期：全屏「正在停止」态，保持界面响应（转圈持续出帧）。
    if app.backend_phase == BackendPhase::Draining {
        ui.column()
            .fill()
            .items_center()
            .justify_center()
            .gap(10.0)
            .children(|ui| {
                ui.spinner().size(22.0);
                ui.text(t(lang, TextKey::StoppingService)).font_semibold();
                ui.text(t(
                    lang,
                    TextKey::TheStopRequestWasAcceptedWaitingForTheProcessToExit,
                ))
                .muted();
            });
        ui.request_repaint();
        return actions;
    }

    let endpoint = display_endpoint(app);
    let network_endpoints: &[GatewayNetworkEndpoint] = app
        .gateway
        .data()
        .map(|status| status.network_endpoints.as_slice())
        .unwrap_or(&[]);
    let running = app
        .gateway
        .data()
        .is_some_and(|status| status.state == "running");
    let address = endpoint
        .strip_prefix("http://")
        .or_else(|| endpoint.strip_prefix("https://"))
        .unwrap_or(endpoint.as_str())
        .to_owned();
    let props = SidebarProps {
        lang,
        gateway_address: &address,
        connection: sidebar_connection(app.connection),
        compact,
    };

    if compact {
        ui.column().fill().min_w(0.0).children(|ui| {
            sidebar::compact(ui, &props, ui_state);
            ui.separator();
            main_content(
                ui,
                app,
                ui_state,
                &endpoint,
                network_endpoints,
                running,
                compact,
                &mut actions,
            );
        });
    } else {
        ui.row().fill().min_w(0.0).children(|ui| {
            sidebar::wide(ui, &props, ui_state);
            ui.container(Style::column().w(1.0).h_fill().bg(theme.border));
            main_content(
                ui,
                app,
                ui_state,
                &endpoint,
                network_endpoints,
                running,
                compact,
                &mut actions,
            );
        });
    }

    actions
}

#[allow(clippy::too_many_arguments)]
fn main_content(
    ui: &mut Ui<'_>,
    app: &AppState,
    ui_state: &mut UiState,
    endpoint: &str,
    network_endpoints: &[GatewayNetworkEndpoint],
    running: bool,
    compact: bool,
    actions: &mut ShellActions,
) {
    let lang = app.lang;
    let pad = layout::page_padding(compact);
    ui.column().fill().min_w(0.0).children(|ui| {
        if app.unreachable && app.backend_phase == BackendPhase::Running {
            ui.column().w_fill().px(pad).pt(12.0).children(|ui| {
                banners::unreachable_banner(ui, lang, &mut actions.recheck);
            });
        }
        if let Some(gateway) = app.gateway.data()
            && gateway.state == "error"
        {
            let detail = translate_gateway_error(lang, gateway.last_error.as_deref());
            ui.column().w_fill().px(pad).pt(12.0).children(|ui| {
                banners::gateway_error_banner(
                    ui,
                    lang,
                    &detail,
                    &mut actions.open_settings_gateway,
                );
            });
        }
        if let ConfigPhase::Failed(message) = app.config.phase() {
            ui.column().w_fill().px(pad).pt(12.0).children(|ui| {
                banners::config_load_failed_banner(ui, lang, message, &mut actions.retry_config);
            });
        }
        if let Some(error) = app.config.error() {
            ui.column().w_fill().px(pad).pt(12.0).children(|ui| {
                banners::save_error_banner(ui, error, &mut actions.dismiss_config_error);
            });
        }

        let route = ui_state.route.clone();
        match &route {
            Route::Quickstart => {
                let input = QuickstartInput {
                    lang,
                    compact,
                    number_locale: number_locale(lang),
                    config: app.config.draft(),
                    config_phase: app.config.phase(),
                    endpoint,
                    network_endpoints,
                    running,
                };
                let outcome = {
                    let UiState {
                        quickstart,
                        clipboard,
                        ..
                    } = &mut *ui_state;
                    layout::scroll_page(ui, compact, |ui| {
                        quickstart::view(ui, quickstart, &input, clipboard)
                    })
                };
                if let Some(next) = outcome.navigate {
                    ui_state.navigate(next);
                }
            }
            other => placeholder(ui, other, lang, compact),
        }

        // 后端异常退出提示弹窗（单模态，声明在最后占槽，D17）。
        backend_exit_dialog(ui, app, ui_state);
    });
}

fn placeholder(ui: &mut Ui<'_>, route: &Route, lang: Lang, compact: bool) {
    let theme = ui.theme();
    layout::scroll_page(ui, compact, |ui| {
        ui.column()
            .w_fill()
            .min_h(360.0)
            .items_center()
            .justify_center()
            .gap(10.0)
            .children(|ui| {
                icons::draw(ui, route.icon(), 32.0, theme.muted_foreground);
                ui.text(t(lang, route.title_key()))
                    .text_size(15.0)
                    .font_semibold();
                ui.text(t(lang, TextKey::PlaceholderViewPending))
                    .text_size(12.5)
                    .text_color(theme.muted_foreground);
            });
    });
}

fn backend_exit_dialog(ui: &mut Ui<'_>, app: &AppState, ui_state: &mut UiState) {
    let Some(message) = app.alert.as_deref() else {
        ui_state.alert_opened = false;
        return;
    };
    let lang = app.lang;
    if !ui_state.alert_opened {
        ui.open_dialog(ALERT_DIALOG_KEY);
        ui_state.alert_opened = true;
    }
    let description = format!(
        "{message}\n{}: {}",
        t(lang, TextKey::LogDirectory),
        app.log_dir
    );
    let confirmed = ui
        .alert_dialog(ALERT_DIALOG_KEY, t(lang, TextKey::ServiceStopped))
        .description(description)
        .confirm(t(lang, TextKey::Confirm))
        .danger()
        .confirmed();
    if confirmed {
        ui.quit();
    }
}
