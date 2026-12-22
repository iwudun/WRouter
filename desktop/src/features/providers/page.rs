//! 供应商页主视图：左侧列表（320）与右侧详情分栏；紧凑布局上下排布。

use cpui::{Style, Ui};

use crate::features::config::ConfigKernel;
use crate::features::providers::detail;
use crate::features::providers::dialogs;
use crate::features::providers::list;
use crate::features::providers::state::{ProvidersUiState, ToastMessage};
use crate::features::providers::{ProvidersContext, ProvidersOutcome};
use crate::features::settings::widgets;
use crate::ui::ClipboardFn;
use crate::ui::feedback;
use crate::ui::i18n::{Lang, t};

fn show_toast(ui: &mut Ui<'_>, lang: Lang, toast: ToastMessage, success: bool) {
    let message = match toast {
        ToastMessage::Key(key) => t(lang, key).to_owned(),
        ToastMessage::Text(text) => text,
    };
    if success {
        ui.toast(message)
            .success()
            .duration(feedback::TOAST_DURATION);
    } else {
        ui.toast(message)
            .danger()
            .duration(feedback::TOAST_DURATION);
    }
}

/// 渲染供应商页内容（外层卡片与顶部标签页由模型管理页框架提供）。
pub fn view(
    ui: &mut Ui<'_>,
    state: &mut ProvidersUiState,
    kernel: &mut ConfigKernel,
    clipboard: &mut ClipboardFn,
    ctx: &ProvidersContext,
) -> ProvidersOutcome {
    let lang = ctx.lang;
    state.sync(kernel, lang);
    if let Some(toast) = state.take_toast() {
        show_toast(ui, lang, toast, false);
    }
    if let Some(toast) = state.take_success_toast() {
        show_toast(ui, lang, toast, true);
    }
    let mut outcome = ProvidersOutcome::default();
    if kernel.draft().is_none() {
        ui.column().w_fill().gap(12.0).children(|ui| {
            widgets::config_missing(ui, lang, kernel.phase());
        });
        return outcome;
    }
    // P7：旧密钥迁移、存量密钥补名、凭据统计拉取与高级设置行同步。
    outcome.actions.extend(state.prepare_detail(kernel, lang));
    let Some(config) = kernel.draft().cloned() else {
        return outcome;
    };
    let editable = kernel.can_edit();
    if ctx.compact {
        ui.scroll()
            .w_fill()
            .min_w(0.0)
            .fill()
            .min_h(0.0)
            .children(|ui| {
                ui.column().w_fill().min_w(0.0).children(|ui| {
                    list::view(ui, state, kernel, &config, editable, lang, false);
                    ui.separator();
                    detail::view(
                        ui,
                        state,
                        kernel,
                        &config,
                        editable,
                        ctx,
                        clipboard,
                        &mut outcome,
                    );
                });
            });
    } else {
        let theme = ui.theme();
        ui.row()
            .w_fill()
            .fill()
            .min_w(0.0)
            .min_h(0.0)
            .items_stretch()
            .children(|ui| {
                ui.column()
                    .w(320.0)
                    .h_fill()
                    .min_h(0.0)
                    .min_w(0.0)
                    .children(|ui| {
                        list::view(ui, state, kernel, &config, editable, lang, true);
                    });
                ui.container(Style::column().w(1.0).h_fill().bg(theme.border.alpha(0.6)));
                ui.column()
                    .w_fill()
                    .fill()
                    .min_w(0.0)
                    .min_h(0.0)
                    .children(|ui| {
                        detail::view(
                            ui,
                            state,
                            kernel,
                            &config,
                            editable,
                            ctx,
                            clipboard,
                            &mut outcome,
                        );
                    });
            });
    }
    dialogs::render_all(ui, state, kernel, &config, editable, ctx, &mut outcome);
    outcome
}
