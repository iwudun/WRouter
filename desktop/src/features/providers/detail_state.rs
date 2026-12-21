//! 供应商详情 P7 区块的状态机（方案 §11）：模型列表与表单、连通性检测、
//! 获取模型、密钥池与凭据统计、冷却清除、测速弹窗与高级设置。
//!
//! - 所有异步目标一份状态（loading / 成功 / 失败 / 耗时）加 seq：切换供应商或
//!   快速重复触发时旧回包按 seq 丢弃（S6）；
//! - 保存类操作的成功提示与弹窗关闭推迟到 `saveConfig` 回包（S5），失败保留现场；
//! - 全部按 `provider.id` 键控的状态在切换供应商时重置，检测徽标记录跨切换保留；
//! - 纯配置变更在 `model_ops` / `credential_ops` / `advanced_ops`，本模块只管
//!   界面状态与流程。

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;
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

use crate::features::config::ConfigKernel;
use crate::features::providers::model::{self, find_provider};
use crate::features::providers::model_ops::{self, ModelCheckRecord, ModelFields, PriceField};
use crate::features::providers::state::ToastMessage;
use crate::features::providers::{ProvidersAction, advanced_ops, credential_ops};
use crate::ui::components::headers_editor::HeaderRow;
use crate::ui::feedback::CopiedFeedback;
use crate::ui::i18n::{Lang, TextKey, t};

/// 测速总超时（秒）；与后端 `speedtest.rs` 默认值一致。
pub const SPEED_TEST_TIMEOUT_SECS: u32 = 10;

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as f64)
        .unwrap_or(0.0)
}

/// 权重显示文本（整数不带小数点；行内权重按钮与初始草稿共用）。
pub fn format_weight(value: f64) -> String {
    number_text(value)
}

/// 数字按 JS `String(number)` 口径转文本（整数不带小数点）。
fn number_text(value: f64) -> String {
    if !value.is_finite() {
        return String::new();
    }
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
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

// ---------------------------------------------------------------------------
// 模型表单
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingTab {
    Chat,
    Decision,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PriceCurrency {
    Cny,
    Usd,
}

impl PriceCurrency {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cny => "CNY",
            Self::Usd => "USD",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PriceTierDraft {
    pub above_tokens: String,
    pub input: String,
    pub output: String,
    pub cache_read: String,
    pub cache_write: String,
}

impl PriceTierDraft {
    fn empty() -> Self {
        Self {
            above_tokens: String::new(),
            input: String::new(),
            output: String::new(),
            cache_read: String::new(),
            cache_write: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModelFormMode {
    Add,
    Edit { original: String },
}

/// 新建一个空的分档草稿（`model_form` 视图的「添加分档」按钮用）。
pub fn empty_price_tier() -> PriceTierDraft {
    PriceTierDraft::empty()
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelFormState {
    pub provider_id: String,
    pub mode: ModelFormMode,
    pub name: String,
    pub context_window: String,
    pub max_output_tokens: String,
    pub input_types: Vec<String>,
    pub output_types: Vec<String>,
    pub capabilities: Vec<String>,
    pub api_format: Option<Wire>,
    pub decision_api_format: Option<Wire>,
    pub binding_tab: BindingTab,
    pub chat_wires: Vec<Wire>,
    pub decision_wires: Vec<Wire>,
    pub touch_chat_binding: bool,
    pub touch_decision_binding: bool,
    pub price_currency: PriceCurrency,
    pub price_input: String,
    pub price_output: String,
    pub price_cache_read: String,
    pub price_cache_write: String,
    pub price_tiers: Vec<PriceTierDraft>,
    pub price_tiers_open: bool,
}

/// 模型表单即时校验结果（按钮禁用与就地提示共用）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelFormValidation {
    pub duplicate_name: bool,
    pub output_types_empty: bool,
    pub price_invalid: bool,
    pub can_confirm: bool,
}

impl ModelFormState {
    pub fn original(&self) -> Option<&str> {
        match &self.mode {
            ModelFormMode::Add => None,
            ModelFormMode::Edit { original } => Some(original.as_str()),
        }
    }

    pub fn is_edit(&self) -> bool {
        matches!(self.mode, ModelFormMode::Edit { .. })
    }

    fn parse_price(&self) -> (Option<Value>, bool, bool) {
        let parse = model_ops::parse_price_field;
        let input = parse(&self.price_input);
        let output = parse(&self.price_output);
        let cache_read = parse(&self.price_cache_read);
        let cache_write = parse(&self.price_cache_write);
        let fields_invalid = [input, output, cache_read, cache_write]
            .iter()
            .any(|field| matches!(field, PriceField::Invalid));
        let mut previous = 0.0_f64;
        let mut tiers_valid = true;
        let mut tiers_out: Vec<Value> = Vec::new();
        for tier in &self.price_tiers {
            let above = parse(&tier.above_tokens);
            let t_input = parse(&tier.input);
            let t_output = parse(&tier.output);
            let t_cache_read = parse(&tier.cache_read);
            let t_cache_write = parse(&tier.cache_write);
            let threshold = match above {
                PriceField::Valid(value) if value > 0.0 && value > previous => Some(value),
                _ => None,
            };
            let covers_any = [t_input, t_output, t_cache_read, t_cache_write]
                .iter()
                .any(|field| !matches!(field, PriceField::Empty));
            let tier_fields_valid = [t_input, t_output, t_cache_read, t_cache_write]
                .iter()
                .all(|field| !matches!(field, PriceField::Invalid));
            let Some(threshold) = threshold else {
                tiers_valid = false;
                continue;
            };
            if !covers_any || !tier_fields_valid {
                tiers_valid = false;
                continue;
            }
            previous = threshold;
            let mut object = serde_json::Map::new();
            object.insert("aboveTokens".to_owned(), model_ops::json_number(threshold));
            if let PriceField::Valid(value) = t_input {
                object.insert("inputPerMillion".to_owned(), model_ops::json_number(value));
            }
            if let PriceField::Valid(value) = t_output {
                object.insert("outputPerMillion".to_owned(), model_ops::json_number(value));
            }
            if let PriceField::Valid(value) = t_cache_read {
                object.insert(
                    "cacheReadPerMillion".to_owned(),
                    model_ops::json_number(value),
                );
            }
            if let PriceField::Valid(value) = t_cache_write {
                object.insert(
                    "cacheWritePerMillion".to_owned(),
                    model_ops::json_number(value),
                );
            }
            tiers_out.push(Value::Object(object));
        }
        let price_complete =
            matches!(input, PriceField::Valid(_)) && matches!(output, PriceField::Valid(_));
        let price_valid = !fields_invalid && tiers_valid;
        let price_dirty = !self.price_input.trim().is_empty()
            || !self.price_output.trim().is_empty()
            || self.price_tiers.iter().any(|tier| {
                [
                    &tier.above_tokens,
                    &tier.input,
                    &tier.output,
                    &tier.cache_read,
                    &tier.cache_write,
                ]
                .iter()
                .any(|field| !field.trim().is_empty())
            });
        let price_invalid = price_dirty && (!price_valid || !price_complete);
        let price = if price_valid && price_complete {
            let mut object = serde_json::Map::new();
            object.insert(
                "currency".to_owned(),
                Value::String(self.price_currency.as_str().to_owned()),
            );
            if let PriceField::Valid(value) = input {
                object.insert("inputPerMillion".to_owned(), model_ops::json_number(value));
            }
            if let PriceField::Valid(value) = output {
                object.insert("outputPerMillion".to_owned(), model_ops::json_number(value));
            }
            if let PriceField::Valid(value) = cache_read {
                object.insert(
                    "cacheReadPerMillion".to_owned(),
                    model_ops::json_number(value),
                );
            }
            if let PriceField::Valid(value) = cache_write {
                object.insert(
                    "cacheWritePerMillion".to_owned(),
                    model_ops::json_number(value),
                );
            }
            if !tiers_out.is_empty() {
                object.insert("tiers".to_owned(), Value::Array(tiers_out.clone()));
            }
            Some(Value::Object(object))
        } else {
            None
        };
        (price, price_invalid, price_dirty)
    }

    pub fn validate(&self, provider: &GatewayProviderConfig) -> ModelFormValidation {
        let trimmed = self.name.trim();
        let duplicate_name = !trimmed.is_empty()
            && model_ops::model_name_taken(provider.models_slice(), trimmed, self.original());
        let output_types_empty = self.output_types.is_empty();
        let (_, price_invalid, _) = self.parse_price();
        let can_confirm =
            !price_invalid && !output_types_empty && !trimmed.is_empty() && !duplicate_name;
        ModelFormValidation {
            duplicate_name,
            output_types_empty,
            price_invalid,
            can_confirm,
        }
    }

    pub fn fields(&self) -> ModelFields {
        let (price, _, _) = self.parse_price();
        let context_window = self
            .context_window
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite() && *value > 0.0);
        let max_output_tokens = self
            .max_output_tokens
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite() && *value > 0.0);
        ModelFields {
            name: self.name.trim().to_owned(),
            context_window,
            max_output_tokens,
            input_types: self.input_types.clone(),
            output_types: self.output_types.clone(),
            capabilities: self.capabilities.clone(),
            api_format: self.api_format,
            decision_api_format: self.decision_api_format,
            touch_chat_binding: self.touch_chat_binding,
            touch_decision_binding: self.touch_decision_binding,
            price,
        }
    }

    pub fn toggle_input_type(&mut self, value: &str, checked: bool) {
        if value == "text" {
            if !self.input_types.iter().any(|item| item == "text") {
                self.input_types.insert(0, "text".to_owned());
            }
            return;
        }
        if checked {
            if !self.input_types.iter().any(|item| item == value) {
                self.input_types.push(value.to_owned());
            }
        } else {
            self.input_types.retain(|item| item != value);
        }
        // 文本恒选（锁定项）。
        if !self.input_types.iter().any(|item| item == "text") {
            self.input_types.insert(0, "text".to_owned());
        }
    }

    pub fn toggle_output_type(&mut self, value: &str, checked: bool) {
        if checked {
            if !self.output_types.iter().any(|item| item == value) {
                self.output_types.push(value.to_owned());
            }
        } else {
            self.output_types.retain(|item| item != value);
        }
    }

    pub fn toggle_capability(&mut self, value: &str, checked: bool) {
        if checked {
            if !self.capabilities.iter().any(|item| item == value) {
                self.capabilities.push(value.to_owned());
            }
        } else {
            self.capabilities.retain(|item| item != value);
        }
    }

    /// 切币种即换数值（避免「9 元」误存成 9 美元）。
    pub fn switch_currency(&mut self, next: PriceCurrency, rate: f64) {
        if next == self.price_currency {
            return;
        }
        let from = self.price_currency.as_str();
        let to = next.as_str();
        self.price_currency = next;
        self.price_input = model_ops::convert_price_text(&self.price_input, from, to, rate);
        self.price_output = model_ops::convert_price_text(&self.price_output, from, to, rate);
        self.price_cache_read =
            model_ops::convert_price_text(&self.price_cache_read, from, to, rate);
        self.price_cache_write =
            model_ops::convert_price_text(&self.price_cache_write, from, to, rate);
        for tier in &mut self.price_tiers {
            tier.input = model_ops::convert_price_text(&tier.input, from, to, rate);
            tier.output = model_ops::convert_price_text(&tier.output, from, to, rate);
            tier.cache_read = model_ops::convert_price_text(&tier.cache_read, from, to, rate);
            tier.cache_write = model_ops::convert_price_text(&tier.cache_write, from, to, rate);
        }
    }

    pub fn add_tier(&mut self) {
        if self.price_tiers.len() < 4 {
            self.price_tiers.push(PriceTierDraft::empty());
        }
    }

    pub fn remove_tier(&mut self, index: usize) {
        if index < self.price_tiers.len() {
            self.price_tiers.remove(index);
        }
    }
}

// ---------------------------------------------------------------------------
// 获取模型
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum ModelsFetchStatus {
    Loading,
    Loaded(Vec<String>),
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelsFetchState {
    pub provider_id: String,
    pub status: ModelsFetchStatus,
    pub search: String,
    pub selected: Vec<String>,
}

// ---------------------------------------------------------------------------
// 连通性检测
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum ConnectivityOutcome {
    Report(Box<GatewayProviderConnectivityCheckReport>),
    Error(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConnectivityDialogState {
    pub provider_id: String,
    pub provider_name: Option<String>,
    pub outcome: ConnectivityOutcome,
}

// ---------------------------------------------------------------------------
// 密钥池
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InlineKeyField {
    Label,
    ApiKey,
    Weight,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InlineKeyEdit {
    pub account_id: String,
    pub field: InlineKeyField,
    pub draft: String,
    pub revealed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AddKeyState {
    pub provider_id: String,
    pub label: String,
    pub api_key: String,
    pub weight: String,
    pub revealed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddKeyValidation {
    pub duplicate_label: bool,
    pub missing_key: bool,
    pub weight_invalid: bool,
    pub can_save: bool,
}

// ---------------------------------------------------------------------------
// 测速
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct SpeedEntry {
    pub id: u64,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpeedTestState {
    pub provider_id: String,
    pub entries: Vec<SpeedEntry>,
    pub custom_url: String,
    pub add_error: Option<TextKey>,
    pub results: HashMap<String, GatewayEndpointSpeedTestResult>,
    pub selected: String,
    pub testing: bool,
    pub last_error: Option<String>,
    pub auto_select: bool,
}

fn normalize_speed_url(url: &str) -> String {
    url.trim().trim_end_matches('/').to_owned()
}

/// 测速地址校验结论（旧 `handleAdd` 三条错误）。
fn validate_speed_url(candidate: &str, entries: &[SpeedEntry]) -> Result<String, TextKey> {
    let trimmed = candidate.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return Err(TextKey::EnterAValidURL19e5f5);
    }
    let lower = trimmed.to_ascii_lowercase();
    let rest = if let Some(rest) = lower.strip_prefix("http://") {
        rest
    } else if let Some(rest) = lower.strip_prefix("https://") {
        rest
    } else if trimmed.contains("://") {
        return Err(TextKey::OnlyHttpAndHttpsURLsAreSupported);
    } else {
        return Err(TextKey::EnterAValidURL19e5f5);
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() {
        return Err(TextKey::EnterAValidURL19e5f5);
    }
    let sanitized = normalize_speed_url(trimmed);
    if entries.iter().any(|entry| entry.url == sanitized) {
        return Err(TextKey::URLAlreadyAdded);
    }
    Ok(sanitized)
}

// ---------------------------------------------------------------------------
// 高级设置行
// ---------------------------------------------------------------------------

fn headers_signature(headers: Option<&Value>) -> String {
    let mut rows = advanced_ops::headers_rows(headers);
    rows.sort_by(|left, right| {
        left.0
            .to_ascii_lowercase()
            .cmp(&right.0.to_ascii_lowercase())
    });
    serde_json::to_string(&rows).unwrap_or_default()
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
    stats_force_refresh: bool,
    pub inline_key_edit: Option<InlineKeyEdit>,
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
        self.stats_force_refresh = false;
        self.inline_key_edit = None;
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
            let base = t(lang, TextKey::Key68a7b2).to_owned();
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
    // 模型列表与连通性检测
    // -----------------------------------------------------------------------

    pub fn enter_check_mode(&mut self, provider: &GatewayProviderConfig) {
        self.check_selection = provider.models_slice().to_vec();
        self.check_mode = true;
        self.connectivity_dialog = None;
    }

    pub fn exit_check_mode(&mut self) {
        self.check_mode = false;
        self.check_selection.clear();
    }

    pub fn toggle_check_model(&mut self, model: &str) {
        if let Some(position) = self.check_selection.iter().position(|item| item == model) {
            self.check_selection.remove(position);
        } else {
            self.check_selection.push(model.to_owned());
        }
    }

    pub fn is_check_selected(&self, model: &str) -> bool {
        self.check_selection.iter().any(|item| item == model)
    }

    /// 开始连通性检测：校验前置并生成 RPC 载荷；`busy` 或未选中任何模型时不发起。
    pub fn start_check(
        &mut self,
        provider_id: &str,
        provider: &GatewayProviderConfig,
    ) -> Result<Option<ProvidersAction>, TextKey> {
        if self.check_busy || self.check_selection.is_empty() {
            return Ok(None);
        }
        let Some(payload) = model_ops::build_connectivity_payload(provider, &self.check_selection)
        else {
            return Ok(None);
        };
        self.check_seq = self.check_seq.wrapping_add(1);
        self.check_busy = true;
        Ok(Some(ProvidersAction::CheckConnectivity {
            provider_id: provider_id.to_owned(),
            seq: self.check_seq,
            payload,
        }))
    }

    /// 落地连通性检测回包：过期（seq 不匹配）丢弃；异常以错误弹窗呈现（S6）。
    pub fn apply_connectivity_result(
        &mut self,
        provider_id: &str,
        seq: u64,
        provider_name: Option<String>,
        result: Result<GatewayProviderConnectivityCheckReport, String>,
    ) {
        if seq != self.check_seq {
            return;
        }
        self.check_busy = false;
        self.check_mode = false;
        self.check_selection.clear();
        match result {
            Ok(report) => {
                let checked_at = now_ms();
                let records = model_ops::model_check_records_from_report(&report, checked_at);
                let entry = self
                    .check_records
                    .entry(provider_id.to_owned())
                    .or_default();
                for (model, record) in records {
                    entry.insert(model, record);
                }
                self.connectivity_dialog = Some(ConnectivityDialogState {
                    provider_id: provider_id.to_owned(),
                    provider_name,
                    outcome: ConnectivityOutcome::Report(Box::new(report)),
                });
            }
            Err(message) => {
                self.connectivity_dialog = Some(ConnectivityDialogState {
                    provider_id: provider_id.to_owned(),
                    provider_name,
                    outcome: ConnectivityOutcome::Error(message),
                });
            }
        }
    }

    pub fn close_connectivity_dialog(&mut self) {
        self.connectivity_dialog = None;
    }

    pub fn check_record(&self, provider_id: &str, model: &str) -> Option<&ModelCheckRecord> {
        self.check_records
            .get(provider_id)
            .and_then(|records| records.get(model))
    }

    // -----------------------------------------------------------------------
    // 模型表单
    // -----------------------------------------------------------------------

    pub fn open_add_model(&mut self, provider_id: &str, provider: &GatewayProviderConfig) {
        let (chat_wires, decision_wires) = model_ops::binding_wire_options(provider);
        self.model_form = Some(ModelFormState {
            provider_id: provider_id.to_owned(),
            mode: ModelFormMode::Add,
            name: String::new(),
            context_window: "1000000".to_owned(),
            max_output_tokens: "128000".to_owned(),
            input_types: vec!["text".to_owned()],
            output_types: vec!["text".to_owned()],
            capabilities: Vec::new(),
            api_format: None,
            decision_api_format: None,
            binding_tab: BindingTab::Chat,
            touch_chat_binding: !chat_wires.is_empty(),
            touch_decision_binding: !decision_wires.is_empty(),
            chat_wires,
            decision_wires,
            price_currency: PriceCurrency::Cny,
            price_input: String::new(),
            price_output: String::new(),
            price_cache_read: String::new(),
            price_cache_write: String::new(),
            price_tiers: Vec::new(),
            price_tiers_open: false,
        });
    }

    pub fn open_edit_model(
        &mut self,
        provider_id: &str,
        provider: &GatewayProviderConfig,
        model: &str,
    ) {
        let (chat_wires, decision_wires) = model_ops::binding_wire_options(provider);
        let (api_format, decision_api_format) = model_ops::model_initial_bindings(provider, model);
        let price = model_ops::model_initial_price(provider, model);
        let price_map = price.as_ref().and_then(Value::as_object);
        let currency = match price_map
            .and_then(|map| map.get("currency"))
            .and_then(Value::as_str)
        {
            Some("USD") => PriceCurrency::Usd,
            _ => PriceCurrency::Cny,
        };
        let tiers: Vec<PriceTierDraft> = price_map
            .and_then(|map| map.get("tiers"))
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_object)
                    .map(|tier| PriceTierDraft {
                        above_tokens: value_number_text(tier.get("aboveTokens")),
                        input: value_number_text(tier.get("inputPerMillion")),
                        output: value_number_text(tier.get("outputPerMillion")),
                        cache_read: value_number_text(tier.get("cacheReadPerMillion")),
                        cache_write: value_number_text(tier.get("cacheWritePerMillion")),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let context_window = provider
            .model_context_window
            .as_ref()
            .and_then(|value| value.get(model))
            .map(|value| value_number_text(Some(value)))
            .unwrap_or_default();
        let max_output_tokens = provider
            .model_max_output_tokens
            .as_ref()
            .and_then(|value| value.get(model))
            .map(|value| value_number_text(Some(value)))
            .unwrap_or_default();
        self.model_form = Some(ModelFormState {
            provider_id: provider_id.to_owned(),
            mode: ModelFormMode::Edit {
                original: model.to_owned(),
            },
            name: model.to_owned(),
            context_window,
            max_output_tokens,
            input_types: model_ops::model_initial_input_types(provider, model),
            output_types: model_ops::model_initial_output_types(provider, model),
            capabilities: model_ops::model_initial_capabilities(provider, model),
            api_format,
            decision_api_format,
            binding_tab: BindingTab::Chat,
            touch_chat_binding: !chat_wires.is_empty() || api_format.is_some(),
            touch_decision_binding: !decision_wires.is_empty() || decision_api_format.is_some(),
            chat_wires,
            decision_wires,
            price_currency: currency,
            price_input: value_number_text(price_map.and_then(|map| map.get("inputPerMillion"))),
            price_output: value_number_text(price_map.and_then(|map| map.get("outputPerMillion"))),
            price_cache_read: value_number_text(
                price_map.and_then(|map| map.get("cacheReadPerMillion")),
            ),
            price_cache_write: value_number_text(
                price_map.and_then(|map| map.get("cacheWritePerMillion")),
            ),
            price_tiers_open: !tiers.is_empty(),
            price_tiers: tiers,
        });
    }

    pub fn close_model_form(&mut self) {
        self.model_form = None;
    }

    pub fn model_form_validation(
        &self,
        provider: &GatewayProviderConfig,
    ) -> Option<ModelFormValidation> {
        self.model_form.as_ref().map(|form| form.validate(provider))
    }

    /// 提交模型表单：成功时等保存回包再关弹窗（S5）；校验失败返回错误文案键。
    pub fn confirm_model_form(&mut self, kernel: &mut ConfigKernel, lang: Lang) -> Option<TextKey> {
        let form = self.model_form.clone()?;
        let validation = {
            let config = kernel.draft()?;
            let provider = find_provider(config, &form.provider_id)?;
            form.validate(provider)
        };
        if !validation.can_confirm {
            return validation
                .duplicate_name
                .then_some(TextKey::ModelNameAlreadyExists);
        }
        let fields = form.fields();
        let mut changed = false;
        kernel.edit_action(|config| {
            changed = match &form.mode {
                ModelFormMode::Add => model_ops::add_model(config, &form.provider_id, &fields),
                ModelFormMode::Edit { original } => {
                    model_ops::update_model(config, &form.provider_id, original, &fields)
                }
            };
        });
        if !changed {
            return Some(TextKey::ModelNameAlreadyExists);
        }
        self.pending_close = Some(PendingClose::ModelForm);
        if matches!(form.mode, ModelFormMode::Add) {
            self.pending_success_toast = Some(ToastMessage::Text(format!(
                "{} {}",
                t(lang, TextKey::Added),
                fields.name
            )));
        }
        None
    }

    /// 删除模型（直接保存，无确认）；成功提示挂在保存回包之后（S5）。
    pub fn remove_model(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        provider_name: Option<&str>,
        model: &str,
        lang: Lang,
    ) -> bool {
        let Some(mut probe) = kernel.draft().cloned() else {
            return false;
        };
        if !model_ops::remove_model(&mut probe, provider_id, model) {
            return false;
        }
        kernel.edit_action(|config| {
            model_ops::remove_model(config, provider_id, model);
        });
        let full = match provider_name.filter(|name| !name.trim().is_empty()) {
            Some(name) => format!("{name}/{model}"),
            None => model.to_owned(),
        };
        self.pending_success_toast = Some(ToastMessage::Text(format!(
            "{} {full}",
            t(lang, TextKey::Removed)
        )));
        true
    }

    // -----------------------------------------------------------------------
    // 获取模型
    // -----------------------------------------------------------------------

    pub fn open_models_fetch(
        &mut self,
        provider_id: &str,
        provider: &GatewayProviderConfig,
    ) -> Option<ProvidersAction> {
        self.models_fetch_seq = self.models_fetch_seq.wrapping_add(1);
        self.models_fetch = Some(ModelsFetchState {
            provider_id: provider_id.to_owned(),
            status: ModelsFetchStatus::Loading,
            search: String::new(),
            selected: Vec::new(),
        });
        Some(ProvidersAction::FetchProviderModels {
            provider_id: provider_id.to_owned(),
            seq: self.models_fetch_seq,
            payload: provider_models_fetch_payload(provider),
        })
    }

    pub fn retry_models_fetch(
        &mut self,
        provider_id: &str,
        provider: &GatewayProviderConfig,
    ) -> Option<ProvidersAction> {
        let dialog = self.models_fetch.as_mut()?;
        if dialog.provider_id != provider_id {
            return None;
        }
        dialog.status = ModelsFetchStatus::Loading;
        self.models_fetch_seq = self.models_fetch_seq.wrapping_add(1);
        Some(ProvidersAction::FetchProviderModels {
            provider_id: provider_id.to_owned(),
            seq: self.models_fetch_seq,
            payload: provider_models_fetch_payload(provider),
        })
    }

    /// 落地获取模型回包：过期（seq / 供应商不匹配）丢弃；`ok=false` 视为失败。
    pub fn apply_models_fetch_result(
        &mut self,
        provider_id: &str,
        seq: u64,
        result: Result<GatewayProviderModelsFetchResult, String>,
    ) {
        if seq != self.models_fetch_seq {
            return;
        }
        let Some(dialog) = self.models_fetch.as_mut() else {
            return;
        };
        if dialog.provider_id != provider_id {
            return;
        }
        dialog.status = match result {
            Ok(fetched) if fetched.ok => ModelsFetchStatus::Loaded(fetched.models),
            Ok(fetched) => ModelsFetchStatus::Failed(
                fetched
                    .message
                    .filter(|message| !message.trim().is_empty())
                    .unwrap_or_else(|| "Failed to fetch models.".to_owned()),
            ),
            Err(message) => ModelsFetchStatus::Failed(message),
        };
    }

    pub fn close_models_fetch(&mut self) {
        self.models_fetch = None;
        self.models_fetch_seq = self.models_fetch_seq.wrapping_add(1);
    }

    pub fn toggle_fetch_model(&mut self, model: &str) {
        let Some(dialog) = self.models_fetch.as_mut() else {
            return;
        };
        if let Some(position) = dialog.selected.iter().position(|item| item == model) {
            dialog.selected.remove(position);
        } else {
            dialog.selected.push(model.to_owned());
        }
    }

    pub fn select_all_fetch_models(&mut self, existing: &[String]) {
        let Some(dialog) = self.models_fetch.as_mut() else {
            return;
        };
        if let ModelsFetchStatus::Loaded(models) = &dialog.status {
            dialog.selected = models
                .iter()
                .filter(|model| !existing.contains(model))
                .cloned()
                .collect();
        }
    }

    pub fn clear_fetch_selection(&mut self) {
        if let Some(dialog) = self.models_fetch.as_mut() {
            dialog.selected.clear();
        }
    }

    /// 确认批量添加（只写模型名，不写虚构元数据 L8）；成功提示与关闭等保存回包（S5）。
    pub fn confirm_models_fetch(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        lang: Lang,
    ) -> bool {
        let Some(dialog) = self.models_fetch.clone() else {
            return false;
        };
        if dialog.provider_id != provider_id || dialog.selected.is_empty() {
            return false;
        }
        let Some(mut probe) = kernel.draft().cloned() else {
            return false;
        };
        if !model_ops::add_models(&mut probe, provider_id, &dialog.selected) {
            return false;
        }
        kernel.edit_action(|config| {
            model_ops::add_models(config, provider_id, &dialog.selected);
        });
        self.pending_close = Some(PendingClose::ModelsFetch);
        self.pending_success_toast = Some(ToastMessage::Text(format!(
            "{} {}",
            t(lang, TextKey::Added),
            dialog.selected.len()
        )));
        true
    }

    // -----------------------------------------------------------------------
    // 密钥池
    // -----------------------------------------------------------------------

    fn ensure_stats(&mut self, provider_id: &str, account_count: usize) -> Option<ProvidersAction> {
        if account_count == 0 {
            self.stats_provider_id = None;
            self.stats_account_count = 0;
            self.stats.clear();
            self.stats_loading = false;
            self.stats_error = None;
            self.stats_force_refresh = false;
            return None;
        }
        let provider_changed = self.stats_provider_id.as_deref() != Some(provider_id);
        if !provider_changed
            && self.stats_account_count == account_count
            && !self.stats_force_refresh
        {
            return None;
        }
        if provider_changed {
            self.stats.clear();
            self.stats_error = None;
        }
        self.stats_provider_id = Some(provider_id.to_owned());
        self.stats_account_count = account_count;
        self.stats_force_refresh = false;
        self.stats_loading = true;
        self.stats_seq = self.stats_seq.wrapping_add(1);
        Some(ProvidersAction::FetchCredentialStats {
            provider_id: provider_id.to_owned(),
            seq: self.stats_seq,
        })
    }

    /// 手动刷新凭据统计（按钮点击）。
    pub fn refresh_stats(&mut self, provider_id: &str) -> Option<ProvidersAction> {
        if self.stats_provider_id.as_deref() != Some(provider_id) {
            self.stats_provider_id = Some(provider_id.to_owned());
        }
        self.stats_error = None;
        self.stats_loading = true;
        self.stats_seq = self.stats_seq.wrapping_add(1);
        Some(ProvidersAction::FetchCredentialStats {
            provider_id: provider_id.to_owned(),
            seq: self.stats_seq,
        })
    }

    /// 落地凭据统计回包：过期丢弃；失败保留旧值并记录原因。
    pub fn apply_stats_result(
        &mut self,
        provider_id: &str,
        seq: u64,
        result: Result<ProviderCredentialStats, String>,
    ) {
        if seq != self.stats_seq || self.stats_provider_id.as_deref() != Some(provider_id) {
            return;
        }
        self.stats_loading = false;
        match result {
            Ok(stats) => {
                let mut next = HashMap::new();
                if let Some(entry) = stats
                    .providers
                    .iter()
                    .find(|entry| entry.provider_id == provider_id)
                {
                    for account in &entry.accounts {
                        next.insert(account.account_id.clone(), account.clone());
                    }
                }
                self.stats = next;
                self.stats_fetched_at_ms = now_ms();
                self.stats_error = None;
            }
            Err(message) => {
                self.stats_error = Some(message);
            }
        }
    }

    pub fn set_credential_mode(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        mode: ProviderKeyMode,
    ) -> bool {
        let mut changed = false;
        kernel.edit_action(|config| {
            changed = credential_ops::set_provider_credential_mode(config, provider_id, mode);
        });
        changed
    }

    pub fn pick_fixed_key(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        account_id: &str,
    ) -> bool {
        let mut changed = false;
        kernel.edit_action(|config| {
            changed = credential_ops::set_provider_fixed_key(config, provider_id, account_id);
        });
        changed
    }

    /// 行内开关：固定模式开启走单次固定键切换；其余直接改该行 enabled。
    pub fn toggle_account_enabled(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        fixed_mode: bool,
        accounts: &[ProviderCredentialConfig],
        account_id: &str,
        enabled: bool,
    ) -> bool {
        if fixed_mode && enabled {
            return self.pick_fixed_key(kernel, provider_id, account_id);
        }
        let mut next = accounts.to_vec();
        let Some(account) = next
            .iter_mut()
            .find(|account| account.id.as_deref() == Some(account_id))
        else {
            return false;
        };
        if account.enabled == Some(enabled) {
            return false;
        }
        account.enabled = Some(enabled);
        let mut changed = false;
        kernel.edit_action(|config| {
            changed = credential_ops::set_provider_accounts(config, provider_id, next.clone());
        });
        changed
    }

    pub fn start_inline_key_edit(
        &mut self,
        accounts: &[ProviderCredentialConfig],
        account_id: &str,
        field: InlineKeyField,
    ) {
        let Some(account) = accounts
            .iter()
            .find(|account| account.id.as_deref() == Some(account_id))
        else {
            return;
        };
        let draft = match field {
            InlineKeyField::Label => account.label.clone().unwrap_or_default(),
            InlineKeyField::ApiKey => account.api_key.clone().unwrap_or_default(),
            InlineKeyField::Weight => number_text(account.weight.unwrap_or(1.0)),
        };
        self.inline_key_edit = Some(InlineKeyEdit {
            account_id: account_id.to_owned(),
            field,
            draft,
            revealed: false,
        });
    }

    pub fn cancel_inline_key_edit(&mut self) {
        self.inline_key_edit = None;
    }

    pub fn toggle_inline_reveal(&mut self) {
        if let Some(edit) = self.inline_key_edit.as_mut() {
            edit.revealed = !edit.revealed;
        }
    }

    pub fn inline_edit_duplicate_label(&self, accounts: &[ProviderCredentialConfig]) -> bool {
        let Some(edit) = self.inline_key_edit.as_ref() else {
            return false;
        };
        if edit.field != InlineKeyField::Label {
            return false;
        }
        let trimmed = edit.draft.trim();
        !trimmed.is_empty()
            && accounts.iter().any(|account| {
                account.id.as_deref() != Some(edit.account_id.as_str())
                    && account.label.as_deref().unwrap_or("").trim() == trimmed
            })
    }

    pub fn inline_edit_weight_valid(&self) -> bool {
        let Some(edit) = self.inline_key_edit.as_ref() else {
            return true;
        };
        edit.field != InlineKeyField::Weight || credential_ops::parse_weight(&edit.draft).is_some()
    }

    pub fn inline_edit_can_save(&self, accounts: &[ProviderCredentialConfig]) -> bool {
        !self.inline_edit_duplicate_label(accounts) && self.inline_edit_weight_valid()
    }

    /// 行内编辑提交（失焦 / 回车 / 保存按钮）：校验不过返回 `false` 并保持编辑态。
    pub fn commit_inline_key_edit(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        accounts: &[ProviderCredentialConfig],
    ) -> bool {
        let Some(edit) = self.inline_key_edit.clone() else {
            return false;
        };
        if !self.inline_edit_can_save(accounts) {
            return false;
        }
        let Some(index) = accounts
            .iter()
            .position(|account| account.id.as_deref() == Some(edit.account_id.as_str()))
        else {
            self.cancel_inline_key_edit();
            return false;
        };
        let mut next = accounts.to_vec();
        let account = &mut next[index];
        let changed = match edit.field {
            InlineKeyField::Label => {
                let trimmed = edit.draft.trim();
                let next_label = (!trimmed.is_empty()).then(|| trimmed.to_owned());
                if next_label == account.label {
                    false
                } else {
                    account.label = next_label;
                    true
                }
            }
            InlineKeyField::ApiKey => {
                let trimmed = edit.draft.trim();
                // 空值保留原密钥（旧语义：不更新）。
                if trimmed.is_empty() || account.api_key.as_deref() == Some(trimmed) {
                    false
                } else {
                    account.api_key = Some(trimmed.to_owned());
                    true
                }
            }
            InlineKeyField::Weight => match credential_ops::parse_weight(&edit.draft) {
                Some(value) if account.weight != Some(value) => {
                    account.weight = Some(value);
                    true
                }
                _ => false,
            },
        };
        self.cancel_inline_key_edit();
        if !changed {
            return false;
        }
        let mut applied = false;
        kernel.edit_action(|config| {
            applied = credential_ops::set_provider_accounts(config, provider_id, next.clone());
        });
        applied
    }

    pub fn open_add_key_dialog(
        &mut self,
        provider_id: &str,
        accounts: &[ProviderCredentialConfig],
        lang: Lang,
    ) {
        self.add_key_dialog = Some(AddKeyState {
            provider_id: provider_id.to_owned(),
            label: next_provider_account_label(accounts, t(lang, TextKey::Key68a7b2)),
            api_key: String::new(),
            weight: "1".to_owned(),
            revealed: false,
        });
    }

    pub fn close_add_key_dialog(&mut self) {
        self.add_key_dialog = None;
    }

    pub fn add_key_validation(
        &self,
        accounts: &[ProviderCredentialConfig],
        fixed_mode: bool,
    ) -> Option<AddKeyValidation> {
        let dialog = self.add_key_dialog.as_ref()?;
        let label = dialog.label.trim();
        let duplicate_label = !label.is_empty()
            && accounts
                .iter()
                .any(|account| account.label.as_deref().unwrap_or("").trim() == label);
        let missing_key = dialog.api_key.trim().is_empty();
        let weight_invalid = !fixed_mode && credential_ops::parse_weight(&dialog.weight).is_none();
        Some(AddKeyValidation {
            duplicate_label,
            missing_key,
            weight_invalid,
            can_save: !duplicate_label && !missing_key && !weight_invalid,
        })
    }

    /// 确认添加密钥：写完整账号行；成功提示与关弹窗等保存回包（S5）。
    pub fn confirm_add_key(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        accounts: &[ProviderCredentialConfig],
        fixed_mode: bool,
        lang: Lang,
    ) -> bool {
        let Some(dialog) = self.add_key_dialog.clone() else {
            return false;
        };
        if dialog.provider_id != provider_id {
            return false;
        }
        let Some(validation) = self.add_key_validation(accounts, fixed_mode) else {
            return false;
        };
        if !validation.can_save {
            return false;
        }
        let label = match dialog.label.trim() {
            "" => next_provider_account_label(accounts, t(lang, TextKey::Key68a7b2)),
            trimmed => trimmed.to_owned(),
        };
        let weight = if fixed_mode {
            None
        } else {
            credential_ops::parse_weight(&dialog.weight)
        };
        let account = credential_ops::build_new_account(
            accounts,
            label.clone(),
            dialog.api_key.trim().to_owned(),
            weight,
            fixed_mode,
        );
        let mut next = accounts.to_vec();
        next.push(account);
        let mut applied = false;
        kernel.edit_action(|config| {
            applied = credential_ops::set_provider_accounts(config, provider_id, next.clone());
        });
        if applied {
            self.pending_close = Some(PendingClose::AddKey);
            self.pending_success_toast = Some(ToastMessage::Text(format!(
                "{} {label}",
                t(lang, TextKey::Added)
            )));
        }
        applied
    }

    pub fn request_delete_key(&mut self, account_id: &str) {
        self.delete_key_id = Some(account_id.to_owned());
    }

    pub fn cancel_delete_key(&mut self) {
        self.delete_key_id = None;
    }

    pub fn confirm_delete_key(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        accounts: &[ProviderCredentialConfig],
        lang: Lang,
    ) -> bool {
        let Some(account_id) = self.delete_key_id.clone() else {
            return false;
        };
        let Some(account) = accounts
            .iter()
            .find(|account| account.id.as_deref() == Some(account_id.as_str()))
        else {
            self.delete_key_id = None;
            return false;
        };
        let label = account
            .label
            .clone()
            .filter(|label| !label.trim().is_empty())
            .unwrap_or_else(|| account_id.clone());
        let next: Vec<ProviderCredentialConfig> = accounts
            .iter()
            .filter(|account| account.id.as_deref() != Some(account_id.as_str()))
            .cloned()
            .collect();
        let mut applied = false;
        kernel.edit_action(|config| {
            applied = credential_ops::set_provider_accounts(config, provider_id, next.clone());
        });
        self.delete_key_id = None;
        if applied {
            self.pending_success_toast = Some(ToastMessage::Text(format!(
                "{} {label}",
                t(lang, TextKey::Removed)
            )));
        }
        applied
    }

    /// 清除冷却：一次只处理一个账号；失败就地提示并检查回执 `cleared`（U4）。
    pub fn start_clear_cooldown(
        &mut self,
        provider_id: &str,
        account_id: &str,
    ) -> Option<ProvidersAction> {
        if self.clearing_account.is_some() {
            return None;
        }
        self.clear_cooldown_error = None;
        self.clearing_account = Some(account_id.to_owned());
        self.clear_seq = self.clear_seq.wrapping_add(1);
        Some(ProvidersAction::ClearCredentialCooldown {
            provider_id: provider_id.to_owned(),
            account_id: account_id.to_owned(),
            seq: self.clear_seq,
        })
    }

    pub fn apply_clear_cooldown_result(
        &mut self,
        provider_id: &str,
        account_id: &str,
        seq: u64,
        result: Result<ClearCredentialCooldownResult, String>,
        lang: Lang,
    ) {
        if seq != self.clear_seq {
            return;
        }
        self.clearing_account = None;
        match result {
            Ok(receipt)
                if credential_ops::cooldown_cleared(&receipt, account_id)
                    && receipt.provider_id == provider_id =>
            {
                self.clear_cooldown_error = None;
                self.success_toast = Some(ToastMessage::Key(TextKey::CooldownCleared));
                self.stats_force_refresh = true;
            }
            Ok(_) => {
                self.clear_cooldown_error = Some((
                    account_id.to_owned(),
                    t(lang, TextKey::FailedToClearCooldown).to_owned(),
                ));
            }
            Err(message) => {
                self.clear_cooldown_error = Some((account_id.to_owned(), message));
            }
        }
    }

    // -----------------------------------------------------------------------
    // 测速弹窗
    // -----------------------------------------------------------------------

    pub fn open_speed_test(&mut self, provider_id: &str, provider: &GatewayProviderConfig) {
        let seed = normalize_speed_url(provider.api_base_url.as_deref().unwrap_or(""));
        self.speed_entry_seq = self.speed_entry_seq.wrapping_add(1);
        let entries = if seed.is_empty() {
            Vec::new()
        } else {
            vec![SpeedEntry {
                id: self.speed_entry_seq,
                url: seed.clone(),
            }]
        };
        self.speed_test = Some(SpeedTestState {
            provider_id: provider_id.to_owned(),
            entries,
            custom_url: String::new(),
            add_error: None,
            results: HashMap::new(),
            selected: seed,
            testing: false,
            last_error: None,
            auto_select: false,
        });
    }

    pub fn close_speed_test(&mut self) {
        self.speed_test = None;
        self.speed_seq = self.speed_seq.wrapping_add(1);
    }

    pub fn add_speed_entry(&mut self) -> bool {
        let Some(dialog) = self.speed_test.as_mut() else {
            return false;
        };
        match validate_speed_url(&dialog.custom_url, &dialog.entries) {
            Ok(url) => {
                self.speed_entry_seq = self.speed_entry_seq.wrapping_add(1);
                dialog.entries.push(SpeedEntry {
                    id: self.speed_entry_seq,
                    url,
                });
                dialog.custom_url.clear();
                dialog.add_error = None;
                dialog.last_error = None;
                true
            }
            Err(key) => {
                dialog.add_error = Some(key);
                false
            }
        }
    }

    pub fn remove_speed_entry(&mut self, id: u64) {
        let Some(dialog) = self.speed_test.as_mut() else {
            return;
        };
        let Some(position) = dialog.entries.iter().position(|entry| entry.id == id) else {
            return;
        };
        let removed = dialog.entries.remove(position);
        dialog.results.remove(&removed.url);
        if dialog.selected == removed.url {
            dialog.selected.clear();
        }
        dialog.last_error = None;
    }

    /// 按延迟升序（已测），未测/失败排最后；同值按 URL 排序。
    pub fn speed_entries_sorted(&self) -> Vec<SpeedEntry> {
        let Some(dialog) = self.speed_test.as_ref() else {
            return Vec::new();
        };
        let mut entries = dialog.entries.clone();
        entries.sort_by(|left, right| {
            let latency = |entry: &SpeedEntry| {
                dialog
                    .results
                    .get(&entry.url)
                    .and_then(|result| result.latency)
                    .unwrap_or(f64::INFINITY)
            };
            latency(left)
                .partial_cmp(&latency(right))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| left.url.cmp(&right.url))
        });
        entries
    }

    pub fn speed_fastest_url(&self) -> Option<String> {
        let dialog = self.speed_test.as_ref()?;
        let mut best: Option<(f64, String)> = None;
        for entry in &dialog.entries {
            let Some(latency) = dialog
                .results
                .get(&entry.url)
                .and_then(|result| result.latency)
            else {
                continue;
            };
            if best.as_ref().is_none_or(|(current, _)| latency < *current) {
                best = Some((latency, entry.url.clone()));
            }
        }
        best.map(|(_, url)| url)
    }

    /// 发起测速：空列表就地报错；载荷显式携带该供应商的代理覆盖。
    pub fn run_speed_test(
        &mut self,
        provider_id: &str,
        provider: &GatewayProviderConfig,
        presets: &[ProxyPreset],
        lang: Lang,
    ) -> Option<ProvidersAction> {
        let dialog = self.speed_test.as_mut()?;
        if dialog.testing || dialog.provider_id != provider_id {
            return None;
        }
        let urls: Vec<String> = dialog
            .entries
            .iter()
            .map(|entry| entry.url.clone())
            .collect();
        if urls.is_empty() {
            dialog.last_error = Some(t(lang, TextKey::NoEndpointsYet).to_owned());
            return None;
        }
        dialog.testing = true;
        dialog.last_error = None;
        dialog.results.clear();
        self.speed_seq = self.speed_seq.wrapping_add(1);
        let mut payload = serde_json::Map::new();
        payload.insert("urls".to_owned(), serde_json::json!(urls));
        payload.insert(
            "timeoutSecs".to_owned(),
            serde_json::json!(SPEED_TEST_TIMEOUT_SECS),
        );
        let override_ = provider_proxy_override(Some(provider), presets);
        if let Some(proxy) = probe_proxy_payload(override_.as_ref())
            && let Ok(value) = serde_json::to_value(&proxy)
        {
            payload.insert("proxy".to_owned(), value);
        }
        Some(ProvidersAction::SpeedTest {
            provider_id: provider_id.to_owned(),
            seq: self.speed_seq,
            payload: Value::Object(payload),
        })
    }

    /// 落地测速回包：过期（seq / 供应商不匹配）丢弃（S6）。
    pub fn apply_speed_result(
        &mut self,
        provider_id: &str,
        seq: u64,
        result: Result<Vec<GatewayEndpointSpeedTestResult>, String>,
    ) {
        if seq != self.speed_seq {
            return;
        }
        let Some(dialog) = self.speed_test.as_mut() else {
            return;
        };
        if dialog.provider_id != provider_id {
            return;
        }
        dialog.testing = false;
        match result {
            Ok(list) => {
                let mut map = HashMap::new();
                for item in &list {
                    map.insert(normalize_speed_url(&item.url), item.clone());
                }
                dialog.results = map;
                if dialog.auto_select {
                    let fastest = list
                        .iter()
                        .filter_map(|item| item.latency.map(|latency| (latency, &item.url)))
                        .min_by(|left, right| {
                            left.0
                                .partial_cmp(&right.0)
                                .unwrap_or(std::cmp::Ordering::Equal)
                        });
                    if let Some((_, url)) = fastest {
                        dialog.selected = normalize_speed_url(url);
                    }
                }
            }
            Err(message) => {
                dialog.last_error = Some(message);
            }
        }
    }

    /// 应用选中地址为主端点地址并关闭弹窗。
    pub fn apply_speed_test(&mut self, kernel: &mut ConfigKernel) -> Option<TextKey> {
        let dialog = self.speed_test.clone()?;
        if dialog.selected.is_empty() {
            return None;
        }
        let mut probe = kernel.draft().cloned()?;
        match model::set_provider_base_url(&mut probe, &dialog.provider_id, &dialog.selected) {
            Err(key) => return Some(key),
            Ok(false) => return None,
            Ok(true) => {}
        }
        kernel.edit_action(|config| {
            let _ = model::set_provider_base_url(config, &dialog.provider_id, &dialog.selected);
        });
        self.speed_test = None;
        None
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

#[cfg(test)]
#[path = "detail_state_tests.rs"]
mod tests;
