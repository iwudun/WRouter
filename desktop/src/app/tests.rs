use super::*;
use crate::client::events::GatewayEvent;
use crate::features::config::{ConfigPhase, SaveKind};
use serde_json::json;

fn state() -> AppState {
    let mut state = AppState::new("C:/logs".to_owned(), "C:/data".to_owned());
    state.lang = Lang::En;
    state
}

fn sample_config_json() -> Value {
    json!({
        "version": 2,
        "preferredProvider": "alpha",
        "Providers": [],
        "APIKEYS": [],
        "policies": {},
        "reliability": {},
        "savings": {"prefixPin": {"enabled": false}, "sticky": {"enabled": false, "ttlSecs": 900, "cacheColdSecs": 300}},
        "modelGroups": [],
        "cost": {"displayCurrency": "CNY", "usdCnyRate": 7.2},
        "theme": "system",
        "launchAtLogin": false,
        "gateway": {"enabled": true, "host": "127.0.0.1", "port": 3460},
        "proxy": {},
        "observability": {},
        "Router": {"fallback": {}}
    })
}

#[test]
fn gateway_status_parses_rpc_shape_into_typed_dto() {
    let value = json!({
        "ok": true,
        "name": "WRouter",
        "version": "0.2.6",
        "endpoint": "http://127.0.0.1:3460",
        "state": "running",
        "gatewayEnabled": true,
        "lastError": null,
    });
    let info = parse_dto::<GatewayStatus>(ApiMethod::GetGatewayStatus, &value).unwrap();
    assert_eq!(info.name, "WRouter");
    assert_eq!(info.version, "0.2.6");
    assert_eq!(info.endpoint, "http://127.0.0.1:3460");
    assert_eq!(info.state, "running");
    assert!(info.gateway_enabled);
    assert_eq!(info.last_error, None);
}

#[test]
fn app_info_and_runtime_control_parse_into_typed_dto() {
    let app_info = json!({
        "name": "WRouter",
        "version": "0.2.6",
        "platform": "windows-x86_64",
        "python": "rust (0.2.6)",
        "ports": {"gateway": 3460, "web": 3462, "proxy": 3463},
        "dataDir": "C:/data",
        "configDir": "C:/config"
    });
    let parsed = parse_dto::<AppInfo>(ApiMethod::GetAppInfo, &app_info).unwrap();
    assert_eq!(parsed.data_dir, "C:/data");
    assert_eq!(parsed.config_dir, "C:/config");

    let control = json!({
        "ok": true,
        "managedBy": "embedded",
        "canPause": true,
        "canExit": false,
        "exitAction": "exitApp",
        "restartHint": "",
        "stopping": false,
        "gatewayState": "running",
        "gatewayEnabled": true,
        "gatewayError": null,
        "gatewayEndpoint": "http://127.0.0.1:3460",
        "gatewayBindHost": "127.0.0.1",
        "externalEndpoints": [],
        "managementEndpoint": "http://127.0.0.1:3462",
        "gatewayAddressSource": "default"
    });
    let parsed = parse_dto::<RuntimeControl>(ApiMethod::GetRuntimeControl, &control).unwrap();
    assert_eq!(parsed.managed_by, "embedded");
    assert!(parsed.can_pause);
    assert!(!parsed.can_exit);
}

#[test]
fn config_load_rpc_result_populates_kernel() {
    let mut app = DesktopApp::for_harness(state());
    let generation = app.state.config.begin_load();
    let request_id = app.next_id();
    app.pending
        .insert(request_id, PendingRequest::ConfigLoad { generation });
    app.apply_update(
        Update::RpcDone {
            request_id,
            method: ApiMethod::GetConfig,
            result: Ok(sample_config_json()),
            elapsed_ms: 1,
        },
        Instant::now(),
    );
    assert_eq!(app.state.config.phase(), &ConfigPhase::Ready);
    assert!(app.state.config.can_edit());
    assert_eq!(
        app.state.config.draft().unwrap().preferred_provider,
        "alpha"
    );
}

#[test]
fn config_load_failure_keeps_read_only_until_retry() {
    let mut app = DesktopApp::for_harness(state());
    let generation = app.state.config.begin_load();
    let request_id = app.next_id();
    app.pending
        .insert(request_id, PendingRequest::ConfigLoad { generation });
    app.apply_update(
        Update::RpcDone {
            request_id,
            method: ApiMethod::GetConfig,
            result: Err(ManagementError::Rejected {
                method: ApiMethod::GetConfig,
                reason: "读取配置失败: boom".to_owned(),
            }),
            elapsed_ms: 1,
        },
        Instant::now(),
    );
    assert!(matches!(
        app.state.config.phase(),
        ConfigPhase::Failed(message) if message.contains("boom")
    ));
    assert!(!app.state.config.can_edit());
}

#[test]
fn config_save_effect_round_trips_through_rpc() {
    let mut state = state();
    let config = AppConfig {
        preferred_provider: "alpha".to_owned(),
        ..Default::default()
    };
    state.config = ConfigKernel::ready(config);
    let mut app = DesktopApp::for_harness(state);
    assert!(
        app.state
            .config
            .edit_action(|config| config.launch_at_login = true)
    );

    let now = Duration::from_millis(0);
    app.flush_config_effects(now);
    let (app_request_id, save_request_id) = app
        .pending
        .iter()
        .find_map(|(request_id, pending)| match pending {
            PendingRequest::ConfigSave { save_request_id } => Some((*request_id, *save_request_id)),
            _ => None,
        })
        .expect("动作型编辑应立即产生保存请求");
    let mut response = sample_config_json();
    response["launchAtLogin"] = json!(true);
    app.apply_update(
        Update::RpcDone {
            request_id: app_request_id,
            method: ApiMethod::SaveConfig,
            result: Ok(response),
            elapsed_ms: 2,
        },
        Instant::now(),
    );
    assert!(app.state.config.saved().unwrap().launch_at_login);
    assert!(!app.state.config.is_dirty());
    assert!(!app.state.config.has_in_flight_save());
    let _ = save_request_id;
}

#[test]
fn config_changed_event_schedules_single_debounced_config_refresh() {
    let mut app = DesktopApp::for_harness(state());
    app.state.invalidator.set_visible(true);
    app.state.connection = ConnectionView::Live;
    let base = Instant::now();
    let generation_before = app.state.config.begin_refresh();
    app.apply_update(
        Update::Sse(SseNotice::Event(GatewayEvent {
            event_type: "config-changed".to_owned(),
            data: json!({}),
        })),
        base,
    );
    app.process_timers(base);
    assert!(
        !app.pending
            .values()
            .any(|pending| matches!(pending, PendingRequest::ConfigLoad { .. })),
        "300ms 去抖前不发起取数"
    );
    app.process_timers(base + Duration::from_millis(300));
    let loads: Vec<u64> = app
        .pending
        .values()
        .filter_map(|pending| match pending {
            PendingRequest::ConfigLoad { generation } => Some(*generation),
            _ => None,
        })
        .collect();
    assert_eq!(loads, vec![generation_before + 1]);
}

#[test]
fn sse_status_and_events_update_state() {
    let mut st = state();
    let base = Instant::now();
    st.apply_sse(SseNotice::Status(SseStatus::Connecting), base);
    assert_eq!(st.connection, ConnectionView::Connecting);
    assert_eq!(st.disconnected_since, Some(base));
    st.apply_sse(
        SseNotice::Status(SseStatus::Live),
        base + Duration::from_millis(50),
    );
    assert_eq!(st.connection, ConnectionView::Live);
    assert_eq!(st.disconnected_since, None);
    st.apply_sse(
        SseNotice::Event(GatewayEvent {
            event_type: "gateway-status".to_owned(),
            data: json!({"ok": true}),
        }),
        base + Duration::from_millis(100),
    );
    assert_eq!(st.events_seen, 1);
    assert_eq!(st.last_event.as_deref(), Some("gateway-status"));
    assert_eq!(
        st.invalidator.next_deadline(),
        Some(base + Duration::from_millis(100))
    );
}

#[test]
fn service_stopping_stops_reconnect_and_switches_to_draining() {
    let mut st = state();
    st.apply_sse(SseNotice::ServiceStopping, Instant::now());
    assert_eq!(st.connection, ConnectionView::Stopped);
    assert!(st.service_stopping);
    assert_eq!(st.backend_phase, BackendPhase::Draining);
    assert_eq!(st.events_seen, 0);
}

#[test]
fn abnormal_backend_exit_raises_alert_while_normal_drain_does_not() {
    let mut st = state();
    st.apply_backend_exited(Err("后端异常结束: boom".to_owned()));
    assert_eq!(st.backend_phase, BackendPhase::Exited);
    assert_eq!(st.alert.as_deref(), Some("后端异常结束: boom"));

    let mut st = state();
    st.backend_phase = BackendPhase::Draining;
    st.apply_backend_exited(Ok(()));
    assert_eq!(st.backend_phase, BackendPhase::Exited);
    assert!(st.alert.is_none(), "请求关闭后的正常停机不应弹异常提示");

    let mut st = state();
    st.apply_backend_exited(Ok(()));
    assert!(st.alert.is_some(), "未请求关闭却退出属于异常，应提示");
}

#[test]
fn close_request_enters_draining_and_keeps_window_open() {
    let mut app = DesktopApp::for_harness(state());
    assert!(!app.request_close());
    assert_eq!(app.state.backend_phase, BackendPhase::Draining);
    assert!(!app.request_close());
    app.state.apply_backend_exited(Ok(()));
    assert!(app.request_close());
}

#[test]
fn unreachable_after_three_seconds_without_sse() {
    let mut app = DesktopApp::for_harness(state());
    let base = Instant::now();
    app.state
        .apply_sse(SseNotice::Status(SseStatus::Reconnecting), base);
    assert!(!app.state.unreachable);
    app.process_timers(base + Duration::from_millis(2999));
    assert!(!app.state.unreachable);
    app.process_timers(base + Duration::from_secs(3));
    assert!(app.state.unreachable);
    app.state.apply_sse(
        SseNotice::Status(SseStatus::Live),
        base + Duration::from_secs(4),
    );
    assert!(!app.state.unreachable);
}

#[test]
fn degraded_poll_marks_status_dirty_every_five_seconds_when_not_live() {
    let mut app = DesktopApp::for_harness(state());
    app.state.invalidator.set_visible(true);
    let base = Instant::now();
    app.state
        .apply_sse(SseNotice::Status(SseStatus::Reconnecting), base);
    app.process_timers(base);
    assert_eq!(
        app.last_degraded_poll, None,
        "断联起点不立即轮询（已有初始取数）"
    );
    app.process_timers(base + Duration::from_secs(5));
    assert_eq!(app.last_degraded_poll, Some(base + Duration::from_secs(5)));
    app.process_timers(base + Duration::from_secs(9));
    assert_eq!(app.last_degraded_poll, Some(base + Duration::from_secs(5)));
    app.process_timers(base + Duration::from_secs(10));
    assert_eq!(app.last_degraded_poll, Some(base + Duration::from_secs(10)));
}

#[test]
fn visible_invalidation_fetches_only_status_prefixes() {
    let mut app = DesktopApp::for_harness(state());
    app.state.invalidator.set_visible(true);
    app.state.connection = ConnectionView::Live;
    let base = Instant::now();
    app.state.apply_sse(
        SseNotice::Event(GatewayEvent {
            event_type: "gateway-status".to_owned(),
            data: json!({}),
        }),
        base,
    );
    let gateway_before = app.state.gateway.generation();
    let runtime_before = app.state.runtime_control.generation();
    let app_info_before = app.state.app_info.generation();
    app.process_timers(base);
    assert!(app.state.gateway.is_loading());
    assert_eq!(app.state.gateway.generation(), gateway_before + 1);
    assert!(app.state.runtime_control.is_loading());
    assert_eq!(app.state.runtime_control.generation(), runtime_before + 1);
    assert_eq!(app.state.app_info.generation(), app_info_before);
    assert!(
        !app.pending
            .values()
            .any(|pending| matches!(pending, PendingRequest::ConfigLoad { .. })),
        "status 组事件不触发配置刷新"
    );
}

#[test]
fn refresh_current_view_refreshes_gateway_and_config() {
    let mut app = DesktopApp::for_harness(state());
    let gateway_before = app.state.gateway.generation();
    let config_generation = app.state.config.begin_refresh();
    app.refresh_current_view();
    assert_eq!(app.state.gateway.generation(), gateway_before + 1);
    assert!(app.pending.values().any(|pending| matches!(
        pending,
        PendingRequest::ConfigLoad { generation } if *generation == config_generation + 1
    )));
}

#[test]
fn save_kind_is_preserved_in_kernel_effect() {
    // 动作型 / 连续输入的保存请求类型在效果里可区分（日志与测试用）。
    let mut kernel = ConfigKernel::ready(AppConfig::default());
    assert!(kernel.edit_input(Duration::from_millis(0), |c| c.theme = "dark".to_owned()));
    match kernel.take_effect(Duration::from_millis(400)) {
        Some(ConfigEffect::SaveConfig(request)) => {
            assert_eq!(request.kind, SaveKind::Continuous)
        }
        other => panic!("expected save effect, got {other:?}"),
    }
}

#[test]
fn drain_timeout_sets_observable_flag_for_exit_failure_hint() {
    // U5：退出 / 停止服务后后端超时未退出 → 停止页给出可观测提示。
    let mut app = DesktopApp::for_harness(state());
    let base = Instant::now();
    app.state.backend_phase = BackendPhase::Draining;
    app.state.drain_started = Some(base);
    app.process_timers(base + DRAIN_TIMEOUT - Duration::from_millis(1));
    assert!(!app.state.drain_timed_out, "未到上限不提示");
    app.process_timers(base + DRAIN_TIMEOUT);
    assert!(app.state.drain_timed_out, "超过上限置超时提示标志");
}

#[test]
fn ui_frame_drain_timeout_triggers_without_update_ticks() {
    // 定时 / 转圈帧不跑 App::update：帧内幂等判定也必须能在超时后置位。
    let mut app = DesktopApp::for_harness(state());
    app.state.backend_phase = BackendPhase::Draining;
    app.check_drain_timeout(Duration::from_millis(10_000));
    assert!(!app.state.drain_timed_out);
    app.check_drain_timeout(
        Duration::from_millis(10_000) + DRAIN_TIMEOUT - Duration::from_millis(1),
    );
    assert!(!app.state.drain_timed_out);
    app.check_drain_timeout(Duration::from_millis(10_000) + DRAIN_TIMEOUT);
    assert!(app.state.drain_timed_out, "仅靠帧内判定也能触发超时提示");
}

#[test]
fn service_stopping_event_records_drain_start() {
    let mut st = state();
    let base = Instant::now();
    st.apply_sse(SseNotice::ServiceStopping, base);
    assert_eq!(st.backend_phase, BackendPhase::Draining);
    assert_eq!(st.drain_started, Some(base));
    assert!(!st.drain_timed_out);
}

#[test]
fn hidden_window_reclaims_caches_after_delay_and_marks_data_dirty() {
    let mut app = DesktopApp::for_harness(state());
    app.state.invalidator.set_visible(true);
    let base = Instant::now();
    app.ui_state.call_log_detail.bind_request("req-1");
    app.ui_state.call_log_detail.detail =
        Some(serde_json::from_value(json!({"request_body_text": "{}"})).unwrap());

    // 短暂不可见后恢复：不释放缓存。
    app.sync_unseen_reclaim(true, base);
    assert_eq!(app.unseen_since, Some(base));
    app.sync_unseen_reclaim(false, base + Duration::from_secs(10));
    assert!(app.unseen_since.is_none());
    assert!(!app.unseen_reclaimed);
    assert!(app.ui_state.call_log_detail.detail.is_some());

    // 持续不可见满阈值：释放详情缓存（保留绑定以便回来自动重取）并标脏。
    app.sync_unseen_reclaim(true, base);
    app.process_timers(base);
    app.sync_unseen_reclaim(true, base + UNSEEN_RECLAIM_DELAY - Duration::from_millis(1));
    assert!(
        app.ui_state.call_log_detail.detail.is_some(),
        "未到阈值不释放"
    );
    app.sync_unseen_reclaim(true, base + UNSEEN_RECLAIM_DELAY);
    assert!(app.unseen_reclaimed);
    assert!(app.ui_state.call_log_detail.detail.is_none());
    assert_eq!(
        app.ui_state.call_log_detail.bound_request_id.as_deref(),
        Some("req-1"),
        "隐藏回收保留绑定，恢复可见后按需重取"
    );
    assert!(app.state.invalidator.is_stale(&["callLogs"]));
    assert!(app.state.invalidator.is_stale(&["usage"]));

    // 同一隐藏周期只回收一次；恢复可见后状态复位。
    app.sync_unseen_reclaim(true, base + UNSEEN_RECLAIM_DELAY + Duration::from_secs(5));
    assert!(app.unseen_reclaimed);
    app.sync_unseen_reclaim(false, base + UNSEEN_RECLAIM_DELAY + Duration::from_secs(6));
    assert!(app.unseen_since.is_none());
    assert!(!app.unseen_reclaimed);
}
