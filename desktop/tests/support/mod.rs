//! 集成测试公用夹具：与生产同一套主题与内嵌字体（Inter + MiSans，中文用例
//! 必须加载），用 `for_harness` 同步注入状态（Harness 不调用 `App::update`）。

#![allow(dead_code)]

pub mod probe;

use std::sync::{Arc, Mutex};

use cpui_test::{Harness, Role, Setup};
use serde_json::{Value, json};
use wr_viewmodel::dto::{
    ApiKeyConfig, AppConfig, AppInfo, GatewayExternalEndpoint, GatewayProviderConfig,
    GatewayStatus, RuntimeControl,
};
use wrouter_desktop::app::{AppState, ConnectionView, DesktopApp};
use wrouter_desktop::client::error::ManagementError;
use wrouter_desktop::client::management::{ApiMethod, ManagementApi};
use wrouter_desktop::features::config::ConfigKernel;
use wrouter_desktop::ui::i18n::Lang;
use wrouter_desktop::ui::{fonts, theme};

/// 对齐现版 `quickstart.test.tsx` 的夹具配置。
pub fn sample_config() -> AppConfig {
    let provider_a = GatewayProviderConfig {
        id: Some("provider-1".to_owned()),
        name: Some("Provider A".to_owned()),
        models: Some(vec!["model-a".to_owned()]),
        model_context_window: Some(json!({"model-a": 512000})),
        model_input_types: Some(json!({"model-a": ["text", "image"]})),
        model_max_output_tokens: Some(json!({"model-a": 65536})),
        model_metadata: Some(json!({"model-a": {"outputTypes": ["text"]}})),
        model_prices: Some(json!({
            "model-a": {"currency": "CNY", "inputPerMillion": 1, "outputPerMillion": 2}
        })),
        ..Default::default()
    };
    let provider_b = GatewayProviderConfig {
        id: Some("provider-2".to_owned()),
        name: Some("Provider B".to_owned()),
        models: Some(vec!["model-b".to_owned()]),
        ..Default::default()
    };
    AppConfig {
        version: 2,
        preferred_provider: "alpha".to_owned(),
        theme: "system".to_owned(),
        api_keys: vec![ApiKeyConfig {
            id: Some("key-1".to_owned()),
            key: Some("sk-quickstart-secret".to_owned()),
            name: Some("ZCode".to_owned()),
            created_at: Some("2026-12-02T12:00:00.000Z".to_owned()),
            enabled: Some(true),
            ..Default::default()
        }],
        providers: vec![provider_a, provider_b],
        ..Default::default()
    }
}

/// 已就绪的应用状态：配置已加载、网关运行、SSE 实时。
pub fn ready_state(lang: Lang) -> AppState {
    let mut state = AppState::new("C:/logs".to_owned(), "C:/data".to_owned());
    state.lang = lang;
    state.config = ConfigKernel::ready(sample_config());
    set_gateway(&mut state, "http://127.0.0.1:3460", Vec::new());
    let generation = state.app_info.begin();
    state.app_info.apply(
        generation,
        Ok(AppInfo {
            name: "WRouter".to_owned(),
            version: "0.2.6".to_owned(),
            data_dir: "C:/data".to_owned(),
            config_dir: "C:/data/config".to_owned(),
            ..Default::default()
        }),
    );
    let generation = state.runtime_control.begin();
    state.runtime_control.apply(
        generation,
        Ok(RuntimeControl {
            ok: true,
            managed_by: "embedded".to_owned(),
            can_pause: true,
            can_exit: false,
            exit_action: "exitApp".to_owned(),
            gateway_state: "running".to_owned(),
            gateway_enabled: true,
            gateway_endpoint: "http://127.0.0.1:3460".to_owned(),
            gateway_bind_host: "127.0.0.1".to_owned(),
            management_endpoint: "http://127.0.0.1:3462".to_owned(),
            gateway_address_source: "config".to_owned(),
            ..Default::default()
        }),
    );
    state.connection = ConnectionView::Live;
    state
}

/// 覆盖网关槽（端点 / 外部网关列表）。
pub fn set_gateway(
    state: &mut AppState,
    endpoint: &str,
    external_endpoints: Vec<GatewayExternalEndpoint>,
) {
    let generation = state.gateway.begin();
    state.gateway.apply(
        generation,
        Ok(GatewayStatus {
            ok: true,
            name: "WRouter".to_owned(),
            version: "0.2.6".to_owned(),
            endpoint: endpoint.to_owned(),
            state: "running".to_owned(),
            gateway_enabled: true,
            external_endpoints,
            ..Default::default()
        }),
    );
}

/// 带记录型剪贴板的测试应用（写入成功并记录被复制文本）。
pub fn app_with_recorder(state: AppState) -> (DesktopApp, Arc<Mutex<Vec<String>>>) {
    let records = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = records.clone();
    let mut app = DesktopApp::for_harness(state);
    app.ui_state.set_clipboard(move |text| {
        sink.lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(text.to_owned());
        true
    });
    (app, records)
}

/// 带恒失败剪贴板的测试应用（U1）。
pub fn app_with_failing_copy(state: AppState) -> DesktopApp {
    let mut app = DesktopApp::for_harness(state);
    app.ui_state.set_clipboard(|_| false);
    app
}

/// 1280×820 亮色 Harness。
pub fn harness(app: DesktopApp) -> Harness<DesktopApp> {
    harness_sized(app, 1280.0, 820.0, false)
}

/// 指定尺寸与亮暗的 Harness。
pub fn harness_sized(app: DesktopApp, width: f32, height: f32, dark: bool) -> Harness<DesktopApp> {
    let (theme, _) = theme::theme(dark);
    Harness::with(
        Setup::new()
            .size(width, height)
            .theme(theme)
            .fonts(fonts::font_set()),
        app,
    )
}

/// 是否存在包含 `needle` 的文本标签。
pub fn has_label(h: &Harness<DesktopApp>, needle: &str) -> bool {
    h.all(Role::Label)
        .iter()
        .any(|element| element.name().is_some_and(|name| name.contains(needle)))
}

/// 全部文本标签内容（诊断用）。
pub fn labels(h: &Harness<DesktopApp>) -> Vec<String> {
    h.all(Role::Label)
        .iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .collect()
}

/// 是否存在指定名字的链接（侧栏导航项）。
pub fn has_link(h: &Harness<DesktopApp>, name: &str) -> bool {
    h.find(Role::Link, name).is_some()
}

/// 找标题包含 `title_needle` 的 Alert，返回其正文（accessible value）。
pub fn alert_value(h: &Harness<DesktopApp>, title_needle: &str) -> Option<String> {
    h.all(Role::Alert)
        .iter()
        .find(|element| {
            element
                .name()
                .is_some_and(|name| name.contains(title_needle))
        })
        .and_then(|element| element.node.value().map(str::to_owned))
}

/// 覆盖 runtimeControl 取数槽（测试夹具）。
pub fn set_runtime_control(state: &mut AppState, control: RuntimeControl) {
    let generation = state.runtime_control.begin();
    state.runtime_control.apply(generation, Ok(control));
}

type RpcHandler = Box<dyn Fn(ApiMethod, &[Value]) -> Result<Value, ManagementError> + Send + Sync>;

/// 同步执行的假管理面客户端（记录调用；按处理器返回回包，可指定失败）。
pub struct FakeClient {
    calls: Mutex<Vec<(ApiMethod, Vec<Value>)>>,
    handler: RpcHandler,
}

impl FakeClient {
    pub fn new(
        handler: impl Fn(ApiMethod, &[Value]) -> Result<Value, ManagementError> + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            calls: Mutex::new(Vec::new()),
            handler: Box::new(handler),
        })
    }

    pub fn calls(&self) -> Vec<(ApiMethod, Vec<Value>)> {
        self.calls
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn count(&self, method: ApiMethod) -> usize {
        self.methods()
            .into_iter()
            .filter(|item| *item == method)
            .count()
    }

    pub fn methods(&self) -> Vec<ApiMethod> {
        self.calls().into_iter().map(|(method, _)| method).collect()
    }

    pub fn args(&self, method: ApiMethod) -> Vec<Vec<Value>> {
        self.calls()
            .into_iter()
            .filter(|(item, _)| *item == method)
            .map(|(_, args)| args)
            .collect()
    }
}

impl ManagementApi for FakeClient {
    fn call(&self, method: ApiMethod, args: Vec<Value>) -> Result<Value, ManagementError> {
        self.calls
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push((method, args.clone()));
        (self.handler)(method, &args)
    }
}

/// 假后端的可变状态（配置保存、地址应用会更新它，供后续 getConfig 读回）。
pub struct FakeRpc {
    pub config: Value,
    pub control: Value,
    pub gateway: Value,
    pub info: Value,
    /// `getApiKeyQuotaUsage` 的回包（密钥 id → 条目）。
    pub quota_usage: Value,
    /// `getApiKeyLastUsed` 的回包（密钥 id → ISO 时间串）。
    pub last_used: Value,
    /// `detectProviderEndpoints` 的回包（测试可覆盖）。
    pub detect_report: Value,
    /// `fetchProviderModels` 的回包（P7）。
    pub models_fetch: Value,
    /// `checkProviderConnectivity` 的回包（P7）。
    pub connectivity_report: Value,
    /// `getProviderCredentialStats` 的回包（P7）。
    pub credential_stats: Value,
    /// `clearCredentialCooldown` 的回包；`None` = 按入参回显 `cleared: true`。
    pub clear_cooldown: Option<Value>,
    /// `testApiEndpoints` 的回包（P7）。
    pub speed_results: Value,
    /// `getCallLogs` 的回包（P8）。
    pub call_logs: Value,
    /// `getUsageStats` 的回包（P8）：按 period 覆盖，缺省回落 `usage_stats`。
    pub usage_stats_by_period: std::collections::BTreeMap<String, Value>,
    /// `getUsageStats` 的默认回包（P8）。
    pub usage_stats: Value,
    /// `getRequestLogDetail` 的回包（P9）：`None` 时返回 JSON `null`（无该记录）。
    pub request_log_detail: Option<Value>,
    /// `getRequestLogTrace` 的默认回包（P9）。
    pub request_log_trace: Value,
    /// `getRequestLogTrace` 按 offset 覆盖的回包（加载更多分页，P9）。
    pub request_log_trace_by_offset: std::collections::BTreeMap<i64, Value>,
}

impl FakeRpc {
    pub fn from_state(state: &AppState) -> Self {
        let config = state
            .config
            .saved()
            .map(|config| serde_json::to_value(config).unwrap_or_else(|_| json!({})))
            .unwrap_or_else(|| json!({}));
        let control = state
            .runtime_control
            .data()
            .map(|control| serde_json::to_value(control).unwrap_or_else(|_| json!({})))
            .unwrap_or_else(|| json!({}));
        let gateway = state
            .gateway
            .data()
            .map(|status| serde_json::to_value(status).unwrap_or_else(|_| json!({})))
            .unwrap_or_else(|| json!({}));
        let info = state
            .app_info
            .data()
            .map(|info| serde_json::to_value(info).unwrap_or_else(|_| json!({})))
            .unwrap_or_else(|| json!({}));
        Self {
            config,
            control,
            gateway,
            info,
            quota_usage: json!({}),
            last_used: json!({}),
            detect_report: json!({"results": []}),
            models_fetch: json!({"ok": true, "models": []}),
            connectivity_report: json!({"failed": [], "passed": [], "results": []}),
            credential_stats: json!({"providers": []}),
            clear_cooldown: None,
            speed_results: json!([]),
            call_logs: empty_call_log_page_json(),
            usage_stats_by_period: std::collections::BTreeMap::new(),
            usage_stats: empty_usage_snapshot_json("today"),
            request_log_detail: None,
            request_log_trace: json!({"items": [], "nextOffset": null, "total": 0}),
            request_log_trace_by_offset: std::collections::BTreeMap::new(),
        }
    }

    /// 默认管理面回包：读方法返回当前假状态，saveConfig / applyGatewayAddress
    /// 更新假状态并回显；未显式实现的方法按业务拒绝返回。
    pub fn handle(&mut self, method: ApiMethod, args: &[Value]) -> Result<Value, ManagementError> {
        match method {
            ApiMethod::GetConfig => Ok(self.config.clone()),
            ApiMethod::SaveConfig => {
                let next = args.first().cloned().unwrap_or_else(|| json!({}));
                self.config = next.clone();
                Ok(next)
            }
            ApiMethod::GetRuntimeControl => Ok(self.control.clone()),
            ApiMethod::GetGatewayStatus => Ok(self.gateway.clone()),
            ApiMethod::GetAppInfo => Ok(self.info.clone()),
            ApiMethod::SetGatewayEnabled => {
                let enabled = args.first().and_then(Value::as_bool).unwrap_or(false);
                self.control["gatewayEnabled"] = json!(enabled);
                self.control["gatewayState"] = json!(if enabled { "running" } else { "stopped" });
                Ok(json!({
                    "ok": true,
                    "enabled": enabled,
                    "state": if enabled { "running" } else { "stopped" },
                }))
            }
            ApiMethod::ApplyGatewayAddress => {
                let host = args
                    .first()
                    .and_then(|value| value.get("host"))
                    .and_then(Value::as_str)
                    .unwrap_or("127.0.0.1");
                let port = args
                    .first()
                    .and_then(|value| value.get("port"))
                    .and_then(Value::as_i64)
                    .unwrap_or(3460);
                self.config["HOST"] = json!(host);
                self.config["PORT"] = json!(port);
                self.config["gateway"]["host"] = json!(host);
                self.config["gateway"]["port"] = json!(port);
                self.control["gatewayBindHost"] = json!(host);
                self.control["gatewayEndpoint"] = json!(format!("http://127.0.0.1:{port}"));
                self.control["externalEndpoints"] = if host == "0.0.0.0" {
                    json!([{
                        "address": "192.168.1.10",
                        "interfaceName": "以太网",
                        "endpoint": format!("http://192.168.1.10:{port}"),
                    }])
                } else {
                    json!([])
                };
                self.gateway["endpoint"] = json!(format!("http://127.0.0.1:{port}"));
                self.gateway["externalEndpoints"] = self.control["externalEndpoints"].clone();
                Ok(json!({
                    "ok": true,
                    "state": "running",
                    "gatewayEndpoint": format!("http://127.0.0.1:{port}"),
                    "gatewayBindHost": host,
                    "externalEndpoints": self.control["externalEndpoints"],
                    "managementEndpoint": self.control["managementEndpoint"],
                    "gatewayAddressSource": "config",
                }))
            }
            ApiMethod::StopService => Ok(json!({
                "ok": true,
                "stopping": true,
                "restartHint": self.control["restartHint"].clone(),
            })),
            ApiMethod::ExportData => Ok(json!({
                "schema": "wrouter-export",
                "schemaVersion": 1,
                "config": self.config.clone(),
            })),
            ApiMethod::TestProxyPreset => Ok(json!({
                "ok": true,
                "proxy": "",
                "targets": [],
            })),
            ApiMethod::SaveApiKeys => {
                let keys = args.first().cloned().unwrap_or_else(|| json!([]));
                let first = keys
                    .as_array()
                    .and_then(|items| items.first())
                    .and_then(|item| item.get("key"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                self.config["APIKEYS"] = keys;
                self.config["APIKEY"] = json!(first);
                Ok(self.config.clone())
            }
            ApiMethod::GetApiKeyQuotaUsage => Ok(self.quota_usage.clone()),
            ApiMethod::GetApiKeyLastUsed => Ok(self.last_used.clone()),
            ApiMethod::DetectProviderEndpoints => Ok(self.detect_report.clone()),
            ApiMethod::FetchProviderModels => Ok(self.models_fetch.clone()),
            ApiMethod::CheckProviderConnectivity => Ok(self.connectivity_report.clone()),
            ApiMethod::GetProviderCredentialStats => Ok(self.credential_stats.clone()),
            ApiMethod::ClearCredentialCooldown => {
                if let Some(result) = self.clear_cooldown.clone() {
                    return Ok(result);
                }
                let call = args.first().cloned().unwrap_or_else(|| json!({}));
                Ok(json!({
                    "accountId": call.get("accountId").cloned().unwrap_or_else(|| json!("")),
                    "providerId": call.get("providerId").cloned().unwrap_or_else(|| json!("")),
                    "cleared": true,
                }))
            }
            ApiMethod::TestApiEndpoints => Ok(self.speed_results.clone()),
            ApiMethod::GetCallLogs => Ok(self.call_logs.clone()),
            ApiMethod::GetRequestLogDetail => {
                Ok(self.request_log_detail.clone().unwrap_or(Value::Null))
            }
            ApiMethod::GetRequestLogTrace => {
                let offset = args
                    .first()
                    .and_then(|value| value.get("offset"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                Ok(self
                    .request_log_trace_by_offset
                    .get(&offset)
                    .cloned()
                    .unwrap_or_else(|| self.request_log_trace.clone()))
            }
            ApiMethod::GetUsageStats => {
                let period = args.first().and_then(Value::as_str).unwrap_or("today");
                Ok(self
                    .usage_stats_by_period
                    .get(period)
                    .cloned()
                    .unwrap_or_else(|| self.usage_stats.clone()))
            }
        }
    }
}

/// 共享假后端状态与记录型客户端。
pub fn shared_rpc(state: &AppState) -> Arc<Mutex<FakeRpc>> {
    Arc::new(Mutex::new(FakeRpc::from_state(state)))
}

pub fn client_for(rpc: &Arc<Mutex<FakeRpc>>) -> Arc<FakeClient> {
    let shared = rpc.clone();
    FakeClient::new(move |method, args| {
        shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .handle(method, args)
    })
}

/// 带同步假客户端的设置页测试 Harness（1280×820 亮色）。
pub fn settings_harness(state: AppState, client: Arc<FakeClient>) -> Harness<DesktopApp> {
    harness(DesktopApp::for_harness_with_client(state, client))
}

/// 空调用日志页回包（`FakeRpc` 默认夹具）。
pub fn empty_call_log_page_json() -> Value {
    json!({
        "generatedAt": "2026-12-21T00:00:00Z",
        "items": [],
        "options": {"credentials": [], "models": []},
        "page": 1,
        "pageSize": 25,
        "statusCounts": {"all": 0, "canceled": 0, "completed": 0, "failed": 0, "pending": 0, "processing": 0},
        "total": 0,
        "totalRows": 0,
        "totalPages": 1,
        "windowSize": 2000
    })
}

/// 空用量快照回包（`FakeRpc` 默认夹具）。
pub fn empty_usage_snapshot_json(range: &str) -> Value {
    json!({
        "clientModels": [],
        "generatedAt": "2026-12-21T00:00:00Z",
        "modelSeries": [],
        "models": [],
        "providerModels": [],
        "range": range,
        "recentRequests": [],
        "series": [],
        "totals": {
            "avgDurationMs": 0.0,
            "cacheRatio": 0.0,
            "cacheTokens": 0,
            "cacheWriteTokens": 0,
            "costUsd": 0.0,
            "errorCount": 0,
            "inputTokens": 0,
            "outputTokens": 0,
            "requestCount": 0,
            "successRate": 0.0,
            "totalTokens": 0,
            "unpricedRequests": 0
        }
    })
}

/// 带同步假客户端的调用日志 / 使用统计页 Harness：导航到指定路由并渲染两帧。
pub fn data_page_harness(
    mut state: AppState,
    route: wrouter_desktop::features::shell::Route,
    rpc_setup: impl FnOnce(&mut FakeRpc),
    lang: Lang,
) -> Harness<DesktopApp> {
    state.lang = lang;
    let rpc = shared_rpc(&state);
    rpc_setup(&mut rpc.lock().unwrap_or_else(|poisoned| poisoned.into_inner()));
    let client = client_for(&rpc);
    let mut app = DesktopApp::for_harness_with_client(state, client);
    app.ui_state.navigate(route);
    let mut h = harness(app);
    h.frame();
    h.frame();
    h
}
