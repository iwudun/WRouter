//! 设置 · 网关子页（方案 §8.1 / §8.2）：服务控制 + 监听地址与局域网 +
//! 开机自启（桌面恒显示，L6）。

use cpui::{Style, Ui};
use wr_viewmodel::common::is_loopback_host;
use wr_viewmodel::dto::RuntimeControl;

use crate::features::config::ConfigKernel;
use crate::features::gateway::{
    self, address_source_label, config_host_port, firewall_command, gateway_state_label,
    parse_port, platform_is_windows, valid_host,
};
use crate::features::settings::actions::SettingsAction;
use crate::features::settings::state::SettingsUiState;
use crate::features::settings::widgets;
use crate::features::settings::{SettingsContext, SettingsOutcome};
use crate::ui::ClipboardFn;
use crate::ui::components::{field, surface};
use crate::ui::feedback;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

const EXIT_CONFIRM_DIALOG_KEY: &str = "settings-exit-confirm";

pub fn view(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    clipboard: &mut ClipboardFn,
    kernel: &mut ConfigKernel,
    ctx: &SettingsContext<'_>,
    outcome: &mut SettingsOutcome,
) {
    ui.column().w_fill().min_w(0.0).gap(20.0).children(|ui| {
        service_control_section(ui, state, ctx, outcome);
        listen_address_section(ui, state, clipboard, kernel, ctx, outcome);
        launch_at_login_row(ui, kernel, ctx);
    });
    exit_confirm_dialog(ui, state, ctx, outcome);
}

fn service_control_section(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    ctx: &SettingsContext<'_>,
    outcome: &mut SettingsOutcome,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let control = ctx.runtime_control.data();
    let ops = ctx.gateway_control;
    widgets::section_header(
        ui,
        t(lang, TextKey::ServiceControl),
        Some(t(
            lang,
            TextKey::PauseTheGatewayWithoutStoppingTheManagementPanelClientsCannotRea,
        )),
    );
    surface::card(ui)
        .w_fill()
        .min_w(0.0)
        .p(12.0)
        .gap(12.0)
        .children(|ui| {
            let status = control
                .map(|c| gateway_state_label(lang, &c.gateway_state, c.gateway_enabled))
                .unwrap_or_else(|| "-".to_owned());
            widgets::kv_row(
                ui,
                ctx.compact,
                t(lang, TextKey::GatewayStatus),
                &status,
                false,
            );
            let source = control
                .map(|c| address_source_label(lang, &c.gateway_address_source))
                .unwrap_or_else(|| "-".to_owned());
            widgets::kv_row(
                ui,
                ctx.compact,
                t(lang, TextKey::AddressSource),
                &source,
                false,
            );
            let gateway_endpoint = control
                .map(|c| c.gateway_endpoint.as_str())
                .filter(|value| !value.trim().is_empty())
                .unwrap_or("-");
            widgets::kv_row(
                ui,
                ctx.compact,
                t(lang, TextKey::GatewayAddress),
                gateway_endpoint,
                true,
            );
            let management_endpoint = control
                .map(|c| c.management_endpoint.as_str())
                .filter(|value| !value.trim().is_empty())
                .unwrap_or("-");
            widgets::kv_row(
                ui,
                ctx.compact,
                t(lang, TextKey::ManagementAddress),
                management_endpoint,
                true,
            );
            if let Some(detail) = control
                .and_then(|c| c.gateway_error.as_deref())
                .map(str::trim)
                .filter(|text| !text.is_empty())
            {
                widgets::danger_box(ui, detail);
            }
            if ctx.runtime_control.error().is_some() {
                widgets::danger_box(ui, t(lang, TextKey::ServiceControlIsUnavailable));
            }
            if let Some(error) = ops.toggle_error.as_deref() {
                widgets::danger_box(ui, error);
            }
            if let Some(error) = ops.exit_error.as_deref() {
                widgets::danger_box(ui, error);
            }
            ui.row()
                .w_fill()
                .flex_wrap()
                .items_center()
                .gap(8.0)
                .children(|ui| {
                    if let Some(control) = control {
                        if control.can_pause {
                            let enabled = control.gateway_enabled;
                            let label_key = if enabled {
                                TextKey::PauseService
                            } else {
                                TextKey::ResumeService
                            };
                            let mut button = ui
                                .button(t(lang, label_key))
                                .outline()
                                .small()
                                .disabled(ops.busy())
                                .loading(ops.toggle_in_flight);
                            if !ops.toggle_in_flight {
                                button = button.icon(icons::icon_source(
                                    if enabled { "Pause" } else { "Play" },
                                    theme.foreground,
                                ));
                            }
                            if button.clicked() {
                                outcome
                                    .actions
                                    .push(SettingsAction::SetGatewayEnabled(!enabled));
                            }
                        }
                        if show_exit_action(control) {
                            ui.spacer();
                            let exit_app = is_exit_app(control);
                            let label_key = if exit_app {
                                TextKey::ExitApp
                            } else {
                                TextKey::StopService
                            };
                            let mut button = ui
                                .button(t(lang, label_key))
                                .danger()
                                .small()
                                .disabled(ops.busy())
                                .loading(ops.stop_in_flight);
                            if !ops.stop_in_flight {
                                button = button
                                    .icon(icons::icon_source("LogOut", theme.danger_foreground));
                            }
                            if button.clicked() && !ops.busy() {
                                state.exit_confirm_open = true;
                            }
                        }
                    }
                });
        });
}

fn is_exit_app(control: &RuntimeControl) -> bool {
    control.managed_by == "embedded" || control.exit_action == "exitApp"
}

fn show_exit_action(control: &RuntimeControl) -> bool {
    is_exit_app(control) || control.can_exit
}

fn exit_confirm_dialog(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    ctx: &SettingsContext<'_>,
    outcome: &mut SettingsOutcome,
) {
    if !state.exit_confirm_open {
        return;
    }
    let Some(control) = ctx.runtime_control.data() else {
        state.exit_confirm_open = false;
        return;
    };
    let lang = ctx.lang;
    let theme = ui.theme();
    let exit_app = is_exit_app(control);
    let title = if exit_app {
        t(lang, TextKey::ExitApp)
    } else {
        t(lang, TextKey::StopService)
    };
    let message = if exit_app {
        t(lang, TextKey::ClosingTheWindowStopsTheBackendServiceAsWell)
    } else {
        t(
            lang,
            TextKey::StopTheServiceNowTheGatewayStopsAndClientsAreDisconnected,
        )
    };
    let restart_hint = if exit_app {
        String::new()
    } else if control.restart_hint.trim().is_empty() {
        ctx.gateway_control.restart_hint.clone()
    } else {
        control.restart_hint.clone()
    };
    let mut cancel = false;
    let mut confirm = false;
    ui.open_dialog(EXIT_CONFIRM_DIALOG_KEY);
    let _ = ui
        .dialog(EXIT_CONFIRM_DIALOG_KEY)
        .title(title.to_owned())
        .children(|ui| {
            ui.container(
                Style::column()
                    .w_fill()
                    .p(10.0)
                    .gap(8.0)
                    .rounded(theme.radius)
                    .border(1.0, theme.danger.alpha(0.30))
                    .bg(theme.danger.alpha(0.05)),
            )
            .children(|ui| {
                ui.row().gap(8.0).items_start().children(|ui| {
                    icons::draw(ui, "CircleAlert", 14.0, theme.danger);
                    ui.text(message.to_owned())
                        .text_size(12.5)
                        .font_medium()
                        .text_color(theme.danger)
                        .w_fill();
                });
                if !restart_hint.is_empty() {
                    ui.row().gap(4.0).flex_wrap().children(|ui| {
                        ui.text(format!("{}:", t(lang, TextKey::RestartCommand)))
                            .text_size(11.0)
                            .font_medium();
                        ui.text(restart_hint.clone())
                            .mono()
                            .text_size(11.0)
                            .text_color(theme.muted_foreground);
                    });
                }
            });
            ui.row().w_fill().justify_end().gap(8.0).children(|ui| {
                if ui.button(t(lang, TextKey::Cancel)).outline().clicked() {
                    cancel = true;
                }
                if ui
                    .button(t(lang, TextKey::Confirm))
                    .danger()
                    .icon(icons::icon_source("LogOut", theme.danger_foreground))
                    .clicked()
                {
                    confirm = true;
                }
            });
        });
    let dismissed = ui.dialog_dismissed(EXIT_CONFIRM_DIALOG_KEY);
    if confirm {
        state.exit_confirm_open = false;
        ui.close_dialog(EXIT_CONFIRM_DIALOG_KEY);
        if exit_app {
            // 桌面内嵌：关窗口即可，后端随壳退出（close_requested 会进入排空态）。
            ui.request_close();
        } else {
            outcome
                .actions
                .push(SettingsAction::StopService { restart_hint });
        }
    } else if cancel || dismissed {
        state.exit_confirm_open = false;
        if cancel {
            ui.close_dialog(EXIT_CONFIRM_DIALOG_KEY);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn listen_lan_toggle(
    ui: &mut Ui<'_>,
    lang: Lang,
    lan_enabled: bool,
    toggle_disabled: bool,
    parsed_port: Option<u16>,
    outcome: &mut SettingsOutcome,
) {
    let theme = ui.theme();
    // ---- 允许局域网访问（状态依据生效绑定，不取草稿）----
    ui.container(
        Style::row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(10.0)
            .px(12.0)
            .py(10.0)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.25)),
    )
    .children(|ui| {
        ui.column().w_fill().min_w(0.0).gap(2.0).children(|ui| {
            ui.row().items_center().gap(4.0).children(|ui| {
                ui.text(t(lang, TextKey::AllowLANAccess))
                    .text_size(12.5)
                    .font_medium();
                field::field_label_hint(
                    ui,
                    t(
                        lang,
                        TextKey::WhenEnabledTheGatewayListensOnAllInterfaces0000AndOtherComputers,
                    ),
                );
            });
            if lan_enabled {
                ui.text(t(
                    lang,
                    TextKey::LANAccessUsesPlainHTTPEnableItOnlyOnTrustedNetworks,
                ))
                .text_size(11.0)
                .line_height(16.0)
                .text_color(theme.muted_foreground);
            }
        });
        let mut toggle = lan_enabled;
        let changed = ui
            .switch(&mut toggle, "")
            .aria_label(t(lang, TextKey::AllowLANAccess).to_owned())
            .disabled(toggle_disabled)
            .changed();
        if changed && !toggle_disabled {
            let next_host = if toggle { "0.0.0.0" } else { "127.0.0.1" };
            if let Some(port) = parsed_port {
                outcome.actions.push(SettingsAction::ApplyGatewayAddress {
                    host: next_host.to_owned(),
                    port,
                });
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn listen_address_fields(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    lang: Lang,
    compact: bool,
    fields_disabled: bool,
    normalized_host: &str,
    valid_host_value: bool,
    valid_port: bool,
) {
    let host_error = (!normalized_host.is_empty() && !valid_host_value)
        .then(|| t(lang, TextKey::HostInvalidHint).to_owned());
    let columns = if compact { 1 } else { 2 };
    ui.grid_cols(columns).w_fill().gap(12.0).children(|ui| {
        let mut host_text = state.host_draft.clone();
        let host_response = ui
            .field(t(lang, TextKey::Host).to_owned())
            .when_some(host_error, |field, error| field.error(error))
            .children(|ui| {
                ui.text_input(&mut host_text)
                    .disabled(fields_disabled)
                    .response()
            });
        if host_response.changed() && !fields_disabled {
            state.host_draft = host_text;
            state.address_draft_dirty = true;
        }
        let mut port_text = state.port_draft.clone();
        let port_error =
            (!valid_port).then(|| t(lang, TextKey::PortMustBeBetween1And65535).to_owned());
        let port_response = ui
            .field(t(lang, TextKey::Port).to_owned())
            .when_some(port_error, |field, error| field.error(error))
            .children(|ui| {
                ui.text_input(&mut port_text)
                    .disabled(fields_disabled)
                    .response()
            });
        if port_response.changed() && !fields_disabled {
            state.port_draft = port_text;
            state.address_draft_dirty = true;
        }
    });
}

fn listen_address_notices(
    ui: &mut Ui<'_>,
    lang: Lang,
    lan_enabled: bool,
    normalized_host: &str,
    env_locked: bool,
    paused: bool,
    apply_error: Option<&str>,
) {
    if !normalized_host.is_empty() && !is_loopback_host(normalized_host) && !lan_enabled {
        widgets::warning_box(
            ui,
            t(
                lang,
                TextKey::TheGatewayWillListenOnANonLoopbackAddressLANDevicesMayConnectMak,
            ),
        );
    }
    if env_locked {
        widgets::info_box(
            ui,
            t(
                lang,
                TextKey::TheGatewayAddressIsFixedByEnvironmentVariablesChangeTheStartupCo,
            ),
        );
    }
    if paused {
        widgets::info_box(
            ui,
            t(lang, TextKey::ResumeTheGatewayBeforeChangingItsAddress),
        );
    }
    if let Some(error) = apply_error {
        widgets::danger_box(ui, error);
    }
}

#[allow(clippy::too_many_arguments)]
fn listen_address_actions(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    lang: Lang,
    busy: bool,
    apply_enabled: bool,
    cfg_host: &str,
    cfg_port: i64,
    cfg_key: &Option<(String, i64)>,
    normalized_host: &str,
    parsed_port: Option<u16>,
    outcome: &mut SettingsOutcome,
) {
    let theme = ui.theme();
    ui.row()
        .w_fill()
        .flex_wrap()
        .justify_end()
        .gap(8.0)
        .children(|ui| {
            if ui
                .button(t(lang, TextKey::DiscardChanges))
                .outline()
                .small()
                .disabled(busy || !state.address_draft_dirty)
                .clicked()
            {
                state.host_draft = cfg_host.to_owned();
                state.port_draft = cfg_port.to_string();
                state.address_draft_dirty = false;
                state.address_synced = cfg_key.clone();
                outcome.actions.push(SettingsAction::ClearAddressError);
            }
            let mut apply_button = ui
                .button(if busy {
                    t(lang, TextKey::SwitchingGatewayAddress)
                } else {
                    t(lang, TextKey::ApplyAddress)
                })
                .primary()
                .small()
                .disabled(!apply_enabled)
                .loading(busy);
            if busy {
                apply_button =
                    apply_button.icon(icons::icon_source("LoaderCircle", theme.accent_foreground));
            }
            if apply_button.clicked()
                && apply_enabled
                && let Some(port) = parsed_port
            {
                outcome.actions.push(SettingsAction::ApplyGatewayAddress {
                    host: normalized_host.to_owned(),
                    port,
                });
                // 保存同步标记：刷新回包到达前保留刚应用的值。
                state.host_draft = normalized_host.to_owned();
                state.port_draft = port.to_string();
                state.address_synced = cfg_key.clone();
            }
        });
}

fn listen_address_section(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    clipboard: &mut ClipboardFn,
    kernel: &mut ConfigKernel,
    ctx: &SettingsContext<'_>,
    outcome: &mut SettingsOutcome,
) {
    let lang = ctx.lang;
    let editable = kernel.can_edit();
    widgets::section_header(ui, t(lang, TextKey::ListenAddress), None);
    let Some((cfg_host, cfg_port)) = kernel.draft().map(config_host_port) else {
        surface::card(ui)
            .w_fill()
            .min_w(0.0)
            .p(12.0)
            .children(|ui| widgets::config_missing(ui, lang, kernel.phase()));
        return;
    };

    // 草稿归属域状态（S8）：不在编辑且配置变化时同步到最新已生效配置。
    let cfg_key = Some((cfg_host.clone(), cfg_port));
    if !state.address_draft_dirty && state.address_synced != cfg_key {
        state.host_draft = cfg_host.clone();
        state.port_draft = cfg_port.to_string();
        state.address_synced = cfg_key.clone();
    }

    let control = ctx.runtime_control.data();
    let busy = ctx.gateway_control.applying();
    let env_locked = control.is_some_and(|c| c.gateway_address_source == "env");
    let paused = control.is_some_and(|c| !c.gateway_enabled);
    let applying = control.is_some_and(|c| c.gateway_state == "applying") || busy;
    let normalized_host = state.host_draft.trim().to_owned();
    let valid_host_value = valid_host(&normalized_host);
    let parsed_port = parse_port(&state.port_draft);
    let valid_port = parsed_port.is_some();
    let unchanged = normalized_host == cfg_host && parsed_port.map(i64::from) == Some(cfg_port);
    let apply_enabled = editable
        && !busy
        && control.is_some()
        && !env_locked
        && !paused
        && !applying
        && valid_host_value
        && valid_port
        && !unchanged;
    let bound_host =
        gateway::effective_bound_host(control.map(|c| c.gateway_bind_host.as_str()), &cfg_host);
    let lan_enabled = !is_loopback_host(&bound_host);
    let toggle_disabled =
        !editable || busy || control.is_none() || env_locked || paused || applying || !valid_port;
    let network_endpoints = control
        .map(|c| c.network_endpoints.clone())
        .unwrap_or_default();
    let firewall_port = parsed_port.unwrap_or(cfg_port.clamp(1, 65_535) as u16);
    let firewall_command = firewall_command(firewall_port, platform_is_windows());
    let fields_disabled = busy || env_locked || !editable;

    surface::card(ui)
        .w_fill()
        .min_w(0.0)
        .p(12.0)
        .gap(12.0)
        .children(|ui| {
            listen_lan_toggle(ui, lang, lan_enabled, toggle_disabled, parsed_port, outcome);
            listen_address_fields(
                ui,
                state,
                lang,
                ctx.compact,
                fields_disabled,
                &normalized_host,
                valid_host_value,
                valid_port,
            );
            if lan_enabled {
                lan_section(
                    ui,
                    state,
                    clipboard,
                    ctx,
                    &network_endpoints,
                    &firewall_command,
                );
            }
            listen_address_notices(
                ui,
                lang,
                lan_enabled,
                &normalized_host,
                env_locked,
                paused,
                ctx.gateway_control.apply_error.as_deref(),
            );
            listen_address_actions(
                ui,
                state,
                lang,
                busy,
                apply_enabled,
                &cfg_host,
                cfg_port,
                &cfg_key,
                &normalized_host,
                parsed_port,
                outcome,
            );
        });
}

fn lan_section(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    clipboard: &mut ClipboardFn,
    ctx: &SettingsContext<'_>,
    network_endpoints: &[wr_viewmodel::dto::GatewayNetworkEndpoint],
    firewall_command: &str,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .p(12.0)
            .gap(8.0)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.25)),
    )
    .children(|ui| {
        ui.text(t(lang, TextKey::LANAddresses))
            .text_size(11.0)
            .font_medium()
            .text_color(theme.muted_foreground);
        if network_endpoints.is_empty() {
            ui.text(t(
                lang,
                TextKey::NoLANAddressDetectedCheckTheHostNetworkConnection,
            ))
            .text_size(11.0)
            .line_height(16.0)
            .text_color(theme.muted_foreground);
        } else {
            ui.column().w_fill().gap(6.0).children(|ui| {
                for endpoint in network_endpoints {
                    surface::inset_row(ui)
                        .w_fill()
                        .bg(theme.surface)
                        .py(6.0)
                        .children(|ui| {
                            ui.text(endpoint.endpoint.clone())
                                .mono()
                                .text_size(11.0)
                                .truncate()
                                .w_fill()
                                .tooltip(endpoint.endpoint.clone());
                            if !endpoint.interface_name.is_empty() {
                                ui.text(endpoint.interface_name.clone())
                                    .text_size(11.0)
                                    .text_color(theme.muted_foreground);
                            }
                            let key = format!("lan:{}", endpoint.endpoint);
                            let copied = feedback::is_copied(&state.copied, &key);
                            if feedback::copy_button(
                                ui,
                                lang,
                                copied,
                                false,
                                t(lang, TextKey::CopyEndpoint),
                                t(lang, TextKey::CopyEndpoint),
                            ) {
                                feedback::copy_value(
                                    ui,
                                    &mut state.copied,
                                    clipboard,
                                    lang,
                                    &key,
                                    &endpoint.endpoint,
                                );
                            }
                        });
                }
            });
        }
        // 接入引导三步。
        let steps = [
            t(
                lang,
                TextKey::AllowInboundTCPInTheHostFirewallPrivateNetwork,
            )
            .to_owned(),
            t(
                lang,
                TextKey::OnOtherComputersSetTheBaseURLToTheLANAddressAboveAndSendARouting,
            )
            .to_owned(),
        ];
        for (index, line) in steps.iter().enumerate() {
            ui.row().gap(6.0).items_start().children(|ui| {
                ui.text(format!("{}.", index + 1))
                    .text_size(11.0)
                    .text_color(theme.muted_foreground);
                ui.text(line.clone())
                    .text_size(11.0)
                    .line_height(16.0)
                    .text_color(theme.muted_foreground)
                    .w_fill();
            });
        }
        let first_endpoint = network_endpoints
            .first()
            .map(|endpoint| endpoint.endpoint.as_str())
            .unwrap_or("http://<LAN IP>:<port>");
        let curl_command = format!("curl {first_endpoint}/health");
        ui.row().gap(6.0).items_start().flex_wrap().children(|ui| {
            ui.text("3.")
                .text_size(11.0)
                .text_color(theme.muted_foreground);
            ui.text(t(lang, TextKey::VerifyConnectivity).to_owned())
                .text_size(11.0)
                .text_color(theme.muted_foreground);
            ui.text(curl_command)
                .mono()
                .text_size(11.0)
                .text_color(theme.foreground);
        });
        // 防火墙命令 + 复制。
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(6.0)
            .children(|ui| {
                ui.container(
                    Style::row()
                        .w_fill()
                        .min_w(0.0)
                        .px(8.0)
                        .py(4.0)
                        .rounded(theme.radius_sm)
                        .bg(theme.muted.alpha(0.45)),
                )
                .children(|ui| {
                    ui.text(firewall_command.to_owned())
                        .mono()
                        .text_size(11.0)
                        .text_color(theme.foreground)
                        .truncate()
                        .w_fill()
                        .tooltip(firewall_command.to_owned());
                });
                let copied = feedback::is_copied(&state.copied, "firewall");
                if feedback::copy_button(
                    ui,
                    lang,
                    copied,
                    false,
                    t(lang, TextKey::CopyFirewallCommand),
                    t(lang, TextKey::CopyFirewallCommand),
                ) {
                    feedback::copy_value(
                        ui,
                        &mut state.copied,
                        clipboard,
                        lang,
                        "firewall",
                        firewall_command,
                    );
                }
            });
    });
}

fn launch_at_login_row(ui: &mut Ui<'_>, kernel: &mut ConfigKernel, ctx: &SettingsContext<'_>) {
    let lang = ctx.lang;
    let editable = kernel.can_edit();
    let current = kernel
        .draft()
        .map(|config| config.launch_at_login)
        .unwrap_or(false);
    let mut checked = current;
    if widgets::switch_row(
        ui,
        &mut checked,
        !editable,
        "Power",
        t(lang, TextKey::SettingsLaunchAtLogin),
        t(lang, TextKey::SettingsLaunchAtLoginDescription),
    ) && editable
    {
        kernel.edit_action(|config| config.launch_at_login = checked);
    }
}
