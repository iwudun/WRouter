//! 聚合模型配置变更与校验（方案 §9.2）：纯 mutator，配置经 `ConfigKernel`
//! 单通道落库（`saveConfig`）。
//!
//! 语义对齐 `shared/model-groups.ts`：顺序即优先级（`serializeTargetsByOrder`）、
//! 打开旧配置即迁移（`migrateTargetsByOrder`）、名称冲突检查（大小写不敏感）、
//! 目标行重复检查（同供应商同名模型只允许一条）。

use serde_json::Value;
use wr_viewmodel::common::next_numbered_name;
use wr_viewmodel::dto::config::{AppConfig, ModelGroupConfig, ModelGroupTarget};
use wr_viewmodel::model_groups::{
    create_model_group, is_duplicate_model_group_target, is_model_group_enabled,
    migrate_targets_by_order, model_group_name_conflict, normalize_model_groups,
    serialize_targets_by_order,
};

/// 目标行的稳定身份（同供应商 + 同模型名小写）。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TargetIdentity {
    pub provider_id: String,
    pub model: String,
}

impl TargetIdentity {
    pub fn of(target: &ModelGroupTarget) -> Self {
        Self {
            provider_id: target.provider_id.trim().to_owned(),
            model: target.model.trim().to_lowercase(),
        }
    }

    pub fn matches(&self, target: &ModelGroupTarget) -> bool {
        target.provider_id.trim() == self.provider_id
            && target.model.trim().to_lowercase() == self.model
    }
}

/// 当前配置里的聚合模型（与后端 `parse_model_groups` 同口径归一，保留空组）。
pub fn groups_of(config: &AppConfig) -> Vec<ModelGroupConfig> {
    let value = serde_json::to_value(&config.model_groups).unwrap_or(Value::Null);
    normalize_model_groups(Some(&value))
}

fn store_groups(config: &mut AppConfig, groups: Vec<ModelGroupConfig>) {
    config.model_groups = groups;
}

/// 改名、改策略、改目标等即时落库的统一入口：每次落库按列表序重排优先级。
pub fn update_group(
    config: &mut AppConfig,
    group_id: &str,
    mutate: impl FnOnce(&mut ModelGroupConfig),
) -> bool {
    let mut groups = groups_of(config);
    let Some(group) = groups.iter_mut().find(|group| group.id == group_id) else {
        return false;
    };
    mutate(group);
    group.targets = serialize_targets_by_order(&group.targets, group.strategy.as_deref());
    store_groups(config, groups);
    true
}

/// 默认名（「New model group N」/「新增聚合模型N」）。
pub fn new_group_name(groups: &[ModelGroupConfig], base: &str) -> String {
    next_numbered_name(groups.iter().map(|group| group.name.as_str()), base)
}

/// 「点击添加」即建的空聚合组（空 targets 组可落库，运行期跳过）。
pub fn make_group(name: &str) -> ModelGroupConfig {
    create_model_group(name)
}

pub fn add_group(config: &mut AppConfig, group: ModelGroupConfig) {
    let mut groups = groups_of(config);
    groups.push(group);
    store_groups(config, groups);
}

pub enum GroupNameIssue {
    Empty,
    Slash,
    Conflict,
}

/// 聚合名校验：必填、不能含斜杠、不能与其它聚合重名（大小写不敏感）。
pub fn validate_group_name(
    name: &str,
    groups: &[ModelGroupConfig],
    self_id: &str,
) -> Result<String, GroupNameIssue> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(GroupNameIssue::Empty);
    }
    if trimmed.contains('/') {
        return Err(GroupNameIssue::Slash);
    }
    if model_group_name_conflict(trimmed, groups, Some(self_id)).is_some() {
        return Err(GroupNameIssue::Conflict);
    }
    Ok(trimmed.to_owned())
}

pub fn set_group_name(config: &mut AppConfig, group_id: &str, name: &str) -> bool {
    let trimmed = name.trim().to_owned();
    update_group(config, group_id, |group| group.name = trimmed)
}

pub fn set_group_strategy(config: &mut AppConfig, group_id: &str, strategy: &str) -> bool {
    let strategy = strategy.to_owned();
    update_group(config, group_id, |group| group.strategy = Some(strategy))
}

pub fn set_group_enabled(config: &mut AppConfig, group_id: &str, enabled: bool) -> bool {
    update_group(config, group_id, |group| group.enabled = Some(enabled))
}

pub fn set_target_weight(
    config: &mut AppConfig,
    group_id: &str,
    index: usize,
    weight: f64,
) -> bool {
    let weight = if weight.is_finite() && weight >= 0.0 {
        weight
    } else {
        0.0
    };
    update_group(config, group_id, |group| {
        if let Some(target) = group.targets.get_mut(index) {
            target.weight = Some(weight);
        }
    })
}

pub fn set_target_model(config: &mut AppConfig, group_id: &str, index: usize, model: &str) -> bool {
    let model = model.trim().to_owned();
    update_group(config, group_id, |group| {
        if let Some(target) = group.targets.get_mut(index) {
            target.model = model;
        }
    })
}

pub fn add_target(config: &mut AppConfig, group_id: &str, provider_id: &str, model: &str) -> bool {
    let target = ModelGroupTarget {
        model: model.trim().to_owned(),
        provider_id: provider_id.trim().to_owned(),
        ..Default::default()
    };
    update_group(config, group_id, |group| {
        if !is_duplicate_model_group_target(group, &target) {
            group.targets.push(target);
        }
    })
}

/// 快捷添加：同名模型跨供应商，按 `(provider_id, model)` 逐条幂等加入。
pub fn add_targets_for_pairs(
    config: &mut AppConfig,
    group_id: &str,
    pairs: &[(String, String)],
) -> bool {
    update_group(config, group_id, |group| {
        for (provider_id, model) in pairs {
            let target = ModelGroupTarget {
                model: model.trim().to_owned(),
                provider_id: provider_id.trim().to_owned(),
                ..Default::default()
            };
            if !is_duplicate_model_group_target(group, &target) {
                group.targets.push(target);
            }
        }
    })
}

pub fn remove_target(config: &mut AppConfig, group_id: &str, index: usize) -> bool {
    update_group(config, group_id, |group| {
        if index < group.targets.len() {
            group.targets.remove(index);
        }
    })
}

/// L5：行先进入「未选齐」草稿态，选齐模型后才把该行替换落库（保留原位置与权重）。
pub fn replace_target(
    config: &mut AppConfig,
    group_id: &str,
    old: &TargetIdentity,
    provider_id: &str,
    model: &str,
) -> bool {
    update_group(config, group_id, |group| {
        let next_provider = provider_id.trim().to_owned();
        let next_model = model.trim().to_owned();
        if let Some(slot) = group.targets.iter_mut().find(|target| old.matches(target)) {
            slot.provider_id = next_provider;
            slot.model = next_model;
            return;
        }
        let target = ModelGroupTarget {
            model: next_model,
            provider_id: next_provider,
            ..Default::default()
        };
        if !is_duplicate_model_group_target(group, &target) {
            group.targets.push(target);
        }
    })
}

pub fn reorder_targets(
    config: &mut AppConfig,
    group_id: &str,
    next: Vec<ModelGroupTarget>,
) -> bool {
    update_group(config, group_id, |group| group.targets = next)
}

/// 打开旧配置即迁移到「顺序即优先级」：有差异才写入（幂等）。
pub fn migrate_group_targets(config: &mut AppConfig, group_id: &str) -> bool {
    let mut groups = groups_of(config);
    let Some(group) = groups.iter_mut().find(|group| group.id == group_id) else {
        return false;
    };
    let migrated = migrate_targets_by_order(group);
    if migrated == group.targets {
        return false;
    }
    group.targets = migrated;
    store_groups(config, groups);
    true
}

/// 打开时是否需要迁移（避免无差异的写入）。
pub fn needs_target_migration(config: &AppConfig, group_id: &str) -> bool {
    groups_of(config)
        .into_iter()
        .find(|group| group.id == group_id)
        .is_some_and(|group| migrate_targets_by_order(&group) != group.targets)
}

pub fn remove_group(config: &mut AppConfig, group_id: &str) -> bool {
    let mut groups = groups_of(config);
    let before = groups.len();
    groups.retain(|group| group.id != group_id);
    if groups.len() == before {
        return false;
    }
    store_groups(config, groups);
    true
}

pub fn reorder_groups(config: &mut AppConfig, next: Vec<ModelGroupConfig>) -> bool {
    let value = serde_json::to_value(&next).unwrap_or(Value::Null);
    store_groups(config, normalize_model_groups(Some(&value)));
    true
}

pub fn is_group_enabled(group: &ModelGroupConfig) -> bool {
    is_model_group_enabled(group)
}
