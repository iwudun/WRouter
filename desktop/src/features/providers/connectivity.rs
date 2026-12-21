//! 连通性检测结果弹窗（P7 方案 §11，修 S6）：按可用 / 不可用分组展示并保留
//! 警告、延迟、Token 消耗、代理来源与支持协议；RPC 异常显示为错误而不是
//! 「0 可用」。

use cpui::{Style, Ui};
use serde_json::Value;
use wr_viewmodel::dto::providers::{
    GatewayProviderConnectivityCheckModelResult, ProviderEndpointProtocol as Wire,
};

use crate::features::providers::ProvidersContext;
use crate::features::providers::detail_state::{ConnectivityOutcome, ProviderDetailState};
use crate::features::providers::endpoints::wire_label;
use crate::features::providers::models::{translate_probe_message, translate_probe_warning_text};
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

pub const CONNECTIVITY_DIALOG_KEY: &str = "provider-connectivity-results";

pub fn view(ui: &mut Ui<'_>, state: &mut ProviderDetailState, ctx: &ProvidersContext) {
    if state.connectivity_dialog.is_none() {
        if ui.is_dialog_open(CONNECTIVITY_DIALOG_KEY) {
            ui.close_dialog(CONNECTIVITY_DIALOG_KEY);
        }
        return;
    }
    let lang = ctx.lang;
    let theme = ui.theme();
    let Some(dialog) = state.connectivity_dialog.clone() else {
        return;
    };
    let mut close = false;

    ui.open_dialog(CONNECTIVITY_DIALOG_KEY);
    let _ = ui
        .dialog(CONNECTIVITY_DIALOG_KEY)
        .title(t(lang, TextKey::CheckResults).to_owned())
        .children(|ui| {
            if let Some(name) = dialog
                .provider_name
                .clone()
                .filter(|name| !name.trim().is_empty())
            {
                ui.text(name).text_size(12.5).font_semibold().truncate();
            }
            match &dialog.outcome {
                ConnectivityOutcome::Error(message) => {
                    ui.container(
                        Style::column()
                            .w_fill()
                            .min_w(0.0)
                            .gap(4.0)
                            .px(10.0)
                            .py(8.0)
                            .rounded(theme.radius)
                            .border(1.0, theme.danger.alpha(0.3))
                            .bg(theme.danger.alpha(0.05)),
                    )
                    .children(|ui| {
                        ui.text(message.clone())
                            .text_size(12.0)
                            .text_color(theme.danger);
                    });
                }
                ConnectivityOutcome::Report(report) => {
                    ui.row().items_center().gap(6.0).children(|ui| {
                        {
                            let badge = ui.badge(format!(
                                "{} {}",
                                report.passed.len(),
                                t(lang, TextKey::Available)
                            ));
                            if !report.passed.is_empty() {
                                let _ = badge.success();
                            }
                        }
                        {
                            let badge = ui.badge(format!(
                                "{} {}",
                                report.failed.len(),
                                t(lang, TextKey::Unavailable)
                            ));
                            if !report.failed.is_empty() {
                                let _ = badge.warning();
                            }
                        }
                    });
                    ui.scroll().w_fill().max_h(320.0).children(|ui| {
                        ui.column().w_fill().min_w(0.0).gap(8.0).children(|ui| {
                            result_group(
                                ui,
                                lang,
                                t(lang, TextKey::AvailableModels).to_owned(),
                                t(lang, TextKey::NoAvailableModels).to_owned(),
                                &report.passed,
                                true,
                            );
                            result_group(
                                ui,
                                lang,
                                t(lang, TextKey::UnavailableModels).to_owned(),
                                t(lang, TextKey::NoUnavailableModels).to_owned(),
                                &report.failed,
                                false,
                            );
                        });
                    });
                }
            }
            ui.row().w_fill().justify_end().children(|ui| {
                if ui.button(t(lang, TextKey::Close)).outline().clicked() {
                    close = true;
                }
            });
        });
    if ui.dialog_dismissed(CONNECTIVITY_DIALOG_KEY) {
        close = true;
    }
    if close {
        state.close_connectivity_dialog();
        ui.close_dialog(CONNECTIVITY_DIALOG_KEY);
    }
}

fn result_group(
    ui: &mut Ui<'_>,
    lang: Lang,
    label: String,
    empty_label: String,
    items: &[GatewayProviderConnectivityCheckModelResult],
    available: bool,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    ui.column().w_fill().min_w(0.0).gap(6.0).children(|ui| {
        ui.text(label)
            .text_size(10.5)
            .font_medium()
            .text_color(muted);
        if items.is_empty() {
            ui.container(
                Style::row()
                    .w_fill()
                    .items_center()
                    .justify_center()
                    .px(8.0)
                    .py(8.0)
                    .rounded(theme.radius)
                    .border(1.0, theme.border.alpha(0.6)),
            )
            .children(|ui| {
                ui.text(empty_label).text_size(11.0).text_color(muted);
            });
            return;
        }
        for item in items {
            result_card(ui, lang, item, available);
        }
    });
}

fn result_card(
    ui: &mut Ui<'_>,
    lang: Lang,
    item: &GatewayProviderConnectivityCheckModelResult,
    available: bool,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .gap(4.0)
            .px(10.0)
            .py(8.0)
            .rounded(theme.radius)
            .border(1.0, theme.border.alpha(0.6)),
    )
    .children(|ui| {
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .justify_between()
            .gap(8.0)
            .children(|ui| {
                ui.container(Style::row().w_fill().min_w(0.0))
                    .children(|ui| {
                        ui.text(item.model.clone())
                            .text_size(12.0)
                            .font_semibold()
                            .truncate()
                            .tooltip(item.model.clone());
                    });
                let badge = ui.badge(if item.supported {
                    t(lang, TextKey::Available)
                } else {
                    t(lang, TextKey::Unavailable)
                });
                let badge = if item.supported {
                    badge.success()
                } else {
                    badge.warning()
                };
                let _ = badge;
            });
        let message = translate_probe_message(Some(item.message.as_str()));
        if !message.is_empty() {
            ui.text(message)
                .text_size(11.0)
                .text_color(muted)
                .truncate()
                .tooltip(translate_probe_message(Some(item.message.as_str())));
        }
        let warning = item
            .protocols
            .iter()
            .find_map(|protocol| protocol.warning.clone().filter(|text| !text.is_empty()));
        if let Some(warning) = warning {
            let translated = translate_probe_warning_text(lang, Some(warning.as_str()));
            if !translated.is_empty() {
                ui.row().items_start().gap(4.0).children(|ui| {
                    icons::draw(ui, "CircleAlert", 12.0, theme.warning);
                    ui.text(translated)
                        .text_size(11.0)
                        .text_color(theme.warning);
                });
            }
        }
        let metric = item
            .protocols
            .iter()
            .find(|protocol| protocol.duration_ms.is_some() || protocol.usage.is_some());
        let latency = metric.and_then(|protocol| protocol.duration_ms);
        let usage = metric.and_then(|protocol| protocol.usage.as_ref());
        let proxy = item.protocols.iter().find_map(|protocol| {
            protocol
                .proxy
                .clone()
                .filter(|proxy| !proxy.trim().is_empty())
        });
        if latency.is_some() || usage.is_some() || proxy.is_some() {
            ui.row()
                .w_fill()
                .min_w(0.0)
                .flex_wrap()
                .items_center()
                .gap(8.0)
                .children(|ui| {
                    if let Some(latency) = latency {
                        ui.text(format!("{}ms", number_text(latency)))
                            .text_size(10.5)
                            .text_color(muted)
                            .tooltip(t(lang, TextKey::Latency).to_owned());
                    }
                    if let Some(usage) = usage {
                        let prompt = usage
                            .get("prompt_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0);
                        let completion = usage
                            .get("completion_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0);
                        ui.text(format!(
                            "↑{prompt} ↓{completion} {}",
                            t(lang, TextKey::Tokens)
                        ))
                        .text_size(10.5)
                        .text_color(muted)
                        .tooltip(t(lang, TextKey::TokensConsumed).to_owned());
                    }
                    if let Some(proxy) = proxy {
                        ui.text(format!("{}: {proxy}", t(lang, TextKey::ProxySource)))
                            .text_size(10.5)
                            .text_color(muted)
                            .tooltip(t(lang, TextKey::ProxySource).to_owned());
                    }
                });
        }
        let supported: Vec<String> = item
            .protocols
            .iter()
            .filter(|protocol| protocol.supported)
            .map(|protocol| match Wire::parse(&protocol.protocol) {
                Some(wire) => wire_label(lang, wire),
                None => protocol.protocol.clone(),
            })
            .collect();
        if !supported.is_empty() {
            ui.row().w_fill().flex_wrap().gap(4.0).children(|ui| {
                for label in &supported {
                    ui.badge(label.clone());
                }
            });
        }
        let _ = available;
    });
}

fn number_text(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}
