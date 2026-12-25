use super::*;

impl DesktopApp {
    /// 定时逻辑：失效域到期、失联判定、降级轮询，然后重排截止时间。
    pub(super) fn process_timers(&mut self, now: Instant) {
        // 1) 失效合并器到期 → 可见时取走待重取前缀（S7）。
        let prefixes = self.state.invalidator.take_due(now);
        self.fetch_dirty(prefixes);

        // 2) 失联判定：SSE 断开连续 3 秒。
        if self.state.backend_phase == BackendPhase::Running
            && !self.state.unreachable
            && let Some(since) = self.state.disconnected_since
            && now.saturating_duration_since(since) >= UNREACHABLE_AFTER
        {
            self.state.unreachable = true;
            log::recoverable("SSE 连续 3 秒不可达：进入失联态");
        }

        // 2.5) 排空超时（U5）：关闭窗口 / 停止服务后超过上限仍未退出 → 可观测提示。
        if self.state.backend_phase == BackendPhase::Draining
            && !self.state.drain_timed_out
            && let Some(started) = self.state.drain_started
            && now.saturating_duration_since(started) >= DRAIN_TIMEOUT
        {
            self.state.drain_timed_out = true;
            log::recoverable("后端排空超过上限仍未退出（显示超时提示）");
        }

        // 3) 非 live 时 5 秒降级轮询（只刷可见视图；P3 视图始终可见）。
        if self.state.backend_phase == BackendPhase::Running
            && self.state.connection != ConnectionView::Live
        {
            let base = self.last_degraded_poll.or(self.state.disconnected_since);
            let due =
                base.is_none_or(|at| now.saturating_duration_since(at) >= DEGRADED_POLL_INTERVAL);
            if due {
                self.last_degraded_poll = Some(now);
                self.state.invalidator.mark_dirty(&["status", "gateway"]);
                self.state
                    .invalidator
                    .mark_dirty(&["status", "runtime-control"]);
                self.state.invalidator.mark_dirty(&["config"]);
                // 降级轮询同样覆盖日志与统计（不可见时 fetch_dirty 只标脏）。
                self.state.invalidator.mark_dirty(&["callLogs"]);
                self.state.invalidator.mark_dirty(&["usage"]);
                let prefixes = self.state.invalidator.take_due(now);
                self.fetch_dirty(prefixes);
            }
        } else if self.state.connection == ConnectionView::Live {
            self.last_degraded_poll = None;
        }

        self.schedule_timers(now);
    }

    pub(super) fn schedule_timers(&mut self, now: Instant) {
        self.deadlines.clear(&DeadlineKind::Invalidation);
        if let Some(at) = self.state.invalidator.next_deadline() {
            self.deadlines.set(
                DeadlineKind::Invalidation,
                at.max(now + Duration::from_millis(1)),
            );
        }
        self.deadlines.clear(&DeadlineKind::Unreachable);
        if self.state.backend_phase == BackendPhase::Running
            && !self.state.unreachable
            && let Some(since) = self.state.disconnected_since
        {
            let at = since + UNREACHABLE_AFTER;
            if at > now {
                self.deadlines.set(DeadlineKind::Unreachable, at);
            }
        }
        self.deadlines.clear(&DeadlineKind::DegradedPoll);
        if self.state.backend_phase == BackendPhase::Running
            && self.state.connection != ConnectionView::Live
        {
            let base = self
                .last_degraded_poll
                .or(self.state.disconnected_since)
                .unwrap_or(now);
            let at = (base + DEGRADED_POLL_INTERVAL).max(now + Duration::from_millis(1));
            self.deadlines.set(DeadlineKind::DegradedPoll, at);
        }
        self.deadlines.clear(&DeadlineKind::DrainTimeout);
        if self.state.backend_phase == BackendPhase::Draining
            && !self.state.drain_timed_out
            && let Some(started) = self.state.drain_started
        {
            let at = started + DRAIN_TIMEOUT;
            if at > now {
                self.deadlines.set(DeadlineKind::DrainTimeout, at);
            }
        }
        self.deadlines.clear(&DeadlineKind::UnseenReclaim);
        if let Some(since) = self.unseen_since
            && !self.unseen_reclaimed
        {
            let at = (since + UNSEEN_RECLAIM_DELAY).max(now + Duration::from_millis(1));
            self.deadlines.set(DeadlineKind::UnseenReclaim, at);
        }
        if let Some(timers) = &self.timers {
            timers.set_deadline(self.deadlines.next());
        }
    }

    /// 发出批量检测队列中的下一个「代理 × 目标」探测。
    pub(super) fn issue_proxy_check_step(&mut self, seq: u64) {
        let next_task = {
            let check = &mut self.ui_state.settings.proxy_check;
            if !check.open || check.seq != seq || !check.busy {
                return;
            }
            if check.cancel_requested || check.queue_index >= check.queue.len() {
                check.busy = false;
                check.queue.clear();
                check.queue_index = 0;
                None
            } else {
                let (preset_id, url) = check.queue[check.queue_index].clone();
                check.queue_index += 1;
                Some((preset_id, url))
            }
        };
        let Some((preset_id, url)) = next_task else {
            return;
        };
        let preset = self
            .state
            .config
            .draft()
            .and_then(|config| config.proxy.presets.as_ref())
            .and_then(|presets| presets.iter().find(|preset| preset.id == preset_id))
            .cloned();
        let Some(preset) = preset else {
            self.issue_proxy_check_step(seq);
            return;
        };
        let args = match serde_json::to_value(&preset) {
            Ok(value) => vec![serde_json::json!({ "preset": value, "targets": [url] })],
            Err(_) => {
                self.issue_proxy_check_step(seq);
                return;
            }
        };
        self.send_rpc(
            PendingRequest::ProxyCheckStep {
                seq,
                preset_id,
                url,
            },
            ApiMethod::TestProxyPreset,
            args,
        );
    }

    /// 驱动配置保存通道：把已到期 / 动作型的保存请求发出去（一次只发一个）。
    pub fn flush_config_effects(&mut self, now: Duration) {
        loop {
            let Some(effect) = self.state.config.take_effect(now) else {
                break;
            };
            match effect {
                ConfigEffect::SaveConfig(request) => self.start_config_save(request),
            }
        }
    }

    /// F5 / Ctrl+R：刷新当前视图用到的数据（P3 快速开始 = 网关状态 + 配置；
    /// 路由密钥页另刷新用量与最后使用）。
    pub fn refresh_current_view(&mut self) {
        self.start_slot_fetch(SlotKind::Gateway);
        self.start_slot_fetch(SlotKind::RuntimeControl);
        self.start_config_load(true);
        match &self.ui_state.route {
            Route::ApiKeys => {
                let ids = self.api_key_ids();
                self.ui_state.api_keys.usage_key_ids = ids;
                self.start_api_key_usage_fetch(true);
            }
            Route::CallLogs => self.start_call_logs_fetch(true),
            Route::UsageStats => self.start_usage_stats_fetch(FetchPlan::both()),
            _ => {}
        }
    }
}
