//! P4 决策域转发：OpenAI Decisions / System One。
//!
//! 不进入聊天语义 IR、SSE、压缩、响应缓存或聊天粘性；只复用认证后的
//! 路由候选、凭据池、代理/指纹、非流 HTTP、日志与计费骨架。

use super::*;
use wr_domain::protocol::decision_endpoint;
use wr_domain::protocol::decisions::{
    DecisionProtocol, decisions_as_systemone, parse_usage, systemone_as_decisions,
    translate_response, validate_request,
};
use wr_domain::provider::endpoint_wire;
use wr_domain::semantic::Usage;

/// 与 `spawn_forward_json` 同形的非流任务；HTTP 层只等结果。
pub fn spawn_forward_decision(
    deps: Arc<GatewayDeps>,
    snapshot: Arc<ConfigSnapshot>,
    protocol: String,
    payload: Value,
    request_id: String,
    identity: GatewayIdentity,
    headers: Vec<(String, String)>,
    request_started: Instant,
) -> tokio::sync::oneshot::Receiver<Result<ForwardJsonResult, ForwardError>> {
    let (result_tx, result_rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let result = forward_decision(
            &deps,
            &snapshot,
            &protocol,
            payload,
            &request_id,
            &identity,
            &headers,
            request_started,
        )
        .await;
        let _ = result_tx.send(result);
    });
    result_rx
}

#[allow(clippy::too_many_arguments)]
async fn forward_decision(
    deps: &GatewayDeps,
    snapshot: &Arc<ConfigSnapshot>,
    protocol: &str,
    mut payload: Value,
    request_id: &str,
    identity: &GatewayIdentity,
    headers: &[(String, String)],
    started: Instant,
) -> Result<ForwardJsonResult, ForwardError> {
    let source = DecisionProtocol::parse(protocol).ok_or_else(|| ForwardError {
        message: format!("unknown decision protocol: {protocol}"),
        attempts: Vec::new(),
    })?;
    if let Err(error) = validate_request(source, &payload) {
        record_decision_log(
            deps,
            snapshot,
            request_id,
            protocol,
            payload
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            error.status,
            None,
            None,
            identity,
            started,
            Some(error.message.clone()),
            Usage::reported(),
            0.0,
        );
        return Ok(decision_error_result(
            error.status,
            &error.message,
            request_id,
        ));
    }
    if let Some(message) = &snapshot.provider_error {
        record_decision_log(
            deps,
            snapshot,
            request_id,
            protocol,
            payload
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            502,
            None,
            None,
            identity,
            started,
            Some(message.clone()),
            Usage::reported(),
            0.0,
        );
        return Err(ForwardError {
            message: message.clone(),
            attempts: Vec::new(),
        });
    }

    let model = payload
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let requested_model = model.clone();
    let (client_model, route_target) = resolve_client_prefix(snapshot, &model);
    if route_target.is_some() {
        payload["model"] = Value::String(client_model.clone());
    }
    if route_target.is_none()
        && snapshot
            .compiled
            .model_registry
            .resolve(Some(&client_model))
            .is_none()
    {
        let message = format!(
            "Model '{client_model}' is not configured. Call models as 'provider/model' or aggregates as 'wrouter/aggregate-name'."
        );
        record_decision_log(
            deps,
            snapshot,
            request_id,
            protocol,
            &requested_model,
            400,
            None,
            None,
            identity,
            started,
            Some(message.clone()),
            Usage::reported(),
            0.0,
        );
        return Ok(decision_error_result(400, &message, request_id));
    }

    let breaker_config = snapshot.config.reliability.circuit_breaker.clone();
    let plan = build_fallback_plan(snapshot, &client_model);
    let mut last_error = "No decision endpoint available".to_owned();
    let mut last_endpoint = None;
    for plan_attempt in &plan.attempts {
        let attempt_model = plan_attempt
            .model
            .clone()
            .unwrap_or_else(|| client_model.clone());
        let attempt_target = plan_attempt.target.as_ref().or(route_target.as_ref());
        payload["model"] = Value::String(attempt_model.clone());
        let (candidates, routing_error) = route_candidates_for_attempt(
            deps,
            snapshot,
            &breaker_config,
            &attempt_model,
            attempt_target,
            protocol,
            &ResolvedSavings::default(),
            None,
            &payload,
        )
        .await;
        if candidates.is_empty() {
            last_error = routing_error.unwrap_or_else(|| "No provider available".to_owned());
            continue;
        }
        for (candidate, account_id) in &candidates {
            let provider = &candidate.provider;
            if deps
                .breaker
                .is_open(&provider.id, Some(provider), &breaker_config)
            {
                continue;
            }
            let target_wire = match decision_target_wire(provider, source, &candidate.model) {
                Ok(Some(wire)) => wire,
                Ok(None) => continue,
                Err(error) => {
                    last_error = error;
                    continue;
                }
            };
            let Some(endpoint) = provider.select_decision_endpoint(target_wire, &candidate.model)
            else {
                continue;
            };
            last_endpoint = Some(endpoint.clone());
            let effective = provider.with_endpoint(&endpoint);
            let Some(url) = decision_endpoint(&effective, target_wire) else {
                continue;
            };
            let upstream_head = upstream_headers_with_fingerprint(&effective, Some(headers));
            let proxy = GatewayDeps::proxy_decision_for(snapshot, &effective, &url);
            payload["model"] = Value::String(candidate.model.clone());
            let (wire_bytes, keys) = if target_wire == source.endpoint_key() {
                match serde_json::to_vec(&payload) {
                    Ok(bytes) => (bytes, None),
                    Err(error) => {
                        last_error = format!("serialize decision request: {error}");
                        continue;
                    }
                }
            } else {
                let (translated, keys) = match (source, target_wire) {
                    (DecisionProtocol::OpenAiDecisions, endpoint_wire::SYSTEMONE) => {
                        match decisions_as_systemone(&payload) {
                            Ok(value) => value,
                            Err(error) => {
                                return Ok(decision_error_result(
                                    error.status,
                                    &error.message,
                                    request_id,
                                ));
                            }
                        }
                    }
                    (DecisionProtocol::SystemOne, endpoint_wire::OPENAI_DECISIONS) => {
                        match systemone_as_decisions(&payload) {
                            Ok(value) => value,
                            Err(error) => {
                                return Ok(decision_error_result(
                                    error.status,
                                    &error.message,
                                    request_id,
                                ));
                            }
                        }
                    }
                    _ => {
                        last_error = "decision shape has no sibling endpoint".to_owned();
                        continue;
                    }
                };
                match serde_json::to_vec(&translated) {
                    Ok(bytes) => (bytes, Some(keys)),
                    Err(error) => {
                        last_error = format!("serialize translated decision request: {error}");
                        continue;
                    }
                }
            };
            let response = match deps
                .upstream
                .post_json_bytes(&effective, &proxy, &url, &upstream_head, &wire_bytes)
                .await
            {
                Ok(response) => response,
                Err(error) => {
                    last_error = format!("decision upstream transport error: {error}");
                    continue;
                }
            };
            let target = DecisionProtocol::parse(target_wire).unwrap_or(source);
            let parsed = serde_json::from_slice::<Value>(&response.body).ok();
            let (body, raw_body) = if response.status >= 300 {
                (
                    parsed.clone().unwrap_or_else(|| {
                        json!({
                            "error": {
                                "type": "upstream_error",
                                "message": format!("Upstream returned HTTP {}", response.status)
                            }
                        })
                    }),
                    Some(response.body.clone()),
                )
            } else if let Some(value) = parsed {
                if target == source {
                    (value.clone(), Some(response.body.clone()))
                } else if let Some(keys) = keys.as_ref() {
                    match translate_response(target, source, &value, keys) {
                        Ok(translated) => (translated, None),
                        Err(error) => {
                            record_decision_log(
                                deps,
                                snapshot,
                                request_id,
                                protocol,
                                &requested_model,
                                error.status,
                                Some(provider.id.clone()),
                                Some(&endpoint),
                                identity,
                                started,
                                Some(error.message.clone()),
                                parse_usage(&value),
                                0.0,
                            );
                            return Ok(decision_error_result(
                                error.status,
                                &error.message,
                                request_id,
                            ));
                        }
                    }
                } else {
                    (value.clone(), Some(response.body.clone()))
                }
            } else {
                let message = "decision upstream response isn't valid JSON".to_owned();
                record_decision_log(
                    deps,
                    snapshot,
                    request_id,
                    protocol,
                    &requested_model,
                    response.status,
                    Some(provider.id.clone()),
                    Some(&endpoint),
                    identity,
                    started,
                    Some(message.clone()),
                    Usage::reported(),
                    0.0,
                );
                return Ok(decision_error_result(502, &message, request_id));
            };

            let semantic_usage = parse_usage(&body);
            let billable = Usage {
                output: Some(0),
                reasoning: Some(0),
                total: semantic_usage.input,
                ..semantic_usage
            };
            let cost = cost_of(
                &effective,
                &candidate.model,
                &billable.to_domain(),
                snapshot.config.cost.usd_cny_rate,
            )
            .usd;
            record_decision_log(
                deps,
                snapshot,
                request_id,
                protocol,
                &requested_model,
                response.status,
                Some(provider.id.clone()),
                Some(&endpoint),
                identity,
                started,
                (response.status >= 300)
                    .then(|| format!("Upstream returned HTTP {}", response.status)),
                semantic_usage,
                cost,
            );
            let _ = account_id;
            return Ok(ForwardJsonResult {
                status: response.status,
                body,
                headers: Vec::new(),
                raw_body,
            });
        }
    }
    record_decision_log(
        deps,
        snapshot,
        request_id,
        protocol,
        &requested_model,
        400,
        None,
        last_endpoint.as_ref(),
        identity,
        started,
        Some(last_error.clone()),
        Usage::reported(),
        0.0,
    );
    Ok(decision_error_result(400, &last_error, request_id))
}

fn decision_target_wire(
    provider: &Provider,
    source: DecisionProtocol,
    model: &str,
) -> Result<Option<&'static str>, String> {
    if let Some(bound) = provider.decision_model_wires.get(model) {
        let wire = match bound.as_str() {
            endpoint_wire::OPENAI_DECISIONS => endpoint_wire::OPENAI_DECISIONS,
            endpoint_wire::SYSTEMONE => endpoint_wire::SYSTEMONE,
            other => return Err(format!("Invalid bound decision endpoint '{other}' for model '{model}'")),
        };
        if provider.select_decision_endpoint(wire, model).is_none() {
            return Err(format!(
                "Bound decision endpoint '{wire}' is unavailable for model '{model}'"
            ));
        }
        return Ok(Some(wire));
    }

    let direct = source.endpoint_key();
    if provider.select_decision_endpoint(direct, model).is_some() {
        return Ok(Some(direct));
    }
    let sibling = match source {
        DecisionProtocol::OpenAiDecisions => endpoint_wire::SYSTEMONE,
        DecisionProtocol::SystemOne => endpoint_wire::OPENAI_DECISIONS,
    };
    Ok(provider
        .select_decision_endpoint(sibling, model)
        .map(|_| sibling))
}

fn decision_error_result(status: u16, message: &str, request_id: &str) -> ForwardJsonResult {
    ForwardJsonResult {
        status,
        body: json!({
            "error": {
                "type": if status == 400 { "invalid_request_error" } else { "wrouter_error" },
                "message": message,
                "request_id": request_id,
            }
        }),
        headers: Vec::new(),
        raw_body: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn record_decision_log(
    deps: &GatewayDeps,
    snapshot: &Arc<ConfigSnapshot>,
    request_id: &str,
    protocol: &str,
    model: &str,
    status: u16,
    provider: Option<String>,
    provider_endpoint: Option<&wr_domain::provider::SelectedEndpoint>,
    identity: &GatewayIdentity,
    started: Instant,
    error: Option<String>,
    usage: Usage,
    cost_usd: f64,
) {
    let mut extra = RequestLogExtra::default()
        .with_identity(&identity.key_name)
        .with_usage(usage.to_domain(), cost_usd);
    if let Some(endpoint) = provider_endpoint {
        let mut payload = Map::new();
        payload.insert("provider_endpoint".to_owned(), endpoint.to_log_value());
        extra = extra.with_extra(payload);
    }
    deps.record_log_extra(
        snapshot,
        request_id,
        &RequestLogEvent {
            protocol: protocol.to_owned(),
            model: model.to_owned(),
            status,
            stream: false,
            duration_ms: elapsed_ms(started),
            provider_attempts: provider.clone().into_iter().collect(),
            retry_attempts: Vec::new(),
            end_reason: if status < 300 {
                "completed"
            } else if status < 500 {
                "invalid_request"
            } else {
                "upstream_error"
            },
            provider,
            account: None,
            api_key_id: Some(identity.key_id.clone()),
            first_byte_ms: None,
            error,
        },
        extra,
    );
}
