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
use crate::features::providers::detail::ProviderDetailState;
use crate::features::providers::model::{
    self, ProviderListEntry, effective_url_mode, endpoint_map, endpoint_models, find_provider,
    provider_keys,
};
use crate::ui::i18n::{Lang, TextKey, t};

mod detection;
mod endpoint_edit;
mod list_ops;
mod model_scope;
#[cfg(test)]
mod tests;

pub use detection::DetectRequest;
pub use endpoint_edit::{DefaultConfirm, EndpointEdit, EndpointTab, EndpointTarget};
pub use model_scope::ModelScopeDialogState;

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

fn endpoint_signature(provider: &GatewayProviderConfig) -> String {
    serde_json::to_string(&json!({
        "type": provider.provider_type,
        "baseUrl": provider.api_base_url,
        "urlMode": provider.url_mode,
        "endpoints": provider.endpoints,
    }))
    .unwrap_or_default()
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
}
