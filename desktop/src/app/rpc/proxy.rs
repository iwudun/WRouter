use super::super::*;

impl DesktopApp {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_rpc_proxy(
        &mut self,
        pending: PendingRequest,
        _method: ApiMethod,
        result: Result<Value, ManagementError>,
        _now: Instant,
    ) {
        match pending {
            PendingRequest::ProxyTest { seq } => {
                let Some(draft) = self.ui_state.settings.proxy_draft.as_mut() else {
                    return;
                };
                if draft.test.seq != seq {
                    return;
                }
                draft.test.busy = false;
                match result {
                    Ok(value) => {
                        match parse_dto::<ProxyPresetTestResult>(ApiMethod::TestProxyPreset, &value)
                        {
                            Ok(parsed) => {
                                draft.test.error = None;
                                draft.test.result = Some(parsed);
                            }
                            Err(message) => {
                                draft.test.result = None;
                                draft.test.error = Some(message);
                            }
                        }
                    }
                    Err(error) => {
                        draft.test.result = None;
                        draft.test.error = Some(error.reason());
                    }
                }
            }
            PendingRequest::ProxyCheckStep {
                seq,
                preset_id,
                url,
            } => {
                let lang = self.state.lang;
                let mut continue_queue = false;
                {
                    let check = &mut self.ui_state.settings.proxy_check;
                    if !check.open || check.seq != seq {
                        return;
                    }
                    let row = match result {
                        Ok(value) => {
                            match parse_dto::<ProxyPresetTestResult>(
                                ApiMethod::TestProxyPreset,
                                &value,
                            ) {
                                Ok(parsed) => {
                                    parsed.targets.into_iter().next().unwrap_or_else(|| {
                                        ProxyPresetTestTargetResult {
                                            url: url.clone(),
                                            ok: false,
                                            error: Some(
                                                t(lang, TextKey::ProxyTestFailed).to_owned(),
                                            ),
                                            ..Default::default()
                                        }
                                    })
                                }
                                Err(message) => ProxyPresetTestTargetResult {
                                    url: url.clone(),
                                    ok: false,
                                    error: Some(message),
                                    ..Default::default()
                                },
                            }
                        }
                        Err(error) => ProxyPresetTestTargetResult {
                            url: url.clone(),
                            ok: false,
                            error: Some(error.reason()),
                            ..Default::default()
                        },
                    };
                    check.results.entry(preset_id).or_default().push(row);
                    if check.cancel_requested || check.queue_index >= check.queue.len() {
                        check.busy = false;
                        check.queue.clear();
                        check.queue_index = 0;
                        check.cancel_requested = false;
                    } else {
                        continue_queue = true;
                    }
                }
                if continue_queue {
                    self.issue_proxy_check_step(seq);
                }
            }
            _ => {}
        }
    }
}
