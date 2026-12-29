//! 供应商详情面板：头部（图标 / 名称 / 启用 / 删除）、供应商名称字段、
//! 端点表（P6）、API 密钥区、高级设置折叠区与模型列表（P7）及各自弹窗。
//! 供应商详情 P7 区块的状态机（方案 §11）：模型列表与表单、连通性检测、
//! 获取模型、密钥池与凭据统计、冷却清除、测速弹窗与高级设置。
//!
//! - 所有异步目标一份状态（loading / 成功 / 失败 / 耗时）加 seq：切换供应商或
//!   快速重复触发时旧回包按 seq 丢弃（S6）；
//! - 保存类操作的成功提示与弹窗关闭推迟到 `saveConfig` 回包（S5），失败保留现场；
//! - 全部按 `provider.id` 键控的状态在切换供应商时重置，检测徽标记录跨切换保留；
//! - 纯配置变更在 `model_ops` / `credential_ops` / `advanced_ops`，本模块只管
//!   界面状态与流程。

use crate::features::config::ConfigKernel;
use crate::features::providers::model::{self, find_provider};
use crate::features::providers::model_catalog;
use crate::features::providers::model_ops::{self, ModelCheckRecord, ModelFields, PriceField};
use crate::features::providers::state::ProvidersUiState;
use crate::features::providers::state::ToastMessage;
use crate::features::providers::{ProvidersAction, advanced_ops, credential_ops};
use crate::features::providers::{ProvidersContext, ProvidersOutcome};
use crate::features::providers::{
    advanced, connectivity, credentials, endpoints, model_form, models, models_fetch, speedtest,
};
use crate::ui::ClipboardFn;
use crate::ui::components::enabled_toggle::enabled_toggle;
use crate::ui::components::headers_editor::HeaderRow;
use crate::ui::feedback;
use crate::ui::feedback::CopiedFeedback;
use crate::ui::format::number_text;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;
use cpui::{Key, Style, Ui};
use serde_json::Value;
use std::collections::HashMap;
use wr_viewmodel::dto::config::AppConfig;
use wr_viewmodel::dto::config::ProxyPreset;
use wr_viewmodel::dto::providers::{
    ClearCredentialCooldownResult, GatewayEndpointSpeedTestResult, GatewayProviderConfig,
    GatewayProviderConnectivityCheckReport, GatewayProviderModelsFetchResult,
    ProviderCredentialAccountStat, ProviderCredentialConfig, ProviderCredentialStats,
    ProviderEndpointProtocol as Wire,
};
use wr_viewmodel::providers::{
    ProviderKeyMode, next_provider_account_label, provider_api_key, provider_models_fetch_payload,
};
use wr_viewmodel::proxy_presets::{ProxySelection, probe_proxy_payload, provider_proxy_override};

mod connectivity_state;
mod keys_state;
mod model_form_state;
mod speedtest_state;
#[cfg(test)]
mod tests;

pub use connectivity_state::{
    ConnectivityDialogState, ConnectivityOutcome, ModelsFetchState, ModelsFetchStatus,
};
pub use keys_state::{AddKeyState, AddKeyValidation, InlineKeyEdit, InlineKeyField};
pub use model_form_state::{
    BindingTab, ModelFormMode, ModelFormState, ModelFormValidation, PriceCurrency, PriceTierDraft,
    SmartFieldEdits, empty_price_tier,
};
use speedtest_state::headers_signature;
pub use speedtest_state::{SPEED_TEST_TIMEOUT_SECS, SpeedEntry, SpeedTestState};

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
    ui.column()
        .w_fill()
        .fill()
        .min_w(0.0)
        .min_h(0.0)
        .children(|ui| {
            header(ui, state, kernel, &provider, &provider_id, editable, lang);
            ui.separator();
            let mut body = |ui: &mut Ui<'_>| {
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
            };
            if ctx.compact {
                body(ui);
            } else {
                ui.scroll()
                    .w_fill()
                    .min_w(0.0)
                    .fill()
                    .min_h(0.0)
                    .children(|ui| body(ui));
            }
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
    let enabled = provider.enabled != Some(false);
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
                ui.badge(t(lang, TextKey::Provider)).primary();
            });
        if let Some(next) = enabled_toggle(ui, enabled, !editable, lang)
            && editable
        {
            state.set_enabled(kernel, provider_id, next);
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PendingClose {
    ModelForm,
    ModelsFetch,
    AddKey,
}

/// 供应商详情 P7 区块的全部本地状态。
#[derive(Debug, Default)]
pub struct ProviderDetailState {
    // ---- 模型列表与连通性检测 ----
    pub check_mode: bool,
    pub check_selection: Vec<String>,
    pub check_busy: bool,
    check_seq: u64,
    /// 检测徽标记录：provider_id → model → 最近一次人工检测（会话内保留）。
    pub check_records: HashMap<String, HashMap<String, ModelCheckRecord>>,
    pub connectivity_dialog: Option<ConnectivityDialogState>,
    pub copied_model: Option<CopiedFeedback>,
    // ---- 模型表单 ----
    pub model_form: Option<ModelFormState>,
    // ---- 获取模型 ----
    pub models_fetch: Option<ModelsFetchState>,
    models_fetch_seq: u64,
    // ---- 凭据池与统计 ----
    pub stats_provider_id: Option<String>,
    stats_account_count: usize,
    stats_seq: u64,
    pub stats: HashMap<String, ProviderCredentialAccountStat>,
    pub stats_fetched_at_ms: f64,
    pub stats_loading: bool,
    pub stats_error: Option<String>,
    pub refresh_feedback: crate::ui::components::refresh_button::RefreshButtonState,
    stats_force_refresh: bool,
    pub inline_key_edit: Option<InlineKeyEdit>,
    /// 行内编辑输入框已失焦、等待鼠标抬起或动作帧后提交（L-042 安全失焦提交）。
    pub inline_key_pending_blur: bool,
    pub add_key_dialog: Option<AddKeyState>,
    pub delete_key_id: Option<String>,
    pub clearing_account: Option<String>,
    clear_seq: u64,
    pub clear_cooldown_error: Option<(String, String)>,
    // ---- 测速 ----
    pub speed_test: Option<SpeedTestState>,
    speed_seq: u64,
    speed_entry_seq: u64,
    // ---- 高级设置 ----
    pub advanced_open: bool,
    pub proxy_draft: Option<ProxySelection>,
    pub header_rows: Vec<HeaderRow>,
    header_owner_id: Option<String>,
    header_signature: Option<String>,
    pub header_next_id: u64,
    // ---- 保存回包后的收尾（S5） ----
    pending_close: Option<PendingClose>,
    pending_success_toast: Option<ToastMessage>,
    /// 独立 RPC 成功后下一帧取走的成功提示。
    pub success_toast: Option<ToastMessage>,
}

fn value_number_text(value: Option<&Value>) -> String {
    value
        .and_then(|value| match value {
            Value::Number(number) => number.as_f64(),
            _ => value.as_f64(),
        })
        .map(number_text)
        .unwrap_or_default()
}

impl ProviderDetailState {
    pub fn new() -> Self {
        Self {
            header_next_id: 0,
            ..Self::default()
        }
    }

    pub fn take_success_toast(&mut self) -> Option<ToastMessage> {
        self.success_toast.take()
    }

    /// 切换供应商 / 清空选择时重置作用域状态（检测徽标记录保留）。
    pub fn reset_for_provider(&mut self) {
        self.check_mode = false;
        self.check_selection.clear();
        self.check_busy = false;
        self.check_seq = self.check_seq.wrapping_add(1);
        self.connectivity_dialog = None;
        self.copied_model = None;
        self.model_form = None;
        self.models_fetch = None;
        self.models_fetch_seq = self.models_fetch_seq.wrapping_add(1);
        self.stats_provider_id = None;
        self.stats_account_count = 0;
        self.stats_seq = self.stats_seq.wrapping_add(1);
        self.stats.clear();
        self.stats_fetched_at_ms = 0.0;
        self.stats_loading = false;
        self.stats_error = None;
        self.refresh_feedback.reset();
        self.stats_force_refresh = false;
        self.inline_key_edit = None;
        self.inline_key_pending_blur = false;
        self.add_key_dialog = None;
        self.delete_key_id = None;
        self.clearing_account = None;
        self.clear_seq = self.clear_seq.wrapping_add(1);
        self.clear_cooldown_error = None;
        self.speed_test = None;
        self.speed_seq = self.speed_seq.wrapping_add(1);
        self.advanced_open = false;
        self.proxy_draft = None;
        self.header_rows.clear();
        self.header_owner_id = None;
        self.header_signature = None;
        self.pending_close = None;
        self.pending_success_toast = None;
    }

    /// 保存回包成功：关闭等待中的弹窗并放出挂起的成功提示（S5）。
    pub fn on_save_success(&mut self) {
        match self.pending_close.take() {
            Some(PendingClose::ModelForm) => self.model_form = None,
            Some(PendingClose::ModelsFetch) => self.models_fetch = None,
            Some(PendingClose::AddKey) => self.add_key_dialog = None,
            None => {}
        }
        if let Some(toast) = self.pending_success_toast.take() {
            self.success_toast = Some(toast);
        }
    }

    /// 保存回包失败：清掉等待中的收尾（弹窗与现场保留）。
    pub fn on_save_failure(&mut self) {
        self.pending_close = None;
        self.pending_success_toast = None;
    }

    /// 每帧入口：旧版单密钥迁移、存量密钥补默认名、凭据统计拉取与高级设置行同步。
    pub fn prepare(
        &mut self,
        kernel: &mut ConfigKernel,
        selected_id: Option<&str>,
        lang: Lang,
    ) -> Vec<ProvidersAction> {
        let mut actions = Vec::new();
        let Some(config) = kernel.draft().cloned() else {
            return actions;
        };
        let Some(provider_id) = selected_id else {
            self.reset_for_provider();
            return actions;
        };
        let Some(provider) = find_provider(&config, provider_id).cloned() else {
            return actions;
        };
        // 旧版单密钥自动迁入凭据池（`api_key` 写显式 null，单次写入）。
        if !provider_api_key(Some(&provider)).trim().is_empty() {
            kernel.edit_action(|config| {
                credential_ops::migrate_provider_legacy_key(config, provider_id);
            });
            return actions;
        }
        // 存量无名称密钥补默认名（`{Key label} N`）。
        let accounts = wr_viewmodel::providers::provider_credential_accounts(Some(&provider));
        if accounts
            .iter()
            .any(|account| account.label.as_deref().unwrap_or("").trim().is_empty())
        {
            let base = t(lang, TextKey::Key).to_owned();
            kernel.edit_action(|config| {
                credential_ops::fill_default_labels(config, provider_id, &base);
            });
        }
        // 凭据统计：进入页面 / 切换供应商 / 密钥数量变化 / 清除冷却成功后拉取。
        if let Some(action) = self.ensure_stats(provider_id, accounts.len()) {
            actions.push(action);
        }
        // 高级设置自定义请求头行同步（自身提交后保持行 id 稳定，U3）。
        self.sync_header_rows(provider_id, &provider);
        // 代理档位草稿与配置归一后一致时清除（回读一致，不再覆盖）。
        if let Some(draft) = self.proxy_draft.clone() {
            let actual =
                advanced_ops::proxy_selection(&provider, &advanced_ops::provider_presets(&config));
            if draft.mode == actual.mode && draft.preset_id == actual.preset_id {
                self.proxy_draft = None;
            }
        }
        actions
    }

    // -----------------------------------------------------------------------
    // 高级设置
    // -----------------------------------------------------------------------

    pub fn toggle_advanced(&mut self) {
        self.advanced_open = !self.advanced_open;
    }

    pub fn effective_proxy_selection(
        &self,
        provider: &GatewayProviderConfig,
        presets: &[ProxyPreset],
    ) -> ProxySelection {
        self.proxy_draft
            .clone()
            .unwrap_or_else(|| advanced_ops::proxy_selection(provider, presets))
    }

    /// 切换网络代理档位；预设列表为空时只保留本地档位（展示空态引导，不落库）。
    pub fn change_proxy(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        mode: &str,
        preset_id: &str,
        presets: &[ProxyPreset],
    ) -> bool {
        if mode == "preset" && presets.is_empty() {
            self.proxy_draft = Some(ProxySelection {
                mode: "preset",
                preset_id: String::new(),
            });
            return false;
        }
        self.proxy_draft = None;
        if mode == "preset" && preset_id.trim().is_empty() {
            self.proxy_draft = Some(ProxySelection {
                mode: "preset",
                preset_id: String::new(),
            });
            return false;
        }
        let mut changed = false;
        kernel.edit_action(|config| {
            changed = advanced_ops::set_provider_proxy(config, provider_id, mode, preset_id);
        });
        changed
    }

    pub fn change_fingerprint(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        mode: &str,
        preset_id: &str,
    ) -> bool {
        let mut changed = false;
        kernel.edit_action(|config| {
            changed =
                advanced_ops::set_provider_client_fingerprint(config, provider_id, mode, preset_id);
        });
        changed
    }

    fn rebuild_header_rows(&mut self, provider: &GatewayProviderConfig) {
        self.header_rows = advanced_ops::headers_rows(provider.headers.as_ref())
            .into_iter()
            .map(|(key, value)| {
                self.header_next_id = self.header_next_id.wrapping_add(1);
                HeaderRow {
                    id: self.header_next_id,
                    key,
                    value,
                }
            })
            .collect();
    }

    /// 同步自定义请求头行：切换供应商或配置被外部改动时重建；自身提交后保持行 id。
    pub fn sync_header_rows(&mut self, provider_id: &str, provider: &GatewayProviderConfig) {
        let signature = headers_signature(provider.headers.as_ref());
        if self.header_owner_id.as_deref() != Some(provider_id) {
            self.header_owner_id = Some(provider_id.to_owned());
            self.header_signature = Some(signature);
            self.rebuild_header_rows(provider);
        } else if self.header_signature.as_deref() != Some(signature.as_str()) {
            self.header_signature = Some(signature);
            self.rebuild_header_rows(provider);
        }
    }

    pub fn add_header_row(&mut self) {
        self.header_next_id = self.header_next_id.wrapping_add(1);
        self.header_rows.push(HeaderRow {
            id: self.header_next_id,
            key: String::new(),
            value: String::new(),
        });
    }

    pub fn remove_header_row(&mut self, id: u64) {
        self.header_rows.retain(|row| row.id != id);
    }

    pub fn header_duplicates(&self) -> Vec<bool> {
        let rows: Vec<(String, String)> = self
            .header_rows
            .iter()
            .map(|row| (row.key.clone(), row.value.clone()))
            .collect();
        advanced_ops::header_row_duplicates(&rows)
    }

    /// 提交自定义请求头（失焦 / 删除行后调用一次）：无变化时不落库。
    pub fn commit_header_rows(&mut self, kernel: &mut ConfigKernel, provider_id: &str) -> bool {
        let rows: Vec<(String, String)> = self
            .header_rows
            .iter()
            .map(|row| (row.key.clone(), row.value.clone()))
            .collect();
        let next = advanced_ops::headers_from_rows(&rows);
        let signature = headers_signature(next.as_ref());
        let Some(config) = kernel.draft() else {
            return false;
        };
        let Some(provider) = find_provider(config, provider_id) else {
            return false;
        };
        let current_norm =
            advanced_ops::headers_from_rows(&advanced_ops::headers_rows(provider.headers.as_ref()));
        if next == current_norm {
            self.header_signature = Some(signature);
            return false;
        }
        self.header_signature = Some(signature);
        let mut applied = false;
        kernel.edit_action(|config| {
            applied = advanced_ops::set_provider_headers(config, provider_id, next.clone());
        });
        applied
    }
}
