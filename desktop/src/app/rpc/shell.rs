use super::super::*;

impl DesktopApp {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_rpc_shell(
        &mut self,
        pending: PendingRequest,
        method: ApiMethod,
        result: Result<Value, ManagementError>,
        _now: Instant,
    ) {
        match pending {
            PendingRequest::Slot { kind, generation } => {
                let applied = match (kind, result) {
                    (SlotKind::AppInfo, Ok(value)) => {
                        let parsed = parse_dto::<AppInfo>(method, &value);
                        self.state.app_info.apply(generation, parsed)
                    }
                    (SlotKind::AppInfo, Err(error)) => {
                        self.state.app_info.apply(generation, Err(error.reason()))
                    }
                    (SlotKind::Gateway, Ok(value)) => {
                        let parsed = parse_dto::<GatewayStatus>(method, &value);
                        self.state.gateway.apply(generation, parsed)
                    }
                    (SlotKind::Gateway, Err(error)) => {
                        self.state.gateway.apply(generation, Err(error.reason()))
                    }
                    (SlotKind::RuntimeControl, Ok(value)) => {
                        let parsed = parse_dto::<RuntimeControl>(method, &value);
                        self.state.runtime_control.apply(generation, parsed)
                    }
                    (SlotKind::RuntimeControl, Err(error)) => self
                        .state
                        .runtime_control
                        .apply(generation, Err(error.reason())),
                };
                if !applied {
                    log::recoverable(&format!(
                        "丢弃过期取数结果: {} (gen {generation})",
                        method.name()
                    ));
                }
            }
            PendingRequest::ExportData => match result {
                Ok(value) => match serde_json::to_string_pretty(&value) {
                    Ok(text) => {
                        self.export_payload = Some(text);
                        self.state.export = ExportState::Choosing;
                    }
                    Err(error) => {
                        let prefix = t(self.state.lang, TextKey::ExportFailed);
                        self.state.export = ExportState::Failed(format!("{prefix}: {error}"));
                    }
                },
                Err(error) => {
                    self.state.export = ExportState::Failed(error.reason());
                }
            },
            _ => {}
        }
    }
}
