//! 应用框架主视图（方案 §7.1 / §8.1）：自绘标题栏、侧栏、全局横幅、
//! 路由分发（快速开始 / 设置六页 / 占位页）、全屏停机与失联态。

use cpui::{Edges, Key, Locale, Shortcut, Style, ToastPosition, Ui};
use wr_viewmodel::common::normalize_display_endpoint;
use wr_viewmodel::dto::GatewayExternalEndpoint;

use crate::app::{AppState, BackendPhase, ConnectionView};
use crate::features::api_keys::{self, ApiKeysAction, ApiKeysContext};
use crate::features::config::ConfigPhase;
use crate::features::gateway;
use crate::features::quickstart::{self, QuickstartInput};
use crate::features::settings::{self, SettingsAction, SettingsContext};
use crate::features::shell::banners;
use crate::features::shell::manage_panel;
use crate::features::shell::route::Route;
use crate::features::shell::sidebar::{self, SidebarConnection, SidebarProps};
use crate::features::shell::state::UiState;
use crate::features::shell::title_bar;
use crate::ui::components::dialog::{ConfirmDialogResult, confirm_dialog};
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::layout;
use crate::ui::tokens::TITLE_BAR_HEIGHT;

/// 后端异常退出提示弹窗的键（单模态，D17）。
pub const ALERT_DIALOG_KEY: &str = "backend-exit";

/// 主视图交给应用执行的意图（在 `ui` 之后由 `DesktopApp` 处理）。
#[derive(Debug, Default, PartialEq)]
pub struct ShellActions {
    pub recheck: bool,
    pub retry_config: bool,
    pub dismiss_config_error: bool,
    pub open_settings_gateway: bool,
    pub refresh_view: bool,
    /// 设置域产出的意图（地址应用、服务控制、偏好、导出、代理测试等）。
    pub settings: Vec<SettingsAction>,
    /// 路由密钥域产出的意图（用量刷新、保存密钥）。
    pub api_keys: Vec<ApiKeysAction>,
    /// 供应商域产出的意图（端点协议检测）。
    pub providers: Vec<crate::features::providers::ProvidersAction>,
    /// 调用日志域产出的意图（取数、打开详情 / 去定价）。
    pub call_logs: Vec<crate::features::call_logs::CallLogsAction>,
    /// 日志详情域产出的意图（取详情 / 流事件、返回、另存、打开外链）。
    pub call_log_detail: Vec<crate::features::call_log_detail::CallLogDetailAction>,
    /// 使用统计域产出的意图（双快照取数）。
    pub usage_stats: Vec<crate::features::usage_stats::UsageStatsAction>,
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

/// 展示币种与汇率（配置未加载或汇率非法时回落 CNY / 7.2）。
pub fn cost_display(
    draft: Option<&wr_viewmodel::dto::config::AppConfig>,
) -> (wr_viewmodel::format::DisplayCurrency, f64) {
    match draft {
        Some(config) => {
            let rate = if config.cost.usd_cny_rate.is_finite() && config.cost.usd_cny_rate > 0.0 {
                config.cost.usd_cny_rate
            } else {
                7.2
            };
            (config.cost.display_currency, rate)
        }
        None => (wr_viewmodel::format::DisplayCurrency::Cny, 7.2),
    }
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

/// 把界面偏好（主题、语言框架文案）同步到 CPUI 运行时。
fn apply_runtime_prefs(ui: &mut Ui<'_>, app: &mut AppState) {
    ui.set_appearance(app.prefs.theme.appearance());
    if app.prefs.theme == crate::features::prefs::ThemePreference::System {
        app.system_theme_dark = crate::ui::theme::is_dark(&ui.theme());
    }
    let locale = if app.lang.is_zh() {
        Locale::zh_cn()
    } else {
        Locale::en()
    };
    if ui.locale() != locale {
        ui.set_locale(locale);
    }
}

/// 渲染整个应用框架。
pub fn view(ui: &mut Ui<'_>, app: &mut AppState, ui_state: &mut UiState) -> ShellActions {
    let mut actions = ShellActions::default();
    let lang = app.lang;
    let theme = ui.theme();
    let compact = layout::is_compact(ui);

    apply_runtime_prefs(ui, app);
    if let Some((toast_lang, key)) = ui_state.pending_toast.take() {
        ui.toast(t(toast_lang, key))
            .success()
            .duration(std::time::Duration::from_millis(
                crate::ui::tokens::motion::TOAST_DURATION_MS,
            ));
    }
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
        gateway::draining_screen(ui, lang, app.drain_timed_out, &app.log_dir);
        return actions;
    }

    // 后端失联（连续 3 秒无响应）：全屏「后端失去响应」页（§8.1）。
    if app.unreachable && app.backend_phase == BackendPhase::Running {
        let detail = app
            .gateway
            .error()
            .or_else(|| app.runtime_control.error())
            .map(str::to_owned);
        let outcome = gateway::unreachable_screen(ui, lang, detail.as_deref(), &app.log_dir);
        actions.recheck = outcome.recheck;
        return actions;
    }

    let endpoint = display_endpoint(app);
    let external_endpoints: Vec<GatewayExternalEndpoint> = app
        .gateway
        .data()
        .map(|status| status.external_endpoints.clone())
        .unwrap_or_default();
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
        let chrome = crate::ui::theme::tokens(&theme).chrome;
        ui.column().fill().min_w(0.0).children(|ui| {
            let manage_trigger = ui
                .container(Style::column().w_fill().bg(chrome))
                .children(|ui| sidebar::compact(ui, &props, ui_state));
            if let Some(trigger) = manage_trigger {
                manage_panel::view(ui, trigger, app, ui_state, &mut actions);
            }
            ui.separator();
            main_content(
                ui,
                app,
                ui_state,
                &endpoint,
                &external_endpoints,
                running,
                compact,
                &mut actions,
            );
        });
    } else {
        let chrome = crate::ui::theme::tokens(&theme).chrome;
        ui.row().fill().min_w(0.0).children(|ui| {
            let manage_trigger = ui
                .container(Style::row().h_fill().bg(chrome))
                .children(|ui| sidebar::wide(ui, &props, ui_state));
            if let Some(trigger) = manage_trigger {
                manage_panel::view(ui, trigger, app, ui_state, &mut actions);
            }
            ui.container(Style::column().w(1.0).h_fill().bg(theme.border));
            main_content(
                ui,
                app,
                ui_state,
                &endpoint,
                &external_endpoints,
                running,
                compact,
                &mut actions,
            );
        });
    }

    actions
}

#[allow(clippy::too_many_arguments)]
fn main_banners(
    ui: &mut Ui<'_>,
    app: &mut AppState,
    lang: Lang,
    pad: f32,
    actions: &mut ShellActions,
) {
    if let Some(gateway) = app.gateway.data()
        && gateway.state == "error"
    {
        let detail = translate_gateway_error(lang, gateway.last_error.as_deref());
        ui.column().w_fill().px(pad).pt(12.0).children(|ui| {
            banners::gateway_error_banner(ui, lang, &detail, &mut actions.open_settings_gateway);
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
}

#[allow(clippy::too_many_arguments)]
fn route_quickstart(
    ui: &mut Ui<'_>,
    app: &mut AppState,
    ui_state: &mut UiState,
    endpoint: &str,
    external_endpoints: &[GatewayExternalEndpoint],
    running: bool,
    compact: bool,
    lang: Lang,
    actions: &mut ShellActions,
) {
    let external_endpoint = gateway::external::selected_external_endpoint(
        external_endpoints,
        app.prefs.preferred_external_address(),
    );
    let control = app.runtime_control.data();
    let (config_host, config_port) = app
        .config
        .draft()
        .map(gateway::config_host_port)
        .unwrap_or_else(|| ("127.0.0.1".to_owned(), 3460));
    let gateway_port = u16::try_from(config_port).ok().filter(|port| *port > 0);
    let external_enabled = gateway::external_enabled(
        control.map(|control| control.gateway_bind_host.as_str()),
        &config_host,
    );
    let applying = control.is_some_and(|control| control.gateway_state == "applying")
        || app.gateway_control.applying();
    let env_locked = control.is_some_and(|control| control.gateway_address_source == "env");
    let paused = control.is_some_and(|control| !control.gateway_enabled);
    let external_toggle_disabled =
        control.is_none() || env_locked || paused || applying || gateway_port.is_none();
    let external_toggle_hint = if control.is_none() {
        Some(TextKey::ServiceControlIsUnavailable)
    } else if env_locked {
        Some(TextKey::TheGatewayAddressIsFixedByEnvironmentVariablesChangeTheStartupCo)
    } else if paused {
        Some(TextKey::ResumeTheGatewayBeforeChangingItsAddress)
    } else if applying {
        Some(TextKey::SwitchingGatewayAddress)
    } else if gateway_port.is_none() {
        Some(TextKey::PortMustBeBetween1And65535)
    } else {
        None
    };
    let input = QuickstartInput {
        lang,
        compact,
        number_locale: app.number_locale(),
        config: app.config.draft(),
        config_phase: app.config.phase(),
        endpoint,
        external_endpoint,
        running,
        gateway_port,
        external_enabled,
        external_toggle_disabled,
        external_toggle_hint,
        external_error: app.gateway_control.apply_error.as_deref(),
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
    if let Some((host, port)) = outcome.apply_gateway_address {
        actions
            .settings
            .push(SettingsAction::ApplyGatewayAddress { host, port });
    }
    if let Some(next) = outcome.navigate {
        match next {
            Route::Settings(page) => ui_state.open_settings(page),
            other => ui_state.navigate(other),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn route_settings(
    ui: &mut Ui<'_>,
    app: &mut AppState,
    ui_state: &mut UiState,
    page: crate::features::shell::SettingsPage,
    compact: bool,
    lang: Lang,
    actions: &mut ShellActions,
) {
    let outcome = {
        let AppState {
            config,
            runtime_control,
            app_info,
            export,
            log_dir,
            data_dir_hint,
            gateway_control,
            prefs,
            prefs_error,
            system_lang,
            system_theme_dark,
            ..
        } = &mut *app;
        let ctx = SettingsContext {
            lang,
            system_lang: *system_lang,
            system_theme_dark: *system_theme_dark,
            compact,
            runtime_control,
            app_info,
            export,
            log_dir,
            data_dir_hint,
            gateway_control,
            prefs,
            prefs_error: prefs_error.as_deref(),
        };
        let UiState {
            settings,
            clipboard,
            ..
        } = &mut *ui_state;
        layout::scroll_page(ui, compact, |ui| {
            settings::view(ui, page, settings, clipboard, config, &ctx)
        })
    };
    actions.settings.extend(outcome.actions);
}

fn route_api_keys(
    ui: &mut Ui<'_>,
    app: &mut AppState,
    ui_state: &mut UiState,
    compact: bool,
    lang: Lang,
    actions: &mut ShellActions,
) {
    let ctx = ApiKeysContext {
        lang,
        compact,
        number_locale: app.number_locale(),
    };
    let outcome = {
        let AppState { config, .. } = &mut *app;
        let UiState {
            api_keys,
            clipboard,
            ..
        } = &mut *ui_state;
        layout::scroll_page(ui, compact, |ui| {
            api_keys::view(ui, api_keys, clipboard, config, &ctx)
        })
    };
    actions.api_keys.extend(outcome.actions);
}

fn route_providers(
    ui: &mut Ui<'_>,
    app: &mut AppState,
    ui_state: &mut UiState,
    compact: bool,
    lang: Lang,
    actions: &mut ShellActions,
) {
    let number_locale = app.number_locale();
    let outcome = {
        let AppState { config, .. } = &mut *app;
        let UiState {
            providers,
            model_groups,
            model_management_tab,
            clipboard,
            ..
        } = &mut *ui_state;
        layout::page_frame(ui, compact, |ui| {
            crate::features::shell::model_management::view(
                ui,
                model_management_tab,
                providers,
                model_groups,
                clipboard,
                config,
                lang,
                compact,
                number_locale,
            )
        })
    };
    actions.providers.extend(outcome);
}

fn route_call_logs(
    ui: &mut Ui<'_>,
    app: &mut AppState,
    ui_state: &mut UiState,
    compact: bool,
    lang: Lang,
    actions: &mut ShellActions,
) {
    let number_locale = app.number_locale();
    let outcome = {
        let AppState { config, .. } = &mut *app;
        let UiState {
            call_logs,
            clipboard,
            ..
        } = &mut *ui_state;
        let (currency, usd_cny_rate) = cost_display(config.draft());
        let ctx = crate::features::call_logs::CallLogsContext {
            lang,
            compact,
            number_locale,
            currency,
            usd_cny_rate,
        };
        layout::page_frame(ui, compact, |ui| {
            crate::features::call_logs::view(ui, call_logs, clipboard, &ctx)
        })
    };
    actions.call_logs.extend(outcome.actions);
}

#[allow(clippy::too_many_arguments)]
fn route_call_log_detail(
    ui: &mut Ui<'_>,
    app: &mut AppState,
    ui_state: &mut UiState,
    request_id: &str,
    endpoint: &str,
    compact: bool,
    lang: Lang,
    actions: &mut ShellActions,
) {
    let number_locale = app.number_locale();
    let outcome = {
        let AppState { config, .. } = &mut *app;
        let UiState {
            call_logs,
            call_log_detail,
            clipboard,
            ..
        } = &mut *ui_state;
        let (currency, usd_cny_rate) = cost_display(config.draft());
        let ctx = crate::features::call_log_detail::CallLogDetailContext {
            lang,
            compact,
            number_locale,
            currency,
            usd_cny_rate,
            gateway_endpoint: endpoint,
        };
        let item = call_logs
            .page
            .items
            .iter()
            .find(|item| item.request_id.as_str() == request_id);
        layout::page_frame(ui, compact, |ui| {
            crate::features::call_log_detail::view(
                ui,
                call_log_detail,
                request_id,
                item,
                clipboard,
                &ctx,
            )
        })
    };
    actions.call_log_detail.extend(outcome.actions);
}

fn route_usage_stats(
    ui: &mut Ui<'_>,
    app: &mut AppState,
    ui_state: &mut UiState,
    compact: bool,
    lang: Lang,
    actions: &mut ShellActions,
) {
    let number_locale = app.number_locale();
    let outcome = {
        let AppState {
            config, gateway, ..
        } = &mut *app;
        let UiState { usage_stats, .. } = &mut *ui_state;
        let draft = config.draft();
        let (currency, usd_cny_rate) = cost_display(draft);
        let api_keys: &[wr_viewmodel::dto::config::ApiKeyConfig] = draft
            .map(|config| config.api_keys.as_slice())
            .unwrap_or(&[]);
        let gateway_state = gateway.data().map(|status| status.state.as_str());
        let ctx = crate::features::usage_stats::UsageStatsContext {
            lang,
            compact,
            number_locale,
            currency,
            usd_cny_rate,
            api_keys,
            gateway_state,
        };
        layout::page_frame(ui, compact, |ui| {
            crate::features::usage_stats::view(ui, usage_stats, &ctx)
        })
    };
    actions.usage_stats.extend(outcome.actions);
}

#[allow(clippy::too_many_arguments)]
fn main_content(
    ui: &mut Ui<'_>,
    app: &mut AppState,
    ui_state: &mut UiState,
    endpoint: &str,
    external_endpoints: &[GatewayExternalEndpoint],
    running: bool,
    compact: bool,
    actions: &mut ShellActions,
) {
    let lang = app.lang;
    let pad = layout::page_padding(compact);
    ui.column().fill().min_w(0.0).children(|ui| {
        main_banners(ui, app, lang, pad, actions);
        let route = ui_state.route.clone();
        match &route {
            Route::Quickstart => route_quickstart(
                ui,
                app,
                ui_state,
                endpoint,
                external_endpoints,
                running,
                compact,
                lang,
                actions,
            ),
            Route::Settings(page) => {
                route_settings(ui, app, ui_state, *page, compact, lang, actions);
            }
            Route::ApiKeys => route_api_keys(ui, app, ui_state, compact, lang, actions),
            Route::Providers => route_providers(ui, app, ui_state, compact, lang, actions),
            Route::CallLogs => route_call_logs(ui, app, ui_state, compact, lang, actions),
            Route::CallLogDetail { request_id } => route_call_log_detail(
                ui, app, ui_state, request_id, endpoint, compact, lang, actions,
            ),
            Route::UsageStats => route_usage_stats(ui, app, ui_state, compact, lang, actions),
        }

        // 后端异常退出提示弹窗（单模态，声明在最后占槽，D17）。
        backend_exit_dialog(ui, app, ui_state);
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
    let result = confirm_dialog(
        ui,
        lang,
        ALERT_DIALOG_KEY,
        t(lang, TextKey::ServiceStopped).to_owned(),
        description,
        t(lang, TextKey::Cancel).to_owned(),
        t(lang, TextKey::Confirm).to_owned(),
        true,
    );
    if result == ConfirmDialogResult::Confirmed {
        ui.quit();
    }
}
