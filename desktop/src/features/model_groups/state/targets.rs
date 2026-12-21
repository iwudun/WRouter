use super::*;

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

/// 模型候选名（供聚合面板与快捷添加使用；与 `distinctProviderModelNames` 同口径）。
pub fn provider_model_names(providers: &[GatewayProviderConfig]) -> Vec<String> {
    distinct_provider_model_names(providers)
}

/// 目标行是否启用（导入给面板以复用状态口径）。
pub fn group_enabled(group: &ModelGroupConfig) -> bool {
    is_model_group_enabled(group)
}

impl ModelGroupsUiState {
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
}
