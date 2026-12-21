//! 供应商域的界面状态与状态机流程（方案 §10，修 S2 / S4 / S5）。
//!
//! - 选中项、名称草稿、端点编辑、检测结果、弹窗全部按 `provider.id` 键控
//!   （`provider_key`：id → 名称 → 下标兜底），切换供应商即清空上一个供应商的
//!   端点编辑值与检测记录（S4）；
//! - 列表筛选 / 排序 / 代理摘要等派生数据在配置修订号、查询或语言变化时重算并
//!   缓存，帧内只读缓存；
//! - 名称输入本地缓冲，失焦 / 回车才落入配置；「应用检测结果」的成功提示挂在
//!   保存回包之后（`pending_toast` 由 `app` 在 `saveConfig` 成功后取走，S5）。

use serde_json::{Map, Value, json};
use wr_viewmodel::dto::config::AppConfig;
use wr_viewmodel::dto::providers::{
    GatewayProviderConfig, GatewayProviderEndpointDetectionResult,
    ProviderEndpointProtocol as Wire, ProviderUrlMode,
};
use wr_viewmodel::provider_endpoints::{
    EndpointKind, decision_wire_order, is_configured_provider_endpoint,
    provider_endpoint_descriptor,
};
use wr_viewmodel::providers::{
    provider_matches_query, provider_probe_api_key, to_provider_protocol,
};
use wr_viewmodel::proxy_presets::probe_proxy_payload;
use wr_viewmodel::url::{normalize_provider_endpoint_base_url, provider_endpoint_url_error};

use crate::features::config::ConfigKernel;
use crate::features::providers::ProvidersAction;
use crate::features::providers::detail_state::ProviderDetailState;
use crate::features::providers::model::{
    self, ProviderListEntry, effective_url_mode, endpoint_map, endpoint_models, find_provider,
    provider_keys,
};
use crate::ui::i18n::{Lang, TextKey, t};

/// 端点表分组（聊天 / 决策）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EndpointTab {
    #[default]
    Chat,
    Decision,
}

/// 端点编辑目标：主端点或某个附加 wire。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndpointTarget {
    Default,
    Wire(Wire),
}

/// 正在编辑的端点地址（携带所属供应商 id，S4）。
#[derive(Clone, Debug, PartialEq)]
pub struct EndpointEdit {
    pub provider_id: String,
    pub target: EndpointTarget,
    pub draft: String,
}

/// 「设为默认」二次确认（端点带模型白名单时）。
#[derive(Clone, Debug, PartialEq)]
pub struct DefaultConfirm {
    pub provider_id: String,
    pub wire: Wire,
    pub model_count: usize,
}

/// 端点模型范围弹窗状态。
#[derive(Clone, Debug, PartialEq)]
pub struct ModelScopeDialogState {
    pub provider_id: String,
    pub wire: Wire,
    pub selected: Vec<String>,
    pub all_models: bool,
    pub require_selection: bool,
    pub confirm_all: bool,
    /// 新建决策端点时的待写入地址（`Some` 表示保存时先建端点）。
    pub new_api_base_url: Option<String>,
}

/// 从调用日志「去定价」跳入的目标（跨视图参数）。
#[derive(Clone, Debug, PartialEq)]
pub struct PricingTarget {
    pub provider_id: Option<String>,
    pub provider_name: Option<String>,
    pub model: String,
}

/// 界面上的一次性提示（校验错误用本地化文案键，RPC 异常保留原文）。
#[derive(Clone, Debug, PartialEq)]
pub enum ToastMessage {
    Key(TextKey),
    Text(String),
}

/// 发起一次端点协议检测的请求（交给 `app` 发 RPC）。
#[derive(Clone, Debug, PartialEq)]
pub struct DetectRequest {
    pub provider_id: String,
    pub seq: u64,
    pub tab: EndpointTab,
    pub payload: Value,
}

/// 供应商域全部界面本地状态（挂在 `UiState` 上）。
#[derive(Debug)]
pub struct ProvidersUiState {
    pub query: String,
    pub selected_id: Option<String>,
    // ---- 派生缓存（修订号 / 查询 / 语言变化才重算） ----
    cache_revision: u64,
    cache_query: String,
    cache_lang: Option<Lang>,
    cache_rows: Vec<ProviderListEntry>,
    // ---- 名称输入缓冲（S2） ----
    pub name_draft: String,
    pub name_owner_id: Option<String>,
    // ---- 端点表与检测（按 provider.id 键控，S4） ----
    pub endpoint_tab: EndpointTab,
    endpoint_owner_id: Option<String>,
    endpoint_signature: Option<String>,
    pub editing_endpoint: Option<EndpointEdit>,
    pub detecting: bool,
    detection_seq: u64,
    pub detections: Vec<GatewayProviderEndpointDetectionResult>,
    pub detection_dialog_open: bool,
    pub default_confirm: Option<DefaultConfirm>,
    pub model_scope: Option<ModelScopeDialogState>,
    // ---- 删除确认（按 id） ----
    pub delete_provider_id: Option<String>,
    // ---- 新增：等待保存回包成功后才选中（同时充当重入保护，S5） ----
    pub pending_created_id: Option<String>,
    /// 等待保存回包成功后弹出的提示（S5）。
    pub pending_toast: Option<TextKey>,
    /// 下一帧渲染时取走的一次性提示。
    pub toast: Option<ToastMessage>,
    /// P7 详情区块（模型 / 密钥池 / 探测 / 高级设置）的本地状态。
    pub detail: ProviderDetailState,
    /// 独立 RPC 成功后下一帧取走的成功提示（P7）。
    pub success_toast: Option<ToastMessage>,
    /// 调用日志「去定价」待处理目标（P8；下一帧 sync 消费）。
    pub pricing_target: Option<PricingTarget>,
}

impl Default for ProvidersUiState {
    fn default() -> Self {
        Self::new()
    }
}

impl ProvidersUiState {
    pub fn new() -> Self {
        Self {
            query: String::new(),
            selected_id: None,
            cache_revision: u64::MAX,
            cache_query: String::new(),
            cache_lang: None,
            cache_rows: Vec::new(),
            name_draft: String::new(),
            name_owner_id: None,
            endpoint_tab: EndpointTab::Chat,
            endpoint_owner_id: None,
            endpoint_signature: None,
            editing_endpoint: None,
            detecting: false,
            detection_seq: 0,
            detections: Vec::new(),
            detection_dialog_open: false,
            default_confirm: None,
            model_scope: None,
            delete_provider_id: None,
            pending_created_id: None,
            pending_toast: None,
            toast: None,
            detail: ProviderDetailState::new(),
            success_toast: None,
            pricing_target: None,
        }
    }

    /// 记录一次「去定价」跳转目标（由 app 在调用日志页触发）。
    pub fn request_pricing(
        &mut self,
        provider_id: Option<String>,
        provider_name: Option<String>,
        model: String,
    ) {
        self.pricing_target = Some(PricingTarget {
            provider_id,
            provider_name,
            model,
        });
    }

    /// 每帧入口：校正选中项、同步按 id 键控的派生状态、按需重算列表缓存。
    pub fn sync(&mut self, kernel: &ConfigKernel, lang: Lang) {
        let Some(config) = kernel.draft() else {
            self.selected_id = None;
            self.cache_rows.clear();
            self.cache_revision = u64::MAX;
            self.reset_provider_scoped();
            return;
        };
        // 从调用日志「去定价」跳入：选中对应供应商并直接打开该模型的编辑弹窗。
        let mut open_pricing_model: Option<(String, String)> = None;
        if let Some(target) = self.pricing_target.take() {
            self.query.clear();
            if let Some((index, provider)) = config.providers.iter().enumerate().find(|(_, p)| {
                target
                    .provider_id
                    .as_deref()
                    .is_some_and(|id| p.id.as_deref() == Some(id))
                    || target
                        .provider_name
                        .as_deref()
                        .is_some_and(|name| p.name.as_deref() == Some(name))
            }) {
                let key = model::provider_key(provider, index);
                self.select(&key);
                let suffix = format!("/{}", target.model);
                let model = provider
                    .models
                    .as_ref()
                    .and_then(|models| {
                        models.iter().find(|name| {
                            name.as_str() == target.model.as_str() || name.ends_with(&suffix)
                        })
                    })
                    .cloned();
                if let Some(model) = model {
                    open_pricing_model = Some((key, model));
                }
            }
        }
        let ids = provider_keys(config);
        let next_selected = match self.selected_id.as_deref() {
            Some(id) if ids.iter().any(|item| item == id) => Some(id.to_owned()),
            _ => ids.first().cloned(),
        };
        if self.selected_id != next_selected {
            self.selected_id = next_selected.clone();
            self.reset_provider_scoped();
        }
        let Some(selected) = self.selected_id.clone() else {
            self.cache_rows.clear();
            return;
        };
        let Some(provider) = find_provider(config, &selected) else {
            return;
        };
        if let Some((owner, model)) = open_pricing_model
            && owner == selected
        {
            self.detail.open_edit_model(&selected, provider, &model);
        }
        // 名称输入缓冲：只在切换供应商时从配置播种（S2：不覆盖正在输入的内容）。
        if self.name_owner_id.as_deref() != Some(selected.as_str()) {
            self.name_owner_id = Some(selected.clone());
            self.name_draft = provider.name.clone().unwrap_or_default();
        }
        // 端点签名变化（配置刷新 / 自身编辑落盘）时作废检测态。
        let signature = endpoint_signature(provider);
        if self.endpoint_owner_id.as_deref() != Some(selected.as_str()) {
            self.endpoint_owner_id = Some(selected.clone());
            self.endpoint_signature = Some(signature);
        } else if self.endpoint_signature.as_deref() != Some(signature.as_str()) {
            self.endpoint_signature = Some(signature);
            self.clear_in_flight_detection();
            self.detections.clear();
        }
        // 弹窗归属校正：别的供应商的弹窗不残留。
        if self
            .default_confirm
            .as_ref()
            .is_some_and(|confirm| confirm.provider_id != selected)
        {
            self.default_confirm = None;
        }
        if self
            .model_scope
            .as_ref()
            .is_some_and(|scope| scope.provider_id != selected)
        {
            self.model_scope = None;
        }
        if self
            .editing_endpoint
            .as_ref()
            .is_some_and(|edit| edit.provider_id != selected)
        {
            self.editing_endpoint = None;
        }
        // 列表缓存：修订号 / 查询 / 语言任一变化才重算。
        if self.cache_revision != kernel.revision()
            || self.cache_query != self.query
            || self.cache_lang != Some(lang)
        {
            self.cache_rows = build_rows(config, &self.query, lang);
            self.cache_revision = kernel.revision();
            self.cache_query = self.query.clone();
            self.cache_lang = Some(lang);
        }
    }

    /// 切换供应商：清空上一个供应商的端点编辑、检测记录与弹窗（S4）。
    fn reset_provider_scoped(&mut self) {
        self.name_owner_id = None;
        self.endpoint_owner_id = None;
        self.endpoint_signature = None;
        self.editing_endpoint = None;
        self.detecting = false;
        self.detection_seq = self.detection_seq.wrapping_add(1);
        self.detections.clear();
        self.detection_dialog_open = false;
        self.default_confirm = None;
        self.model_scope = None;
        self.endpoint_tab = EndpointTab::Chat;
        self.detail.reset_for_provider();
    }

    fn clear_in_flight_detection(&mut self) {
        self.detecting = false;
        self.detection_seq = self.detection_seq.wrapping_add(1);
        self.detection_dialog_open = false;
    }

    pub fn rows(&self) -> &[ProviderListEntry] {
        &self.cache_rows
    }

    pub fn select(&mut self, key: &str) {
        if self.selected_id.as_deref() != Some(key) {
            self.selected_id = Some(key.to_owned());
            self.reset_provider_scoped();
        }
    }

    pub fn selected_provider<'a>(
        &self,
        config: &'a AppConfig,
    ) -> Option<&'a GatewayProviderConfig> {
        find_provider(config, self.selected_id.as_deref()?)
    }

    pub fn take_toast(&mut self) -> Option<ToastMessage> {
        self.toast.take()
    }

    /// 取走一次性成功提示（P7 独立 RPC / 保存回包后的成功反馈）。
    pub fn take_success_toast(&mut self) -> Option<ToastMessage> {
        self.success_toast
            .take()
            .or_else(|| self.detail.success_toast.take())
    }

    /// 每帧入口（P7）：旧密钥迁移、存量密钥补名、凭据统计拉取与高级设置行同步。
    pub fn prepare_detail(
        &mut self,
        kernel: &mut ConfigKernel,
        lang: Lang,
    ) -> Vec<ProvidersAction> {
        self.detail
            .prepare(kernel, self.selected_id.as_deref(), lang)
    }

    // -----------------------------------------------------------------------
    // 列表：添加 / 排序 / 启停 / 删除
    // -----------------------------------------------------------------------

    /// 点击添加：立即写入草稿并排保存；保存回包成功后才选中新条目（S5）。
    /// 保存返回前不再受理第二次点击（重入保护）。
    pub fn add_provider(&mut self, kernel: &mut ConfigKernel, lang: Lang) -> bool {
        if self.pending_created_id.is_some() || !kernel.can_edit() {
            return false;
        }
        let base = t(lang, TextKey::NewProvider);
        let mut created = String::new();
        let applied = kernel.edit_action(|config| {
            created = model::add_provider(config, base);
        });
        if !applied {
            return false;
        }
        self.query.clear();
        self.pending_created_id = Some(created);
        true
    }

    /// `saveConfig` 成功：选中刚创建的供应商并取走挂起的成功提示；P7 的
    /// 弹窗关闭与成功提示同样等回包后再落地（S5）。
    pub fn on_save_success(&mut self, config: Option<&AppConfig>) -> Option<TextKey> {
        if let Some(id) = self.pending_created_id.take()
            && config.is_some_and(|config| find_provider(config, &id).is_some())
        {
            self.selected_id = Some(id);
            self.reset_provider_scoped();
        }
        self.detail.on_save_success();
        if let Some(toast) = self.detail.success_toast.take() {
            self.success_toast = Some(toast);
        }
        self.pending_toast.take()
    }

    /// `saveConfig` 失败：清掉等待中的新增选中与成功提示（内核已回滚并报错）。
    pub fn on_save_failure(&mut self) {
        self.pending_created_id = None;
        self.pending_toast = None;
        self.detail.on_save_failure();
    }

    pub fn reorder_providers(
        &mut self,
        kernel: &mut ConfigKernel,
        ordered_keys: &[String],
    ) -> bool {
        edit_checked(kernel, |config| {
            Ok(model::reorder_providers(config, ordered_keys))
        })
        .unwrap_or(false)
    }

    pub fn set_enabled(&mut self, kernel: &mut ConfigKernel, key: &str, enabled: bool) -> bool {
        edit_checked(kernel, |config| {
            Ok(model::set_provider_enabled(config, key, enabled))
        })
        .unwrap_or(false)
    }

    pub fn request_delete(&mut self, key: &str) {
        self.delete_provider_id = Some(key.to_owned());
    }

    pub fn cancel_delete(&mut self) {
        self.delete_provider_id = None;
    }

    /// 确认删除（按 id）；返回是否已删除。
    pub fn confirm_delete(&mut self, kernel: &mut ConfigKernel) -> bool {
        let Some(key) = self.delete_provider_id.take() else {
            return false;
        };
        if !kernel.can_edit() {
            return false;
        }
        let mut removed = false;
        kernel.edit_action(|config| {
            removed = model::remove_provider(config, &key);
        });
        if removed && self.selected_id.as_deref() == Some(key.as_str()) {
            self.selected_id = None;
            self.reset_provider_scoped();
        }
        removed
    }

    // -----------------------------------------------------------------------
    // 详情：供应商名称（S2 本地缓冲）
    // -----------------------------------------------------------------------

    pub fn cancel_name(&mut self, config: &AppConfig) {
        let Some(selected) = self.selected_id.as_deref() else {
            return;
        };
        self.name_draft = find_provider(config, selected)
            .and_then(|provider| provider.name.clone())
            .unwrap_or_default();
    }

    /// 提交名称（失焦 / 回车）：空、重复、保留名都恢复原值并返回提示键。
    pub fn commit_name(&mut self, kernel: &mut ConfigKernel) -> Option<TextKey> {
        let selected = self.selected_id.clone()?;
        let trimmed = self.name_draft.trim().to_owned();
        let outcome = {
            let config = kernel.draft()?;
            let provider = find_provider(config, &selected)?;
            let current = provider.name.clone().unwrap_or_default();
            if trimmed.is_empty() || trimmed == current {
                Err(None)
            } else {
                match model::validate_provider_name(&config.providers, &selected, &trimmed) {
                    Ok(name) => Ok(name),
                    Err(key) => Err(Some(key)),
                }
            }
        };
        match outcome {
            Ok(name) => {
                kernel.edit_action(|config| {
                    model::set_provider_name(config, &selected, &name);
                });
                self.name_draft = name;
                None
            }
            Err(toast) => {
                if let Some(config) = kernel.draft() {
                    self.cancel_name(config);
                }
                toast
            }
        }
    }

    // -----------------------------------------------------------------------
    // 端点地址编辑
    // -----------------------------------------------------------------------

    pub fn is_editing_endpoint(&self, provider_id: &str, target: EndpointTarget) -> bool {
        self.editing_endpoint
            .as_ref()
            .is_some_and(|edit| edit.provider_id == provider_id && edit.target == target)
    }

    pub fn start_endpoint_edit(
        &mut self,
        provider_id: &str,
        target: EndpointTarget,
        value: String,
    ) {
        self.endpoint_owner_id = Some(provider_id.to_owned());
        self.editing_endpoint = Some(EndpointEdit {
            provider_id: provider_id.to_owned(),
            target,
            draft: value,
        });
    }

    pub fn cancel_endpoint_edit(&mut self) {
        self.editing_endpoint = None;
    }

    /// 提交端点地址编辑：空地址摘键 / 删除；错误保持编辑态并返回提示键。
    pub fn commit_endpoint_edit(&mut self, kernel: &mut ConfigKernel) -> Option<TextKey> {
        let edit = self.editing_endpoint.clone()?;
        let value = edit.draft.trim().to_owned();
        let Some(config) = kernel.draft().cloned() else {
            self.cancel_endpoint_edit();
            return None;
        };
        let Some(provider) = find_provider(&config, &edit.provider_id).cloned() else {
            self.cancel_endpoint_edit();
            return None;
        };
        match edit.target {
            EndpointTarget::Default => {
                let Some(wire) = to_provider_protocol(provider.type_str()) else {
                    self.cancel_endpoint_edit();
                    return None;
                };
                let mode = effective_url_mode(&provider, wire, true);
                if let Some(error) = provider_endpoint_url_error(&value, wire, mode) {
                    return Some(url_error_key(&error));
                }
                let current = provider.api_base_url.clone().unwrap_or_default();
                if value != current {
                    let result = edit_checked(kernel, |config| {
                        model::set_provider_base_url(config, &edit.provider_id, &value)
                    });
                    match result {
                        Ok(true) => {
                            self.invalidate_detections();
                            self.clear_wire_detection(wire);
                        }
                        Ok(false) => {}
                        Err(key) => return Some(key),
                    }
                }
                self.cancel_endpoint_edit();
                None
            }
            EndpointTarget::Wire(wire) => {
                let current = provider
                    .endpoints
                    .as_ref()
                    .and_then(|map| map.get(wire.as_str()))
                    .cloned();
                let mode = effective_url_mode(&provider, wire, false);
                if let Some(error) = provider_endpoint_url_error(&value, wire, mode) {
                    return Some(url_error_key(&error));
                }
                if value.is_empty() {
                    if is_configured_provider_endpoint(current.as_ref()) {
                        self.invalidate_detections();
                        self.clear_wire_detection(wire);
                        let pid = edit.provider_id.clone();
                        let _ = edit_checked(kernel, |config| {
                            Ok(model::remove_provider_endpoint(config, &pid, wire))
                        });
                    }
                    self.cancel_endpoint_edit();
                    return None;
                }
                if let Some(current) =
                    current.filter(|endpoint| is_configured_provider_endpoint(Some(endpoint)))
                {
                    let current_url = current
                        .get("api_base_url")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    if value != current_url {
                        self.invalidate_detections();
                        self.clear_wire_detection(wire);
                        let pid = edit.provider_id.clone();
                        match edit_checked(kernel, |config| {
                            model::set_endpoint_api_base_url(config, &pid, wire, &value)
                        }) {
                            Ok(_) => {}
                            Err(key) => return Some(key),
                        }
                    }
                    self.cancel_endpoint_edit();
                    return None;
                }
                // 新端点：Base 归一化；决策端点先弹模型范围（默认全部模型）。
                let base =
                    normalize_provider_endpoint_base_url(&value, wire, ProviderUrlMode::Base);
                if provider_endpoint_descriptor(wire).kind == EndpointKind::Decision {
                    self.model_scope = Some(ModelScopeDialogState {
                        provider_id: edit.provider_id.clone(),
                        wire,
                        selected: Vec::new(),
                        all_models: true,
                        require_selection: true,
                        confirm_all: false,
                        new_api_base_url: Some(base),
                    });
                    self.cancel_endpoint_edit();
                    return None;
                }
                let mut endpoints = endpoint_map(&provider);
                endpoints.insert(
                    wire.as_str().to_owned(),
                    json!({"api_base_url": base, "urlMode": "base"}),
                );
                self.invalidate_detections();
                self.clear_wire_detection(wire);
                let pid = edit.provider_id.clone();
                match edit_checked(kernel, |config| {
                    model::set_provider_endpoints(config, &pid, &endpoints)
                }) {
                    Ok(_) => {}
                    Err(key) => return Some(key),
                }
                self.cancel_endpoint_edit();
                None
            }
        }
    }

    // -----------------------------------------------------------------------
    // 端点 URL 模式、设为默认、模型范围、删除端点
    // -----------------------------------------------------------------------

    /// 切换端点 Base/Full 模式；非法时返回提示键且不写入。
    pub fn toggle_endpoint_mode(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        wire: Wire,
        is_default: bool,
        mode: ProviderUrlMode,
    ) -> Option<TextKey> {
        let result = if is_default {
            edit_checked(kernel, |config| {
                model::set_provider_url_mode(config, provider_id, mode)
            })
        } else {
            edit_checked(kernel, |config| {
                model::set_endpoint_url_mode(config, provider_id, wire, mode)
            })
        };
        match result {
            Ok(true) => {
                self.invalidate_detections();
                if !is_default {
                    self.clear_wire_detection(wire);
                }
                None
            }
            Ok(false) => None,
            Err(key) => Some(key),
        }
    }

    /// 「设为默认」：端点带模型白名单时先弹二次确认，否则直接提升。
    pub fn request_default_endpoint(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        wire: Wire,
    ) -> Option<TextKey> {
        let config = kernel.draft()?.clone();
        let provider = find_provider(&config, provider_id)?.clone();
        let default_wire = to_provider_protocol(provider.type_str());
        let configured = is_configured_provider_endpoint(
            provider
                .endpoints
                .as_ref()
                .and_then(|map| map.get(wire.as_str())),
        );
        if default_wire.is_none() || default_wire == Some(wire) || !configured || !wire.is_chat() {
            return None;
        }
        if let Some(models) = endpoint_models(&provider, wire) {
            self.default_confirm = Some(DefaultConfirm {
                provider_id: provider_id.to_owned(),
                wire,
                model_count: models.len(),
            });
            return None;
        }
        self.confirm_default_for(kernel, provider_id, wire)
    }

    pub fn cancel_default_confirm(&mut self) {
        self.default_confirm = None;
    }

    /// 二次确认「提升后丢弃模型范围」。
    pub fn confirm_default(&mut self, kernel: &mut ConfigKernel) -> Option<TextKey> {
        let confirm = self.default_confirm.take()?;
        self.confirm_default_for(kernel, &confirm.provider_id, confirm.wire)
    }

    fn confirm_default_for(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        wire: Wire,
    ) -> Option<TextKey> {
        let result = edit_checked(kernel, |config| {
            model::set_provider_default_endpoint(config, provider_id, wire)
        });
        match result {
            Ok(true) => {
                self.invalidate_detections();
                self.detections.clear();
                None
            }
            Ok(false) => None,
            Err(key) => Some(key),
        }
    }

    /// 打开已有端点的模型范围弹窗。
    pub fn open_model_scope(
        &mut self,
        provider_id: &str,
        wire: Wire,
        provider: &GatewayProviderConfig,
    ) {
        let models = endpoint_models(provider, wire);
        let require_selection = provider_endpoint_descriptor(wire).kind == EndpointKind::Decision;
        let all_models = models.is_none();
        self.model_scope = Some(ModelScopeDialogState {
            provider_id: provider_id.to_owned(),
            wire,
            selected: models.unwrap_or_default(),
            all_models,
            require_selection,
            confirm_all: false,
            new_api_base_url: None,
        });
    }

    pub fn close_model_scope(&mut self) {
        self.model_scope = None;
    }

    /// 勾选「全部模型」：决策端点需要二次确认（`confirm_all`），不直接勾上。
    pub fn toggle_scope_all(&mut self, next: bool) {
        let Some(scope) = self.model_scope.as_mut() else {
            return;
        };
        if next && scope.require_selection {
            scope.confirm_all = true;
        } else {
            scope.all_models = next;
            scope.confirm_all = false;
        }
    }

    /// 「Confirm all models」：确认使用全部模型并保存。
    pub fn confirm_scope_all(&mut self, kernel: &mut ConfigKernel) -> Option<TextKey> {
        if let Some(scope) = self.model_scope.as_mut() {
            scope.all_models = true;
            scope.confirm_all = false;
        }
        self.apply_model_scope(kernel)
    }

    pub fn toggle_scope_model(&mut self, model: &str, checked: bool) {
        let Some(scope) = self.model_scope.as_mut() else {
            return;
        };
        scope.confirm_all = false;
        if checked {
            if !scope.selected.iter().any(|item| item == model) {
                scope.selected.push(model.to_owned());
            }
        } else {
            scope.selected.retain(|item| item != model);
        }
    }

    /// 保存模型范围（新决策端点同时写入端点）。
    pub fn apply_model_scope(&mut self, kernel: &mut ConfigKernel) -> Option<TextKey> {
        let scope = self.model_scope.clone()?;
        let models = if scope.all_models {
            None
        } else {
            Some(scope.selected.clone())
        };
        if let Some(base_url) = scope.new_api_base_url.clone() {
            let config = kernel.draft()?.clone();
            let provider = find_provider(&config, &scope.provider_id)?.clone();
            let mut endpoints = endpoint_map(&provider);
            let mut endpoint = Map::new();
            endpoint.insert("api_base_url".to_owned(), Value::String(base_url));
            endpoint.insert("urlMode".to_owned(), Value::String("base".to_owned()));
            if let Some(models) = models.as_ref().filter(|items| !items.is_empty()) {
                endpoint.insert(
                    "models".to_owned(),
                    Value::Array(models.iter().map(|m| Value::String(m.clone())).collect()),
                );
            }
            endpoints.insert(scope.wire.as_str().to_owned(), Value::Object(endpoint));
            self.invalidate_detections();
            self.clear_wire_detection(scope.wire);
            let pid = scope.provider_id.clone();
            match edit_checked(kernel, |config| {
                model::set_provider_endpoints(config, &pid, &endpoints)
            }) {
                Ok(_) => {
                    self.model_scope = None;
                    None
                }
                Err(key) => Some(key),
            }
        } else {
            self.invalidate_detections();
            self.clear_wire_detection(scope.wire);
            let pid = scope.provider_id.clone();
            let wire = scope.wire;
            match edit_checked(kernel, |config| {
                model::set_provider_endpoint_models(config, &pid, wire, models.clone())
            }) {
                Ok(true) => {
                    self.model_scope = None;
                    None
                }
                Ok(false) => {
                    self.model_scope = None;
                    None
                }
                Err(key) => Some(key),
            }
        }
    }

    /// 模型范围弹窗里与当前绑定的冲突数（`Endpoint model scope conflicts with bindings`）。
    pub fn scope_conflict_count(
        provider: &GatewayProviderConfig,
        scope: &ModelScopeDialogState,
    ) -> usize {
        if scope.all_models {
            return 0;
        }
        let bindings = if provider_endpoint_descriptor(scope.wire).kind == EndpointKind::Decision {
            provider.decision_model_wires.as_ref()
        } else {
            provider.model_wires.as_ref()
        };
        let Some(map) = bindings.and_then(Value::as_object) else {
            return 0;
        };
        map.iter()
            .filter(|(model, bound)| {
                bound.as_str() == Some(scope.wire.as_str())
                    && !scope.selected.iter().any(|item| item == model.as_str())
            })
            .count()
    }

    pub fn model_scope_can_save(scope: &ModelScopeDialogState) -> bool {
        scope.all_models || !scope.selected.is_empty() || !scope.require_selection
    }

    // -----------------------------------------------------------------------
    // 协议检测（generation 防串 + 按 provider.id/tab 键控）
    // -----------------------------------------------------------------------

    pub fn change_endpoint_tab(&mut self, tab: EndpointTab) {
        if self.endpoint_tab == tab {
            return;
        }
        self.endpoint_tab = tab;
        self.clear_in_flight_detection();
        self.cancel_endpoint_edit();
    }

    pub fn detection_for(&self, wire: Wire) -> Option<&GatewayProviderEndpointDetectionResult> {
        self.detections
            .iter()
            .find(|result| result.wire == wire.as_str())
    }

    pub fn visible_detections(&self) -> Vec<&GatewayProviderEndpointDetectionResult> {
        let kind = match self.endpoint_tab {
            EndpointTab::Chat => EndpointKind::Chat,
            EndpointTab::Decision => EndpointKind::Decision,
        };
        self.detections
            .iter()
            .filter(|result| {
                Wire::parse(&result.wire)
                    .is_some_and(|wire| provider_endpoint_descriptor(wire).kind == kind)
            })
            .collect()
    }

    /// 当前端点 Tab 可见检测结果在 `detections` 里的下标（弹窗应用结果用）。
    pub fn visible_detection_indices(&self) -> Vec<usize> {
        let kind = match self.endpoint_tab {
            EndpointTab::Chat => EndpointKind::Chat,
            EndpointTab::Decision => EndpointKind::Decision,
        };
        self.detections
            .iter()
            .enumerate()
            .filter(|(_, result)| {
                Wire::parse(&result.wire)
                    .is_some_and(|wire| provider_endpoint_descriptor(wire).kind == kind)
            })
            .map(|(index, _)| index)
            .collect()
    }

    fn invalidate_detections(&mut self) {
        self.clear_in_flight_detection();
    }

    fn clear_wire_detection(&mut self, wire: Wire) {
        self.detections
            .retain(|result| result.wire != wire.as_str());
    }

    pub fn current_detection_seq(&self) -> u64 {
        self.detection_seq
    }

    /// 点击检测：校验前置条件并生成本次 RPC 载荷；通过时登记 generation。
    /// `only` 用于决策端点行菜单的「Detect decision endpoints」单端点检测。
    pub fn start_detection(
        &mut self,
        kernel: &ConfigKernel,
        selected_id: &str,
        only: Option<Wire>,
    ) -> Result<Option<DetectRequest>, TextKey> {
        let Some(config) = kernel.draft() else {
            return Ok(None);
        };
        let Some(provider) = find_provider(config, selected_id) else {
            return Ok(None);
        };
        let tab = self.endpoint_tab;
        let api_key = provider_probe_api_key(Some(provider));
        if api_key.trim().is_empty() {
            return Err(TextKey::AddAtLeastOneAPIKeyBeforeDetectingProtocols);
        }
        let base_url = provider.api_base_url.clone().unwrap_or_default();
        if tab == EndpointTab::Chat && base_url.trim().is_empty() {
            return Err(TextKey::FillInTheDefaultEndpointAddressBeforeDetectingProtocols);
        }
        if tab == EndpointTab::Chat && provider.models_slice().is_empty() {
            return Err(TextKey::AddAtLeastOneModelBeforeDetectingProtocols);
        }
        let decision_wires: Vec<Wire> = decision_wire_order()
            .into_iter()
            .filter(|wire| {
                only.is_none_or(|target| target == *wire)
                    && is_configured_provider_endpoint(
                        provider
                            .endpoints
                            .as_ref()
                            .and_then(|map| map.get(wire.as_str())),
                    )
            })
            .collect();
        if tab == EndpointTab::Decision {
            if decision_wires.is_empty() {
                return Ok(None);
            }
            let missing_probe_model = decision_wires.iter().any(|wire| {
                let endpoint_first =
                    endpoint_models(provider, *wire).and_then(|models| models.first().cloned());
                endpoint_first.is_none() && provider.models_slice().is_empty()
            });
            if missing_probe_model {
                return Err(TextKey::NoProbeModelAvailableForDecisionEndpoint);
            }
        }
        let payload = build_detect_payload(provider, tab, &api_key, &base_url, &decision_wires);
        self.detection_seq = self.detection_seq.wrapping_add(1);
        let seq = self.detection_seq;
        self.detecting = true;
        self.detection_dialog_open = false;
        self.endpoint_owner_id = Some(selected_id.to_owned());
        Ok(Some(DetectRequest {
            provider_id: selected_id.to_owned(),
            seq,
            tab,
            payload,
        }))
    }

    /// 落地检测回包：过期（seq / 供应商 / tab 不匹配）直接丢弃；异常以 Toast 呈现。
    pub fn apply_detection_report(
        &mut self,
        provider_id: &str,
        seq: u64,
        tab: EndpointTab,
        result: Result<Vec<GatewayProviderEndpointDetectionResult>, String>,
    ) {
        if seq != self.detection_seq
            || self.selected_id.as_deref() != Some(provider_id)
            || self.endpoint_tab != tab
        {
            return;
        }
        self.detecting = false;
        match result {
            Ok(results) => {
                self.detections
                    .retain(|existing| !results.iter().any(|result| result.wire == existing.wire));
                self.detections.extend(results);
                self.detection_dialog_open = true;
            }
            Err(message) => {
                self.toast = Some(ToastMessage::Text(message));
            }
        }
    }

    /// 应用检测结果：默认端点 / 附加端点 / 决策端点各自的规则；成功提示挂在
    /// 保存回包之后（`pending_toast`，S5）。
    pub fn apply_detection(&mut self, kernel: &mut ConfigKernel, index: usize) -> Option<TextKey> {
        let result = self.detections.get(index).cloned()?;
        if !result.ok {
            return None;
        }
        let provider_id = self.selected_id.clone()?;
        let wire = Wire::parse(&result.wire)?;
        let descriptor = provider_endpoint_descriptor(wire);
        let result_mode =
            if descriptor.supports_full_url && result.url_mode.as_deref() == Some("full") {
                ProviderUrlMode::Full
            } else {
                ProviderUrlMode::Base
            };
        if let Some(error) = provider_endpoint_url_error(&result.base_url, wire, result_mode) {
            return Some(url_error_key(&error));
        }
        let config = kernel.draft()?.clone();
        let provider = find_provider(&config, &provider_id)?.clone();
        let default_wire = to_provider_protocol(provider.type_str());
        if default_wire == Some(wire) {
            if effective_url_mode(&provider, wire, true) != result_mode {
                return Some(TextKey::DetectionResultURLModeDoesNotMatchTheEndpoint);
            }
            self.invalidate_detections();
            self.clear_wire_detection(wire);
            let base_url = result.base_url.clone();
            match edit_checked(kernel, |config| {
                model::set_provider_base_url(config, &provider_id, &base_url)
            }) {
                Ok(_) => {
                    self.detection_dialog_open = false;
                    self.pending_toast = Some(TextKey::EndpointAppliedAndSaved);
                    None
                }
                Err(key) => Some(key),
            }
        } else {
            let existing = provider
                .endpoints
                .as_ref()
                .and_then(|map| map.get(wire.as_str()))
                .cloned();
            if descriptor.kind == EndpointKind::Decision && existing.is_none() {
                return Some(TextKey::DecisionDetectionOnlyUpdatesConfiguredEndpoints);
            }
            if existing.is_some() && effective_url_mode(&provider, wire, false) != result_mode {
                return Some(TextKey::DetectionResultURLModeDoesNotMatchTheEndpoint);
            }
            let mut endpoint = existing
                .as_ref()
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_else(|| {
                    let mut map = Map::new();
                    map.insert("api_base_url".to_owned(), Value::String(String::new()));
                    map.insert("urlMode".to_owned(), Value::String("base".to_owned()));
                    map
                });
            endpoint.insert(
                "api_base_url".to_owned(),
                Value::String(normalize_provider_endpoint_base_url(
                    &result.base_url,
                    wire,
                    result_mode,
                )),
            );
            endpoint.insert(
                "urlMode".to_owned(),
                Value::String(result_mode.as_str().to_owned()),
            );
            let mut endpoints = endpoint_map(&provider);
            endpoints.insert(wire.as_str().to_owned(), Value::Object(endpoint));
            self.invalidate_detections();
            self.clear_wire_detection(wire);
            match edit_checked(kernel, |config| {
                model::set_provider_endpoints(config, &provider_id, &endpoints)
            }) {
                Ok(_) => {
                    self.detection_dialog_open = false;
                    self.pending_toast = Some(TextKey::EndpointAppliedAndSaved);
                    None
                }
                Err(key) => Some(key),
            }
        }
    }
}

/// 先校验再写入：在草稿副本上跑一遍 mutator，`Ok(true)` 才真正 `edit_action`。
fn edit_checked(
    kernel: &mut ConfigKernel,
    edit: impl Fn(&mut AppConfig) -> Result<bool, TextKey>,
) -> Result<bool, TextKey> {
    let Some(mut probe) = kernel.draft().cloned() else {
        return Ok(false);
    };
    match edit(&mut probe)? {
        false => Ok(false),
        true => {
            let mut applied = false;
            kernel.edit_action(|config| {
                applied = edit(config).unwrap_or(false);
            });
            Ok(applied)
        }
    }
}

fn url_error_key(message: &str) -> TextKey {
    match message {
        "Gemini Interactions Full URL cannot include a fragment." => {
            TextKey::GeminiInteractionsFullURLCannotIncludeAFragment
        }
        "Gemini Interactions Full URL must end with /interactions." => {
            TextKey::GeminiInteractionsFullURLMustEndWithInteractions
        }
        _ => TextKey::EnterAValidURL,
    }
}

fn endpoint_signature(provider: &GatewayProviderConfig) -> String {
    serde_json::to_string(&json!({
        "type": provider.provider_type,
        "baseUrl": provider.api_base_url,
        "urlMode": provider.url_mode,
        "endpoints": provider.endpoints,
    }))
    .unwrap_or_default()
}

fn translate_proxy_text(lang: Lang, text: &str) -> String {
    let key = match text {
        "Do not use proxy" => Some(TextKey::DoNotUseProxy),
        "No proxy preset selected" => Some(TextKey::NoProxyPresetSelected),
        "Direct connection" => Some(TextKey::DirectConnection),
        "Follow global default" => Some(TextKey::FollowGlobalDefault),
        _ => None,
    };
    match key {
        Some(key) => t(lang, key).to_owned(),
        None => text.to_owned(),
    }
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;

fn build_rows(config: &AppConfig, query: &str, lang: Lang) -> Vec<ProviderListEntry> {
    let normalized = query.trim().to_lowercase();
    let translate = |text: &str| translate_proxy_text(lang, text);
    config
        .providers
        .iter()
        .enumerate()
        .filter(|(_, provider)| {
            normalized.is_empty() || provider_matches_query(provider, &normalized)
        })
        .map(|(index, provider)| model::provider_list_entry(provider, index, config, &translate))
        .collect()
}

fn build_detect_payload(
    provider: &GatewayProviderConfig,
    tab: EndpointTab,
    api_key: &str,
    base_url: &str,
    decision_wires: &[Wire],
) -> Value {
    let mut map = Map::new();
    map.insert("apiKey".to_owned(), json!(api_key));
    if let Some(fingerprint) = provider.client_fingerprint.clone() {
        map.insert("clientFingerprint".to_owned(), fingerprint);
    }
    if let Some(headers) = provider.headers.clone() {
        map.insert("headers".to_owned(), headers);
    }
    if let Some(proxy) = proxy_payload_value(provider) {
        map.insert("proxy".to_owned(), proxy);
    }
    map.insert("models".to_owned(), json!(provider.models_slice().to_vec()));
    match tab {
        EndpointTab::Chat => {
            map.insert("baseUrl".to_owned(), json!(base_url));
            map.insert("kind".to_owned(), json!("chat"));
            let mode = to_provider_protocol(provider.type_str())
                .map(|wire| effective_url_mode(provider, wire, true))
                .unwrap_or(ProviderUrlMode::Base);
            map.insert("urlMode".to_owned(), json!(mode.as_str()));
        }
        EndpointTab::Decision => {
            map.insert("kind".to_owned(), json!("decision"));
            let endpoints: Vec<Value> = decision_wires
                .iter()
                .map(|wire| {
                    let endpoint = provider
                        .endpoints
                        .as_ref()
                        .and_then(|map| map.get(wire.as_str()));
                    let endpoint_base = endpoint
                        .and_then(|endpoint| endpoint.get("api_base_url"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let models = endpoint_models(provider, *wire)
                        .unwrap_or_else(|| provider.models_slice().to_vec());
                    json!({
                        "wire": wire.as_str(),
                        "baseUrl": endpoint_base,
                        "urlMode": effective_url_mode(provider, *wire, false).as_str(),
                        "models": models,
                    })
                })
                .collect();
            map.insert("endpoints".to_owned(), Value::Array(endpoints));
        }
    }
    Value::Object(map)
}

fn proxy_payload_value(provider: &GatewayProviderConfig) -> Option<Value> {
    let raw = provider.proxy.clone()?;
    let override_ =
        serde_json::from_value::<wr_viewmodel::dto::config::ProviderProxyOverride>(raw).ok()?;
    let payload = probe_proxy_payload(Some(&override_))?;
    serde_json::to_value(payload).ok()
}
