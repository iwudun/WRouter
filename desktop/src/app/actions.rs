use super::*;
use crate::platform::memory;

impl DesktopApp {
    /// 应用设置域产出的意图（地址应用 / 服务控制 / 偏好 / 导出 / 代理测试）。
    pub(super) fn apply_settings_action(&mut self, action: SettingsAction) {
        match action {
            SettingsAction::ClearAddressError => {
                self.state.gateway_control.apply_error = None;
            }
            SettingsAction::ApplyGatewayAddress { host, port } => {
                if self.state.gateway_control.apply_in_flight.is_some() {
                    return;
                }
                self.state.gateway_control.apply_error = None;
                self.state.gateway_control.apply_in_flight = Some((host.clone(), port));
                self.send_rpc(
                    PendingRequest::ApplyGatewayAddress {
                        host: host.clone(),
                        port,
                    },
                    ApiMethod::ApplyGatewayAddress,
                    vec![serde_json::json!({ "host": host, "port": port })],
                );
            }
            SettingsAction::SetGatewayEnabled(enabled) => {
                if self.state.gateway_control.toggle_in_flight {
                    return;
                }
                self.state.gateway_control.toggle_error = None;
                self.state.gateway_control.toggle_in_flight = true;
                self.send_rpc(
                    PendingRequest::SetGatewayEnabled,
                    ApiMethod::SetGatewayEnabled,
                    vec![serde_json::json!(enabled)],
                );
            }
            SettingsAction::StopService { restart_hint } => {
                if self.state.gateway_control.stop_in_flight {
                    return;
                }
                self.state.gateway_control.exit_error = None;
                self.state.gateway_control.stop_in_flight = true;
                self.send_rpc(
                    PendingRequest::StopService { restart_hint },
                    ApiMethod::StopService,
                    Vec::new(),
                );
            }
            SettingsAction::StartExport => self.start_export(),
            SettingsAction::UpdatePrefs(prefs) => self.apply_prefs(prefs),
            SettingsAction::TestProxyPreset { seq, preset } => {
                match serde_json::to_value(&preset) {
                    Ok(value) => self.send_rpc(
                        PendingRequest::ProxyTest { seq },
                        ApiMethod::TestProxyPreset,
                        vec![serde_json::json!({ "preset": value })],
                    ),
                    Err(error) => {
                        if let Some(draft) = self.ui_state.settings.proxy_draft.as_mut()
                            && draft.test.seq == seq
                        {
                            draft.test.busy = false;
                            draft.test.error = Some(format!("序列化代理预设失败: {error}"));
                        }
                    }
                }
            }
            SettingsAction::StartProxyCheck { seq } => self.issue_proxy_check_step(seq),
            SettingsAction::CheckUpdate { seq } => self.start_update_check(seq),
            SettingsAction::OpenReleasePage { url } => self.open_external_url(&url),
        }
    }

    /// 应用界面偏好：即时生效并持久化到 `ui-prefs.json`（失败显示原因、不静默）。
    pub(super) fn apply_prefs(&mut self, prefs: UiPrefs) {
        let lang = prefs.effective_lang(self.state.system_lang);
        let save_error = self
            .prefs_dir
            .as_ref()
            .and_then(|dir| prefs::save_to_dir(dir, &prefs).err());
        self.state.prefs = prefs;
        self.state.lang = lang;
        self.state.prefs_seed_pending = false;
        self.state.prefs_error = None;
        if let Some(error) = save_error {
            log::recoverable(&format!("保存界面偏好失败: {error}"));
            let prefix = t(self.state.lang, TextKey::SavePreferencesFailed);
            self.state.prefs_error = Some(format!("{prefix}: {error}"));
        }
    }

    /// `AppConfig.theme` 只读迁移种子：仅当 `ui-prefs.json` 缺失时，首次配置加载后
    /// 把后端主题写入偏好文件一次。
    pub(super) fn maybe_seed_prefs(&mut self) {
        if !self.state.prefs_seed_pending {
            return;
        }
        let Some(theme) = self
            .state
            .config
            .saved()
            .map(|config| ThemePreference::parse(&config.theme))
        else {
            return;
        };
        let mut prefs = self.state.prefs.clone();
        prefs.theme = theme;
        self.apply_prefs(prefs);
    }

    /// 开机自启与配置对账（配置加载/保存成功后调用；幂等，按目标值去重）。
    pub(super) fn sync_autostart(&mut self, enabled: bool) {
        if self.last_autostart == Some(enabled) {
            return;
        }
        self.last_autostart = Some(enabled);
        self.autostart_calls.push(enabled);
        if !self.autostart_sync_enabled {
            return;
        }
        if std::env::var("WROUTER_DESKTOP_SKIP_AUTOSTART_SYNC").as_deref() == Ok("1") {
            return;
        }
        match autostart::apply(enabled) {
            Ok(true) => log::recoverable(&format!("开机自启已同步为 launchAtLogin={enabled}")),
            Ok(false) => {}
            Err(error) => log::recoverable(&format!("开机自启对账失败: {error}")),
        }
    }

    /// 网关地址/启停变化后刷新 config、runtimeControl、gatewayStatus 三处状态。
    pub(super) fn refresh_after_gateway_change(&mut self) {
        self.start_config_load(true);
        self.start_slot_fetch(SlotKind::RuntimeControl);
        self.start_slot_fetch(SlotKind::Gateway);
    }

    /// 按失效前缀发起对应取数（status 组、配置、日志与用量；其余域在 P6~P9 接入）。
    ///
    /// S7：失效域只在对应视图可见时重取；不可见时只标脏，回到可见时由
    /// [`Self::sync_route_data`] 触发一次重取。
    pub fn fetch_dirty(&mut self, prefixes: Vec<&'static [&'static str]>) {
        for prefix in prefixes {
            match prefix {
                ["status", "gateway"] => self.start_slot_fetch(SlotKind::Gateway),
                ["status", "runtime-control"] => self.start_slot_fetch(SlotKind::RuntimeControl),
                ["config"] => self.start_config_load(true),
                // `log-appended` / `inflight-changed`：只在调用日志页（含详情页，
                // 用于更新在途条目的状态）可见时重取，其余视图只标脏（S7）。
                ["callLogs"] => match self.ui_state.route {
                    Route::CallLogs | Route::CallLogDetail { .. } => {
                        self.start_call_logs_fetch(false);
                    }
                    _ => self.state.invalidator.mark_dirty(&["callLogs"]),
                },
                // `usage-updated`：路由密钥页刷新最后使用与额度用量；使用统计页
                // 刷新双快照；其余视图只标脏（S7）。
                ["usage"] => match self.ui_state.route {
                    Route::ApiKeys => self.start_api_key_usage_fetch(false),
                    Route::UsageStats => {
                        self.start_usage_stats_fetch(FetchPlan::both());
                    }
                    _ => self.state.invalidator.mark_dirty(&["usage"]),
                },
                _ => {}
            }
        }
    }

    /// 路由切换与脏域出队：进入调用日志 / 使用统计页时发起一次取数；同路由
    /// 下积压的脏域（隐藏期间被标脏）在此补取。
    pub(super) fn sync_route_data(&mut self) {
        let route = self.ui_state.route.clone();
        if route != self.last_route {
            let previous = std::mem::replace(&mut self.last_route, route.clone());
            self.release_route_caches(&previous, &route);
            match &route {
                Route::CallLogs => {
                    self.state.invalidator.clear_dirty(&["callLogs"]);
                    self.start_call_logs_fetch(false);
                }
                // 进入详情页：列表里已有该条目则无需取数（从列表点入）；否则
                // （直接路由进入 / 列表尚未加载）取一次调用日志以找到条目。
                Route::CallLogDetail { request_id } => {
                    self.state.invalidator.clear_dirty(&["callLogs"]);
                    let known = self
                        .ui_state
                        .call_logs
                        .page
                        .items
                        .iter()
                        .any(|item| &item.request_id == request_id);
                    if !known {
                        self.start_call_logs_fetch(false);
                    }
                }
                Route::UsageStats => {
                    self.state.invalidator.clear_dirty(&["usage"]);
                    self.start_usage_stats_fetch(FetchPlan::both());
                }
                _ => {}
            }
            return;
        }
        match route {
            Route::CallLogs | Route::CallLogDetail { .. }
                if self.state.invalidator.is_stale(&["callLogs"]) =>
            {
                self.state.invalidator.clear_dirty(&["callLogs"]);
                self.start_call_logs_fetch(false);
            }
            Route::UsageStats if self.state.invalidator.is_stale(&["usage"]) => {
                self.state.invalidator.clear_dirty(&["usage"]);
                self.start_usage_stats_fetch(FetchPlan::both());
            }
            _ => {}
        }
    }

    /// 离开重数据路由时释放其可重建缓存：详情/统计页的数据与解析缓存
    /// 在离开后重新进入会按需重新取数，不随页面切换长期常驻。
    fn release_route_caches(&mut self, previous: &Route, _next: &Route) {
        let mut released = false;
        if matches!(previous, Route::CallLogDetail { .. }) {
            self.ui_state.call_log_detail.on_leave();
            released = true;
        }
        if matches!(previous, Route::UsageStats) {
            self.ui_state.usage_stats.release_reclaimable();
            released = true;
        }
        if released {
            memory::collect_free_pages();
        }
    }

    /// 把已保存配置里的 `launchAtLogin` 与系统登录项对账（幂等）。
    pub(super) fn sync_saved_autostart(&mut self) {
        if let Some(enabled) = self
            .state
            .config
            .saved()
            .map(|config| config.launch_at_login)
        {
            self.sync_autostart(enabled);
        }
    }

    pub(super) fn apply_shell_actions(&mut self, actions: ShellActions) -> bool {
        let mut changed = false;
        if actions.open_settings_gateway {
            self.ui_state.open_settings(SettingsPage::Gateway);
            changed = true;
        }
        if actions.recheck {
            self.recheck();
            changed = true;
        }
        if actions.retry_config {
            self.start_config_load(false);
            changed = true;
        }
        if actions.dismiss_config_error {
            self.state.config.dismiss_error();
            changed = true;
        }
        if actions.refresh_view {
            self.refresh_current_view();
            changed = true;
        }
        for action in actions.settings {
            self.apply_settings_action(action);
            changed = true;
        }
        for action in actions.api_keys {
            self.apply_api_keys_action(action);
            changed = true;
        }
        for action in actions.providers {
            self.apply_providers_action(action);
            changed = true;
        }
        for action in actions.call_logs {
            self.apply_call_logs_action(action);
            changed = true;
        }
        for action in actions.call_log_detail {
            self.apply_call_log_detail_action(action);
            changed = true;
        }
        for action in actions.usage_stats {
            self.apply_usage_stats_action(action);
            changed = true;
        }
        changed
    }

    /// 应用调用日志页产出的意图（取数、打开详情 / 去定价）。
    pub(super) fn apply_call_logs_action(&mut self, action: CallLogsAction) {
        match action {
            CallLogsAction::Fetch { manual } => self.start_call_logs_fetch(manual),
            CallLogsAction::OpenDetail { request_id } => {
                self.ui_state.navigate(Route::CallLogDetail { request_id });
            }
            CallLogsAction::OpenPricing {
                provider_id,
                provider_name,
                model,
            } => {
                self.ui_state
                    .providers
                    .request_pricing(provider_id, provider_name, model);
                self.ui_state.model_management_tab = ModelManagementTab::Providers;
                self.ui_state.navigate(Route::Providers);
            }
        }
    }

    /// 应用日志详情页产出的意图（取详情 / 流事件、返回、另存原始文本、打开外链）。
    pub(super) fn apply_call_log_detail_action(&mut self, action: CallLogDetailAction) {
        match action {
            CallLogDetailAction::FetchDetail { request_id } => {
                self.start_detail_fetch(request_id);
            }
            CallLogDetailAction::FetchTrace {
                request_id,
                offset,
                limit,
            } => {
                self.start_trace_fetch(request_id, offset, limit);
            }
            CallLogDetailAction::Back => {
                self.ui_state.call_log_detail.on_leave();
                self.ui_state.navigate(Route::CallLogs);
            }
            CallLogDetailAction::SaveFile {
                suggested_name,
                content,
            } => {
                self.pending_save = Some((suggested_name, content));
                self.save_dialog_opened = false;
            }
            CallLogDetailAction::OpenUrl { url } => {
                self.open_external_url(&url);
            }
        }
    }

    /// 应用使用统计页产出的意图（双快照取数）。
    pub(super) fn apply_usage_stats_action(&mut self, action: UsageStatsAction) {
        match action {
            UsageStatsAction::Fetch(plan) => self.start_usage_stats_fetch(plan),
        }
    }

    /// 应用供应商页产出的意图（端点检测、模型拉取、连通性 / 凭据统计 / 清冷却 / 测速、跳转代理设置）。
    pub(super) fn apply_providers_action(&mut self, action: ProvidersAction) {
        match action {
            ProvidersAction::DetectEndpoints {
                provider_id,
                seq,
                tab,
                payload,
            } => {
                self.send_rpc(
                    PendingRequest::DetectProviderEndpoints {
                        provider_id,
                        seq,
                        tab,
                    },
                    ApiMethod::DetectProviderEndpoints,
                    vec![payload],
                );
            }
            ProvidersAction::FetchProviderModels {
                provider_id,
                seq,
                payload,
            } => {
                self.send_rpc(
                    PendingRequest::FetchProviderModels { provider_id, seq },
                    ApiMethod::FetchProviderModels,
                    vec![payload],
                );
            }
            ProvidersAction::CheckConnectivity {
                provider_id,
                seq,
                payload,
            } => {
                self.send_rpc(
                    PendingRequest::ConnectivityCheck { provider_id, seq },
                    ApiMethod::CheckProviderConnectivity,
                    vec![payload],
                );
            }
            ProvidersAction::FetchCredentialStats { provider_id, seq } => {
                self.send_rpc(
                    PendingRequest::CredentialStats {
                        provider_id: provider_id.clone(),
                        seq,
                    },
                    ApiMethod::GetProviderCredentialStats,
                    vec![serde_json::json!({ "providerId": provider_id })],
                );
            }
            ProvidersAction::ClearCredentialCooldown {
                provider_id,
                account_id,
                seq,
            } => {
                self.send_rpc(
                    PendingRequest::ClearCooldown {
                        provider_id: provider_id.clone(),
                        account_id: account_id.clone(),
                        seq,
                    },
                    ApiMethod::ClearCredentialCooldown,
                    vec![serde_json::json!({
                        "providerId": provider_id,
                        "accountId": account_id,
                    })],
                );
            }
            ProvidersAction::SpeedTest {
                provider_id,
                seq,
                payload,
            } => {
                self.send_rpc(
                    PendingRequest::SpeedTest { provider_id, seq },
                    ApiMethod::TestApiEndpoints,
                    vec![payload],
                );
            }
            ProvidersAction::OpenProxySettings => {
                self.ui_state.open_settings(SettingsPage::Network);
            }
        }
    }

    /// 应用路由密钥页产出的意图（用量刷新 / `saveApiKeys`）。
    pub(super) fn apply_api_keys_action(&mut self, action: ApiKeysAction) {
        match action {
            ApiKeysAction::FetchUsage { manual } => {
                self.ui_state.api_keys.usage_key_ids = self.api_key_ids();
                self.start_api_key_usage_fetch(manual);
            }
            ApiKeysAction::SaveKeys(request) => {
                let request = *request;
                let args = match serde_json::to_value(&request.keys) {
                    Ok(value) => vec![value],
                    Err(error) => {
                        log::recoverable(&format!("序列化路由密钥失败（按保存失败处理）: {error}"));
                        Vec::new()
                    }
                };
                self.send_rpc(
                    PendingRequest::SaveApiKeys {
                        seq: request.seq,
                        edit: Box::new(request.edit),
                    },
                    ApiMethod::SaveApiKeys,
                    args,
                );
            }
        }
    }

    pub(super) fn api_key_ids(&self) -> Option<Vec<String>> {
        let config = self.state.config.draft()?;
        Some(
            wr_viewmodel::api_keys::create_api_key_list(config)
                .iter()
                .map(key_id_of)
                .collect(),
        )
    }

    /// 进入路由密钥页 / 密钥增删后自动拉取用量（对齐现版 `useEffect([apiKeys.length])`）。
    pub(super) fn sync_api_key_usage(&mut self) -> bool {
        if self.ui_state.route != Route::ApiKeys {
            self.ui_state.api_keys.usage_key_ids = None;
            return false;
        }
        let Some(ids) = self.api_key_ids() else {
            return false;
        };
        if self.ui_state.api_keys.usage_key_ids.as_ref() == Some(&ids) {
            return false;
        }
        self.ui_state.api_keys.usage_key_ids = Some(ids);
        self.start_api_key_usage_fetch(false);
        true
    }

    /// 落地一次 `saveApiKeys` 回包：成功同步配置与弹窗，失败回滚草稿并就地报错。
    pub(super) fn apply_api_keys_save_result(
        &mut self,
        seq: u64,
        edit: &OptimisticEdit,
        result: Result<AppConfig, String>,
    ) {
        if self.ui_state.api_keys.save_seq != seq {
            log::recoverable("丢弃过期的路由密钥保存回包");
            return;
        }
        let state = &mut self.ui_state.api_keys;
        match result {
            Ok(config) => {
                self.state.config.apply_optimistic_result(edit, Ok(config));
                log::recoverable("路由密钥已保存");
                state.saving = false;
                state.error = None;
                match state.pending_success.take() {
                    Some(ApiKeySaveSuccess::Created(created)) => {
                        state.add_open = false;
                        state.add_models_open = false;
                        state.add_model_query.clear();
                        state.add_draft = wr_viewmodel::api_keys::create_api_key_draft();
                        state.created = Some(created);
                    }
                    Some(ApiKeySaveSuccess::CloseEdit) => {
                        state.edit_target = None;
                        state.edit_models_open = false;
                        state.edit_model_query.clear();
                    }
                    Some(ApiKeySaveSuccess::None) | None => {}
                }
            }
            Err(reason) => {
                log::recoverable(&format!("保存路由密钥失败: {reason}"));
                self.state
                    .config
                    .apply_optimistic_result(edit, Err(reason.clone()));
                state.saving = false;
                state.error = Some(reason);
                state.pending_success = None;
            }
        }
    }
}
