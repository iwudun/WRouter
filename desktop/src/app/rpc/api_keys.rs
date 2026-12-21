use super::super::*;

impl DesktopApp {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_rpc_api_keys(
        &mut self,
        pending: PendingRequest,
        _method: ApiMethod,
        result: Result<Value, ManagementError>,
        _now: Instant,
    ) {
        match pending {
            PendingRequest::SaveApiKeys { seq, edit } => {
                let parsed = match result {
                    Ok(value) => parse_dto::<AppConfig>(ApiMethod::SaveApiKeys, &value),
                    Err(error) => Err(error.reason()),
                };
                self.apply_api_keys_save_result(seq, &edit, parsed);
            }
            PendingRequest::ApiKeyQuotaUsage { seq } => {
                let state = &mut self.ui_state.api_keys;
                if state.usage_seq != seq {
                    return;
                }
                if state.usage_pending > 0 {
                    state.usage_pending -= 1;
                }
                match result {
                    Ok(value) => {
                        state.usage = wr_viewmodel::usage::parse_quota_usage_entries(&value);
                    }
                    Err(error) => log::recoverable(&format!(
                        "获取路由密钥用量失败（保留旧值）: {}",
                        error.reason()
                    )),
                }
                if state.usage_pending == 0 {
                    state.usage_loading = false;
                }
            }
            PendingRequest::ApiKeyLastUsed { seq } => {
                let state = &mut self.ui_state.api_keys;
                if state.usage_seq != seq {
                    return;
                }
                if state.usage_pending > 0 {
                    state.usage_pending -= 1;
                }
                match result {
                    Ok(value) => {
                        if let Ok(map) = parse_dto::<std::collections::BTreeMap<String, String>>(
                            ApiMethod::GetApiKeyLastUsed,
                            &value,
                        ) {
                            state.last_used = map;
                        }
                    }
                    Err(error) => log::recoverable(&format!(
                        "获取路由密钥最后使用时间失败（保留旧值）: {}",
                        error.reason()
                    )),
                }
                if state.usage_pending == 0 {
                    state.usage_loading = false;
                }
            }
            _ => {}
        }
    }
}
