//! 聚合模型纯逻辑（移植 `pages/home/shared/model-groups.ts`）。
//!
//! 归一化与后端 `wr-domain/src/routing/contracts.rs` 的
//! `ModelGroupTarget::from_value` / `ModelGroup::from_value` 同口径；
//! 配置层展示归一保留空 targets 的组（20261129_02），运行期路由编译由
//! 后端 `parse_model_groups` 跳过空组。

use std::collections::HashSet;

use serde_json::Value;

use crate::dto::config::{ModelGroupConfig, ModelGroupTarget};
use crate::dto::providers::GatewayProviderConfig;

/// 聚合模型命名空间保留名（客户端 `wrouter/<聚合名>` 前缀调用与
/// `/v1/models` 的 `owned_by`）。
pub const RESERVED_PROVIDER_SLUG: &str = "wrouter";

/// 聚合策略白名单。
pub const MODEL_GROUP_STRATEGIES: [&str; 3] = ["first", "weighted", "sticky"];

const BASE36_ALPHABET: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";

fn base36(mut value: u64) -> String {
    if value == 0 {
        return "0".to_owned();
    }
    let mut digits = Vec::new();
    while value > 0 {
        digits.push(BASE36_ALPHABET[(value % 36) as usize] as char);
        value /= 36;
    }
    digits.iter().rev().collect()
}

fn random_base36(length: usize) -> String {
    let bytes = uuid::Uuid::new_v4().into_bytes();
    (0..length)
        .map(|index| BASE36_ALPHABET[(bytes[index % bytes.len()] as usize) % 36] as char)
        .collect()
}

/// JS `Number(value)` 的 JSON 值语义近似。
fn js_number(value: &Value) -> f64 {
    match value {
        Value::Null => 0.0,
        Value::Bool(flag) => {
            if *flag {
                1.0
            } else {
                0.0
            }
        }
        Value::Number(number) => number.as_f64().unwrap_or(f64::NAN),
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                0.0
            } else {
                trimmed.parse::<f64>().unwrap_or(f64::NAN)
            }
        }
        Value::Array(items) => {
            if items.is_empty() {
                0.0
            } else if items.len() == 1 {
                js_number(&items[0])
            } else {
                f64::NAN
            }
        }
        Value::Object(_) => f64::NAN,
    }
}

/// JS `Boolean(value)` 的真值判定。
fn js_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|value| value != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

pub fn is_model_group_strategy(value: &str) -> bool {
    MODEL_GROUP_STRATEGIES.contains(&value)
}

fn normalize_target(raw: &Value) -> Option<ModelGroupTarget> {
    let map = raw.as_object()?;
    let provider_id = map
        .get("providerId")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let model = map
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if provider_id.is_empty() || model.is_empty() {
        return None;
    }
    let mut target = ModelGroupTarget {
        model: model.to_owned(),
        provider_id: provider_id.to_owned(),
        ..Default::default()
    };
    if let Some(raw_weight) = map.get("weight") {
        let weight = js_number(raw_weight);
        if weight.is_finite() && weight >= 0.0 {
            target.weight = Some(weight);
        }
    }
    if let Some(raw_priority) = map.get("priority") {
        let priority = js_number(raw_priority);
        if priority.is_finite() {
            target.priority = Some(priority.trunc() as i64);
        }
    }
    if let Some(raw_enabled) = map.get("enabled") {
        target.enabled = Some(js_truthy(raw_enabled));
    }
    Some(target)
}

/// 与后端 `parse_model_groups` 同口径：非法项跳过、名称小写去重首见胜出。
///
/// 20261129_02：**空 targets 的组保留** —— 「点击添加」即落库的新聚合模型在
/// 用户选目标之前就是空组；只有运行期路由编译会跳过空组。
pub fn normalize_model_groups(raw: Option<&Value>) -> Vec<ModelGroupConfig> {
    let Some(Value::Array(items)) = raw else {
        return Vec::new();
    };
    let mut seen: HashSet<String> = HashSet::new();
    let mut groups: Vec<ModelGroupConfig> = Vec::new();
    for item in items {
        let Some(value) = item.as_object() else {
            continue;
        };
        let name = value
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if name.is_empty() {
            continue;
        }
        let targets = match value.get("targets") {
            Some(Value::Array(entries)) => entries.iter().filter_map(normalize_target).collect(),
            _ => Vec::new(),
        };
        let key = name.to_lowercase();
        if !seen.insert(key) {
            continue;
        }
        let id = value
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(create_model_group_id);
        let enabled = value.get("enabled").map(js_truthy);
        let strategy = value
            .get("strategy")
            .and_then(Value::as_str)
            .filter(|strategy| is_model_group_strategy(strategy))
            .map(str::to_owned);
        groups.push(ModelGroupConfig {
            id,
            name: name.to_owned(),
            enabled,
            strategy,
            targets,
            extra: Default::default(),
        });
    }
    groups
}

/// 稳定 id（时间戳 36 进制 + 随机段）。
pub fn create_model_group_id() -> String {
    let now = chrono::Utc::now().timestamp_millis().max(0) as u64;
    format!("mg-{}-{}", base36(now), random_base36(6))
}

/// 「点击添加」即建的空聚合组（20261129_02）。
pub fn create_model_group(name: &str) -> ModelGroupConfig {
    ModelGroupConfig {
        id: create_model_group_id(),
        name: name.to_owned(),
        enabled: Some(true),
        strategy: Some("first".to_owned()),
        targets: Vec::new(),
        extra: Default::default(),
    }
}

pub fn is_model_group_enabled(group: &ModelGroupConfig) -> bool {
    group.enabled != Some(false)
}

pub fn model_group_target_weight(target: &ModelGroupTarget) -> f64 {
    match target.weight {
        Some(weight) if weight.is_finite() && weight >= 0.0 => weight,
        _ => 1.0,
    }
}

/// 顺序即优先级：first/sticky 按列表序给 0..n-1；weighted 全体同层
/// （priority 0）。启用开关统一 `enabled: true`。
pub fn serialize_targets_by_order(
    targets: &[ModelGroupTarget],
    strategy: Option<&str>,
) -> Vec<ModelGroupTarget> {
    targets
        .iter()
        .enumerate()
        .map(|(index, target)| {
            let priority = if strategy == Some("weighted") {
                0
            } else {
                index as i64
            };
            if target.priority == Some(priority) && target.enabled == Some(true) {
                return target.clone();
            }
            let mut next = target.clone();
            next.enabled = Some(true);
            next.priority = Some(priority);
            next
        })
        .collect()
}

/// 旧配置打开即迁移：按旧 priority 升序稳定排序后按新语义序列化。
pub fn migrate_targets_by_order(group: &ModelGroupConfig) -> Vec<ModelGroupTarget> {
    let mut sorted = group.targets.clone();
    sorted.sort_by_key(|target| target.priority.unwrap_or(0));
    serialize_targets_by_order(&sorted, group.strategy.as_deref())
}

/// 聚合名冲突检查：与其他聚合重名（大小写不敏感，排除自身）时返回重名的
/// 聚合名。
pub fn model_group_name_conflict(
    name: &str,
    groups: &[ModelGroupConfig],
    self_id: Option<&str>,
) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let key = trimmed.to_lowercase();
    groups
        .iter()
        .find(|item| {
            !self_id.is_some_and(|id| id == item.id) && item.name.trim().to_lowercase() == key
        })
        .map(|item| item.name.clone())
}

/// 「按模型名跨供应商」快捷视图：返回所有提供该模型的供应商。
pub fn providers_serving_model<'a>(
    providers: &'a [GatewayProviderConfig],
    model: &str,
) -> Vec<&'a GatewayProviderConfig> {
    let key = model.trim().to_lowercase();
    if key.is_empty() {
        return Vec::new();
    }
    providers
        .iter()
        .filter(|provider| {
            provider
                .models_slice()
                .iter()
                .any(|candidate| candidate.trim().to_lowercase() == key)
        })
        .collect()
}

/// 已配置供应商的全部模型名（小写去重，保留首见大小写；按小写排序）。
pub fn distinct_provider_model_names(providers: &[GatewayProviderConfig]) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut names: Vec<String> = Vec::new();
    for provider in providers {
        for model in provider.models_slice() {
            let trimmed = model.trim();
            let key = trimmed.to_lowercase();
            if trimmed.is_empty() || !seen.insert(key) {
                continue;
            }
            names.push(trimmed.to_owned());
        }
    }
    names.sort_by_key(|name| name.to_lowercase());
    names
}

/// 目标行重复检查（同 providerId + 同模型名的目标只允许一条）。
pub fn is_duplicate_model_group_target(
    group: &ModelGroupConfig,
    target: &ModelGroupTarget,
) -> bool {
    group.targets.iter().any(|item| {
        item.provider_id == target.provider_id
            && item.model.trim().to_lowercase() == target.model.trim().to_lowercase()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn provider(id: &str, name: &str, models: &[&str]) -> GatewayProviderConfig {
        serde_json::from_value(json!({
            "id": id,
            "name": name,
            "models": models,
        }))
        .expect("测试供应商配置可反序列化")
    }

    #[test]
    fn normalize_model_groups_keeps_valid_groups_skips_invalid_and_dedupes_names() {
        let raw = json!([
            {"id": "g1", "name": " Agg ", "strategy": "weighted", "targets": [{"providerId": "p1", "model": "m1", "weight": 2}]},
            {"name": "agg", "targets": [{"providerId": "p2", "model": "m2"}]},
            {"name": "", "targets": [{"providerId": "p3", "model": "m3"}]},
            {"name": "empty", "targets": []},
            {"name": "bad-targets", "targets": [{"providerId": "", "model": "m"}, "junk"]},
            "junk",
            null
        ]);
        let groups = normalize_model_groups(Some(&raw));
        let names: Vec<&str> = groups.iter().map(|group| group.name.as_str()).collect();
        assert_eq!(names, vec!["Agg", "empty", "bad-targets"]);
        assert_eq!(groups[0].id, "g1");
        assert_eq!(groups[0].strategy.as_deref(), Some("weighted"));
        assert_eq!(
            groups[0].targets[0],
            ModelGroupTarget {
                model: "m1".to_owned(),
                provider_id: "p1".to_owned(),
                weight: Some(2.0),
                ..Default::default()
            }
        );
        assert!(groups[1].targets.is_empty());
        assert!(groups[2].targets.is_empty());
    }

    #[test]
    fn normalize_model_groups_returns_empty_for_missing_or_non_array_input() {
        assert!(normalize_model_groups(None).is_empty());
        assert!(normalize_model_groups(Some(&json!("x"))).is_empty());
        assert!(normalize_model_groups(Some(&json!({}))).is_empty());
    }

    #[test]
    fn normalize_model_groups_generates_id_and_normalizes_weight_priority_defaults() {
        let raw = json!([
            {"name": "g", "targets": [{"model": "m", "providerId": "p", "priority": 2.7, "weight": -3}]}
        ]);
        let groups = normalize_model_groups(Some(&raw));
        assert_eq!(groups.len(), 1);
        let group = &groups[0];
        assert!(group.id.starts_with("mg-"));
        // 负权重被丢弃（读取侧回退 1）；priority 截断为整数。
        assert_eq!(group.targets[0].weight, None);
        assert_eq!(group.targets[0].priority, Some(2));
    }

    #[test]
    fn model_group_name_conflict_flags_duplicates_case_insensitively() {
        let groups = vec![ModelGroupConfig {
            id: "g1".to_owned(),
            name: "smart-router".to_owned(),
            targets: vec![ModelGroupTarget {
                model: "m1".to_owned(),
                provider_id: "p1".to_owned(),
                ..Default::default()
            }],
            ..Default::default()
        }];
        assert_eq!(
            model_group_name_conflict("SMART-ROUTER", &groups, None),
            Some("smart-router".to_owned())
        );
        assert_eq!(
            model_group_name_conflict("SMART-ROUTER", &groups, Some("g1")),
            None
        );
        assert_eq!(model_group_name_conflict("brand-new", &groups, None), None);
        assert_eq!(model_group_name_conflict("  ", &groups, None), None);
    }

    #[test]
    fn cross_provider_helpers_match_frontend() {
        let providers = vec![
            provider("p1", "Primary", &["gpt-4o", "solo-a"]),
            provider("p2", "Secondary", &["GPT-4o", "solo-b"]),
            provider("p3", "Third", &[]),
        ];
        let ids: Vec<String> = providers_serving_model(&providers, "gpt-4o")
            .into_iter()
            .map(|item| item.id.clone().unwrap_or_default())
            .collect();
        assert_eq!(ids, vec!["p1", "p2"]);
        assert!(providers_serving_model(&providers, "nope").is_empty());
        assert_eq!(
            distinct_provider_model_names(&providers),
            vec!["gpt-4o", "solo-a", "solo-b"]
        );
    }

    #[test]
    fn serialize_targets_by_order_assigns_priority_and_enabled() {
        let targets = vec![
            ModelGroupTarget {
                model: "a".to_owned(),
                provider_id: "p1".to_owned(),
                priority: Some(9),
                enabled: Some(false),
                ..Default::default()
            },
            ModelGroupTarget {
                model: "b".to_owned(),
                provider_id: "p2".to_owned(),
                ..Default::default()
            },
        ];
        let serialized = serialize_targets_by_order(&targets, Some("first"));
        assert_eq!(
            serialized,
            vec![
                ModelGroupTarget {
                    model: "a".to_owned(),
                    provider_id: "p1".to_owned(),
                    priority: Some(0),
                    enabled: Some(true),
                    ..Default::default()
                },
                ModelGroupTarget {
                    model: "b".to_owned(),
                    provider_id: "p2".to_owned(),
                    priority: Some(1),
                    enabled: Some(true),
                    ..Default::default()
                },
            ]
        );
        assert_eq!(
            serialize_targets_by_order(&targets, Some("sticky"))[0].priority,
            Some(0)
        );
    }

    #[test]
    fn serialize_targets_by_order_weighted_shares_priority_zero() {
        let targets = vec![
            ModelGroupTarget {
                model: "a".to_owned(),
                provider_id: "p1".to_owned(),
                ..Default::default()
            },
            ModelGroupTarget {
                model: "b".to_owned(),
                provider_id: "p2".to_owned(),
                ..Default::default()
            },
        ];
        assert_eq!(
            serialize_targets_by_order(&targets, Some("weighted")),
            vec![
                ModelGroupTarget {
                    model: "a".to_owned(),
                    provider_id: "p1".to_owned(),
                    priority: Some(0),
                    enabled: Some(true),
                    ..Default::default()
                },
                ModelGroupTarget {
                    model: "b".to_owned(),
                    provider_id: "p2".to_owned(),
                    priority: Some(0),
                    enabled: Some(true),
                    ..Default::default()
                },
            ]
        );
    }

    #[test]
    fn serialize_targets_by_order_keeps_unchanged_target_equal() {
        let target = ModelGroupTarget {
            model: "a".to_owned(),
            provider_id: "p1".to_owned(),
            priority: Some(0),
            enabled: Some(true),
            ..Default::default()
        };
        assert_eq!(
            serialize_targets_by_order(std::slice::from_ref(&target), Some("first"))[0],
            target
        );
    }

    #[test]
    fn migrate_targets_by_order_sorts_stably_by_priority_then_reindexes() {
        let group = ModelGroupConfig {
            id: "g".to_owned(),
            name: "g".to_owned(),
            strategy: Some("first".to_owned()),
            targets: vec![
                ModelGroupTarget {
                    model: "slow".to_owned(),
                    provider_id: "p1".to_owned(),
                    priority: Some(5),
                    ..Default::default()
                },
                ModelGroupTarget {
                    model: "fast".to_owned(),
                    provider_id: "p2".to_owned(),
                    priority: Some(0),
                    ..Default::default()
                },
                ModelGroupTarget {
                    model: "mid".to_owned(),
                    provider_id: "p3".to_owned(),
                    priority: Some(0),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let migrated = migrate_targets_by_order(&group);
        let models: Vec<&str> = migrated
            .iter()
            .map(|target| target.model.as_str())
            .collect();
        assert_eq!(models, vec!["fast", "mid", "slow"]);
        let priorities: Vec<Option<i64>> = migrated.iter().map(|target| target.priority).collect();
        assert_eq!(priorities, vec![Some(0), Some(1), Some(2)]);
    }

    #[test]
    fn target_helpers_and_group_factories() {
        assert!(is_model_group_strategy("first"));
        assert!(is_model_group_strategy("weighted"));
        assert!(is_model_group_strategy("sticky"));
        assert!(!is_model_group_strategy("random"));
        let created = create_model_group("agg");
        assert!(created.id.starts_with("mg-"));
        assert_eq!(created.enabled, Some(true));
        assert_eq!(created.strategy.as_deref(), Some("first"));
        assert!(created.targets.is_empty());
        assert!(is_model_group_enabled(&created));
        let mut disabled = created.clone();
        disabled.enabled = Some(false);
        assert!(!is_model_group_enabled(&disabled));
        let target = ModelGroupTarget {
            weight: Some(-1.0),
            ..Default::default()
        };
        assert_eq!(model_group_target_weight(&target), 1.0);
        let target = ModelGroupTarget {
            weight: Some(0.0),
            ..Default::default()
        };
        assert_eq!(model_group_target_weight(&target), 0.0);
        let target = ModelGroupTarget {
            weight: Some(2.5),
            ..Default::default()
        };
        assert_eq!(model_group_target_weight(&target), 2.5);
        let group = ModelGroupConfig {
            targets: vec![ModelGroupTarget {
                model: "M1".to_owned(),
                provider_id: "p1".to_owned(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(is_duplicate_model_group_target(
            &group,
            &ModelGroupTarget {
                model: " m1 ".to_owned(),
                provider_id: "p1".to_owned(),
                ..Default::default()
            }
        ));
        assert!(!is_duplicate_model_group_target(
            &group,
            &ModelGroupTarget {
                model: "m1".to_owned(),
                provider_id: "p2".to_owned(),
                ..Default::default()
            }
        ));
    }
}
