//! 集成测试公用夹具：与生产同一套主题与内嵌字体（Inter + MiSans，中文用例
//! 必须加载），用 `for_harness` 同步注入状态（Harness 不调用 `App::update`）。

#![allow(dead_code)]

use std::sync::{Arc, Mutex};

use cpui_test::{Harness, Role, Setup};
use serde_json::json;
use wr_viewmodel::dto::{
    ApiKeyConfig, AppConfig, AppInfo, GatewayNetworkEndpoint, GatewayProviderConfig, GatewayStatus,
    RuntimeControl,
};
use wrouter_desktop::app::{AppState, ConnectionView, DesktopApp};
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
            gateway_state: "running".to_owned(),
            gateway_enabled: true,
            gateway_endpoint: "http://127.0.0.1:3460".to_owned(),
            ..Default::default()
        }),
    );
    state.connection = ConnectionView::Live;
    state
}

/// 覆盖网关槽（端点 / 局域网列表）。
pub fn set_gateway(
    state: &mut AppState,
    endpoint: &str,
    network_endpoints: Vec<GatewayNetworkEndpoint>,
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
            network_endpoints,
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
