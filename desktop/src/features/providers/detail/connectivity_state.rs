use super::*;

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

impl ProviderDetailState {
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
                let checked_at = crate::runtime::now_ms() as f64;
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
}
