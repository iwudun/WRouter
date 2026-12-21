use super::super::*;

impl DesktopApp {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_rpc_providers(
        &mut self,
        pending: PendingRequest,
        _method: ApiMethod,
        result: Result<Value, ManagementError>,
        _now: Instant,
    ) {
        match pending {
            PendingRequest::DetectProviderEndpoints {
                provider_id,
                seq,
                tab,
            } => {
                let parsed = match result {
                    Ok(value) => match parse_dto::<GatewayProviderEndpointDetectionReport>(
                        ApiMethod::DetectProviderEndpoints,
                        &value,
                    ) {
                        Ok(report) => Ok(report.results),
                        Err(message) => Err(message),
                    },
                    Err(error) => Err(error.reason()),
                };
                self.ui_state
                    .providers
                    .apply_detection_report(&provider_id, seq, tab, parsed);
            }
            PendingRequest::FetchProviderModels { provider_id, seq } => {
                let parsed = match result {
                    Ok(value) => parse_dto::<GatewayProviderModelsFetchResult>(
                        ApiMethod::FetchProviderModels,
                        &value,
                    ),
                    Err(error) => Err(error.reason()),
                };
                self.ui_state
                    .providers
                    .detail
                    .apply_models_fetch_result(&provider_id, seq, parsed);
            }
            PendingRequest::ConnectivityCheck { provider_id, seq } => {
                let provider_name = self.state.config.draft().and_then(|config| {
                    crate::features::providers::model::find_provider(config, &provider_id)
                        .and_then(|provider| provider.name.clone())
                });
                let parsed = match result {
                    Ok(value) => parse_dto::<GatewayProviderConnectivityCheckReport>(
                        ApiMethod::CheckProviderConnectivity,
                        &value,
                    ),
                    Err(error) => Err(error.reason()),
                };
                self.ui_state.providers.detail.apply_connectivity_result(
                    &provider_id,
                    seq,
                    provider_name,
                    parsed,
                );
            }
            PendingRequest::CredentialStats { provider_id, seq } => {
                let parsed = match result {
                    Ok(value) => parse_dto::<ProviderCredentialStats>(
                        ApiMethod::GetProviderCredentialStats,
                        &value,
                    ),
                    Err(error) => Err(error.reason()),
                };
                self.ui_state
                    .providers
                    .detail
                    .apply_stats_result(&provider_id, seq, parsed);
            }
            PendingRequest::ClearCooldown {
                provider_id,
                account_id,
                seq,
            } => {
                let parsed = match result {
                    Ok(value) => parse_dto::<ClearCredentialCooldownResult>(
                        ApiMethod::ClearCredentialCooldown,
                        &value,
                    ),
                    Err(error) => Err(error.reason()),
                };
                self.ui_state.providers.detail.apply_clear_cooldown_result(
                    &provider_id,
                    &account_id,
                    seq,
                    parsed,
                    self.state.lang,
                );
            }
            PendingRequest::SpeedTest { provider_id, seq } => {
                let parsed = match result {
                    Ok(value) => parse_dto::<Vec<GatewayEndpointSpeedTestResult>>(
                        ApiMethod::TestApiEndpoints,
                        &value,
                    ),
                    Err(error) => Err(error.reason()),
                };
                self.ui_state
                    .providers
                    .detail
                    .apply_speed_result(&provider_id, seq, parsed);
            }
            _ => {}
        }
    }
}
