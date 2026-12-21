use super::*;

/// 生成本次连通性检测的 RPC 载荷；无可用候选 / 无模型时返回 `None`。
///
/// 对齐旧 `checkProviderConnectivity`：只探当前主协议，显式携带代理覆盖与
/// 客户端指纹（follow-global / off 时不带字段）。
pub fn build_connectivity_payload(
    provider: &GatewayProviderConfig,
    models: &[String],
) -> Option<Value> {
    let api_key = provider_probe_api_key(Some(provider));
    let draft = create_provider_draft_from_provider(provider);
    let protocols = [draft.protocol];
    let candidates: Vec<_> = provider_probe_candidates(&draft)
        .into_iter()
        .filter_map(|candidate| {
            let mut candidate = candidate;
            candidate
                .protocols
                .retain(|protocol| protocols.iter().any(|item| item.as_str() == protocol));
            (is_provider_probe_candidate_ready(&candidate) && !candidate.protocols.is_empty())
                .then_some(candidate)
        })
        .collect();
    let models: Vec<String> = models
        .iter()
        .map(|model| model.trim().to_owned())
        .filter(|model| !model.is_empty())
        .collect();
    if candidates.is_empty() || models.is_empty() {
        return None;
    }
    let mut payload = Map::new();
    payload.insert("apiKey".to_owned(), json!(api_key));
    payload.insert(
        "candidates".to_owned(),
        serde_json::to_value(&candidates).ok()?,
    );
    if let Some(fingerprint) = client_fingerprint_override_from_selection(
        &draft.client_fingerprint_mode,
        &draft.client_fingerprint_preset_id,
    ) {
        payload.insert(
            "clientFingerprint".to_owned(),
            serde_json::to_value(&fingerprint).ok()?,
        );
    }
    payload.insert("forceRefresh".to_owned(), json!(true));
    payload.insert("models".to_owned(), json!(models));
    let override_ = proxy_override_from_selection(draft.proxy_mode, &draft.proxy_preset_id);
    if let Some(proxy) = probe_proxy_payload(override_.as_ref()) {
        payload.insert("proxy".to_owned(), serde_json::to_value(&proxy).ok()?);
    }
    payload.insert(
        "protocols".to_owned(),
        Value::Array(
            protocols
                .iter()
                .map(|protocol| json!(protocol.as_str()))
                .collect(),
        ),
    );
    Some(Value::Object(payload))
}

/// 单模型最近一次人工检测结果（模型行「可用 / 不可用」徽标数据源，仅会话内保存）。
#[derive(Clone, Debug, PartialEq)]
pub struct ModelCheckRecord {
    /// 该次检测完成时刻（毫秒时间戳）。
    pub checked_at_ms: f64,
    pub message: Option<String>,
    pub supported: bool,
    pub warning: Option<String>,
}

/// 检测报告 → 每模型的最新记录：同一模型多次探测「任一协议通过即可用」，
/// 警告取首条非空。
pub fn model_check_records_from_report(
    report: &GatewayProviderConnectivityCheckReport,
    checked_at_ms: f64,
) -> Vec<(String, ModelCheckRecord)> {
    let mut records: Vec<(String, ModelCheckRecord)> = Vec::new();
    for item in &report.results {
        let warning = item
            .protocols
            .iter()
            .find_map(|protocol| protocol.warning.clone().filter(|text| !text.is_empty()));
        let previous = records.iter().position(|(model, _)| model == &item.model);
        match previous {
            Some(index) => {
                let existing = &records[index].1;
                let supported = item.supported || existing.supported;
                let message = if supported && !item.supported {
                    existing.message.clone()
                } else {
                    Some(item.message.clone())
                };
                let merged_warning = warning.or_else(|| existing.warning.clone());
                records[index].1 = ModelCheckRecord {
                    checked_at_ms,
                    message,
                    supported,
                    warning: merged_warning,
                };
            }
            None => {
                records.push((
                    item.model.clone(),
                    ModelCheckRecord {
                        checked_at_ms,
                        message: Some(item.message.clone()),
                        supported: item.supported,
                        warning,
                    },
                ));
            }
        }
    }
    records
}
