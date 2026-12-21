//! 供应商详情面板：头部（图标 / 名称 / 启用 / 删除）、供应商名称字段、
//! 端点表（P6）、API 密钥区、高级设置折叠区与模型列表（P7）及各自弹窗。

use cpui::{Key, Style, Ui};
use wr_viewmodel::dto::config::AppConfig;

use crate::features::config::ConfigKernel;
use crate::features::providers::state::ProvidersUiState;
use crate::features::providers::{ProvidersContext, ProvidersOutcome};
use crate::features::providers::{
    advanced, connectivity, credentials, endpoints, model_form, models, models_fetch, speedtest,
};
use crate::ui::ClipboardFn;
use crate::ui::feedback;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

#[allow(clippy::too_many_arguments)]
pub fn view(
    ui: &mut Ui<'_>,
    state: &mut ProvidersUiState,
    kernel: &mut ConfigKernel,
    config: &AppConfig,
    editable: bool,
    ctx: &ProvidersContext,
    clipboard: &mut ClipboardFn,
    outcome: &mut ProvidersOutcome,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let Some(provider) = state.selected_provider(config).cloned() else {
        ui.column()
            .w_fill()
            .min_h(240.0)
            .items_center()
            .justify_center()
            .gap(8.0)
            .children(|ui| {
                icons::draw(ui, "Server", 32.0, theme.muted_foreground.alpha(0.45));
                ui.text(t(lang, TextKey::SelectAProviderToViewDetails).to_owned())
                    .text_size(13.0)
                    .text_color(theme.muted_foreground);
            });
        return;
    };
    let Some(provider_id) = state.selected_id.clone() else {
        return;
    };
    header(ui, state, kernel, &provider, &provider_id, editable, lang);
    ui.separator();
    ui.column()
        .w_fill()
        .min_w(0.0)
        .gap(14.0)
        .p(16.0)
        .children(|ui| {
            name_field(ui, state, kernel, config, editable, lang);
            endpoints::view(
                ui,
                state,
                kernel,
                config,
                &provider,
                &provider_id,
                editable,
                ctx,
                outcome,
            );
            credentials::view(
                ui,
                state,
                kernel,
                &provider,
                &provider_id,
                editable,
                ctx,
                outcome,
            );
            advanced::view(
                ui,
                &mut state.detail,
                kernel,
                config,
                &provider,
                &provider_id,
                editable,
                ctx,
                outcome,
            );
            models::view(
                ui,
                state,
                kernel,
                clipboard,
                &provider,
                &provider_id,
                editable,
                ctx,
                outcome,
            );
        });
    model_form::view(
        ui,
        &mut state.detail,
        kernel,
        config,
        &provider,
        editable,
        ctx,
    );
    models_fetch::view(
        ui,
        &mut state.detail,
        kernel,
        &provider,
        &provider_id,
        editable,
        ctx,
        outcome,
    );
    connectivity::view(ui, &mut state.detail, ctx);
    speedtest::view(
        ui,
        &mut state.detail,
        kernel,
        config,
        &provider,
        &provider_id,
        editable,
        ctx,
        outcome,
    );
}

fn header(
    ui: &mut Ui<'_>,
    state: &mut ProvidersUiState,
    kernel: &mut ConfigKernel,
    provider: &wr_viewmodel::dto::providers::GatewayProviderConfig,
    provider_id: &str,
    editable: bool,
    lang: Lang,
) {
    let theme = ui.theme();
    let raw_name = provider.name.clone().unwrap_or_default();
    let display_name = if raw_name.trim().is_empty() {
        t(lang, TextKey::Unnamed).to_owned()
    } else {
        raw_name.clone()
    };
    let mut enabled = provider.enabled != Some(false);
    ui.container(
        Style::row()
            .w_fill()
            .min_w(0.0)
            .h(48.0)
            .px(16.0)
            .items_center()
            .gap(8.0),
    )
    .children(|ui| {
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(8.0)
            .children(|ui| {
                ui.container(
                    Style::row()
                        .w(28.0)
                        .h(28.0)
                        .items_center()
                        .justify_center()
                        .rounded(theme.radius)
                        .bg(theme.muted.alpha(0.6)),
                )
                .children(|ui| {
                    icons::draw(ui, "Box", 16.0, theme.accent);
                });
                ui.text(display_name.clone())
                    .text_size(13.5)
                    .font_semibold()
                    .truncate();
                ui.badge(t(lang, TextKey::Provider));
            });
        let status_label = t(lang, TextKey::ProviderStatus).to_owned();
        if ui
            .switch(&mut enabled, "")
            .aria_label(status_label)
            .disabled(!editable)
            .changed()
            && editable
        {
            state.set_enabled(kernel, provider_id, enabled);
        }
        let subject = if raw_name.trim().is_empty() {
            t(lang, TextKey::Provider).to_owned()
        } else {
            raw_name.clone()
        };
        let remove_aria = format!("{} {subject}", t(lang, TextKey::Remove));
        if ui
            .button("")
            .icon(icons::icon_source("Trash2", theme.foreground))
            .icon_only()
            .ghost()
            .small()
            .disabled(!editable)
            .tooltip(t(lang, TextKey::RemoveProvider))
            .aria_label(remove_aria)
            .clicked()
        {
            state.request_delete(provider_id);
        }
    });
}

fn name_field(
    ui: &mut Ui<'_>,
    state: &mut ProvidersUiState,
    kernel: &mut ConfigKernel,
    config: &AppConfig,
    editable: bool,
    lang: Lang,
) {
    let label = t(lang, TextKey::ProviderName).to_owned();
    let placeholder = t(lang, TextKey::FillInProviderName).to_owned();
    ui.column().w_fill().min_w(0.0).gap(6.0).children(|ui| {
        ui.text(label.clone()).text_size(12.5).font_medium();
        let response = {
            let widget = ui
                .text_input(&mut state.name_draft)
                .w_fill()
                .disabled(!editable)
                .aria_label(label)
                .placeholder(placeholder);
            widget.response()
        };
        if editable && (response.submitted() || response.lost_focus()) {
            if let Some(key) = state.commit_name(kernel) {
                ui.toast(t(lang, key))
                    .danger()
                    .duration(feedback::TOAST_DURATION);
            }
        } else if editable && response.focused() && ui.key_pressed(Key::Escape) {
            state.cancel_name(config);
        }
    });
}
