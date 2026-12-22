use super::super::*;

impl DesktopApp {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_rpc_settings(
        &mut self,
        pending: PendingRequest,
        _method: ApiMethod,
        result: Result<Value, ManagementError>,
        _now: Instant,
    ) {
        match pending {
            PendingRequest::ConfigLoad { generation } => {
                let parsed = match result {
                    Ok(value) => parse_dto::<AppConfig>(ApiMethod::GetConfig, &value),
                    Err(error) => Err(error.reason()),
                };
                let outcome = self.state.config.apply_loaded(generation, parsed);
                match outcome {
                    LoadOutcome::LoadedFirst => {
                        log::recoverable("配置加载完成");
                        self.maybe_seed_prefs();
                        self.sync_saved_autostart();
                    }
                    LoadOutcome::FailedFirst(message) => {
                        log::recoverable(&format!("读取配置失败（保持只读）: {message}"));
                    }
                    LoadOutcome::FailedRefresh(message) => {
                        log::recoverable(&format!("刷新配置失败（保留旧配置）: {message}"));
                    }
                    LoadOutcome::LoadedRefresh => {
                        self.maybe_seed_prefs();
                        self.sync_saved_autostart();
                    }
                    LoadOutcome::Ignored => {
                        log::recoverable(&format!("丢弃过期配置加载结果 (gen {generation})"));
                    }
                }
            }
            PendingRequest::ConfigSave { save_request_id } => {
                let parsed = match result {
                    Ok(value) => parse_dto::<AppConfig>(ApiMethod::SaveConfig, &value),
                    Err(error) => Err(error.reason()),
                };
                let success = parsed.is_ok();
                let applied = self.state.config.apply_save_result(save_request_id, parsed);
                if !applied {
                    log::recoverable("丢弃未知或过期的保存回包");
                } else if success {
                    log::recoverable("配置已保存");
                    self.sync_saved_autostart();
                    // 供应商新增：保存回包成功后才选中新条目（S5）。
                    if let Some(key) = self
                        .ui_state
                        .providers
                        .on_save_success(self.state.config.draft())
                    {
                        self.ui_state.pending_toast = Some((self.state.lang, key));
                    }
                    if let Some(key) = self.ui_state.model_groups.on_save_success() {
                        self.ui_state.pending_toast = Some((self.state.lang, key));
                    }
                } else {
                    self.ui_state.providers.on_save_failure();
                    self.ui_state.model_groups.on_save_failure();
                    if let Some(error) = self.state.config.error() {
                        log::save_failed("config", error, false);
                    }
                }
            }
            _ => {}
        }
    }
}
