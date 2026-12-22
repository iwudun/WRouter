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

#[test]
fn add_model_group_ignored_while_previous_save_is_in_flight() {
    let mut state = ModelGroupsUiState::new();
    let mut kernel = ready(Vec::new());
    assert!(state.add_model_group(&mut kernel, Lang::En).is_some());
    let _ = take_save(&mut kernel).expect("建组立即落库");
    assert!(kernel.has_in_flight_save());
    assert!(
        state.add_model_group(&mut kernel, Lang::En).is_none(),
        "保存回包前拒绝再次建组，避免连点生成两个空分组"
    );
    assert_eq!(saved_groups(&kernel).len(), 1);
}
