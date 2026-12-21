use super::*;

/// 发起一次端点协议检测的请求（交给 `app` 发 RPC）。
#[derive(Clone, Debug, PartialEq)]
pub struct DetectRequest {
    pub provider_id: String,
    pub seq: u64,
    pub tab: EndpointTab,
    pub payload: Value,
}

fn build_detect_payload(
    provider: &GatewayProviderConfig,
    tab: EndpointTab,
    api_key: &str,
    base_url: &str,
    decision_wires: &[Wire],
) -> Value {
    let mut map = Map::new();
    map.insert("apiKey".to_owned(), json!(api_key));
    if let Some(fingerprint) = provider.client_fingerprint.clone() {
        map.insert("clientFingerprint".to_owned(), fingerprint);
    }
    if let Some(headers) = provider.headers.clone() {
        map.insert("headers".to_owned(), headers);
    }
    if let Some(proxy) = proxy_payload_value(provider) {
        map.insert("proxy".to_owned(), proxy);
    }
    map.insert("models".to_owned(), json!(provider.models_slice().to_vec()));
    match tab {
        EndpointTab::Chat => {
            map.insert("baseUrl".to_owned(), json!(base_url));
            map.insert("kind".to_owned(), json!("chat"));
            let mode = to_provider_protocol(provider.type_str())
                .map(|wire| effective_url_mode(provider, wire, true))
                .unwrap_or(ProviderUrlMode::Base);
            map.insert("urlMode".to_owned(), json!(mode.as_str()));
        }
        EndpointTab::Decision => {
            map.insert("kind".to_owned(), json!("decision"));
            let endpoints: Vec<Value> = decision_wires
                .iter()
                .map(|wire| {
                    let endpoint = provider
                        .endpoints
                        .as_ref()
                        .and_then(|map| map.get(wire.as_str()));
                    let endpoint_base = endpoint
                        .and_then(|endpoint| endpoint.get("api_base_url"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let models = endpoint_models(provider, *wire)
                        .unwrap_or_else(|| provider.models_slice().to_vec());
                    json!({
                        "wire": wire.as_str(),
                        "baseUrl": endpoint_base,
                        "urlMode": effective_url_mode(provider, *wire, false).as_str(),
                        "models": models,
                    })
                })
                .collect();
            map.insert("endpoints".to_owned(), Value::Array(endpoints));
        }
    }
    Value::Object(map)
}

fn proxy_payload_value(provider: &GatewayProviderConfig) -> Option<Value> {
    let raw = provider.proxy.clone()?;
    let override_ =
        serde_json::from_value::<wr_viewmodel::dto::config::ProviderProxyOverride>(raw).ok()?;
    let payload = probe_proxy_payload(Some(&override_))?;
    serde_json::to_value(payload).ok()
}

impl ProvidersUiState {
    pub fn detection_for(&self, wire: Wire) -> Option<&GatewayProviderEndpointDetectionResult> {
        self.detections
            .iter()
            .find(|result| result.wire == wire.as_str())
    }

    pub fn visible_detections(&self) -> Vec<&GatewayProviderEndpointDetectionResult> {
        let kind = match self.endpoint_tab {
            EndpointTab::Chat => EndpointKind::Chat,
            EndpointTab::Decision => EndpointKind::Decision,
        };
        self.detections
            .iter()
            .filter(|result| {
                Wire::parse(&result.wire)
                    .is_some_and(|wire| provider_endpoint_descriptor(wire).kind == kind)
            })
            .collect()
    }

    /// 当前端点 Tab 可见检测结果在 `detections` 里的下标（弹窗应用结果用）。
    pub fn visible_detection_indices(&self) -> Vec<usize> {
        let kind = match self.endpoint_tab {
            EndpointTab::Chat => EndpointKind::Chat,
            EndpointTab::Decision => EndpointKind::Decision,
        };
        self.detections
            .iter()
            .enumerate()
            .filter(|(_, result)| {
                Wire::parse(&result.wire)
                    .is_some_and(|wire| provider_endpoint_descriptor(wire).kind == kind)
            })
            .map(|(index, _)| index)
            .collect()
    }

    pub(super) fn invalidate_detections(&mut self) {
        self.clear_in_flight_detection();
    }

    pub(super) fn clear_wire_detection(&mut self, wire: Wire) {
        self.detections
            .retain(|result| result.wire != wire.as_str());
    }

    pub fn current_detection_seq(&self) -> u64 {
        self.detection_seq
    }

    /// 点击检测：校验前置条件并生成本次 RPC 载荷；通过时登记 generation。
    /// `only` 用于决策端点行菜单的「Detect decision endpoints」单端点检测。
    pub fn start_detection(
        &mut self,
        kernel: &ConfigKernel,
        selected_id: &str,
        only: Option<Wire>,
    ) -> Result<Option<DetectRequest>, TextKey> {
        let Some(config) = kernel.draft() else {
            return Ok(None);
        };
        let Some(provider) = find_provider(config, selected_id) else {
            return Ok(None);
        };
        let tab = self.endpoint_tab;
        let api_key = provider_probe_api_key(Some(provider));
        if api_key.trim().is_empty() {
            return Err(TextKey::AddAtLeastOneAPIKeyBeforeDetectingProtocols);
        }
        let base_url = provider.api_base_url.clone().unwrap_or_default();
        if tab == EndpointTab::Chat && base_url.trim().is_empty() {
            return Err(TextKey::FillInTheDefaultEndpointAddressBeforeDetectingProtocols);
        }
        if tab == EndpointTab::Chat && provider.models_slice().is_empty() {
            return Err(TextKey::AddAtLeastOneModelBeforeDetectingProtocols);
        }
        let decision_wires: Vec<Wire> = decision_wire_order()
            .into_iter()
            .filter(|wire| {
                only.is_none_or(|target| target == *wire)
                    && is_configured_provider_endpoint(
                        provider
                            .endpoints
                            .as_ref()
                            .and_then(|map| map.get(wire.as_str())),
                    )
            })
            .collect();
        if tab == EndpointTab::Decision {
            if decision_wires.is_empty() {
                return Ok(None);
            }
            let missing_probe_model = decision_wires.iter().any(|wire| {
                let endpoint_first =
                    endpoint_models(provider, *wire).and_then(|models| models.first().cloned());
                endpoint_first.is_none() && provider.models_slice().is_empty()
            });
            if missing_probe_model {
                return Err(TextKey::NoProbeModelAvailableForDecisionEndpoint);
            }
        }
        let payload = build_detect_payload(provider, tab, &api_key, &base_url, &decision_wires);
        self.detection_seq = self.detection_seq.wrapping_add(1);
        let seq = self.detection_seq;
        self.detecting = true;
        self.detection_dialog_open = false;
        self.endpoint_owner_id = Some(selected_id.to_owned());
        Ok(Some(DetectRequest {
            provider_id: selected_id.to_owned(),
            seq,
            tab,
            payload,
        }))
    }

    /// 落地检测回包：过期（seq / 供应商 / tab 不匹配）直接丢弃；异常以 Toast 呈现。
    pub fn apply_detection_report(
        &mut self,
        provider_id: &str,
        seq: u64,
        tab: EndpointTab,
        result: Result<Vec<GatewayProviderEndpointDetectionResult>, String>,
    ) {
        if seq != self.detection_seq
            || self.selected_id.as_deref() != Some(provider_id)
            || self.endpoint_tab != tab
        {
            return;
        }
        self.detecting = false;
        match result {
            Ok(results) => {
                self.detections
                    .retain(|existing| !results.iter().any(|result| result.wire == existing.wire));
                self.detections.extend(results);
                self.detection_dialog_open = true;
            }
            Err(message) => {
                self.toast = Some(ToastMessage::Text(message));
            }
        }
    }

    /// 应用检测结果：默认端点 / 附加端点 / 决策端点各自的规则；成功提示挂在
    /// 保存回包之后（`pending_toast`，S5）。
    pub fn apply_detection(&mut self, kernel: &mut ConfigKernel, index: usize) -> Option<TextKey> {
        let result = self.detections.get(index).cloned()?;
        if !result.ok {
            return None;
        }
        let provider_id = self.selected_id.clone()?;
        let wire = Wire::parse(&result.wire)?;
        let descriptor = provider_endpoint_descriptor(wire);
        let result_mode =
            if descriptor.supports_full_url && result.url_mode.as_deref() == Some("full") {
                ProviderUrlMode::Full
            } else {
                ProviderUrlMode::Base
            };
        if let Some(error) = provider_endpoint_url_error(&result.base_url, wire, result_mode) {
            return Some(url_error_key(&error));
        }
        let config = kernel.draft()?.clone();
        let provider = find_provider(&config, &provider_id)?.clone();
        let default_wire = to_provider_protocol(provider.type_str());
        if default_wire == Some(wire) {
            if effective_url_mode(&provider, wire, true) != result_mode {
                return Some(TextKey::DetectionResultURLModeDoesNotMatchTheEndpoint);
            }
            self.invalidate_detections();
            self.clear_wire_detection(wire);
            let base_url = result.base_url.clone();
            match edit_checked(kernel, |config| {
                model::set_provider_base_url(config, &provider_id, &base_url)
            }) {
                Ok(_) => {
                    self.detection_dialog_open = false;
                    self.pending_toast = Some(TextKey::EndpointAppliedAndSaved);
                    None
                }
                Err(key) => Some(key),
            }
        } else {
            let existing = provider
                .endpoints
                .as_ref()
                .and_then(|map| map.get(wire.as_str()))
                .cloned();
            if descriptor.kind == EndpointKind::Decision && existing.is_none() {
                return Some(TextKey::DecisionDetectionOnlyUpdatesConfiguredEndpoints);
            }
            if existing.is_some() && effective_url_mode(&provider, wire, false) != result_mode {
                return Some(TextKey::DetectionResultURLModeDoesNotMatchTheEndpoint);
            }
            let mut endpoint = existing
                .as_ref()
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_else(|| {
                    let mut map = Map::new();
                    map.insert("api_base_url".to_owned(), Value::String(String::new()));
                    map.insert("urlMode".to_owned(), Value::String("base".to_owned()));
                    map
                });
            endpoint.insert(
                "api_base_url".to_owned(),
                Value::String(normalize_provider_endpoint_base_url(
                    &result.base_url,
                    wire,
                    result_mode,
                )),
            );
            endpoint.insert(
                "urlMode".to_owned(),
                Value::String(result_mode.as_str().to_owned()),
            );
            let mut endpoints = endpoint_map(&provider);
            endpoints.insert(wire.as_str().to_owned(), Value::Object(endpoint));
            self.invalidate_detections();
            self.clear_wire_detection(wire);
            match edit_checked(kernel, |config| {
                model::set_provider_endpoints(config, &provider_id, &endpoints)
            }) {
                Ok(_) => {
                    self.detection_dialog_open = false;
                    self.pending_toast = Some(TextKey::EndpointAppliedAndSaved);
                    None
                }
                Err(key) => Some(key),
            }
        }
    }
}
