//! 高级设置折叠区（P7 方案 §11）：网络代理、客户端指纹、自定义请求头。
//!
//! 恒收起，已配置项由标题行摘要展示（只列非默认项）；展开后三字段依次排列。

use crate::ui::components::select::UiSelectExt;
use cpui::{Response, Style, Ui, Widget};
use wr_viewmodel::dto::config::AppConfig;
use wr_viewmodel::dto::providers::{BUILTIN_CLIENT_FINGERPRINT_PRESETS, GatewayProviderConfig};

use crate::features::config::ConfigKernel;
use crate::features::providers::detail::ProviderDetailState;
use crate::features::providers::{
    ProvidersAction, ProvidersContext, ProvidersOutcome, advanced_ops,
};
use crate::ui::components::field::field_label_hint;
use crate::ui::components::headers_editor::headers_editor;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;
use cpui::accesskit::Role;

#[allow(clippy::too_many_arguments)]
pub fn view(
    ui: &mut Ui<'_>,
    state: &mut ProviderDetailState,
    kernel: &mut ConfigKernel,
    config: &AppConfig,
    provider: &GatewayProviderConfig,
    provider_id: &str,
    editable: bool,
    ctx: &ProvidersContext,
    outcome: &mut ProvidersOutcome,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let presets = advanced_ops::provider_presets(config);
    let summary = advanced_ops::advanced_summary_items(lang, provider, &presets);

    ui.column().w_fill().min_w(0.0).children(|ui| {
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(6.0)
            .children(|ui| {
                let label = t(lang, TextKey::AdvancedSettings).to_owned();
                let mut toggle = ui
                    .add(AdvancedSettingsToggle {
                        label: label.clone(),
                        open: state.advanced_open,
                    })
                    .aria_role(Role::Button)
                    .aria_label(label);
                if !summary.is_empty() {
                    toggle = toggle.tooltip(summary.join(" · "));
                }
                if toggle.clicked() {
                    state.toggle_advanced();
                }
                if !summary.is_empty() {
                    ui.container(Style::row().w_fill().min_w(0.0))
                        .children(|ui| {
                            ui.text(summary.join(" · "))
                                .text_size(11.0)
                                .text_color(muted)
                                .truncate();
                        });
                }
            });

        if state.advanced_open {
            ui.container(
                Style::column()
                    .w_fill()
                    .min_w(0.0)
                    .gap(12.0)
                    .mt(6.0)
                    .p(12.0)
                    .rounded(theme.radius)
                    .border(1.0, theme.border.alpha(0.6))
                    .bg(theme.surface.alpha(0.6)),
            )
            .children(|ui| {
                proxy_field(
                    ui,
                    state,
                    kernel,
                    provider_id,
                    provider,
                    &presets,
                    editable,
                    lang,
                    outcome,
                );
                ui.separator();
                fingerprint_field(ui, state, kernel, provider_id, provider, editable, lang);
                ui.separator();
                headers_field(ui, state, kernel, provider_id, editable, lang);
            });
        }
    });
}

/// 高级设置折叠标题：与「API 密钥」同字号 / 字重，展开箭头紧随标题右侧。
struct AdvancedSettingsToggle {
    label: String,
    open: bool,
}

impl Widget for AdvancedSettingsToggle {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let theme = ui.theme();
        let muted = theme.muted_foreground;
        let ((), response) = ui
            .container(
                Style::row()
                    .items_center()
                    .gap(4.0)
                    .py(2.0)
                    .pr(4.0)
                    .rounded(theme.radius_sm),
            )
            .hover(move |style| style.bg(theme.muted.alpha(0.35)))
            .children_with_response(|ui| {
                ui.text(self.label).text_size(12.5).font_medium();
                icons::draw(
                    ui,
                    if self.open {
                        "ChevronDown"
                    } else {
                        "ChevronRight"
                    },
                    14.0,
                    muted,
                );
            });
        response
    }
}

fn section_title(ui: &mut Ui<'_>, title: &str, hint: &str) {
    ui.row().items_center().gap(4.0).children(|ui| {
        ui.text(title.to_owned()).text_size(12.0).font_medium();
        field_label_hint(ui, hint);
    });
}

#[allow(clippy::too_many_arguments)]
fn proxy_field(
    ui: &mut Ui<'_>,
    state: &mut ProviderDetailState,
    kernel: &mut ConfigKernel,
    provider_id: &str,
    provider: &GatewayProviderConfig,
    presets: &[wr_viewmodel::dto::config::ProxyPreset],
    editable: bool,
    lang: Lang,
    outcome: &mut ProvidersOutcome,
) {
    let selection = state.effective_proxy_selection(provider, presets);
    let mut mode_value = selection.mode.to_owned();
    let mut preset_value = selection.preset_id.clone();
    let current_preset = selection.preset_id.clone();
    let mode_options = vec![
        (
            "inherit".to_owned(),
            t(lang, TextKey::FollowGlobalDefault).to_owned(),
        ),
        (
            "direct".to_owned(),
            t(lang, TextKey::DirectConnection).to_owned(),
        ),
        (
            "preset".to_owned(),
            t(lang, TextKey::UseACustomProxy).to_owned(),
        ),
    ];
    let preset_disabled = selection.mode != "preset" || presets.is_empty() || !editable;
    let mut preset_options: Vec<(String, String)> = Vec::new();
    if preset_value.is_empty() {
        preset_options.push((
            String::new(),
            t(lang, TextKey::NoProxyPresetSelected).to_owned(),
        ));
    }
    for preset in presets {
        preset_options.push((preset.id.clone(), advanced_ops::proxy_preset_label(preset)));
    }
    ui.row()
        .w_fill()
        .min_w(0.0)
        .items_start()
        .gap(12.0)
        .children(|ui| {
            ui.column().w(150.0).min_w(150.0).children(|ui| {
                section_title(
                    ui,
                    t(lang, TextKey::NetworkProxy),
                    t(
                        lang,
                        TextKey::FollowTheGlobalDefaultOrChooseADedicatedProxyForThisProvider,
                    ),
                );
            });
            ui.column().w_fill().min_w(0.0).gap(6.0).children(|ui| {
                ui.row()
                    .w_fill()
                    .min_w(0.0)
                    .items_center()
                    .gap(6.0)
                    .children(|ui| {
                        let mode_label = t(lang, TextKey::NetworkProxy).to_owned();
                        if ui
                            .select_adaptive(&mut mode_value, &mode_options)
                            .w(180.0)
                            .disabled(!editable)
                            .aria_label(mode_label)
                            .changed()
                        {
                            let next_preset = if mode_value == "preset" {
                                if !current_preset.is_empty() {
                                    current_preset.clone()
                                } else {
                                    presets
                                        .first()
                                        .map(|preset| preset.id.clone())
                                        .unwrap_or_default()
                                }
                            } else {
                                String::new()
                            };
                            state.change_proxy(
                                kernel,
                                provider_id,
                                &mode_value,
                                &next_preset,
                                presets,
                            );
                        }
                        let preset_label = t(lang, TextKey::CustomProxies).to_owned();
                        if ui
                            .select_adaptive(&mut preset_value, &preset_options)
                            .w_fill()
                            .disabled(preset_disabled || !editable)
                            .aria_label(preset_label)
                            .changed()
                            && !preset_value.is_empty()
                        {
                            state.change_proxy(
                                kernel,
                                provider_id,
                                "preset",
                                &preset_value,
                                presets,
                            );
                        }
                    });
                let effective = state.effective_proxy_selection(provider, presets);
                if effective.mode == "preset" && presets.is_empty() {
                    let theme = ui.theme();
                    ui.row()
                        .w_fill()
                        .min_w(0.0)
                        .items_center()
                        .justify_between()
                        .gap(6.0)
                        .px(10.0)
                        .py(6.0)
                        .rounded(theme.radius)
                        .border(1.0, theme.warning.alpha(0.4))
                        .bg(theme.warning.alpha(0.1))
                        .children(|ui| {
                            ui.text(t(lang, TextKey::NoCustomProxiesYet).to_owned())
                                .text_size(11.0);
                            if ui
                                .button(t(lang, TextKey::ConfigureProxiesInSettings))
                                .outline()
                                .small()
                                .clicked()
                            {
                                outcome.actions.push(ProvidersAction::OpenProxySettings);
                            }
                        });
                }
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn fingerprint_field(
    ui: &mut Ui<'_>,
    state: &mut ProviderDetailState,
    kernel: &mut ConfigKernel,
    provider_id: &str,
    provider: &GatewayProviderConfig,
    editable: bool,
    lang: Lang,
) {
    let selection = advanced_ops::fingerprint_selection(provider);
    let mut mode_value = selection.client_fingerprint_mode.clone();
    let mut preset_value = selection.client_fingerprint_preset_id.clone();
    let current_preset = selection.client_fingerprint_preset_id.clone();
    let mode_options = vec![
        ("off".to_owned(), t(lang, TextKey::Off).to_owned()),
        (
            "passthrough".to_owned(),
            t(lang, TextKey::PassThroughClientIdentity).to_owned(),
        ),
        (
            "preset".to_owned(),
            t(lang, TextKey::BuiltInPreset).to_owned(),
        ),
    ];
    let preset_disabled = selection.client_fingerprint_mode != "preset"
        || BUILTIN_CLIENT_FINGERPRINT_PRESETS.is_empty()
        || !editable;
    let mut preset_options: Vec<(String, String)> = Vec::new();
    if preset_value.is_empty() {
        preset_options.push((
            String::new(),
            t(lang, TextKey::NoFingerprintPresetSelected).to_owned(),
        ));
    }
    for preset in BUILTIN_CLIENT_FINGERPRINT_PRESETS {
        preset_options.push((
            preset.id.to_owned(),
            advanced_ops::fingerprint_preset_label(lang, preset),
        ));
    }
    ui.row()
        .w_fill()
        .min_w(0.0)
        .items_start()
        .gap(12.0)
        .children(|ui| {
            ui.column().w(150.0).min_w(150.0).children(|ui| {
                section_title(
                    ui,
                    t(lang, TextKey::ClientFingerprint),
                    &format!(
                        "{}\n{}",
                        t(
                            lang,
                            TextKey::ControlWhichClientIdentityIsSentToTheUpstreamProvider
                        ),
                        t(lang, TextKey::ClientFingerprintHint)
                    ),
                );
            });
            ui.row()
                .w_fill()
                .min_w(0.0)
                .items_center()
                .gap(6.0)
                .children(|ui| {
                    let mode_label = t(lang, TextKey::ClientFingerprint).to_owned();
                    if ui
                        .select_adaptive(&mut mode_value, &mode_options)
                        .w(180.0)
                        .disabled(!editable)
                        .aria_label(mode_label)
                        .changed()
                    {
                        let next_preset = if mode_value == "preset" {
                            if !current_preset.is_empty() {
                                current_preset.clone()
                            } else {
                                BUILTIN_CLIENT_FINGERPRINT_PRESETS
                                    .first()
                                    .map(|preset| preset.id.to_owned())
                                    .unwrap_or_default()
                            }
                        } else {
                            String::new()
                        };
                        state.change_fingerprint(kernel, provider_id, &mode_value, &next_preset);
                    }
                    let preset_label = t(lang, TextKey::FingerprintPresets).to_owned();
                    if ui
                        .select_adaptive(&mut preset_value, &preset_options)
                        .w_fill()
                        .disabled(preset_disabled || !editable)
                        .aria_label(preset_label)
                        .changed()
                        && !preset_value.is_empty()
                    {
                        state.change_fingerprint(kernel, provider_id, "preset", &preset_value);
                    }
                });
        });
}

fn headers_field(
    ui: &mut Ui<'_>,
    state: &mut ProviderDetailState,
    kernel: &mut ConfigKernel,
    provider_id: &str,
    editable: bool,
    lang: Lang,
) {
    let duplicates = state.header_duplicates();
    let editor = headers_editor(
        ui,
        &mut state.header_rows,
        &mut state.header_next_id,
        &duplicates,
        lang,
        editable,
    );
    if editor.commit && editable {
        state.commit_header_rows(kernel, provider_id);
    }
}
