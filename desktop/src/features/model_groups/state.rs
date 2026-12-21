//! 聚合模型域的界面状态与纯状态机流程（方案 §9，修 L5）。
//!
//! - 「点击添加」即建空目标组并落库，面板内即时编辑（无保存 / 取消按钮）；
//! - 修改目标行供应商时行先进入「未选齐」草稿态，选齐模型后才落库（L5）；
//! - 拖拽排序松手时整序提交，失败由 `ConfigKernel` 动作型回滚并在面板内提示。

use std::collections::BTreeMap;

use serde_json::Value;
use wr_viewmodel::dto::config::{AppConfig, ModelGroupConfig, ModelGroupTarget};
use wr_viewmodel::dto::providers::GatewayProviderConfig;
use wr_viewmodel::model_groups::{
    distinct_provider_model_names, is_model_group_enabled, providers_serving_model,
};

use crate::features::config::ConfigKernel;
use crate::features::model_groups::model::{
    self, GroupNameIssue, TargetIdentity, add_group, add_target, add_targets_for_pairs, groups_of,
    make_group, new_group_name, remove_group, remove_target, reorder_groups, reorder_targets,
    replace_target, set_group_enabled, set_group_name, set_group_strategy, set_target_model,
    set_target_weight, validate_group_name,
};
use crate::ui::feedback::CopiedFeedback;
use crate::ui::i18n::{Lang, TextKey, t};

/// 模型管理页的顶部标签页（P5 先接模型分组；供应商标签页 P6 补齐）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProvidersTab {
    #[default]
    Providers,
    ModelGroups,
}

/// 聚合模型编辑面板里被改过供应商、尚未选齐模型的目标行（L5 草稿态）。
#[derive(Clone, Debug, PartialEq)]
pub struct TargetDraft {
    /// 行的稳定键（帧间不变）。
    pub key: u64,
    /// 替换哪一个正式目标（`None` 表示「自定义添加」的新行）。
    pub replaces: Option<TargetIdentity>,
    pub provider_id: String,
    pub model: String,
}

/// 目标行的展示键（拖拽重排按它识别条目）。
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TargetRowKey {
    Formal(String, String),
    Draft(u64),
}

/// 目标行展示模型：正式行或草稿行。
#[derive(Clone, Debug, PartialEq)]
pub enum TargetRow {
    Formal {
        target: ModelGroupTarget,
    },
    Draft {
        key: u64,
        replaces: Option<TargetIdentity>,
        provider_id: String,
        model: String,
    },
}

impl TargetRow {
    pub fn key(&self) -> TargetRowKey {
        match self {
            TargetRow::Formal { target } => {
                let identity = TargetIdentity::of(target);
                TargetRowKey::Formal(identity.provider_id, identity.model)
            }
            TargetRow::Draft { key, .. } => TargetRowKey::Draft(*key),
        }
    }
}

/// 按配置目标顺序与草稿态拼出展示行：被草稿替换的正式行原位显示为草稿行，
/// 「自定义添加」的未保存行排在末尾。
pub fn target_rows(group: &ModelGroupConfig, drafts: &[TargetDraft]) -> Vec<TargetRow> {
    let mut rows = Vec::new();
    for target in &group.targets {
        let identity = TargetIdentity::of(target);
        match drafts
            .iter()
            .find(|draft| draft.replaces.as_ref() == Some(&identity))
        {
            Some(draft) => rows.push(TargetRow::Draft {
                key: draft.key,
                replaces: draft.replaces.clone(),
                provider_id: draft.provider_id.clone(),
                model: draft.model.clone(),
            }),
            None => rows.push(TargetRow::Formal {
                target: target.clone(),
            }),
        }
    }
    for draft in drafts.iter().filter(|draft| draft.replaces.is_none()) {
        rows.push(TargetRow::Draft {
            key: draft.key,
            replaces: None,
            provider_id: draft.provider_id.clone(),
            model: draft.model.clone(),
        });
    }
    rows
}

/// 该行当前是否处于「未选齐」草稿态（不落库，不发保存）。
pub fn row_has_missing_model(row: &TargetRow) -> bool {
    matches!(row, TargetRow::Draft { model, .. } if model.trim().is_empty())
}

/// 目标行的可用性（面板状态圆点：有效绿 / 失效琥珀）。
pub fn target_availability(
    target: &ModelGroupTarget,
    providers: &[GatewayProviderConfig],
) -> (bool, bool) {
    let provider = providers
        .iter()
        .find(|provider| provider_key(provider) == target.provider_id.trim());
    let Some(provider) = provider else {
        return (true, false);
    };
    let model_found = provider
        .models_slice()
        .iter()
        .any(|name| name.trim().to_lowercase() == target.model.trim().to_lowercase());
    (false, !model_found)
}

pub fn provider_key(provider: &GatewayProviderConfig) -> String {
    provider
        .id
        .clone()
        .filter(|id| !id.trim().is_empty())
        .or_else(|| provider.name.clone().map(|name| name.trim().to_owned()))
        .unwrap_or_default()
}

/// 聚合模型域的全部界面本地状态（挂在 `UiState` 上）。
#[derive(Debug)]
pub struct ModelGroupsUiState {
    pub tab: ProvidersTab,
    pub query: String,
    /// 当前编辑的正式组 id（`None` 为未选中）。
    pub active_group_id: Option<String>,
    /// 面板级错误（名称校验等；保存失败另由 `kernel.error()` 供面板展示）。
    pub group_error: Option<TextKey>,
    /// 列表操作（删除后提示等）不需要额外状态。
    pub name_draft: String,
    pub name_owner_id: Option<String>,
    /// L5：未选齐模型的目标行草稿。
    pub drafts: Vec<TargetDraft>,
    pub next_draft_key: u64,
    /// 每行权重输入缓冲（行键 → 文本）。
    pub weight_drafts: BTreeMap<TargetRowKey, String>,
    /// 快捷添加弹窗。
    pub quick_add_open: bool,
    pub quick_model: String,
    pub quick_selected: Vec<String>,
    /// 删除聚合模型二次确认（按 id 键控）。
    pub delete_group_id: Option<String>,
    /// 上次自动打开首个分组时的 id（避免重复触发迁移写入）。
    pub auto_opened: Option<String>,
    /// 当前显示「已复制」的分组调用名。
    pub copied: Option<CopiedFeedback>,
}

impl Default for ModelGroupsUiState {
    fn default() -> Self {
        Self::new()
    }
}

impl ModelGroupsUiState {
    pub fn new() -> Self {
        Self {
            tab: ProvidersTab::ModelGroups,
            query: String::new(),
            active_group_id: None,
            group_error: None,
            name_draft: String::new(),
            name_owner_id: None,
            drafts: Vec::new(),
            next_draft_key: 0,
            weight_drafts: BTreeMap::new(),
            quick_add_open: false,
            quick_model: String::new(),
            quick_selected: Vec::new(),
            delete_group_id: None,
            auto_opened: None,
            copied: None,
        }
    }

    fn next_draft_key(&mut self) -> u64 {
        self.next_draft_key = self.next_draft_key.wrapping_add(1);
        self.next_draft_key
    }

    /// 打开正式组进入面板编辑；首次打开旧配置时迁移目标排序（有差异才落库）。
    pub fn open_group(&mut self, kernel: &mut ConfigKernel, group_id: &str) -> bool {
        let Some(config) = kernel.draft() else {
            return false;
        };
        let Some(group) = groups_of(config)
            .into_iter()
            .find(|group| group.id == group_id)
        else {
            return false;
        };
        let changed_group = self.active_group_id.as_deref() != Some(group_id);
        if changed_group {
            self.drafts.clear();
            self.weight_drafts.clear();
            self.quick_add_open = false;
            self.quick_model.clear();
            self.quick_selected.clear();
        }
        self.active_group_id = Some(group.id.clone());
        self.group_error = None;
        self.name_owner_id = Some(group.id.clone());
        self.name_draft = group.name.clone();
        if model::needs_target_migration(config, group_id) {
            let id = group_id.to_owned();
            kernel.edit_action(|config| {
                model::migrate_group_targets(config, &id);
            });
        }
        true
    }

    /// 如果当前激活组已不存在（删除或外部刷新），清掉编辑上下文。
    pub fn sync_active(&mut self, kernel: &ConfigKernel) {
        let Some(config) = kernel.draft() else {
            self.active_group_id = None;
            return;
        };
        if let Some(id) = self.active_group_id.clone()
            && !groups_of(config).iter().any(|group| group.id == id)
        {
            self.active_group_id = None;
            self.drafts.clear();
            self.weight_drafts.clear();
            self.group_error = None;
        }
        if let Some(group) = self.active_group(kernel) {
            self.name_owner_id = Some(group.id.clone());
        }
    }

    pub fn active_group(&self, kernel: &ConfigKernel) -> Option<ModelGroupConfig> {
        let id = self.active_group_id.as_deref()?;
        let config = kernel.draft()?;
        groups_of(config).into_iter().find(|group| group.id == id)
    }

    /// 「点击添加」：立即生成默认名与稳定 id、空目标落库并打开编辑。
    pub fn add_model_group(&mut self, kernel: &mut ConfigKernel, lang: Lang) -> Option<String> {
        let config = kernel.draft()?;
        let groups = groups_of(config);
        let base = t(lang, TextKey::NewModelGroup);
        let name = new_group_name(&groups, base);
        let group = make_group(&name);
        let id = group.id.clone();
        if !kernel.edit_action(|config| add_group(config, group)) {
            return None;
        }
        self.group_error = None;
        self.open_group(kernel, &id);
        Some(id)
    }

    /// 重命名当前激活组：校验通过才落库（非法名不写配置）。
    pub fn rename_active(&mut self, kernel: &mut ConfigKernel, new_name: &str) -> bool {
        let Some(group_id) = self.active_group_id.clone() else {
            return false;
        };
        let Some(config) = kernel.draft().cloned() else {
            return false;
        };
        let groups = groups_of(&config);
        match validate_group_name(new_name, &groups, &group_id) {
            Ok(valid) => {
                let current = groups
                    .iter()
                    .find(|group| group.id == group_id)
                    .map(|group| group.name.clone());
                if current.as_deref() == Some(valid.as_str()) {
                    self.name_draft = valid;
                    self.group_error = None;
                    return false;
                }
                self.group_error = None;
                self.name_draft = valid.clone();
                kernel.edit_action(|config| {
                    set_group_name(config, &group_id, &valid);
                });
                true
            }
            Err(issue) => {
                self.group_error = Some(match issue {
                    GroupNameIssue::Empty => TextKey::EnterAName,
                    GroupNameIssue::Slash => TextKey::NameCannotContainASlash,
                    GroupNameIssue::Conflict => TextKey::ModelGroupNameAlreadyExists,
                });
                false
            }
        }
    }

    pub fn set_strategy(&mut self, kernel: &mut ConfigKernel, strategy: &str) -> bool {
        let Some(group_id) = self.active_group_id.clone() else {
            return false;
        };
        self.group_error = None;
        kernel.edit_action(|config| {
            set_group_strategy(config, &group_id, strategy);
        })
    }

    pub fn set_enabled(
        &mut self,
        kernel: &mut ConfigKernel,
        group_id: &str,
        enabled: bool,
    ) -> bool {
        kernel.edit_action(|config| {
            set_group_enabled(config, group_id, enabled);
        })
    }

    /// 删除分组：落库成功语义由内核承担（乐观移除，失败回滚）。
    pub fn remove_group(&mut self, kernel: &mut ConfigKernel, group_id: &str) -> bool {
        let removed = kernel.edit_action(|config| {
            remove_group(config, group_id);
        });
        if removed && self.active_group_id.as_deref() == Some(group_id) {
            self.active_group_id = None;
            self.drafts.clear();
            self.weight_drafts.clear();
            self.group_error = None;
        }
        removed
    }

    pub fn reorder_groups(
        &mut self,
        kernel: &mut ConfigKernel,
        next: Vec<ModelGroupConfig>,
    ) -> bool {
        kernel.edit_action(|config| {
            reorder_groups(config, next);
        })
    }

    fn with_active_targets(
        &mut self,
        kernel: &mut ConfigKernel,
        mutate: impl FnOnce(&mut AppConfig, &str),
    ) -> bool {
        let Some(group_id) = self.active_group_id.clone() else {
            return false;
        };
        self.group_error = None;
        kernel.edit_action(|config| mutate(config, &group_id))
    }

    pub fn update_target_model(
        &mut self,
        kernel: &mut ConfigKernel,
        index: usize,
        model: &str,
    ) -> bool {
        let model = model.to_owned();
        self.with_active_targets(kernel, move |config, group_id| {
            set_target_model(config, group_id, index, &model);
        })
    }

    pub fn update_target_weight(
        &mut self,
        kernel: &mut ConfigKernel,
        index: usize,
        weight: f64,
    ) -> bool {
        self.with_active_targets(kernel, move |config, group_id| {
            set_target_weight(config, group_id, index, weight);
        })
    }

    pub fn remove_target(&mut self, kernel: &mut ConfigKernel, index: usize) -> bool {
        self.with_active_targets(kernel, move |config, group_id| {
            remove_target(config, group_id, index);
        })
    }

    pub fn add_target(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        model_name: &str,
    ) -> bool {
        let provider_id = provider_id.to_owned();
        let model_name = model_name.to_owned();
        self.with_active_targets(kernel, move |config, group_id| {
            add_target(config, group_id, &provider_id, &model_name);
        })
    }

    pub fn add_targets_for_pairs(
        &mut self,
        kernel: &mut ConfigKernel,
        pairs: &[(String, String)],
    ) -> bool {
        let pairs = pairs.to_vec();
        self.with_active_targets(kernel, move |config, group_id| {
            add_targets_for_pairs(config, group_id, &pairs);
        })
    }

    /// 自定义添加：追加一条未保存的目标行草稿。
    pub fn add_pending_target(&mut self) -> u64 {
        let key = self.next_draft_key();
        self.drafts.push(TargetDraft {
            key,
            replaces: None,
            provider_id: String::new(),
            model: String::new(),
        });
        key
    }

    /// 移除未选齐的草稿行（正式行请走 [`remove_target`]）。
    pub fn remove_draft(&mut self, key: u64) {
        self.drafts.retain(|draft| draft.key != key);
        self.weight_drafts
            .retain(|row_key, _| *row_key != TargetRowKey::Draft(key));
    }

    /// L5：修改正式目标行的供应商 → 行进入「未选齐」草稿态（不落库）。
    pub fn begin_target_provider_change(
        &mut self,
        kernel: &ConfigKernel,
        index: usize,
        new_provider: &str,
    ) -> bool {
        let Some(group) = self.active_group(kernel) else {
            return false;
        };
        let Some(target) = group.targets.get(index) else {
            return false;
        };
        let identity = TargetIdentity::of(target);
        if let Some(draft) = self
            .drafts
            .iter_mut()
            .find(|draft| draft.replaces.as_ref() == Some(&identity))
        {
            draft.provider_id = new_provider.trim().to_owned();
            draft.model.clear();
            return true;
        }
        let key = self.next_draft_key();
        self.drafts.push(TargetDraft {
            key,
            replaces: Some(identity),
            provider_id: new_provider.trim().to_owned(),
            model: String::new(),
        });
        true
    }

    /// 草稿行改供应商：清空模型选择，继续保持未选齐态（不落库）。
    pub fn update_draft_provider(&mut self, draft_key: u64, provider_id: &str) -> bool {
        let Some(draft) = self.drafts.iter_mut().find(|draft| draft.key == draft_key) else {
            return false;
        };
        draft.provider_id = provider_id.trim().to_owned();
        draft.model.clear();
        true
    }

    /// 草稿行选模型：供应商与模型都齐了才落库（替换正式行或追加新目标），
    /// 并清掉草稿行；只选了模型但供应商为空时不落库。
    pub fn update_draft_model(
        &mut self,
        kernel: &mut ConfigKernel,
        draft_key: u64,
        model_name: &str,
    ) -> bool {
        let Some(position) = self.drafts.iter().position(|draft| draft.key == draft_key) else {
            return false;
        };
        self.drafts[position].model = model_name.trim().to_owned();
        let ready = {
            let draft = &self.drafts[position];
            !draft.provider_id.trim().is_empty() && !draft.model.trim().is_empty()
        };
        if !ready {
            return false;
        }
        let draft = self.drafts.remove(position);
        let committed = match &draft.replaces {
            Some(old) => {
                let old = old.clone();
                let provider_id = draft.provider_id.clone();
                let model_name = draft.model.clone();
                self.with_active_targets(kernel, move |config, group_id| {
                    replace_target(config, group_id, &old, &provider_id, &model_name);
                })
            }
            None => {
                let provider_id = draft.provider_id.clone();
                let model_name = draft.model.clone();
                self.with_active_targets(kernel, move |config, group_id| {
                    add_target(config, group_id, &provider_id, &model_name);
                })
            }
        };
        if !committed {
            self.drafts.insert(position, draft);
        } else {
            self.weight_drafts
                .retain(|row_key, _| *row_key != TargetRowKey::Draft(draft_key));
        }
        committed
    }

    /// 拖拽松手后按展示行顺序整序提交（未选齐草稿行保留原位语义：替换行按原
    /// 身份跟随，新行不进入配置）。
    pub fn commit_row_order(&mut self, kernel: &mut ConfigKernel, rows: &[TargetRow]) -> bool {
        let Some(group) = self.active_group(kernel) else {
            return false;
        };
        let mut next: Vec<ModelGroupTarget> = Vec::new();
        for row in rows {
            match row {
                TargetRow::Formal { target } => next.push(target.clone()),
                TargetRow::Draft {
                    replaces: Some(identity),
                    ..
                } => {
                    if let Some(target) = group.targets.iter().find(|t| identity.matches(t)) {
                        next.push(target.clone());
                    }
                }
                TargetRow::Draft { replaces: None, .. } => {}
            }
        }
        let same = next.len() == group.targets.len()
            && next
                .iter()
                .zip(group.targets.iter())
                .all(|(left, right)| TargetIdentity::of(left) == TargetIdentity::of(right));
        if same {
            return false;
        }
        self.with_active_targets(kernel, move |config, group_id| {
            reorder_targets(config, group_id, next);
        })
    }

    // ---- 快捷添加弹窗 ----

    pub fn open_quick_add(&mut self) {
        self.quick_add_open = true;
        self.quick_model.clear();
        self.quick_selected.clear();
    }

    pub fn close_quick_add(&mut self) {
        self.quick_add_open = false;
        self.quick_model.clear();
        self.quick_selected.clear();
    }

    pub fn pick_quick_model(&mut self, providers: &[GatewayProviderConfig], model_name: &str) {
        self.quick_model = model_name.to_owned();
        self.quick_selected = providers_serving_model(providers, model_name)
            .into_iter()
            .map(provider_key)
            .collect();
    }

    pub fn toggle_quick_provider(&mut self, key: &str, checked: bool) {
        self.quick_selected.retain(|item| item != key);
        if checked {
            self.quick_selected.push(key.to_owned());
        }
    }

    pub fn quick_provider_keys(&self, providers: &[GatewayProviderConfig]) -> Vec<String> {
        providers_serving_model(providers, &self.quick_model)
            .into_iter()
            .map(provider_key)
            .collect()
    }

    /// 应用快捷添加：按勾选的供应商各加一条同名模型目标。
    pub fn confirm_quick_add(
        &mut self,
        kernel: &mut ConfigKernel,
        providers: &[GatewayProviderConfig],
    ) -> bool {
        let model_name = self.quick_model.trim().to_owned();
        let pairs: Vec<(String, String)> = providers_serving_model(providers, &model_name)
            .into_iter()
            .filter(|provider| self.quick_selected.contains(&provider_key(provider)))
            .map(|provider| {
                let model = provider
                    .models_slice()
                    .iter()
                    .find(|candidate| candidate.trim().to_lowercase() == model_name.to_lowercase())
                    .cloned()
                    .unwrap_or_else(|| model_name.clone());
                (provider_key(provider), model)
            })
            .collect();
        let committed = self.add_targets_for_pairs(kernel, &pairs);
        self.close_quick_add();
        committed
    }
}

/// 模型候选名（供聚合面板与快捷添加使用；与 `distinctProviderModelNames` 同口径）。
pub fn provider_model_names(providers: &[GatewayProviderConfig]) -> Vec<String> {
    distinct_provider_model_names(providers)
}

/// 目标行是否启用（导入给面板以复用状态口径）。
pub fn group_enabled(group: &ModelGroupConfig) -> bool {
    is_model_group_enabled(group)
}

/// 供测试构造配置样本。
pub fn config_with_groups(groups: Vec<ModelGroupConfig>) -> AppConfig {
    let value = serde_json::to_value(&groups).unwrap_or(Value::Null);
    wr_viewmodel::config::normalize_config(AppConfig {
        model_groups: wr_viewmodel::model_groups::normalize_model_groups(Some(&value)),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::config::ConfigEffect;
    use std::time::Duration;
    use wr_viewmodel::dto::config::{ApiKeyConfig, AppConfig};

    fn target(provider_id: &str, model: &str) -> ModelGroupTarget {
        ModelGroupTarget {
            model: model.to_owned(),
            provider_id: provider_id.to_owned(),
            ..Default::default()
        }
    }

    fn group(id: &str, name: &str) -> ModelGroupConfig {
        ModelGroupConfig {
            id: id.to_owned(),
            name: name.to_owned(),
            enabled: Some(true),
            strategy: Some("first".to_owned()),
            targets: vec![target("p1", "gpt-4o"), target("p2", "gpt-4o")],
            ..Default::default()
        }
    }

    fn ready(groups: Vec<ModelGroupConfig>) -> ConfigKernel {
        ConfigKernel::ready(config_with_groups(groups))
    }

    fn take_save(kernel: &mut ConfigKernel) -> Option<wr_viewmodel::dto::AppConfig> {
        match kernel.take_effect(Duration::from_millis(0)) {
            Some(ConfigEffect::SaveConfig(request)) => Some(request.config),
            None => None,
        }
    }

    /// 取出一笔待发保存并立即以成功回包落地（释放单通道在途位）。
    fn drain_save(kernel: &mut ConfigKernel) -> Option<AppConfig> {
        match kernel.take_effect(Duration::from_millis(0)) {
            Some(ConfigEffect::SaveConfig(request)) => {
                let config = request.config.clone();
                assert!(kernel.apply_save_result(request.request_id, Ok(request.config)));
                Some(config)
            }
            None => None,
        }
    }

    fn saved_groups(kernel: &ConfigKernel) -> Vec<ModelGroupConfig> {
        groups_of(kernel.draft().expect("draft"))
    }

    #[test]
    fn add_model_group_creates_empty_group_and_opens_editor() {
        let mut state = ModelGroupsUiState::new();
        let mut kernel = ready(Vec::new());
        let id = state
            .add_model_group(&mut kernel, Lang::En)
            .expect("立即建组");
        let groups = saved_groups(&kernel);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].name, "New model group 1");
        assert!(groups[0].targets.is_empty());
        assert!(groups[0].id.starts_with("mg-"));
        assert_eq!(state.active_group_id.as_deref(), Some(id.as_str()));
        assert_eq!(state.name_draft, "New model group 1");
        let saved = take_save(&mut kernel).expect("建组立即落库");
        assert_eq!(saved.model_groups.len(), 1);
    }

    #[test]
    fn empty_target_group_survives_normalization_and_accepts_targets() {
        let mut state = ModelGroupsUiState::new();
        let mut kernel = ready(Vec::new());
        state.add_model_group(&mut kernel, Lang::En);
        assert!(state.add_target(&mut kernel, "p1", "m1"));
        let groups = saved_groups(&kernel);
        let targets = &groups[0].targets;
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].provider_id, "p1");
        assert_eq!(targets[0].model, "m1");
        assert_eq!(targets[0].priority, Some(0));
        assert_eq!(targets[0].enabled, Some(true));
    }

    #[test]
    fn consecutive_adds_increment_group_names() {
        let mut state = ModelGroupsUiState::new();
        let mut kernel = ready(Vec::new());
        state.add_model_group(&mut kernel, Lang::En);
        state.add_model_group(&mut kernel, Lang::En);
        let names: Vec<String> = saved_groups(&kernel)
            .into_iter()
            .map(|group| group.name)
            .collect();
        assert_eq!(names, vec!["New model group 1", "New model group 2"]);
    }

    #[test]
    fn add_model_group_uses_localized_default_name() {
        let mut state = ModelGroupsUiState::new();
        let mut kernel = ready(Vec::new());
        state.add_model_group(&mut kernel, Lang::Zh);
        assert_eq!(saved_groups(&kernel)[0].name, "新增聚合模型1");
    }

    #[test]
    fn add_model_group_save_failure_rolls_back_draft_and_reports_error() {
        let mut state = ModelGroupsUiState::new();
        let mut kernel = ready(Vec::new());
        state.add_model_group(&mut kernel, Lang::En);
        let request = kernel.take_effect(Duration::from_millis(0));
        let Some(ConfigEffect::SaveConfig(request)) = request else {
            panic!("应有保存请求");
        };
        assert!(
            kernel.apply_save_result(request.request_id, Err("save failed".to_owned())),
            "回包落地"
        );
        assert!(
            saved_groups(&kernel).is_empty(),
            "动作型保存失败：草稿回滚到保存前（空组不残留）"
        );
        assert_eq!(kernel.error(), Some("save failed"));
        state.sync_active(&kernel);
        assert!(
            state.active_group_id.is_none(),
            "回滚后激活组不存在 → 清空编辑上下文"
        );
    }

    #[test]
    fn rename_validates_empty_slash_and_duplicate_names() {
        let mut state = ModelGroupsUiState::new();
        let mut kernel = ready(vec![group("g1", "alpha"), group("g2", "beta")]);
        assert!(state.open_group(&mut kernel, "g1"));

        assert!(!state.rename_active(&mut kernel, "  "));
        assert_eq!(state.group_error, Some(TextKey::EnterAName));
        assert!(!state.rename_active(&mut kernel, "a/b"));
        assert_eq!(state.group_error, Some(TextKey::NameCannotContainASlash));
        assert!(!state.rename_active(&mut kernel, "BETA"));
        assert_eq!(
            state.group_error,
            Some(TextKey::ModelGroupNameAlreadyExists)
        );
        assert_eq!(saved_groups(&kernel)[0].name, "alpha", "非法名不落库");

        assert!(state.rename_active(&mut kernel, "alpha-edited"));
        assert!(state.group_error.is_none());
        assert_eq!(saved_groups(&kernel)[0].name, "alpha-edited");
        let saved = take_save(&mut kernel).expect("改名即时落库");
        assert_eq!(saved.model_groups[0].name, "alpha-edited");
    }

    #[test]
    fn open_group_migrates_target_order_once() {
        let mut legacy = group("g1", "legacy");
        legacy.targets = vec![
            ModelGroupTarget {
                priority: Some(5),
                ..target("p1", "slow")
            },
            ModelGroupTarget {
                priority: Some(0),
                ..target("p2", "fast")
            },
            ModelGroupTarget {
                priority: Some(0),
                ..target("p3", "mid")
            },
        ];
        let mut kernel = ready(vec![legacy, group("g-empty", "empty")]);
        kernel = ConfigKernel::ready(AppConfig {
            model_groups: {
                let mut cfg = kernel.draft().unwrap().clone();
                cfg.model_groups[1].targets.clear();
                cfg.model_groups
            },
            ..Default::default()
        });

        let mut state = ModelGroupsUiState::new();
        assert!(state.open_group(&mut kernel, "g1"));
        let migrated = &saved_groups(&kernel)[0];
        let models: Vec<&str> = migrated
            .targets
            .iter()
            .map(|target| target.model.as_str())
            .collect();
        assert_eq!(models, vec!["fast", "mid", "slow"]);
        let priorities: Vec<Option<i64>> = migrated.targets.iter().map(|t| t.priority).collect();
        assert_eq!(priorities, vec![Some(0), Some(1), Some(2)]);
        assert!(take_save(&mut kernel).is_some(), "迁移有差异才落库");

        // 重复打开幂等：不再产生保存。
        assert!(state.open_group(&mut kernel, "g1"));
        assert!(take_save(&mut kernel).is_none());

        // 打开空目标组不产生迁移写入。
        assert!(state.open_group(&mut kernel, "g-empty"));
        assert!(take_save(&mut kernel).is_none());
    }

    #[test]
    fn target_add_is_idempotent_and_remove_persists() {
        let mut state = ModelGroupsUiState::new();
        let mut kernel = ready(vec![group("g1", "alpha")]);
        assert!(state.open_group(&mut kernel, "g1"));
        drain_save(&mut kernel);
        state.add_target(&mut kernel, "p1", "GPT-4o");
        assert_eq!(
            saved_groups(&kernel)[0].targets.len(),
            2,
            "同供应商同名模型幂等去重"
        );
        state.add_target(&mut kernel, "p2", "m2");
        assert_eq!(saved_groups(&kernel)[0].targets.len(), 3);
        drain_save(&mut kernel);
        state.remove_target(&mut kernel, 0);
        let providers: Vec<String> = saved_groups(&kernel)[0]
            .targets
            .iter()
            .map(|target| target.provider_id.clone())
            .collect();
        assert_eq!(providers, vec!["p2", "p2"]);
        assert!(drain_save(&mut kernel).is_some(), "删除目标即时落库");
    }

    #[test]
    fn enable_toggle_and_delete_persist_and_clear_editor() {
        let mut state = ModelGroupsUiState::new();
        let mut kernel = ready(vec![group("g1", "alpha")]);
        state.set_enabled(&mut kernel, "g1", false);
        assert_eq!(saved_groups(&kernel)[0].enabled, Some(false));
        assert!(take_save(&mut kernel).is_some());

        assert!(state.open_group(&mut kernel, "g1"));
        assert!(state.remove_group(&mut kernel, "g1"));
        assert!(saved_groups(&kernel).is_empty());
        assert!(
            state.active_group_id.is_none(),
            "删除当前编辑组清空编辑上下文"
        );
        assert!(state.active_group(&kernel).is_none());
    }

    #[test]
    fn l5_provider_change_draft_keeps_row_until_model_chosen() {
        // L5：只改供应商时行进入未选齐草稿态，不落库、不丢行；选齐模型后才写配置。
        let mut state = ModelGroupsUiState::new();
        let mut kernel = ready(vec![group("g1", "alpha")]);
        assert!(state.open_group(&mut kernel, "g1"));
        drain_save(&mut kernel);

        assert!(state.begin_target_provider_change(&kernel, 0, "p3"));
        assert!(
            saved_groups(&kernel)[0].targets[0].provider_id == "p1",
            "只改供应商不写配置"
        );
        assert!(drain_save(&mut kernel).is_none(), "草稿态不发保存请求");
        let draft_key = state.drafts[0].key;
        let rows = target_rows(&state.active_group(&kernel).unwrap(), &state.drafts);
        assert_eq!(rows.len(), 2, "行仍保留");
        match &rows[0] {
            TargetRow::Draft {
                provider_id, model, ..
            } => {
                assert_eq!(provider_id, "p3");
                assert!(model.is_empty());
                assert!(row_has_missing_model(&rows[0]));
            }
            other => panic!("首行应为草稿行: {other:?}"),
        }
        // 未选齐时再改供应商仍不落库。
        assert!(state.update_draft_provider(draft_key, "p4"));
        assert!(drain_save(&mut kernel).is_none());
        // 选齐模型后才落库：替换原位置，保留后续行的优先级。
        assert!(state.update_draft_model(&mut kernel, draft_key, "m4"));
        assert!(state.drafts.is_empty(), "落库后清掉草稿行");
        let targets = &saved_groups(&kernel)[0].targets;
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].provider_id, "p4");
        assert_eq!(targets[0].model, "m4");
        assert_eq!(targets[0].priority, Some(0));
        assert_eq!(targets[1].provider_id, "p2");
        assert_eq!(targets[1].priority, Some(1));
        assert!(drain_save(&mut kernel).is_some(), "选齐模型后整序落库");
    }

    #[test]
    fn drag_reorder_commits_on_drop_and_failure_rolls_back() {
        let mut state = ModelGroupsUiState::new();
        let mut kernel = ready(vec![group("g1", "alpha")]);
        assert!(state.open_group(&mut kernel, "g1"));
        drain_save(&mut kernel);

        let active = state.active_group(&kernel).unwrap();
        let mut rows = target_rows(&active, &state.drafts);
        rows.swap(0, 1);
        assert!(state.commit_row_order(&mut kernel, &rows));
        let targets = &saved_groups(&kernel)[0].targets;
        assert_eq!(targets[0].provider_id, "p2");
        assert_eq!(targets[0].priority, Some(0));
        assert_eq!(targets[1].provider_id, "p1");
        assert_eq!(targets[1].priority, Some(1));

        // 失败回滚：草稿恢复原顺序，内核错误供面板提示。
        let Some(ConfigEffect::SaveConfig(request)) = kernel.take_effect(Duration::from_millis(0))
        else {
            panic!("应有保存请求");
        };
        assert!(kernel.apply_save_result(request.request_id, Err("save failed".to_owned())));
        let targets = &saved_groups(&kernel)[0].targets;
        assert_eq!(targets[0].provider_id, "p1", "失败回滚到保存前顺序");
        assert_eq!(kernel.error(), Some("save failed"));

        // 顺序没变时不产生写入。
        let rows = target_rows(&saved_groups(&kernel)[0], &state.drafts);
        assert!(!state.commit_row_order(&mut kernel, &rows));
        assert!(take_save(&mut kernel).is_none());
    }

    #[test]
    fn quick_add_and_pending_target_rows_commit_when_complete() {
        let providers = vec![
            GatewayProviderConfig {
                id: Some("p1".to_owned()),
                name: Some("Primary".to_owned()),
                models: Some(vec!["gpt-4o".to_owned(), "m1".to_owned()]),
                ..Default::default()
            },
            GatewayProviderConfig {
                id: Some("p2".to_owned()),
                name: Some("Secondary".to_owned()),
                models: Some(vec!["GPT-4o".to_owned()]),
                ..Default::default()
            },
        ];
        let mut state = ModelGroupsUiState::new();
        let mut kernel = ready(vec![ModelGroupConfig {
            id: "g1".to_owned(),
            name: "alpha".to_owned(),
            enabled: Some(true),
            strategy: Some("first".to_owned()),
            targets: vec![],
            ..Default::default()
        }]);
        assert!(state.open_group(&mut kernel, "g1"));

        // 快捷添加：默认全选提供该模型的供应商；取消一个只添加另一个。
        state.open_quick_add();
        state.pick_quick_model(&providers, "gpt-4o");
        assert_eq!(state.quick_selected.len(), 2);
        state.toggle_quick_provider("p1", false);
        assert!(state.confirm_quick_add(&mut kernel, &providers));
        let targets = &saved_groups(&kernel)[0].targets;
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].provider_id, "p2");
        assert_eq!(targets[0].model, "GPT-4o", "保留供应商侧大小写");
        assert!(!state.quick_add_open);

        // 自定义添加：供应商与模型选齐才转正入配置，未选齐只是草稿行。
        let key = state.add_pending_target();
        assert!(!state.update_draft_model(&mut kernel, key, "m1"));
        assert_eq!(
            saved_groups(&kernel)[0].targets.len(),
            1,
            "供应商没选不落库"
        );
        assert!(state.update_draft_provider(key, "p1"));
        assert!(state.update_draft_model(&mut kernel, key, "m1"));
        let targets = &saved_groups(&kernel)[0].targets;
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[1].provider_id, "p1");
        assert_eq!(targets[1].model, "m1");
        assert!(state.drafts.is_empty());
    }

    #[test]
    fn unrelated_config_edits_are_preserved_across_group_saves() {
        // 内核单通道：其他域的编辑（如 APIKEYS）与聚合模型保存互不覆盖。
        let mut config = config_with_groups(vec![group("g1", "alpha")]);
        config.api_keys = vec![ApiKeyConfig {
            id: Some("key_a".to_owned()),
            key: Some("sk-a".to_owned()),
            name: Some("Alpha".to_owned()),
            ..Default::default()
        }];
        let mut kernel = ConfigKernel::ready(config);
        let mut state = ModelGroupsUiState::new();
        assert!(state.open_group(&mut kernel, "g1"));
        state.set_strategy(&mut kernel, "weighted");
        let saved = take_save(&mut kernel).expect("保存配置");
        assert_eq!(saved.api_keys.len(), 1, "其他域字段不丢");
        assert_eq!(saved.model_groups[0].strategy.as_deref(), Some("weighted"));
        let priorities: Vec<Option<i64>> = saved.model_groups[0]
            .targets
            .iter()
            .map(|target| target.priority)
            .collect();
        assert_eq!(priorities, vec![Some(0), Some(0)], "weighted 全体同层");
    }
}
