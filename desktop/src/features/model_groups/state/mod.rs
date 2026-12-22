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

mod quick_add;
mod targets;
#[cfg(test)]
mod tests;

pub use targets::{
    TargetDraft, TargetRow, TargetRowKey, group_enabled, provider_key, provider_model_names,
    row_has_missing_model, target_availability, target_rows,
};

/// 聚合模型域的全部界面本地状态（挂在 `UiState` 上）。
#[derive(Debug)]
pub struct ModelGroupsUiState {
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
    /// 等待保存回包成功后再弹出的成功提示（S5：失败回滚不提示成功）。
    pub pending_success: Option<TextKey>,
}

impl Default for ModelGroupsUiState {
    fn default() -> Self {
        Self::new()
    }
}

/// 供测试构造配置样本。
pub fn config_with_groups(groups: Vec<ModelGroupConfig>) -> AppConfig {
    let value = serde_json::to_value(&groups).unwrap_or(Value::Null);
    wr_viewmodel::config::normalize_config(AppConfig {
        model_groups: wr_viewmodel::model_groups::normalize_model_groups(Some(&value)),
        ..Default::default()
    })
}

impl ModelGroupsUiState {
    pub fn new() -> Self {
        Self {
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
            pending_success: None,
        }
    }

    /// 保存回包成功：取走等待中的成功提示（如删除分组）。
    pub fn on_save_success(&mut self) -> Option<TextKey> {
        self.pending_success.take()
    }

    /// 保存回包失败：内核已回滚并报错，丢弃等待中的成功提示。
    pub fn on_save_failure(&mut self) {
        self.pending_success = None;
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
        if kernel.has_in_flight_save() {
            return None;
        }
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
}
