//! 快速开始 · 网关地址面板：左右双栏展示本地与局域网网关地址及协议路径，
//! 局域网栏提供快捷开关（复用 applyGatewayAddress 热切换）。

use cpui::{Style, Theme, Ui};
use wr_viewmodel::common::normalize_display_endpoint;

use crate::features::quickstart::copy::{copy_button, copy_value, is_copied};
use crate::features::quickstart::state::QuickstartUiState;
use crate::features::quickstart::view::{QuickstartInput, QuickstartOutcome};
use crate::ui::ClipboardFn;
use crate::ui::components::{field, surface};
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AddressScope {
    Local,
    Lan,
}

impl AddressScope {
    fn key_prefix(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Lan => "lan",
        }
    }

    fn label_key(self) -> TextKey {
        match self {
            Self::Local => TextKey::LocalGatewayAddress,
            Self::Lan => TextKey::LANGatewayAddress,
        }
    }
}

const PROTOCOLS: [(&str, TextKey, &str); 4] = [
    ("openai", TextKey::OpenAICompatible, "/v1/chat/completions"),
    ("anthropic", TextKey::AnthropicCompatible, "/v1/messages"),
    ("responses", TextKey::Responses, "/v1/responses"),
    (
        "gemini",
        TextKey::Gemini,
        "/v1beta/models/...:generateContent",
    ),
];

fn column_style(theme: &Theme, fill_height: bool) -> Style {
    Style::column()
        .w_fill()
        .min_w(0.0)
        .gap(8.0)
        .p(12.0)
        .rounded(theme.radius)
        .border(1.0, theme.border)
        .bg(theme.muted.alpha(0.18))
        .when(fill_height, |style| style.h_fill())
}

pub fn view(
    ui: &mut Ui<'_>,
    state: &mut QuickstartUiState,
    input: &QuickstartInput<'_>,
    clipboard: &mut ClipboardFn,
    outcome: &mut QuickstartOutcome,
) {
    let local_base = normalize_display_endpoint(input.endpoint.trim())
        .trim_end_matches('/')
        .to_owned();
    let lan_base = input.lan_endpoint.map(|endpoint| {
        normalize_display_endpoint(endpoint.endpoint.trim())
            .trim_end_matches('/')
            .to_owned()
    });
    if input.compact {
        ui.column().w_fill().min_w(0.0).gap(12.0).children(|ui| {
            local_column(ui, state, input, clipboard, &local_base);
            lan_column(ui, state, input, clipboard, outcome, lan_base.as_deref());
        });
    } else {
        ui.grid_cols(2)
            .w_fill()
            .min_w(0.0)
            .gap(16.0)
            .children(|ui| {
                local_column(ui, state, input, clipboard, &local_base);
                lan_column(ui, state, input, clipboard, outcome, lan_base.as_deref());
            });
    }
}

fn local_column(
    ui: &mut Ui<'_>,
    state: &mut QuickstartUiState,
    input: &QuickstartInput<'_>,
    clipboard: &mut ClipboardFn,
    base_url: &str,
) {
    let lang = input.lang;
    let theme = ui.theme();
    ui.container(column_style(&theme, !input.compact))
        .children(|ui| {
            ui.row()
                .w_fill()
                .min_w(0.0)
                .items_center()
                .gap(8.0)
                .children(|ui| {
                    let dot = if input.running {
                        theme.success
                    } else {
                        theme.muted_foreground.alpha(0.45)
                    };
                    ui.container(Style::row().w(8.0).h(8.0).rounded(4.0).bg(dot));
                    ui.text(t(lang, TextKey::LocalGatewayAddress))
                        .text_size(12.5)
                        .font_semibold();
                });
            base_address_row(ui, state, clipboard, lang, base_url, AddressScope::Local);
            protocol_rows(ui, state, clipboard, lang, base_url, AddressScope::Local);
        });
}

fn lan_column(
    ui: &mut Ui<'_>,
    state: &mut QuickstartUiState,
    input: &QuickstartInput<'_>,
    clipboard: &mut ClipboardFn,
    outcome: &mut QuickstartOutcome,
    lan_base: Option<&str>,
) {
    let lang = input.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    ui.container(column_style(&theme, !input.compact))
        .children(|ui| {
            ui.row()
                .w_fill()
                .min_w(0.0)
                .items_center()
                .gap(4.0)
                .children(|ui| {
                    ui.text(t(lang, TextKey::LANGatewayAddress))
                        .text_size(12.5)
                        .font_semibold();
                    field::field_label_hint(
                        ui,
                        t(
                            lang,
                            TextKey::WhenEnabledTheGatewayListensOnAllInterfaces0000AndOtherComputers,
                        ),
                    );
                    ui.spacer();
                    let mut toggle = input.lan_enabled;
                    let changed = ui
                        .switch(&mut toggle, "")
                        .aria_label(t(lang, TextKey::AllowLANAccess).to_owned())
                        .disabled(input.lan_toggle_disabled)
                        .changed();
                    if changed
                        && !input.lan_toggle_disabled
                        && let Some(port) = input.gateway_port
                    {
                        let host = if toggle { "0.0.0.0" } else { "127.0.0.1" };
                        outcome.apply_gateway_address = Some((host.to_owned(), port));
                    }
                });
            if let Some(error) = input.lan_error {
                inline_error(ui, error);
            } else if let Some(hint) = input.lan_toggle_hint {
                ui.text(t(lang, hint))
                    .text_size(11.0)
                    .line_height(16.0)
                    .text_color(muted);
            }
            if !input.lan_enabled {
                ui.container(
                    Style::column()
                        .w_fill()
                        .min_w(0.0)
                        .gap(4.0)
                        .px(10.0)
                        .py(10.0)
                        .rounded(theme.radius)
                        .border(1.0, theme.border)
                        .bg(theme.surface),
                )
                .children(|ui| {
                    ui.text(t(lang, TextKey::EnableLANGatewayToShowItsEndpoints))
                        .text_size(11.0)
                        .line_height(16.0)
                        .text_color(muted);
                    ui.text(t(
                        lang,
                        TextKey::LANAccessUsesPlainHTTPEnableItOnlyOnTrustedNetworks,
                    ))
                    .text_size(11.0)
                    .line_height(16.0)
                    .text_color(muted);
                });
                return;
            }
            let Some(endpoint) = input.lan_endpoint else {
                ui.container(
                    Style::column()
                        .w_fill()
                        .min_w(0.0)
                        .px(10.0)
                        .py(10.0)
                        .rounded(theme.radius)
                        .border(1.0, theme.border)
                        .bg(theme.surface),
                )
                .children(|ui| {
                    ui.text(t(
                        lang,
                        TextKey::NoLANAddressDetectedCheckTheHostNetworkConnection,
                    ))
                    .text_size(11.0)
                    .line_height(16.0)
                    .text_color(muted);
                });
                return;
            };
            base_address_row(
                ui,
                state,
                clipboard,
                lang,
                lan_base.unwrap_or(""),
                AddressScope::Lan,
            );
            ui.row()
                .w_fill()
                .min_w(0.0)
                .items_center()
                .gap(6.0)
                .children(|ui| {
                    if endpoint.interface_name.is_empty() {
                        ui.spacer();
                    } else {
                        ui.text(endpoint.interface_name.clone())
                            .text_size(11.0)
                            .text_color(muted)
                            .truncate()
                            .w_fill();
                    }
                    if endpoint.virtual_adapter {
                        ui.badge(t(lang, TextKey::VirtualAdapter));
                    }
                });
            let hint = if endpoint.virtual_adapter {
                TextKey::VirtualAdaptersAreUsuallyReachableOnlyFromLocalVMsWSLOrContainers
            } else {
                TextKey::OtherComputersUseALANAddressAboveWithARoutingKey
            };
            ui.text(t(lang, hint))
                .text_size(11.0)
                .line_height(16.0)
                .text_color(muted);
            protocol_rows(
                ui,
                state,
                clipboard,
                lang,
                lan_base.unwrap_or(""),
                AddressScope::Lan,
            );
        });
}

fn base_address_row(
    ui: &mut Ui<'_>,
    state: &mut QuickstartUiState,
    clipboard: &mut ClipboardFn,
    lang: Lang,
    base_url: &str,
    scope: AddressScope,
) {
    let theme = ui.theme();
    let empty = base_url.is_empty();
    surface::inset_row(ui)
        .w_fill()
        .bg(theme.surface)
        .children(|ui| {
            let display = if empty {
                t(lang, TextKey::NotConfigured).to_owned()
            } else {
                base_url.to_owned()
            };
            ui.text(display)
                .mono()
                .text_size(11.5)
                .text_color(if empty {
                    theme.muted_foreground
                } else {
                    theme.foreground
                })
                .truncate()
                .w_fill()
                .tooltip(base_url.to_owned());
            let key = format!("{}:gateway", scope.key_prefix());
            let copied = is_copied(state, &key);
            let aria = format!("{} {base_url}", t(lang, TextKey::CopyEndpoint));
            if copy_button(
                ui,
                lang,
                copied,
                empty,
                aria,
                t(lang, TextKey::CopyEndpoint),
            ) {
                copy_value(ui, state, clipboard, lang, &key, base_url);
            }
        });
}

fn protocol_rows(
    ui: &mut Ui<'_>,
    state: &mut QuickstartUiState,
    clipboard: &mut ClipboardFn,
    lang: Lang,
    base_url: &str,
    scope: AddressScope,
) {
    if base_url.is_empty() {
        return;
    }
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    ui.column().w_fill().gap(6.0).children(|ui| {
        for (id, label_key, suffix) in PROTOCOLS {
            let label = t(lang, label_key);
            let url = format!("{base_url}{suffix}");
            let path = format!("POST {url}");
            ui.container(
                Style::row()
                    .w_fill()
                    .min_w(0.0)
                    .items_center()
                    .gap(8.0)
                    .px(10.0)
                    .py(6.0)
                    .rounded(theme.radius)
                    .bg(theme.muted.alpha(0.3)),
            )
            .children(|ui| {
                ui.text(label).text_size(11.0).font_medium();
                ui.row()
                    .w_fill()
                    .min_w(0.0)
                    .items_center()
                    .gap(4.0)
                    .children(|ui| {
                        ui.text(path.clone())
                            .mono()
                            .text_size(11.0)
                            .text_color(muted)
                            .truncate()
                            .w_fill()
                            .tooltip(path.clone());
                        let key = format!("{}:{id}", scope.key_prefix());
                        let copied = is_copied(state, &key);
                        let aria = format!(
                            "{} {} · {}",
                            t(lang, TextKey::Copy),
                            label,
                            t(lang, scope.label_key())
                        );
                        if copy_button(
                            ui,
                            lang,
                            copied,
                            false,
                            aria,
                            t(lang, TextKey::CopyEndpoint),
                        ) {
                            copy_value(ui, state, clipboard, lang, &key, &url);
                        }
                    });
            });
        }
    });
}

fn inline_error(ui: &mut Ui<'_>, text: &str) {
    let theme = ui.theme();
    ui.container(
        Style::row()
            .w_fill()
            .min_w(0.0)
            .items_start()
            .gap(6.0)
            .px(8.0)
            .py(6.0)
            .rounded(theme.radius_sm)
            .border(1.0, theme.danger.alpha(0.30))
            .bg(theme.danger.alpha(0.05)),
    )
    .children(|ui| {
        icons::draw(ui, "CircleAlert", 12.0, theme.danger);
        ui.text(text.to_owned())
            .text_size(11.0)
            .line_height(16.0)
            .text_color(theme.danger)
            .w_fill();
    });
}
