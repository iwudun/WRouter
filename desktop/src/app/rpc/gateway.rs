use super::super::*;

impl DesktopApp {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_rpc_gateway(
        &mut self,
        pending: PendingRequest,
        method: ApiMethod,
        result: Result<Value, ManagementError>,
        now: Instant,
    ) {
        match pending {
            PendingRequest::ApplyGatewayAddress { host, port } => {
                self.state.gateway_control.apply_in_flight = None;
                match result {
                    Ok(value) => match parse_dto::<ApplyGatewayAddressResult>(method, &value) {
                        Ok(_) => {
                            self.state.gateway_control.apply_error = None;
                            let settings = &mut self.ui_state.settings;
                            settings.host_draft = host;
                            settings.port_draft = port.to_string();
                            settings.address_draft_dirty = false;
                            self.refresh_after_gateway_change();
                            self.ui_state.pending_toast =
                                Some((self.state.lang, TextKey::ListenAddressApplied));
                        }
                        Err(message) => {
                            self.state.gateway_control.apply_error = Some(message);
                        }
                    },
                    Err(error) => {
                        self.state.gateway_control.apply_error = Some(error.reason());
                    }
                }
            }
            PendingRequest::SetGatewayEnabled => {
                self.state.gateway_control.toggle_in_flight = false;
                match result {
                    Ok(value) => {
                        let _ = parse_dto::<SetGatewayEnabledResult>(method, &value);
                        self.state.gateway_control.toggle_error = None;
                        self.start_slot_fetch(SlotKind::RuntimeControl);
                        self.start_slot_fetch(SlotKind::Gateway);
                    }
                    Err(error) => {
                        self.state.gateway_control.toggle_error = Some(error.reason());
                    }
                }
            }
            PendingRequest::StopService { restart_hint } => {
                self.state.gateway_control.stop_in_flight = false;
                match result {
                    Ok(value) => {
                        let hint = parse_dto::<StopServiceResult>(method, &value)
                            .ok()
                            .map(|parsed| parsed.restart_hint)
                            .filter(|hint| !hint.trim().is_empty())
                            .unwrap_or(restart_hint);
                        self.state.gateway_control.restart_hint = hint;
                        self.state.gateway_control.exit_error = None;
                        self.state.service_stopping = true;
                        if self.state.backend_phase == BackendPhase::Running {
                            self.state.backend_phase = BackendPhase::Draining;
                            self.state.drain_started.get_or_insert(now);
                        }
                    }
                    Err(error) => {
                        self.state.gateway_control.exit_error = Some(error.reason());
                    }
                }
            }
            _ => {}
        }
    }
}
