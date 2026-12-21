use super::*;

/// 端点模型范围弹窗状态。
#[derive(Clone, Debug, PartialEq)]
pub struct ModelScopeDialogState {
    pub provider_id: String,
    pub wire: Wire,
    pub selected: Vec<String>,
    pub all_models: bool,
    pub require_selection: bool,
    pub confirm_all: bool,
    /// 新建决策端点时的待写入地址（`Some` 表示保存时先建端点）。
    pub new_api_base_url: Option<String>,
}

impl ProvidersUiState {
    /// 打开已有端点的模型范围弹窗。
    pub fn open_model_scope(
        &mut self,
        provider_id: &str,
        wire: Wire,
        provider: &GatewayProviderConfig,
    ) {
        let models = endpoint_models(provider, wire);
        let require_selection = provider_endpoint_descriptor(wire).kind == EndpointKind::Decision;
        let all_models = models.is_none();
        self.model_scope = Some(ModelScopeDialogState {
            provider_id: provider_id.to_owned(),
            wire,
            selected: models.unwrap_or_default(),
            all_models,
            require_selection,
            confirm_all: false,
            new_api_base_url: None,
        });
    }

    pub fn close_model_scope(&mut self) {
        self.model_scope = None;
    }

    /// 勾选「全部模型」：决策端点需要二次确认（`confirm_all`），不直接勾上。
    pub fn toggle_scope_all(&mut self, next: bool) {
        let Some(scope) = self.model_scope.as_mut() else {
            return;
        };
        if next && scope.require_selection {
            scope.confirm_all = true;
        } else {
            scope.all_models = next;
            scope.confirm_all = false;
        }
    }

    /// 「Confirm all models」：确认使用全部模型并保存。
    pub fn confirm_scope_all(&mut self, kernel: &mut ConfigKernel) -> Option<TextKey> {
        if let Some(scope) = self.model_scope.as_mut() {
            scope.all_models = true;
            scope.confirm_all = false;
        }
        self.apply_model_scope(kernel)
    }

    pub fn toggle_scope_model(&mut self, model: &str, checked: bool) {
        let Some(scope) = self.model_scope.as_mut() else {
            return;
        };
        scope.confirm_all = false;
        if checked {
            if !scope.selected.iter().any(|item| item == model) {
                scope.selected.push(model.to_owned());
            }
        } else {
            scope.selected.retain(|item| item != model);
        }
    }

    /// 保存模型范围（新决策端点同时写入端点）。
    pub fn apply_model_scope(&mut self, kernel: &mut ConfigKernel) -> Option<TextKey> {
        let scope = self.model_scope.clone()?;
        let models = if scope.all_models {
            None
        } else {
            Some(scope.selected.clone())
        };
        if let Some(base_url) = scope.new_api_base_url.clone() {
            let config = kernel.draft()?.clone();
            let provider = find_provider(&config, &scope.provider_id)?.clone();
            let mut endpoints = endpoint_map(&provider);
            let mut endpoint = Map::new();
            endpoint.insert("api_base_url".to_owned(), Value::String(base_url));
            endpoint.insert("urlMode".to_owned(), Value::String("base".to_owned()));
            if let Some(models) = models.as_ref().filter(|items| !items.is_empty()) {
                endpoint.insert(
                    "models".to_owned(),
                    Value::Array(models.iter().map(|m| Value::String(m.clone())).collect()),
                );
            }
            endpoints.insert(scope.wire.as_str().to_owned(), Value::Object(endpoint));
            self.invalidate_detections();
            self.clear_wire_detection(scope.wire);
            let pid = scope.provider_id.clone();
            match edit_checked(kernel, |config| {
                model::set_provider_endpoints(config, &pid, &endpoints)
            }) {
                Ok(_) => {
                    self.model_scope = None;
                    None
                }
                Err(key) => Some(key),
            }
        } else {
            self.invalidate_detections();
            self.clear_wire_detection(scope.wire);
            let pid = scope.provider_id.clone();
            let wire = scope.wire;
            match edit_checked(kernel, |config| {
                model::set_provider_endpoint_models(config, &pid, wire, models.clone())
            }) {
                Ok(true) => {
                    self.model_scope = None;
                    None
                }
                Ok(false) => {
                    self.model_scope = None;
                    None
                }
                Err(key) => Some(key),
            }
        }
    }

    /// 模型范围弹窗里与当前绑定的冲突数（`Endpoint model scope conflicts with bindings`）。
    pub fn scope_conflict_count(
        provider: &GatewayProviderConfig,
        scope: &ModelScopeDialogState,
    ) -> usize {
        if scope.all_models {
            return 0;
        }
        let bindings = if provider_endpoint_descriptor(scope.wire).kind == EndpointKind::Decision {
            provider.decision_model_wires.as_ref()
        } else {
            provider.model_wires.as_ref()
        };
        let Some(map) = bindings.and_then(Value::as_object) else {
            return 0;
        };
        map.iter()
            .filter(|(model, bound)| {
                bound.as_str() == Some(scope.wire.as_str())
                    && !scope.selected.iter().any(|item| item == model.as_str())
            })
            .count()
    }

    pub fn model_scope_can_save(scope: &ModelScopeDialogState) -> bool {
        scope.all_models || !scope.selected.is_empty() || !scope.require_selection
    }
}
