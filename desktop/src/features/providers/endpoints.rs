//! 端点表（方案 §10）：聊天 / 决策分组、URL 模式、地址行内编辑、
//! 模型范围入口、协议检测入口与检测徽标。

use cpui::{Response, Style, Ui, Widget, accesskit::Role};
use serde_json::Value;
use wr_viewmodel::dto::config::AppConfig;
use wr_viewmodel::dto::providers::{
    GatewayProviderConfig, GatewayProviderEndpointDetectionResult,
    ProviderEndpointProtocol as Wire, ProviderUrlMode,
};
use wr_viewmodel::provider_endpoints::{
    EndpointKind, chat_wire_order, decision_wire_order, is_configured_provider_endpoint,
    provider_endpoint_descriptor,
};
use wr_viewmodel::providers::{provider_protocol_short_label, to_provider_protocol};

use crate::features::config::ConfigKernel;
use crate::features::providers::model::{effective_url_mode, endpoint_models};
use crate::features::providers::state::{EndpointTab, EndpointTarget, ProvidersUiState};
use crate::features::providers::{ProvidersAction, ProvidersContext, ProvidersOutcome};
use crate::ui::components::field::field_label_hint;
use crate::ui::feedback;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

pub use crate::widgets::model_meta::wire_label;

fn wire_title(lang: Lang, wire: Wire) -> String {
    let label = wire_label(lang, wire);
    let suffix = provider_endpoint_descriptor(wire).path_hint;
    if suffix.is_empty() {
        label
    } else {
        format!("{label} ({suffix})")
    }
}

#[allow(clippy::too_many_arguments)]
pub fn view(
    ui: &mut Ui<'_>,
    state: &mut ProvidersUiState,
    kernel: &mut ConfigKernel,
    config: &AppConfig,
    provider: &GatewayProviderConfig,
    provider_id: &str,
    editable: bool,
    ctx: &ProvidersContext,
    outcome: &mut ProvidersOutcome,
) {
    let _ = config;
    let lang = ctx.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let default_wire = to_provider_protocol(provider.type_str());
    let legacy_read_only = default_wire.is_none();
    let decision_count = decision_wire_order()
        .into_iter()
        .filter(|wire| {
            is_configured_provider_endpoint(
                provider
                    .endpoints
                    .as_ref()
                    .and_then(|map| map.get(wire.as_str())),
            )
        })
        .count();

    ui.column().w_fill().min_w(0.0).gap(8.0).children(|ui| {
        ui.row()
            .w_fill()
            .min_w(0.0)
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(8.0)
            .children(|ui| {
                ui.row().min_w(0.0).items_center().gap(4.0).children(|ui| {
                    ui.text(t(lang, TextKey::ModelEndpoints).to_owned())
                        .text_size(12.5)
                        .font_medium();
                    field_label_hint(
                        ui,
                        t(lang, TextKey::TheDefaultEndpointIsTheFallbackOtherEndpointsMatchTheClientProto),
                    );
                    let mut tab = state.endpoint_tab;
                    let tab_aria = t(lang, TextKey::ModelEndpoints).to_owned();
                    let changed = ui.with_theme(
                        crate::ui::theme::segmented_theme(&ui.theme()),
                        |ui| {
                            ui.segmented(&mut tab).small().aria_label(tab_aria).children(|group| {
                                group.item(EndpointTab::Chat, t(lang, TextKey::Chat));
                                group.item(EndpointTab::Decision, t(lang, TextKey::Decision));
                            })
                        },
                    );
                    if changed {
                        state.change_endpoint_tab(tab);
                    }
                });
                let detecting = state.detecting;
                ui.row()
                    .items_center()
                    .flex_wrap()
                    .gap(8.0)
                    .children(|ui| {
                        let detect_label = if detecting {
                            t(lang, TextKey::Detecting).to_owned()
                        } else if state.endpoint_tab == EndpointTab::Chat {
                            t(lang, TextKey::DetectChatProtocols).to_owned()
                        } else {
                            t(lang, TextKey::DetectDecisionEndpoints).to_owned()
                        };
                        let disabled = detecting
                            || match state.endpoint_tab {
                                EndpointTab::Chat => provider
                                    .api_base_url
                                    .as_deref()
                                    .unwrap_or("")
                                    .trim()
                                    .is_empty(),
                                EndpointTab::Decision => decision_count == 0,
                            };
                        if ui
                            .button(detect_label)
                            .outline()
                            .small()
                            .icon(icons::icon_source(
                                "RefreshCw",
                                if detecting { theme.accent } else { muted },
                            ))
                            .disabled(disabled)
                            .clicked()
                        {
                            match state.start_detection(kernel, provider_id, None) {
                                Ok(Some(request)) => {
                                    outcome.actions.push(ProvidersAction::DetectEndpoints {
                                        provider_id: request.provider_id,
                                        seq: request.seq,
                                        tab: request.tab,
                                        payload: request.payload,
                                    });
                                }
                                Ok(None) => {}
                                Err(key) => {
                                    ui.toast(t(lang, key))
                                        .danger()
                                        .duration(feedback::TOAST_DURATION);
                                }
                            }
                        }
                        let speed_label = t(lang, TextKey::ManageSpeedTest).to_owned();
                        if ui
                            .button(speed_label)
                            .outline()
                            .small()
                            .icon(icons::icon_source("Zap", muted))
                            .clicked()
                        {
                            state.detail.open_speed_test(provider_id, provider);
                        }
                    });
            });

        if legacy_read_only {
            ui.alert(t(lang, TextKey::LegacyGeminiProviderTypeIsReadOnly).to_owned())
                .warning();
        }

        ui.container(
            Style::column()
                .w_fill()
                .min_w(0.0)
                .rounded(theme.radius)
                .border(1.0, theme.border.alpha(0.6)),
        )
        .children(|ui| {
            ui.scroll().w_fill().h(176.0).children(|ui| {
                match state.endpoint_tab {
                    EndpointTab::Chat => {
                        match default_wire {
                            Some(wire) => default_row(
                                ui, state, kernel, provider, provider_id, wire, editable, legacy_read_only,
                                lang,
                            ),
                            None => legacy_row(ui, provider, editable, lang),
                        }
                        for wire in chat_wire_order() {
                            if Some(wire) != default_wire {
                                attached_row(
                                    ui, state, kernel, provider, provider_id, wire, editable, lang,
                                    outcome,
                                );
                            }
                        }
                    }
                    EndpointTab::Decision => {
                        for wire in decision_wire_order() {
                            attached_row(
                                ui, state, kernel, provider, provider_id, wire, editable, lang,
                                outcome,
                            );
                        }
                    }
                }
            });
        });
    });
}

fn legacy_row(ui: &mut Ui<'_>, provider: &GatewayProviderConfig, editable: bool, lang: Lang) {
    let theme = ui.theme();
    let raw = provider.type_str().unwrap_or("Unknown");
    let label = provider_protocol_short_label(raw);
    let base_url = provider.api_base_url.clone().unwrap_or_default();
    row_shell(ui).children(|ui| {
        label_cell(ui, label.clone(), label);
        ui.container(Style::row().w(96.0)).children(|_ui| {});
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(8.0)
            .children(|ui| {
                let display = if base_url.is_empty() {
                    t(lang, TextKey::NotConfigured).to_owned()
                } else {
                    base_url.clone()
                };
                ui.button(display.clone())
                    .ghost()
                    .small()
                    .w_fill()
                    .disabled(true)
                    .tooltip(display.clone())
                    .aria_label(t(lang, TextKey::DefaultEndpointAddress).to_owned())
                    .clicked();
            });
        ui.row().items_center().gap(6.0).children(|ui| {
            ui.badge(t(lang, TextKey::Default));
            ui.badge(t(lang, TextKey::ReadOnly)).warning();
        });
        let _ = (theme, editable);
    });
}

#[allow(clippy::too_many_arguments)]
fn default_row(
    ui: &mut Ui<'_>,
    state: &mut ProvidersUiState,
    kernel: &mut ConfigKernel,
    provider: &GatewayProviderConfig,
    provider_id: &str,
    wire: Wire,
    editable: bool,
    legacy_read_only: bool,
    lang: Lang,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let descriptor = provider_endpoint_descriptor(wire);
    let supports_full = descriptor.supports_full_url;
    let mode = effective_url_mode(provider, wire, true);
    let base_url = provider.api_base_url.clone().unwrap_or_default();
    let detections = state
        .detection_for(wire)
        .filter(|_| !base_url.trim().is_empty())
        .cloned();

    row_shell(ui).children(|ui| {
        label_cell(ui, wire_label(lang, wire), wire_title(lang, wire));
        ui.container(Style::row().w(96.0)).children(|ui| {
            url_mode_control(
                ui,
                state,
                kernel,
                provider_id,
                wire,
                mode,
                true,
                !supports_full || !editable || legacy_read_only,
                (!supports_full).then(|| {
                    t(
                        lang,
                        TextKey::GeminiGenerateContentEndpointsOnlySupportBaseURLMode,
                    )
                    .to_owned()
                }),
                lang,
            );
        });
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(8.0)
            .children(|ui| {
                ui.container(Style::row().w_fill().min_w(0.0))
                    .children(|ui| {
                        endpoint_address(
                            ui,
                            state,
                            kernel,
                            provider_id,
                            EndpointTarget::Default,
                            t(lang, TextKey::DefaultEndpointAddress),
                            &base_url,
                            legacy_read_only || !editable,
                            lang,
                        );
                    });
                if let Some(result) = &detections {
                    detection_badge(ui, lang, result);
                }
            });
        ui.row().items_center().gap(6.0).children(|ui| {
            ui.badge(t(lang, TextKey::Default));
            if legacy_read_only {
                ui.badge(t(lang, TextKey::ReadOnly)).warning();
            }
            if wire == Wire::GeminiGenerateContent && provider.url_mode.as_deref() == Some("full") {
                ui.text(t(lang, TextKey::BaseCompatibility).to_owned())
                    .text_size(11.0)
                    .text_color(muted)
                    .tooltip(t(lang, TextKey::GeminiFullModeFallsBackToBase));
            }
            let actions_label = t(lang, TextKey::EndpointActions).to_owned();
            let trigger = ui
                .button("")
                .icon(icons::icon_source("MoreHorizontal", muted))
                .icon_only()
                .ghost()
                .small()
                .tooltip(actions_label.clone())
                .aria_label(actions_label)
                .response();
            ui.dropdown_menu(&trigger).children(|ui| {
                let edit_label = t(lang, TextKey::EditEndpointAddress).to_owned();
                if ui
                    .menu_item(edit_label)
                    .disabled(!editable || legacy_read_only)
                    .clicked()
                {
                    state.start_endpoint_edit(
                        provider_id,
                        EndpointTarget::Default,
                        base_url.clone(),
                    );
                }
                let scope_label = t(lang, TextKey::ModelScope).to_owned();
                ui.menu_item(scope_label)
                    .disabled(true)
                    .tooltip(t(lang, TextKey::DefaultEndpointAlwaysServesAllModels));
                let default_label = t(lang, TextKey::SetAsDefault).to_owned();
                ui.menu_item(default_label)
                    .disabled(true)
                    .tooltip(t(lang, TextKey::ThisEndpointIsAlreadyTheDefault));
            });
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn attached_row(
    ui: &mut Ui<'_>,
    state: &mut ProvidersUiState,
    kernel: &mut ConfigKernel,
    provider: &GatewayProviderConfig,
    provider_id: &str,
    wire: Wire,
    editable: bool,
    lang: Lang,
    outcome: &mut ProvidersOutcome,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let descriptor = provider_endpoint_descriptor(wire);
    let endpoint = provider
        .endpoints
        .as_ref()
        .and_then(|map| map.get(wire.as_str()))
        .cloned();
    let configured = is_configured_provider_endpoint(endpoint.as_ref());
    let mode = if configured {
        effective_url_mode(provider, wire, false)
    } else {
        ProviderUrlMode::Base
    };
    let url = endpoint
        .as_ref()
        .and_then(|value| value.get("api_base_url"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let models = endpoint_models(provider, wire);
    let full_mode = endpoint
        .as_ref()
        .and_then(|value| value.get("urlMode"))
        .and_then(Value::as_str)
        == Some("full");
    let detection = state.detection_for(wire).filter(|_| configured).cloned();

    row_shell(ui).children(|ui| {
        label_cell(ui, wire_label(lang, wire), wire_title(lang, wire));
        ui.container(Style::row().w(96.0)).children(|ui| {
            url_mode_control(
                ui,
                state,
                kernel,
                provider_id,
                wire,
                mode,
                false,
                !configured || !descriptor.supports_full_url || !editable,
                (!descriptor.supports_full_url).then(|| {
                    t(
                        lang,
                        TextKey::GeminiGenerateContentEndpointsOnlySupportBaseURLMode,
                    )
                    .to_owned()
                }),
                lang,
            );
        });
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(8.0)
            .children(|ui| {
                ui.container(Style::row().w_fill().min_w(0.0))
                    .children(|ui| {
                        endpoint_address(
                            ui,
                            state,
                            kernel,
                            provider_id,
                            EndpointTarget::Wire(wire),
                            t(lang, TextKey::EndpointAddress),
                            &url,
                            !editable,
                            lang,
                        );
                    });
                if let Some(result) = &detection {
                    detection_badge(ui, lang, result);
                }
            });
        ui.row().items_center().gap(6.0).children(|ui| {
            if configured {
                let label = match &models {
                    Some(items) => {
                        let unit = if items.len() == 1 {
                            t(lang, TextKey::ModelCountSingular)
                        } else {
                            t(lang, TextKey::ModelCountPlural)
                        };
                        format!("{} {unit}", items.len())
                    }
                    None => t(lang, TextKey::AllModels).to_owned(),
                };
                if ui
                    .button(label.clone())
                    .ghost()
                    .small()
                    .tooltip(label)
                    .clicked()
                {
                    state.open_model_scope(provider_id, wire, provider);
                }
            } else {
                ui.text(t(lang, TextKey::NotConfigured).to_owned())
                    .text_size(11.0)
                    .text_color(muted.alpha(0.7));
            }
            if wire == Wire::GeminiGenerateContent && full_mode {
                ui.text(t(lang, TextKey::BaseCompatibility).to_owned())
                    .text_size(11.0)
                    .text_color(muted)
                    .tooltip(t(lang, TextKey::GeminiFullModeFallsBackToBase));
            }
            if configured {
                let actions_label = t(lang, TextKey::EndpointActions).to_owned();
                let trigger = ui
                    .button("")
                    .icon(icons::icon_source("MoreHorizontal", muted))
                    .icon_only()
                    .ghost()
                    .small()
                    .tooltip(actions_label.clone())
                    .aria_label(actions_label)
                    .response();
                ui.dropdown_menu(&trigger).children(|ui| {
                    let edit_label = t(lang, TextKey::EditEndpointAddress).to_owned();
                    if ui.menu_item(edit_label).disabled(!editable).clicked() {
                        state.start_endpoint_edit(
                            provider_id,
                            EndpointTarget::Wire(wire),
                            url.clone(),
                        );
                    }
                    let scope_label = t(lang, TextKey::ModelScope).to_owned();
                    if ui.menu_item(scope_label).disabled(!editable).clicked() {
                        state.open_model_scope(provider_id, wire, provider);
                    }
                    if descriptor.kind == EndpointKind::Decision {
                        let detect_label = t(lang, TextKey::DetectDecisionEndpoints).to_owned();
                        if ui.menu_item(detect_label).disabled(!editable).clicked() {
                            match state.start_detection(kernel, provider_id, Some(wire)) {
                                Ok(Some(request)) => {
                                    outcome.actions.push(ProvidersAction::DetectEndpoints {
                                        provider_id: request.provider_id,
                                        seq: request.seq,
                                        tab: request.tab,
                                        payload: request.payload,
                                    });
                                }
                                Ok(None) => {}
                                Err(key) => {
                                    ui.toast(t(lang, key))
                                        .danger()
                                        .duration(feedback::TOAST_DURATION);
                                }
                            }
                        }
                    } else {
                        let default_label = t(lang, TextKey::SetAsDefault).to_owned();
                        if ui.menu_item(default_label).disabled(!editable).clicked()
                            && let Some(key) =
                                state.request_default_endpoint(kernel, provider_id, wire)
                        {
                            ui.toast(t(lang, key))
                                .danger()
                                .duration(feedback::TOAST_DURATION);
                        }
                    }
                });
            }
        });
    });
}

fn row_shell<'u, 'a>(ui: &'u mut Ui<'a>) -> cpui::Container<'u, 'a> {
    let theme = ui.theme();
    ui.container(
        Style::row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(12.0)
            .px(12.0)
            .py(4.0),
    )
    .hover(move |style| style.bg(theme.muted.alpha(0.25)))
}

fn label_cell(ui: &mut Ui<'_>, label: String, title: String) {
    ui.container(Style::row().w(128.0).min_w(0.0))
        .children(|ui| {
            ui.text(label)
                .text_size(12.0)
                .font_medium()
                .truncate()
                .tooltip(title);
        });
}

#[allow(clippy::too_many_arguments)]
fn url_mode_control(
    ui: &mut Ui<'_>,
    state: &mut ProvidersUiState,
    kernel: &mut ConfigKernel,
    provider_id: &str,
    wire: Wire,
    mode: ProviderUrlMode,
    is_default: bool,
    disabled: bool,
    disabled_reason: Option<String>,
    lang: Lang,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let base_hint = t(
        lang,
        TextKey::RootURLEndpointPathIsAppendedClickToSwitchToFull,
    )
    .to_owned();
    let full_hint = t(lang, TextKey::CompleteURLCalledAsIsClickToSwitchToBase).to_owned();
    ui.row().items_center().gap(2.0).children(|ui| {
        ui.container(
            Style::row()
                .items_center()
                .gap(2.0)
                .p(2.0)
                .rounded(7.0)
                .bg(theme.muted.alpha(0.7)),
        )
        .children(|ui| {
            for (target, label_key, hint) in [
                (ProviderUrlMode::Base, TextKey::Base, base_hint),
                (ProviderUrlMode::Full, TextKey::Full, full_hint),
            ] {
                let active = target == mode;
                let tip = if disabled {
                    disabled_reason.clone().unwrap_or_else(|| hint.clone())
                } else {
                    hint.clone()
                };
                let label = t(lang, label_key).to_owned();
                let clicked = if active {
                    ui.button(label)
                        .small()
                        .outline()
                        .disabled(disabled)
                        .tooltip(tip)
                        .clicked()
                } else {
                    ui.button(label)
                        .small()
                        .ghost()
                        .disabled(disabled)
                        .tooltip(tip)
                        .clicked()
                };
                if clicked
                    && !disabled
                    && !active
                    && let Some(key) =
                        state.toggle_endpoint_mode(kernel, provider_id, wire, is_default, target)
                {
                    ui.toast(t(lang, key))
                        .danger()
                        .duration(feedback::TOAST_DURATION);
                }
            }
        });
        let _ = muted;
    });
}

#[allow(clippy::too_many_arguments)]
fn endpoint_address(
    ui: &mut Ui<'_>,
    state: &mut ProvidersUiState,
    kernel: &mut ConfigKernel,
    provider_id: &str,
    target: EndpointTarget,
    aria_label: &str,
    value: &str,
    read_only: bool,
    lang: Lang,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    if state.is_editing_endpoint(provider_id, target) {
        let mut commit = false;
        let mut cancel = false;
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(4.0)
            .children(|ui| {
                let mut response = None;
                if let Some(edit) = state.editing_endpoint.as_mut() {
                    let widget = ui
                        .text_input(&mut edit.draft)
                        .small()
                        .h(28.0)
                        .mono()
                        .w_fill()
                        .autofocus()
                        .aria_label(aria_label.to_owned());
                    response = Some(widget.response());
                }
                if let Some(response) = response
                    && (response.submitted() || response.lost_focus())
                {
                    commit = true;
                }
                let save_aria = t(lang, TextKey::SaveEndpoint).to_owned();
                if ui
                    .button("")
                    .icon(icons::icon_source("Check", theme.success))
                    .icon_only()
                    .ghost()
                    .small()
                    .tooltip(save_aria.clone())
                    .aria_label(save_aria)
                    .clicked()
                {
                    commit = true;
                }
                let cancel_aria = t(lang, TextKey::Cancel).to_owned();
                if ui
                    .button("")
                    .icon(icons::icon_source("X", muted))
                    .icon_only()
                    .ghost()
                    .small()
                    .tooltip(cancel_aria.clone())
                    .aria_label(cancel_aria)
                    .clicked()
                {
                    cancel = true;
                }
            });
        if cancel {
            state.cancel_endpoint_edit();
        } else if commit && let Some(key) = state.commit_endpoint_edit(kernel) {
            ui.toast(t(lang, key))
                .danger()
                .duration(feedback::TOAST_DURATION);
        }
        return;
    }
    let display = if value.is_empty() {
        t(lang, TextKey::NotConfigured).to_owned()
    } else {
        value.to_owned()
    };
    let tooltip = if value.is_empty() {
        display.clone()
    } else {
        value.to_owned()
    };
    let clicked = ui
        .add(EndpointAddressDisplay {
            display,
            muted: value.is_empty(),
        })
        .disabled(read_only)
        .aria_role(Role::Button)
        .aria_label(aria_label.to_owned())
        .tooltip(tooltip)
        .clicked();
    if clicked {
        state.start_endpoint_edit(provider_id, target, value.to_owned());
    }
}

/// 端点地址展示（非编辑态）：左对齐等宽文本（旧版 `pl-[30px] text-left font-mono
/// text-body`），整块可点进入编辑。
struct EndpointAddressDisplay {
    display: String,
    muted: bool,
}

impl Widget for EndpointAddressDisplay {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let theme = ui.theme();
        let color = if self.muted {
            theme.muted_foreground.alpha(0.7)
        } else {
            theme.foreground.alpha(0.9)
        };
        let ((), response) = ui
            .container(
                Style::row()
                    .w_fill()
                    .min_w(0.0)
                    .items_center()
                    .pl(30.0)
                    .py(2.0)
                    .rounded(theme.radius_sm),
            )
            .hover(move |style| style.bg(theme.muted.alpha(0.25)))
            .children_with_response(|ui| {
                ui.text(self.display)
                    .mono()
                    .text_size(12.5)
                    .text_color(color)
                    .truncate()
                    .w_fill();
            });
        response
    }
}

fn detection_badge(ui: &mut Ui<'_>, lang: Lang, result: &GatewayProviderEndpointDetectionResult) {
    let label = if result.ok {
        t(lang, TextKey::Available)
    } else {
        t(lang, TextKey::Unavailable)
    };
    let badge = ui.badge(label);
    let badge = if result.ok {
        badge.success()
    } else {
        badge.danger()
    };
    badge.tooltip(detection_title(lang, result));
}

/// 检测徽标悬停信息（与现版 `detectionTitle` 同字段顺序）。
pub fn detection_title(lang: Lang, result: &GatewayProviderEndpointDetectionResult) -> String {
    let mut lines = Vec::new();
    let detected_at = result
        .detected_at
        .map(|ms| wr_viewmodel::datetime::format_timestamp_millis(ms, lang.to_viewmodel()))
        .unwrap_or_else(|| "—".to_owned());
    lines.push(format!("{}: {}", t(lang, TextKey::DetectedAt), detected_at));
    let message = result
        .message
        .clone()
        .filter(|message| !message.trim().is_empty())
        .unwrap_or_else(|| {
            if result.ok {
                t(lang, TextKey::Available).to_owned()
            } else {
                t(lang, TextKey::Unavailable).to_owned()
            }
        });
    lines.push(format!(
        "{}: {}",
        t(lang, TextKey::DetectionResult),
        message
    ));
    if let Some(status) = result.status {
        lines.push(format!("HTTP {status}"));
    }
    if let Some(endpoint) = result
        .endpoint
        .as_deref()
        .filter(|endpoint| !endpoint.is_empty())
    {
        lines.push(endpoint.to_owned());
    }
    if let Some(model) = result.model.as_deref().filter(|model| !model.is_empty()) {
        lines.push(format!("{}: {}", t(lang, TextKey::Model), model));
    }
    if let Some(warning) = result
        .warning
        .as_deref()
        .filter(|warning| !warning.trim().is_empty())
    {
        lines.push(warning.to_owned());
    }
    lines.join("\n")
}
