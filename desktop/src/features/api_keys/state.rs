//! 路由密钥域的界面状态与纯状态机流程（方案 §9，修 U1/U2/L11）。
//!
//! - 草稿 / 弹窗 / 复制反馈 / 用量数据全部归属本域状态（切换视图不丢）；
//! - 密钥增删改走 `saveApiKeys` 外部保存通道：先经 [`ConfigKernel::begin_optimistic_edit`]
//!   乐观写草稿，回包经 [`ConfigKernel::apply_optimistic_result`] 落地或回滚；
//! - 校验口径对齐 `useApiKeysState`：名称必填、自定义过期必填（U2：额度填 0 或负数
//!   按无效输入就地提示，不再静默当作不限）。

use std::collections::{BTreeMap, HashSet};

use serde_json::Value;
use wr_viewmodel::api_keys::{
    AddApiKeyDraft, ApiKeyExpirationPreset, ApiKeyListItem, create_api_key_draft,
    create_api_key_edit_draft, create_api_key_list, create_generated_api_key,
    expires_at_from_api_key_draft, normalize_api_keys, parse_allowed_ips,
    update_api_key_editable_config,
};
use wr_viewmodel::dto::ApiKeyConfig;
use wr_viewmodel::format::DisplayCurrency;

use crate::features::config::{ConfigKernel, OptimisticEdit};
use crate::ui::feedback::CopiedFeedback;
use crate::ui::i18n::TextKey;

/// 状态筛选片（与状态列同一口径，互斥）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ApiKeyStatusFilter {
    #[default]
    All,
    Enabled,
    Disabled,
    Expired,
    Exhausted,
}

impl ApiKeyStatusFilter {
    pub const ALL: [ApiKeyStatusFilter; 5] = [
        ApiKeyStatusFilter::All,
        ApiKeyStatusFilter::Enabled,
        ApiKeyStatusFilter::Disabled,
        ApiKeyStatusFilter::Expired,
        ApiKeyStatusFilter::Exhausted,
    ];

    pub const fn label_key(self) -> TextKey {
        match self {
            Self::All => TextKey::All,
            Self::Enabled => TextKey::Enabled,
            Self::Disabled => TextKey::Disabled,
            Self::Expired => TextKey::Expired,
            Self::Exhausted => TextKey::QuotaExhausted,
        }
    }

    pub fn matches(self, status: wr_viewmodel::api_keys::ApiKeyEffectiveStatus) -> bool {
        use wr_viewmodel::api_keys::ApiKeyEffectiveStatus as Status;
        match self {
            Self::All => true,
            Self::Enabled => status == Status::Enabled,
            Self::Disabled => status == Status::Disabled,
            Self::Expired => status == Status::Expired,
            Self::Exhausted => status == Status::Exhausted,
        }
    }
}

/// 新建成功后展示弹窗的内容。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedKey {
    pub name: String,
    pub value: String,
}

/// 保存成功落地后要切换的弹窗状态。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApiKeySaveSuccess {
    None,
    Created(CreatedKey),
    CloseEdit,
}

/// 交给应用发起 `saveApiKeys` RPC 的请求（携带乐观编辑快照，供回包落地/回滚）。
#[derive(Clone, Debug, PartialEq)]
pub struct ApiKeySaveRequest {
    pub seq: u64,
    pub keys: Vec<ApiKeyConfig>,
    pub edit: OptimisticEdit,
}

/// 表单就地校验问题（`None` 为合法）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DraftIssues {
    pub name: Option<TextKey>,
    pub expiration: Option<TextKey>,
    pub quota_tokens: Option<TextKey>,
    pub quota_cost: Option<TextKey>,
    /// IP 白名单输入（逗号/空白分隔的 IP 或 CIDR）。
    pub allowed_ips: Option<TextKey>,
}

impl DraftIssues {
    pub fn is_ok(&self) -> bool {
        self.name.is_none()
            && self.expiration.is_none()
            && self.quota_tokens.is_none()
            && self.quota_cost.is_none()
            && self.allowed_ips.is_none()
    }
}

/// Token 额度（U2）：留空 = 不限；非空必须是大于 0 的整数。
pub fn quota_tokens_issue(text: &str) -> Option<TextKey> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.parse::<f64>() {
        Ok(value) if value.is_finite() && value > 0.0 && value.fract() == 0.0 => None,
        _ => Some(TextKey::EnterPositiveWholeNumber),
    }
}

/// 金额额度（U2）：留空 = 不限；非空必须是大于 0 的数字。
pub fn quota_cost_issue(text: &str) -> Option<TextKey> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.parse::<f64>() {
        Ok(value) if value.is_finite() && value > 0.0 => None,
        _ => Some(TextKey::EnterPositiveNumber),
    }
}

/// 草稿就地校验（`require_name`：新建时名称必填；编辑不要求名称）。
pub fn draft_issues(draft: &AddApiKeyDraft, require_name: bool) -> DraftIssues {
    let name = (require_name && draft.name.trim().is_empty()).then_some(TextKey::NameIsRequired);
    let expiration = match draft.expiration_preset {
        ApiKeyExpirationPreset::Custom => {
            if draft.expires_at.trim().is_empty() {
                Some(TextKey::ExpirationIsRequired)
            } else if expires_at_from_api_key_draft(draft, None).is_none() {
                Some(TextKey::ExpirationInvalid)
            } else {
                None
            }
        }
        _ => None,
    };
    DraftIssues {
        name,
        expiration,
        quota_tokens: quota_tokens_issue(&draft.quota_tokens),
        quota_cost: quota_cost_issue(&draft.quota_cost),
        allowed_ips: parse_allowed_ips(&draft.allowed_ips)
            .is_none()
            .then_some(TextKey::AllowedIpsInvalid),
    }
}

/// 切换费用币种并按当前汇率换算已填金额（对齐 `switchQuotaCostCurrency`：
/// CNY→USD ÷ rate，USD→CNY × rate，保留 6 位小数）。
pub fn switch_cost_currency(
    draft: &mut AddApiKeyDraft,
    currency: DisplayCurrency,
    usd_cny_rate: f64,
) {
    if draft.quota_cost_currency == currency {
        return;
    }
    let amount = draft
        .quota_cost
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value > 0.0);
    if let Some(amount) = amount
        && usd_cny_rate.is_finite()
        && usd_cny_rate > 0.0
    {
        let converted = if currency == DisplayCurrency::Usd {
            amount / usd_cny_rate
        } else {
            amount * usd_cny_rate
        };
        let rounded = (converted * 1_000_000.0).round() / 1_000_000.0;
        draft.quota_cost = if rounded.fract() == 0.0 {
            format!("{rounded:.0}")
        } else {
            format!("{rounded}")
        };
    }
    draft.quota_cost_currency = currency;
}

/// 列表项的唯一键（归一化保证 id 存在，缺省按序号兜底）。
pub fn key_id_of(item: &ApiKeyListItem) -> String {
    item.key
        .id
        .clone()
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| format!("key-{}", item.index + 1))
}

fn normalize_list(keys: Vec<ApiKeyConfig>) -> Vec<ApiKeyConfig> {
    let value = serde_json::to_value(&keys).unwrap_or(Value::Null);
    normalize_api_keys(&value, None)
}

/// 路由密钥域的全部界面本地状态（挂在 `UiState` 上）。
#[derive(Debug)]
pub struct ApiKeysUiState {
    pub query: String,
    pub status_filter: ApiKeyStatusFilter,
    /// 删除二次确认弹窗的目标（按 key id 键控）。
    pub delete_target: Option<String>,
    /// 已显示明文的密钥（按 key id）。
    pub revealed: HashSet<String>,
    /// 当前显示「已复制」的条目（同一时刻只有一个）。
    pub copied: Option<CopiedFeedback>,
    /// `getApiKeyQuotaUsage` 的最近结果（密钥 id → 条目，含 `totals` 累计用量）。
    pub usage: BTreeMap<String, wr_viewmodel::dto::usage::ApiKeyQuotaUsageEntry>,
    /// `getApiKeyLastUsed` 的最近结果（密钥 id → ISO 时间串）。
    pub last_used: BTreeMap<String, String>,
    /// 手动刷新进行中（按钮转圈）。
    pub usage_loading: bool,
    /// 用量取数序号（丢弃过期回包）。
    pub usage_seq: u64,
    /// 尚未回包的用量 RPC 数（两项都回包才结束 loading）。
    pub usage_pending: u8,
    /// 上一次自动拉取用量时的密钥 id 列表（进入页面 / 增删密钥时变化即重拉）。
    pub usage_key_ids: Option<Vec<String>>,
    pub add_open: bool,
    /// 新建弹窗名称框是否已被编辑过（未触碰前不显示「名称不能为空」的就地提示）。
    pub add_name_touched: bool,
    pub add_draft: AddApiKeyDraft,
    /// 新建弹窗「模型限制」折叠区展开态（默认收起）。
    pub add_models_open: bool,
    pub add_model_query: String,
    /// 正在编辑的密钥 id（`None` 为关闭）。
    pub edit_target: Option<String>,
    pub edit_draft: AddApiKeyDraft,
    /// 编辑弹窗「模型限制」展开态（已设模型限制时默认展开）。
    pub edit_models_open: bool,
    pub edit_model_query: String,
    /// 新建成功后展示密钥的弹窗内容。
    pub created: Option<CreatedKey>,
    /// 最近一次保存失败的原因（列表卡与弹窗内就地展示）。
    pub error: Option<String>,
    /// 是否有 `saveApiKeys` 在途（在途期间禁止重复提交与启停/删除）。
    pub saving: bool,
    pub save_seq: u64,
    pub pending_success: Option<ApiKeySaveSuccess>,
}

impl Default for ApiKeysUiState {
    fn default() -> Self {
        Self::new()
    }
}

impl ApiKeysUiState {
    pub fn new() -> Self {
        Self {
            query: String::new(),
            status_filter: ApiKeyStatusFilter::All,
            delete_target: None,
            revealed: HashSet::new(),
            copied: None,
            usage: BTreeMap::new(),
            last_used: BTreeMap::new(),
            usage_loading: false,
            usage_seq: 0,
            usage_pending: 0,
            usage_key_ids: None,
            add_open: false,
            add_name_touched: false,
            add_draft: create_api_key_draft(),
            add_models_open: false,
            add_model_query: String::new(),
            edit_target: None,
            edit_draft: create_api_key_draft(),
            edit_models_open: false,
            edit_model_query: String::new(),
            created: None,
            error: None,
            saving: false,
            save_seq: 0,
            pending_success: None,
        }
    }

    pub fn open_add_dialog(&mut self) {
        self.created = None;
        self.add_name_touched = false;
        self.add_draft = create_api_key_draft();
        self.add_models_open = false;
        self.add_model_query.clear();
        self.error = None;
        self.add_open = true;
    }

    pub fn close_add_dialog(&mut self) {
        self.add_open = false;
    }

    pub fn open_edit_dialog(&mut self, item: &ApiKeyListItem) {
        self.edit_target = Some(key_id_of(item));
        self.edit_draft = create_api_key_edit_draft(&item.key);
        self.edit_models_open = !item.models.is_empty();
        self.edit_model_query.clear();
        self.error = None;
    }

    pub fn close_edit_dialog(&mut self) {
        self.edit_target = None;
    }

    pub fn close_created(&mut self) {
        self.created = None;
    }

    pub fn toggle_revealed(&mut self, id: &str) {
        if !self.revealed.remove(id) {
            self.revealed.insert(id.to_owned());
        }
    }

    pub fn is_revealed(&self, id: &str) -> bool {
        self.revealed.contains(id)
    }

    pub fn add_issues(&self) -> DraftIssues {
        draft_issues(&self.add_draft, true)
    }

    pub fn edit_issues(&self) -> DraftIssues {
        draft_issues(&self.edit_draft, false)
    }

    pub fn can_submit_add(&self) -> bool {
        self.add_issues().is_ok()
    }

    pub fn can_submit_edit(&self) -> bool {
        self.edit_issues().is_ok()
    }

    fn start_save(
        &mut self,
        kernel: &mut ConfigKernel,
        keys: Vec<ApiKeyConfig>,
        success: ApiKeySaveSuccess,
    ) -> Option<ApiKeySaveRequest> {
        if self.saving {
            return None;
        }
        let seq = self.save_seq.wrapping_add(1);
        let payload = keys.clone();
        let edit = kernel.begin_optimistic_edit(|config| {
            let legacy = keys
                .first()
                .and_then(|key| key.key.clone())
                .unwrap_or_default();
            config.api_key = Some(legacy);
            config.api_keys = keys;
        })?;
        self.save_seq = seq;
        self.saving = true;
        self.error = None;
        self.pending_success = Some(success);
        Some(ApiKeySaveRequest {
            seq,
            keys: payload,
            edit,
        })
    }

    /// 新建密钥：校验通过后生成密钥（`sk-` + 24 字节 base64url，Rust 随机源，
    /// L11）、乐观写入草稿并发起保存。
    pub fn submit_add(&mut self, kernel: &mut ConfigKernel) -> Option<ApiKeySaveRequest> {
        if self.saving || !self.can_submit_add() {
            return None;
        }
        let config = kernel.draft()?;
        let created = create_generated_api_key(&self.add_draft);
        let mut keys = config.api_keys.clone();
        keys.push(created.clone());
        let keys = normalize_list(keys);
        let created = CreatedKey {
            name: created.name.unwrap_or_default().trim().to_owned(),
            value: created.key.unwrap_or_default(),
        };
        self.start_save(kernel, keys, ApiKeySaveSuccess::Created(created))
    }

    /// 编辑既有密钥：按位置替换（顺序由归一化列表决定），保留原密钥值与创建时间。
    pub fn submit_edit(&mut self, kernel: &mut ConfigKernel) -> Option<ApiKeySaveRequest> {
        if self.saving || !self.can_submit_edit() {
            return None;
        }
        let target_id = self.edit_target.clone()?;
        let config = kernel.draft()?;
        let items = create_api_key_list(config);
        let target = items
            .iter()
            .find(|item| key_id_of(item) == target_id)
            .cloned()?;
        let mut keys = config.api_keys.clone();
        if let Some(slot) = keys.get_mut(target.index) {
            *slot = update_api_key_editable_config(slot, &self.edit_draft);
        }
        let keys = normalize_list(keys);
        self.start_save(kernel, keys, ApiKeySaveSuccess::CloseEdit)
    }

    /// 启用 / 禁用：先乐观应用，失败由内核回滚并在 `error` 展示原因。
    pub fn toggle_enabled(
        &mut self,
        kernel: &mut ConfigKernel,
        key_id: &str,
    ) -> Option<ApiKeySaveRequest> {
        if self.saving {
            return None;
        }
        let config = kernel.draft()?;
        let items = create_api_key_list(config);
        let target = items.iter().find(|item| key_id_of(item) == key_id)?;
        let mut keys = config.api_keys.clone();
        if let Some(slot) = keys.get_mut(target.index) {
            slot.enabled = if slot.enabled == Some(false) {
                None
            } else {
                Some(false)
            };
        }
        let keys = normalize_list(keys);
        self.start_save(kernel, keys, ApiKeySaveSuccess::None)
    }

    /// 删除密钥：先乐观移除，失败由内核回滚并提示。
    pub fn remove_key(
        &mut self,
        kernel: &mut ConfigKernel,
        key_id: &str,
    ) -> Option<ApiKeySaveRequest> {
        if self.saving {
            return None;
        }
        let config = kernel.draft()?;
        let items = create_api_key_list(config);
        let target = items.iter().find(|item| key_id_of(item) == key_id)?;
        let keys: Vec<ApiKeyConfig> = config
            .api_keys
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != target.index)
            .map(|(_, key)| key.clone())
            .collect();
        let keys = normalize_list(keys);
        self.start_save(kernel, keys, ApiKeySaveSuccess::None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wr_viewmodel::api_keys::inferred_api_key_expiration_preset;
    use wr_viewmodel::config::normalize_config;
    use wr_viewmodel::dto::AppConfig;
    use wr_viewmodel::dto::config::ApiKeyLimitConfig;

    use crate::features::config::{ConfigEffect, SaveKind};

    fn config_with(keys: Vec<ApiKeyConfig>) -> AppConfig {
        normalize_config(AppConfig {
            api_keys: keys,
            ..Default::default()
        })
    }

    fn key_a() -> ApiKeyConfig {
        serde_json::from_value(serde_json::json!({
            "createdAt": "2026-12-01T00:00:00.000Z",
            "id": "key_a",
            "key": "sk-plain-a",
            "name": "Alpha"
        }))
        .expect("样本密钥可反序列化")
    }

    fn ready(keys: Vec<ApiKeyConfig>) -> ConfigKernel {
        ConfigKernel::ready(config_with(keys))
    }

    fn take_save(kernel: &mut ConfigKernel) -> Option<crate::features::config::SaveRequest> {
        kernel
            .take_effect(std::time::Duration::from_millis(0))
            .map(|ConfigEffect::SaveConfig(request)| request)
    }

    /// 模拟应用侧的回包落地（成功 / 失败）。
    fn settle(
        kernel: &mut ConfigKernel,
        state: &mut ApiKeysUiState,
        request: &ApiKeySaveRequest,
        result: Result<AppConfig, String>,
    ) {
        let ok = result.is_ok();
        kernel.apply_optimistic_result(&request.edit, result);
        state.saving = false;
        match ok {
            true => {
                state.error = None;
                if let Some(success) = state.pending_success.take() {
                    match success {
                        ApiKeySaveSuccess::Created(created) => {
                            state.add_open = false;
                            state.add_draft = create_api_key_draft();
                            state.created = Some(created);
                        }
                        ApiKeySaveSuccess::CloseEdit => state.edit_target = None,
                        ApiKeySaveSuccess::None => {}
                    }
                }
            }
            false => {
                state.pending_success = None;
                state.error = Some("save failed".to_owned());
            }
        }
    }

    #[test]
    fn name_required_and_empty_quota_means_unlimited() {
        // 名称必填；Token 与金额都留空也能提交（= 不限额）。
        let mut state = ApiKeysUiState::new();
        let mut kernel = ready(Vec::new());
        state.open_add_dialog();
        assert!(!state.can_submit_add());
        assert_eq!(state.add_issues().name, Some(TextKey::NameIsRequired));
        state.add_draft.name = "ZCode".to_owned();
        assert_eq!(state.add_draft.quota_tokens, "");
        assert_eq!(state.add_draft.quota_cost, "");
        assert!(state.can_submit_add());
        let request = state.submit_add(&mut kernel).expect("应允许提交");
        assert_eq!(request.keys.len(), 1);
        assert_eq!(request.keys[0].name.as_deref(), Some("ZCode"));
        assert!(request.keys[0].limits.is_none(), "空白额度 = 不限额");
    }

    #[test]
    fn custom_expiration_is_required_for_add_and_edit() {
        let mut state = ApiKeysUiState::new();
        let kernel = ready(vec![key_a()]);
        state.open_add_dialog();
        state.add_draft.name = "ZCode".to_owned();
        state.add_draft.expiration_preset = ApiKeyExpirationPreset::Custom;
        state.add_draft.expires_at = "  ".to_owned();
        assert!(!state.can_submit_add());
        assert_eq!(
            state.add_issues().expiration,
            Some(TextKey::ExpirationIsRequired)
        );
        state.add_draft.expires_at = "不是时间".to_owned();
        assert_eq!(
            state.add_issues().expiration,
            Some(TextKey::ExpirationInvalid)
        );
        state.add_draft.expires_at = "2027-01-02T03:04".to_owned();
        assert!(state.can_submit_add());

        let item = create_api_key_list(kernel.draft().unwrap()).remove(0);
        state.open_edit_dialog(&item);
        state.edit_draft.expiration_preset = ApiKeyExpirationPreset::Custom;
        state.edit_draft.expires_at = String::new();
        assert!(!state.can_submit_edit());
        assert_eq!(
            state.edit_issues().expiration,
            Some(TextKey::ExpirationIsRequired)
        );
    }

    #[test]
    fn create_success_closes_dialog_and_exposes_created_key() {
        let mut state = ApiKeysUiState::new();
        let mut kernel = ready(Vec::new());
        state.open_add_dialog();
        state.add_draft.name = "ZCode".to_owned();
        let request = state.submit_add(&mut kernel).expect("应提交");
        assert!(state.saving, "提交进行中");
        assert_eq!(request.keys.len(), 1);
        assert!(
            request.keys[0]
                .key
                .as_deref()
                .is_some_and(|key| key.starts_with("sk-")),
            "L11：密钥由 Rust 侧生成"
        );
        assert!(kernel.is_dirty(), "乐观编辑已进入草稿（saved 尚未更新）");
        assert!(take_save(&mut kernel).is_none(), "外部通道不排 saveConfig");

        let saved = normalize_config(AppConfig {
            api_keys: request.keys.clone(),
            ..Default::default()
        });
        settle(&mut kernel, &mut state, &request, Ok(saved));
        assert!(!state.saving);
        assert!(!state.add_open, "成功后关闭新建弹窗");
        let created = state.created.as_ref().expect("展示新密钥弹窗");
        assert_eq!(created.name, "ZCode");
        assert_eq!(Some(created.value.as_str()), request.keys[0].key.as_deref());
    }

    #[test]
    fn saving_guard_rejects_duplicate_submits() {
        let mut state = ApiKeysUiState::new();
        let mut kernel = ready(Vec::new());
        state.open_add_dialog();
        state.add_draft.name = "ZCode".to_owned();
        let first = state.submit_add(&mut kernel).expect("首次提交");
        // 提交进行中：再点不落库、不递增序号、不重复入草稿。
        assert!(state.submit_add(&mut kernel).is_none());
        assert!(state.toggle_enabled(&mut kernel, "key_a").is_none());
        assert_eq!(state.save_seq, first.seq);
        assert_eq!(kernel.draft().unwrap().api_keys.len(), 1);
    }

    #[test]
    fn toggle_edit_and_remove_share_one_persistence_entry() {
        let mut state = ApiKeysUiState::new();
        let mut kernel = ready(vec![key_a()]);

        // 启停。
        let request = state
            .toggle_enabled(&mut kernel, "key_a")
            .expect("启停走保存入口");
        assert_eq!(request.keys[0].enabled, Some(false));
        settle(
            &mut kernel,
            &mut state,
            &request,
            Ok(normalize_config(AppConfig {
                api_keys: request.keys.clone(),
                ..Default::default()
            })),
        );

        // 编辑：保留 key 与创建时间，名称更新。
        let item = create_api_key_list(kernel.draft().unwrap()).remove(0);
        state.open_edit_dialog(&item);
        state.edit_draft.name = "Renamed".to_owned();
        let request = state.submit_edit(&mut kernel).expect("编辑走保存入口");
        assert_eq!(request.keys[0].id.as_deref(), Some("key_a"));
        assert_eq!(request.keys[0].key.as_deref(), Some("sk-plain-a"));
        assert_eq!(request.keys[0].name.as_deref(), Some("Renamed"));
        settle(
            &mut kernel,
            &mut state,
            &request,
            Ok(normalize_config(AppConfig {
                api_keys: request.keys.clone(),
                ..Default::default()
            })),
        );
        assert!(state.edit_target.is_none(), "编辑成功关闭弹窗");

        // 删除。
        let request = state
            .remove_key(&mut kernel, "key_a")
            .expect("删除走保存入口");
        assert!(request.keys.is_empty());
        assert!(
            create_api_key_list(kernel.draft().unwrap()).is_empty(),
            "乐观移除立即反映到列表"
        );
        settle(
            &mut kernel,
            &mut state,
            &request,
            Ok(normalize_config(AppConfig {
                api_keys: Vec::new(),
                ..Default::default()
            })),
        );
        assert!(create_api_key_list(kernel.draft().unwrap()).is_empty());
    }

    #[test]
    fn toggle_failure_rolls_back_draft_and_keeps_key_enabled() {
        let mut state = ApiKeysUiState::new();
        let mut kernel = ready(vec![key_a()]);
        let request = state
            .toggle_enabled(&mut kernel, "key_a")
            .expect("发起禁用");
        settle(
            &mut kernel,
            &mut state,
            &request,
            Err("save failed".to_owned()),
        );

        let items = create_api_key_list(kernel.draft().unwrap());
        assert_eq!(items.len(), 1);
        assert!(items[0].enabled, "失败回滚：草稿里的密钥仍是启用");
        assert!(!kernel.is_dirty(), "回滚后与已保存版本一致");
        assert_eq!(state.error.as_deref(), Some("save failed"));
    }

    #[test]
    fn toggle_success_reflects_disabled_in_list() {
        let mut state = ApiKeysUiState::new();
        let mut kernel = ready(vec![key_a()]);
        let request = state
            .toggle_enabled(&mut kernel, "key_a")
            .expect("发起禁用");
        let saved = normalize_config(AppConfig {
            api_keys: request.keys.clone(),
            ..Default::default()
        });
        settle(&mut kernel, &mut state, &request, Ok(saved));

        let items = create_api_key_list(kernel.draft().unwrap());
        assert!(!items[0].enabled, "成功：列表反映已禁用");
        assert!(state.error.is_none());
        assert_eq!(kernel.saved().unwrap().api_keys.len(), 1);
    }

    #[test]
    fn quota_zero_or_negative_is_inline_error_not_unlimited() {
        // U2：填 0 或负数按无效输入就地提示，不再静默当作不限。
        let mut state = ApiKeysUiState::new();
        state.open_add_dialog();
        state.add_draft.name = "ZCode".to_owned();
        for bad in ["0", "-5", "1.5"] {
            state.add_draft.quota_tokens = bad.to_owned();
            assert_eq!(
                state.add_issues().quota_tokens,
                Some(TextKey::EnterPositiveWholeNumber),
                "Token 额度 {bad} 应就地报错"
            );
            assert!(!state.can_submit_add());
        }
        state.add_draft.quota_tokens = "100".to_owned();
        for bad in ["0", "-1.5", "abc"] {
            state.add_draft.quota_cost = bad.to_owned();
            assert_eq!(
                state.add_issues().quota_cost,
                Some(TextKey::EnterPositiveNumber),
                "金额额度 {bad} 应就地报错"
            );
            assert!(!state.can_submit_add());
        }
        state.add_draft.quota_cost = "12.5".to_owned();
        assert!(state.can_submit_add());
    }

    #[test]
    fn cost_currency_switch_converts_entered_amount_by_rate() {
        let mut draft = create_api_key_draft();
        draft.quota_cost = "7.2".to_owned();
        draft.quota_cost_currency = DisplayCurrency::Cny;
        switch_cost_currency(&mut draft, DisplayCurrency::Usd, 7.2);
        assert_eq!(draft.quota_cost, "1");
        assert_eq!(draft.quota_cost_currency, DisplayCurrency::Usd);
        switch_cost_currency(&mut draft, DisplayCurrency::Cny, 7.2);
        assert_eq!(draft.quota_cost, "7.2");
        // 空值只切符号。
        draft.quota_cost.clear();
        switch_cost_currency(&mut draft, DisplayCurrency::Usd, 7.2);
        assert_eq!(draft.quota_cost, "");
        assert_eq!(draft.quota_cost_currency, DisplayCurrency::Usd);
    }

    #[test]
    fn edit_keeps_inferred_expiration_preset_and_unknown_window() {
        let mut key = key_a();
        key.limits = Some(ApiKeyLimitConfig {
            max_cost: Some(10.0),
            max_cost_currency: Some("CNY".to_owned()),
            quota_window_ms: Some(7_200_000),
            ..Default::default()
        });
        key.created_at = Some("2026-12-01T00:00:00.000Z".to_owned());
        key.expires_at = Some("2026-12-31T00:00:00.000Z".to_owned());
        let draft = create_api_key_edit_draft(&key);
        assert_eq!(
            inferred_api_key_expiration_preset(&key),
            Some(ApiKeyExpirationPreset::Days30)
        );
        assert_eq!(draft.expiration_preset, ApiKeyExpirationPreset::Days30);
        assert_eq!(
            draft.quota_window,
            wr_viewmodel::api_keys::QuotaWindowChoice::Custom
        );
        assert_eq!(draft.quota_window_custom_ms, Some(7_200_000));
        // 只改名字保存：过期时间沿用原值（不因保存把有效期顺延）。
        let mut state = ApiKeysUiState::new();
        let mut kernel = ready(vec![key.clone()]);
        let item = create_api_key_list(kernel.draft().unwrap()).remove(0);
        state.open_edit_dialog(&item);
        state.edit_draft.name = "Renamed".to_owned();
        let request = state.submit_edit(&mut kernel).expect("编辑保存");
        assert_eq!(
            request.keys[0].expires_at.as_deref(),
            Some("2026-12-31T00:00:00.000Z")
        );
        let limits = request.keys[0].limits.as_ref().unwrap();
        assert_eq!(limits.quota_window_ms, Some(7_200_000), "未知窗口原样保留");
    }

    #[test]
    fn explicit_saveconfig_kind_is_untouched_by_optimistic_edits() {
        // 外部保存通道不排 saveConfig：已有 saveConfig 待发时照常只发一次。
        let mut kernel = ready(Vec::new());
        assert!(kernel.edit_action(|config| config.launch_at_login = true));
        let mut state = ApiKeysUiState::new();
        state.open_add_dialog();
        state.add_draft.name = "ZCode".to_owned();
        let request = state.submit_add(&mut kernel).unwrap();
        let save = take_save(&mut kernel).expect("saveConfig 只发一次");
        assert_eq!(save.kind, SaveKind::Action);
        assert!(save.config.launch_at_login);
        assert_eq!(save.config.api_keys.len(), 1, "乐观编辑已进入草稿");
        let _ = request;
    }
}
