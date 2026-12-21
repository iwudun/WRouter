use super::*;

/// 端点表分组（聊天 / 决策）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EndpointTab {
    #[default]
    Chat,
    Decision,
}

/// 端点编辑目标：主端点或某个附加 wire。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndpointTarget {
    Default,
    Wire(Wire),
}

/// 正在编辑的端点地址（携带所属供应商 id，S4）。
#[derive(Clone, Debug, PartialEq)]
pub struct EndpointEdit {
    pub provider_id: String,
    pub target: EndpointTarget,
    pub draft: String,
}

/// 「设为默认」二次确认（端点带模型白名单时）。
#[derive(Clone, Debug, PartialEq)]
pub struct DefaultConfirm {
    pub provider_id: String,
    pub wire: Wire,
    pub model_count: usize,
}

impl ProvidersUiState {
    // -----------------------------------------------------------------------
    // 端点地址编辑
    // -----------------------------------------------------------------------

    pub fn is_editing_endpoint(&self, provider_id: &str, target: EndpointTarget) -> bool {
        self.editing_endpoint
            .as_ref()
            .is_some_and(|edit| edit.provider_id == provider_id && edit.target == target)
    }

    pub fn start_endpoint_edit(
        &mut self,
        provider_id: &str,
        target: EndpointTarget,
        value: String,
    ) {
        self.endpoint_owner_id = Some(provider_id.to_owned());
        self.editing_endpoint = Some(EndpointEdit {
            provider_id: provider_id.to_owned(),
            target,
            draft: value,
        });
    }

    pub fn cancel_endpoint_edit(&mut self) {
        self.editing_endpoint = None;
    }

    /// 提交端点地址编辑：空地址摘键 / 删除；错误保持编辑态并返回提示键。
    pub fn commit_endpoint_edit(&mut self, kernel: &mut ConfigKernel) -> Option<TextKey> {
        let edit = self.editing_endpoint.clone()?;
        let value = edit.draft.trim().to_owned();
        let Some(config) = kernel.draft().cloned() else {
            self.cancel_endpoint_edit();
            return None;
        };
        let Some(provider) = find_provider(&config, &edit.provider_id).cloned() else {
            self.cancel_endpoint_edit();
            return None;
        };
        match edit.target {
            EndpointTarget::Default => {
                let Some(wire) = to_provider_protocol(provider.type_str()) else {
                    self.cancel_endpoint_edit();
                    return None;
                };
                let mode = effective_url_mode(&provider, wire, true);
                if let Some(error) = provider_endpoint_url_error(&value, wire, mode) {
                    return Some(url_error_key(&error));
                }
                let current = provider.api_base_url.clone().unwrap_or_default();
                if value != current {
                    let result = edit_checked(kernel, |config| {
                        model::set_provider_base_url(config, &edit.provider_id, &value)
                    });
                    match result {
                        Ok(true) => {
                            self.invalidate_detections();
                            self.clear_wire_detection(wire);
                        }
                        Ok(false) => {}
                        Err(key) => return Some(key),
                    }
                }
                self.cancel_endpoint_edit();
                None
            }
            EndpointTarget::Wire(wire) => {
                let current = provider
                    .endpoints
                    .as_ref()
                    .and_then(|map| map.get(wire.as_str()))
                    .cloned();
                let mode = effective_url_mode(&provider, wire, false);
                if let Some(error) = provider_endpoint_url_error(&value, wire, mode) {
                    return Some(url_error_key(&error));
                }
                if value.is_empty() {
                    if is_configured_provider_endpoint(current.as_ref()) {
                        self.invalidate_detections();
                        self.clear_wire_detection(wire);
                        let pid = edit.provider_id.clone();
                        let _ = edit_checked(kernel, |config| {
                            Ok(model::remove_provider_endpoint(config, &pid, wire))
                        });
                    }
                    self.cancel_endpoint_edit();
                    return None;
                }
                if let Some(current) =
                    current.filter(|endpoint| is_configured_provider_endpoint(Some(endpoint)))
                {
                    let current_url = current
                        .get("api_base_url")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    if value != current_url {
                        self.invalidate_detections();
                        self.clear_wire_detection(wire);
                        let pid = edit.provider_id.clone();
                        match edit_checked(kernel, |config| {
                            model::set_endpoint_api_base_url(config, &pid, wire, &value)
                        }) {
                            Ok(_) => {}
                            Err(key) => return Some(key),
                        }
                    }
                    self.cancel_endpoint_edit();
                    return None;
                }
                // 新端点：Base 归一化；决策端点先弹模型范围（默认全部模型）。
                let base =
                    normalize_provider_endpoint_base_url(&value, wire, ProviderUrlMode::Base);
                if provider_endpoint_descriptor(wire).kind == EndpointKind::Decision {
                    self.model_scope = Some(ModelScopeDialogState {
                        provider_id: edit.provider_id.clone(),
                        wire,
                        selected: Vec::new(),
                        all_models: true,
                        require_selection: true,
                        confirm_all: false,
                        new_api_base_url: Some(base),
                    });
                    self.cancel_endpoint_edit();
                    return None;
                }
                let mut endpoints = endpoint_map(&provider);
                endpoints.insert(
                    wire.as_str().to_owned(),
                    json!({"api_base_url": base, "urlMode": "base"}),
                );
                self.invalidate_detections();
                self.clear_wire_detection(wire);
                let pid = edit.provider_id.clone();
                match edit_checked(kernel, |config| {
                    model::set_provider_endpoints(config, &pid, &endpoints)
                }) {
                    Ok(_) => {}
                    Err(key) => return Some(key),
                }
                self.cancel_endpoint_edit();
                None
            }
        }
    }

    // -----------------------------------------------------------------------
    // 端点 URL 模式、设为默认、模型范围、删除端点
    // -----------------------------------------------------------------------

    /// 切换端点 Base/Full 模式；非法时返回提示键且不写入。
    pub fn toggle_endpoint_mode(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        wire: Wire,
        is_default: bool,
        mode: ProviderUrlMode,
    ) -> Option<TextKey> {
        let result = if is_default {
            edit_checked(kernel, |config| {
                model::set_provider_url_mode(config, provider_id, mode)
            })
        } else {
            edit_checked(kernel, |config| {
                model::set_endpoint_url_mode(config, provider_id, wire, mode)
            })
        };
        match result {
            Ok(true) => {
                self.invalidate_detections();
                if !is_default {
                    self.clear_wire_detection(wire);
                }
                None
            }
            Ok(false) => None,
            Err(key) => Some(key),
        }
    }

    /// 「设为默认」：端点带模型白名单时先弹二次确认，否则直接提升。
    pub fn request_default_endpoint(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        wire: Wire,
    ) -> Option<TextKey> {
        let config = kernel.draft()?.clone();
        let provider = find_provider(&config, provider_id)?.clone();
        let default_wire = to_provider_protocol(provider.type_str());
        let configured = is_configured_provider_endpoint(
            provider
                .endpoints
                .as_ref()
                .and_then(|map| map.get(wire.as_str())),
        );
        if default_wire.is_none() || default_wire == Some(wire) || !configured || !wire.is_chat() {
            return None;
        }
        if let Some(models) = endpoint_models(&provider, wire) {
            self.default_confirm = Some(DefaultConfirm {
                provider_id: provider_id.to_owned(),
                wire,
                model_count: models.len(),
            });
            return None;
        }
        self.confirm_default_for(kernel, provider_id, wire)
    }

    pub fn cancel_default_confirm(&mut self) {
        self.default_confirm = None;
    }

    /// 二次确认「提升后丢弃模型范围」。
    pub fn confirm_default(&mut self, kernel: &mut ConfigKernel) -> Option<TextKey> {
        let confirm = self.default_confirm.take()?;
        self.confirm_default_for(kernel, &confirm.provider_id, confirm.wire)
    }

    fn confirm_default_for(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        wire: Wire,
    ) -> Option<TextKey> {
        let result = edit_checked(kernel, |config| {
            model::set_provider_default_endpoint(config, provider_id, wire)
        });
        match result {
            Ok(true) => {
                self.invalidate_detections();
                self.detections.clear();
                None
            }
            Ok(false) => None,
            Err(key) => Some(key),
        }
    }

    // -----------------------------------------------------------------------
    // 协议检测（generation 防串 + 按 provider.id/tab 键控）
    // -----------------------------------------------------------------------

    pub fn change_endpoint_tab(&mut self, tab: EndpointTab) {
        if self.endpoint_tab == tab {
            return;
        }
        self.endpoint_tab = tab;
        self.clear_in_flight_detection();
        self.cancel_endpoint_edit();
    }
}
