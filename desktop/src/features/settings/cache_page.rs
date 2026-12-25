//! 设置 · 缓存与回退子页（方案 §8.1）：会话粘性 / 前缀钉扎 + 全局失败回退。
//! 已退役的 Token 压缩 / 响应缓存不再展示。

use crate::ui::components::select::UiSelectExt;
use cpui::Ui;

use crate::features::config::ConfigKernel;
use crate::features::settings::model::{
    parse_non_negative_int, parse_retry_count, set_fallback_mode, set_fallback_models_from_text,
    set_fallback_retry_count, update_savings,
};
use crate::features::settings::state::SettingsUiState;
use crate::features::settings::widgets;
use crate::features::settings::{SettingsContext, SettingsOutcome};
use crate::ui::components::surface;
use crate::ui::i18n::{TextKey, t};

pub fn view(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    kernel: &mut ConfigKernel,
    ctx: &SettingsContext<'_>,
    _outcome: &mut SettingsOutcome,
) {
    let lang = ctx.lang;
    let editable = kernel.can_edit();
    let Some(config) = kernel.draft().cloned() else {
        ui.column()
            .w_fill()
            .gap(12.0)
            .children(|ui| widgets::config_missing(ui, lang, kernel.phase()));
        return;
    };
    let savings = config.savings;
    let fallback = config.router.fallback;
    // 先把本地缓冲对齐到当前配置值（正在编辑的字段不会被覆盖）。
    state
        .ttl_text
        .sync(savings.sticky.ttl_secs.max(0).to_string());
    state
        .retry_text
        .sync(fallback.retry_count.unwrap_or(1).to_string());
    let fallback_mode = fallback.mode.clone().unwrap_or_else(|| "off".to_owned());
    let fallback_models_text = fallback.models.clone().unwrap_or_default().join("\n");
    state.fallback_models_text.sync(fallback_models_text);
    let now = ui.elapsed();

    ui.column().w_fill().min_w(0.0).gap(20.0).children(|ui| {
        widgets::section_header(
            ui,
            t(lang, TextKey::CacheAffinity),
            Some(t(
                lang,
                TextKey::KeepSessionsAndPrefixesOnTheSameUpstreamToImprovePromptCacheHits,
            )),
        );
        surface::card(ui)
            .w_fill()
            .min_w(0.0)
            .p(12.0)
            .gap(12.0)
            .children(|ui| {
                let mut sticky_enabled = savings.sticky.enabled;
                if widgets::switch_row(
                    ui,
                    &mut sticky_enabled,
                    !editable,
                    "Anchor",
                    t(lang, TextKey::SessionStickiness),
                    t(
                        lang,
                        TextKey::KeepOneProviderAcrossTurnsOfTheSameSessionSoItsPromptCacheStaysW,
                    ),
                ) && editable
                {
                    kernel.edit_action(|config| {
                        update_savings(config, |savings| {
                            savings.sticky.enabled = sticky_enabled;
                        });
                    });
                }
                if savings.sticky.enabled {
                    ui.column()
                        .w_fill()
                        .pl(if ctx.compact { 0.0 } else { 44.0 })
                        .max_w(220.0)
                        .gap(4.0)
                        .children(|ui| {
                            if let Some(value) = widgets::numeric_field(
                                ui,
                                lang,
                                t(lang, TextKey::StickyTTLSeconds),
                                &mut state.ttl_text,
                                !editable,
                                parse_non_negative_int,
                            ) {
                                kernel.edit_input(now, |config| {
                                    update_savings(config, |savings| {
                                        savings.sticky.ttl_secs = value;
                                    });
                                });
                            }
                        });
                }
                let mut prefix_pin = savings.prefix_pin.enabled;
                if widgets::switch_row(
                    ui,
                    &mut prefix_pin,
                    !editable,
                    "Pin",
                    t(lang, TextKey::PrefixPinning),
                    t(
                        lang,
                        TextKey::PinRequestsThatShareTheSameCacheControlPrefixToTheProviderThatSe,
                    ),
                ) && editable
                {
                    kernel.edit_action(|config| {
                        update_savings(config, |savings| {
                            savings.prefix_pin.enabled = prefix_pin;
                        });
                    });
                }
            });

        widgets::section_header(ui, t(lang, TextKey::FailureFallback), None);
        surface::card(ui)
            .w_fill()
            .min_w(0.0)
            .p(12.0)
            .gap(12.0)
            .children(|ui| {
                let options: [(&'static str, String); 3] = [
                    ("off", t(lang, TextKey::Off).to_owned()),
                    ("retry", t(lang, TextKey::Retry).to_owned()),
                    ("model-chain", t(lang, TextKey::FallbackTargets).to_owned()),
                ];
                let mut selected: &'static str = match fallback_mode.as_str() {
                    "retry" => "retry",
                    "model-chain" => "model-chain",
                    _ => "off",
                };
                let changed = ui
                    .field(t(lang, TextKey::GlobalFallback).to_owned())
                    .description(t(
                        lang,
                        TextKey::WhatToDoWhenThePrimaryModelAttemptFailsRetryItWalkAFallbackModel,
                    ))
                    .children(|ui| {
                        ui.select_adaptive(&mut selected, &options)
                            .disabled(!editable)
                            .aria_label(t(lang, TextKey::GlobalFallback).to_owned())
                            .changed()
                    });
                if changed && editable {
                    let mode = selected;
                    kernel.edit_action(|config| set_fallback_mode(config, mode));
                }
                if fallback_mode == "retry" {
                    ui.column().w(220.0).max_w(220.0).gap(4.0).children(|ui| {
                        if let Some(value) = widgets::numeric_field(
                            ui,
                            lang,
                            t(lang, TextKey::RetryCount),
                            &mut state.retry_text,
                            !editable,
                            parse_retry_count,
                        ) {
                            kernel.edit_input(now, |config| {
                                set_fallback_retry_count(config, value);
                            });
                        }
                    });
                }
                if fallback_mode == "model-chain" {
                    let mut text = state.fallback_models_text.text.clone();
                    let response = ui
                        .field(t(lang, TextKey::FallbackModelsOnePerLine).to_owned())
                        .children(|ui| {
                            ui.textarea(&mut text)
                                .disabled(!editable)
                                .h(72.0)
                                .response()
                        });
                    if response.changed() && editable {
                        state.fallback_models_text.edit(text.clone());
                        kernel.edit_input(now, |config| {
                            set_fallback_models_from_text(config, &text);
                        });
                    }
                    if response.lost_focus() && editable {
                        state.fallback_models_text.dirty = false;
                    }
                }
            });
    });
}
