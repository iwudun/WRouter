use super::*;

mod api_keys;
mod call_logs;
mod gateway;
mod providers;
mod proxy;
mod settings;
mod shell;
mod usage_stats;

impl DesktopApp {
    /// 发一次管理面 RPC：生产走后台线程（`Update::RpcDone` 回传）；夹具同步落地。
    pub(super) fn send_rpc(
        &mut self,
        pending: PendingRequest,
        method: ApiMethod,
        args: Vec<Value>,
    ) {
        let request_id = self.next_id();
        self.pending.insert(request_id, pending);
        if self.sync_io {
            let started = Instant::now();
            let client = self.client.clone();
            let result = client.call(method, args);
            let elapsed_ms = started.elapsed().as_millis() as u64;
            self.apply_rpc_done(request_id, method, result, elapsed_ms, Instant::now());
        } else if let Some(pool) = &self.rpc_pool {
            pool.submit(
                self.post.clone(),
                self.client.clone(),
                request_id,
                method,
                args,
            );
        } else {
            spawn_rpc(
                self.post.clone(),
                self.client.clone(),
                request_id,
                method,
                args,
            );
        }
    }

    /// 发起一次取数：开始槽（保留旧数据）→ 记 pending → 起请求线程。
    pub(super) fn start_slot_fetch(&mut self, kind: SlotKind) {
        let (method, generation) = match kind {
            SlotKind::AppInfo => (ApiMethod::GetAppInfo, self.state.app_info.begin()),
            SlotKind::Gateway => (ApiMethod::GetGatewayStatus, self.state.gateway.begin()),
            SlotKind::RuntimeControl => (
                ApiMethod::GetRuntimeControl,
                self.state.runtime_control.begin(),
            ),
        };
        self.send_rpc(
            PendingRequest::Slot { kind, generation },
            method,
            Vec::new(),
        );
    }

    /// 加载配置（`refresh=false`：首启/重试；`refresh=true`：SSE 触发的静默刷新）。
    pub fn start_config_load(&mut self, refresh: bool) {
        let generation = if refresh {
            self.state.config.begin_refresh()
        } else {
            self.state.config.begin_load()
        };
        self.send_rpc(
            PendingRequest::ConfigLoad { generation },
            ApiMethod::GetConfig,
            Vec::new(),
        );
    }

    pub(super) fn start_config_save(&mut self, request: SaveRequest) {
        let args = match serde_json::to_value(&request.config) {
            Ok(value) => vec![value],
            Err(error) => {
                log::recoverable(&format!("序列化配置失败（按保存失败处理）: {error}"));
                Vec::new()
            }
        };
        self.send_rpc(
            PendingRequest::ConfigSave {
                save_request_id: request.request_id,
            },
            ApiMethod::SaveConfig,
            args,
        );
    }

    pub(super) fn start_export(&mut self) {
        if matches!(
            self.state.export,
            ExportState::Fetching | ExportState::Choosing
        ) {
            return;
        }
        self.state.export = ExportState::Fetching;
        self.send_rpc(
            PendingRequest::ExportData,
            ApiMethod::ExportData,
            Vec::new(),
        );
    }

    /// 发起一次 `getCallLogs`（手动刷新显示旋转反馈）。
    pub(super) fn start_call_logs_fetch(&mut self, manual: bool) {
        let seq = self.ui_state.call_logs.begin_fetch(manual);
        let args = vec![self.ui_state.call_logs.filter.args()];
        self.send_rpc(
            PendingRequest::CallLogs { seq },
            ApiMethod::GetCallLogs,
            args,
        );
    }

    /// 发起一次 `getRequestLogDetail`（详情页首次取数）。
    pub(super) fn start_detail_fetch(&mut self, request_id: String) {
        let seq = self.ui_state.call_log_detail.begin_detail_fetch();
        self.send_rpc(
            PendingRequest::LogDetail { seq },
            ApiMethod::GetRequestLogDetail,
            vec![serde_json::json!({ "request_id": request_id })],
        );
    }

    /// 发起一次 `getRequestLogTrace`（`offset=0` 首屏；否则加载更多）。
    pub(super) fn start_trace_fetch(&mut self, request_id: String, offset: i64, limit: i64) {
        let seq = self.ui_state.call_log_detail.begin_trace_fetch(offset > 0);
        self.send_rpc(
            PendingRequest::LogTrace { seq, offset },
            ApiMethod::GetRequestLogTrace,
            vec![serde_json::json!({
                "request_id": request_id,
                "offset": offset,
                "limit": limit,
            })],
        );
    }

    /// 按计划发起使用统计的范围快照 / 活跃度快照取数（两者各有世代）。
    pub(super) fn start_usage_stats_fetch(&mut self, plan: FetchPlan) {
        if plan.stats {
            let seq = self.ui_state.usage_stats.begin_stats_fetch();
            let args = self.ui_state.usage_stats.stats_request_args();
            self.send_rpc(
                PendingRequest::UsageStats {
                    kind: UsageStatsKind::Stats,
                    seq,
                },
                ApiMethod::GetUsageStats,
                args,
            );
        }
        if plan.activity {
            let seq = self.ui_state.usage_stats.begin_activity_fetch();
            let args = self.ui_state.usage_stats.activity_request_args();
            self.send_rpc(
                PendingRequest::UsageStats {
                    kind: UsageStatsKind::Activity,
                    seq,
                },
                ApiMethod::GetUsageStats,
                args,
            );
        }
    }

    /// 拉取路由密钥用量与最后使用（两项各自失败都静默保留旧值）。
    pub(super) fn start_api_key_usage_fetch(&mut self, manual: bool) {
        let seq = {
            let state = &mut self.ui_state.api_keys;
            state.usage_seq = state.usage_seq.wrapping_add(1);
            if manual {
                state.usage_loading = true;
            }
            state.usage_pending = 2;
            state.usage_seq
        };
        self.send_rpc(
            PendingRequest::ApiKeyQuotaUsage { seq },
            ApiMethod::GetApiKeyQuotaUsage,
            Vec::new(),
        );
        self.send_rpc(
            PendingRequest::ApiKeyLastUsed { seq },
            ApiMethod::GetApiKeyLastUsed,
            Vec::new(),
        );
    }

    /// 把一条 `Update` 应用到状态（异步结果唯一落地入口）。
    pub(super) fn apply_update(&mut self, update: Update, now: Instant) {
        match update {
            Update::Backend(BackendEvent::Ready(_)) => {}
            Update::Backend(BackendEvent::Exited(result)) => {
                let drain_ms = self
                    .state
                    .drain_started
                    .map(|started| now.saturating_duration_since(started).as_millis());
                match &result {
                    Ok(()) => {
                        log::backend_exited(Ok(()));
                        if let Some(ms) = drain_ms {
                            log::backend_drained(ms);
                        }
                    }
                    Err(message) => log::backend_exited(Err(message.as_str())),
                }
                if let Some(sse) = &self.sse {
                    sse.stop();
                }
                for poller in &self.pollers {
                    poller.stop();
                }
                self.state.apply_backend_exited(result);
            }
            Update::Sse(notice) => self.state.apply_sse(notice, now),
            Update::Refreshed { method, value } => match method {
                ApiMethod::GetGatewayStatus => {
                    if let Ok(status) = parse_dto::<GatewayStatus>(method, &value) {
                        self.state.gateway.replace(status);
                        log::status_refreshed(method.name());
                    }
                }
                ApiMethod::GetRuntimeControl => {
                    if let Ok(control) = parse_dto::<RuntimeControl>(method, &value) {
                        self.state.runtime_control.replace(control);
                    }
                }
                _ => {}
            },
            Update::RpcDone {
                request_id,
                method,
                result,
                elapsed_ms,
            } => self.apply_rpc_done(request_id, method, result, elapsed_ms, now),
            Update::UpdateCheckDone { seq, result } => self.apply_update_check_done(seq, result),
        }
    }

    /// 一次 RPC 结果的唯一落地入口（生产经 `Update::RpcDone`，夹具同步直调）。
    pub(super) fn apply_rpc_done(
        &mut self,
        request_id: u64,
        method: ApiMethod,
        result: Result<Value, ManagementError>,
        elapsed_ms: u64,
        now: Instant,
    ) {
        if let Err(error) = &result {
            log::rpc_failed(method.name(), elapsed_ms, &error.reason());
        }
        let Some(pending) = self.pending.remove(&request_id) else {
            log::recoverable(&format!("收到未知 request_id 的 RPC 结果: {request_id}"));
            return;
        };
        match pending {
            PendingRequest::Slot { .. } | PendingRequest::ExportData => {
                self.apply_rpc_shell(pending, method, result, now)
            }
            PendingRequest::ApplyGatewayAddress { .. }
            | PendingRequest::SetGatewayEnabled
            | PendingRequest::StopService { .. } => {
                self.apply_rpc_gateway(pending, method, result, now)
            }
            PendingRequest::ProxyTest { .. } | PendingRequest::ProxyCheckStep { .. } => {
                self.apply_rpc_proxy(pending, method, result, now)
            }
            PendingRequest::ConfigLoad { .. } | PendingRequest::ConfigSave { .. } => {
                self.apply_rpc_settings(pending, method, result, now)
            }
            PendingRequest::SaveApiKeys { .. }
            | PendingRequest::ApiKeyQuotaUsage { .. }
            | PendingRequest::ApiKeyLastUsed { .. } => {
                self.apply_rpc_api_keys(pending, method, result, now)
            }
            PendingRequest::DetectProviderEndpoints { .. }
            | PendingRequest::FetchProviderModels { .. }
            | PendingRequest::ConnectivityCheck { .. }
            | PendingRequest::CredentialStats { .. }
            | PendingRequest::ClearCooldown { .. }
            | PendingRequest::SpeedTest { .. } => {
                self.apply_rpc_providers(pending, method, result, now)
            }
            PendingRequest::CallLogs { .. }
            | PendingRequest::LogDetail { .. }
            | PendingRequest::LogTrace { .. } => {
                self.apply_rpc_call_logs(pending, method, result, now)
            }
            PendingRequest::UsageStats { .. } => {
                self.apply_rpc_usage_stats(pending, method, result, now)
            }
        }
    }
}
