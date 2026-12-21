//! 供应商状态机单测（L2）：添加保存时机、按 id 键控（S4）、名称缓冲（S2）、
//! 端点编辑 / 设为默认 / 模型范围 / 协议检测与成功提示时机（S5）。

use std::time::Duration;

use serde_json::{Value, json};
use wr_viewmodel::config::normalize_config;
use wr_viewmodel::dto::config::AppConfig;
use wr_viewmodel::dto::providers::GatewayProviderConfig;

use super::*;
use crate::features::config::{ConfigEffect, SaveRequest};

fn config(providers: Value) -> AppConfig {
    normalize_config(
        serde_json::from_value(json!({
            "APIKEYS": [{"id": "k1", "key": "sk-test", "name": "K", "enabled": true}],
            "Providers": providers,
        }))
        .expect("测试配置可反序列化"),
    )
}

fn make_kernel(config: AppConfig) -> ConfigKernel {
    ConfigKernel::ready(config)
}

fn take_save(kernel: &mut ConfigKernel) -> SaveRequest {
    match kernel
        .take_effect(Duration::from_secs(1))
        .expect("应有待保存请求")
    {
        ConfigEffect::SaveConfig(request) => request,
    }
}

fn complete_save(kernel: &mut ConfigKernel) {
    let request = take_save(kernel);
    let saved = request.config.clone();
    assert!(
        kernel.apply_save_result(request.request_id, Ok(saved)),
        "在途保存回包应被接受"
    );
}

fn provider_of(kernel: &ConfigKernel, key: &str) -> GatewayProviderConfig {
    find_provider(kernel.draft().expect("草稿存在"), key)
        .cloned()
        .expect("供应商存在")
}

fn chat_provider(id: &str, name: &str) -> Value {
    json!({
        "id": id,
        "name": name,
        "type": "openai_chat_completions",
        "api_base_url": "https://host.test/v1",
        "models": ["m1", "m2"],
        "enabled": true,
        "accounts": [{"id": "a1", "api_key": "sk-account", "enabled": true}],
    })
}

fn detection(
    wire: &str,
    ok: bool,
    base_url: &str,
    url_mode: &str,
) -> GatewayProviderEndpointDetectionResult {
    GatewayProviderEndpointDetectionResult {
        wire: wire.to_owned(),
        ok,
        base_url: base_url.to_owned(),
        url_mode: Some(url_mode.to_owned()),
        message: Some(if ok {
            "ok".to_owned()
        } else {
            "failed".to_owned()
        }),
        ..Default::default()
    }
}

#[test]
fn add_provider_selects_only_after_save_success_and_blocks_reentry() {
    let mut kernel = make_kernel(config(json!([
        {"id": "p1", "name": "Alpha"},
        {"id": "p2", "name": "Beta"}
    ])));
    let mut state = ProvidersUiState::new();
    state.sync(&kernel, Lang::En);
    assert_eq!(state.selected_id.as_deref(), Some("p1"));

    assert!(state.add_provider(&mut kernel, Lang::En));
    assert_eq!(state.pending_created_id.as_deref(), Some("provider"));
    assert_eq!(kernel.draft().unwrap().providers.len(), 3);
    // 保存返回前不选中新条目，且拒绝第二次点击。
    assert_eq!(state.selected_id.as_deref(), Some("p1"));
    assert!(!state.add_provider(&mut kernel, Lang::En));
    assert_eq!(kernel.draft().unwrap().providers.len(), 3);
    let created = &kernel.draft().unwrap().providers[2];
    assert_eq!(created.name.as_deref(), Some("New provider 1"));
    assert_eq!(
        created.provider_type.as_deref(),
        Some("openai_chat_completions")
    );
    assert_eq!(created.api_base_url, None);

    complete_save(&mut kernel);
    assert_eq!(state.on_save_success(kernel.draft()), None);
    assert_eq!(state.selected_id.as_deref(), Some("provider"));
    state.sync(&kernel, Lang::En);
    assert_eq!(state.name_draft, "New provider 1");

    // 保存失败：回滚草稿、不选中、清理等待态。
    assert!(state.add_provider(&mut kernel, Lang::En));
    let request = take_save(&mut kernel);
    assert!(kernel.apply_save_result(request.request_id, Err("boom".to_owned())));
    state.on_save_failure();
    assert_eq!(kernel.draft().unwrap().providers.len(), 3);
    assert_eq!(state.selected_id.as_deref(), Some("provider"));
    assert!(state.pending_created_id.is_none());
}

#[test]
fn switching_provider_clears_endpoint_editing_and_detections() {
    let kernel = make_kernel(config(json!([
        chat_provider("p1", "Alpha"),
        chat_provider("p2", "Beta")
    ])));
    let mut state = ProvidersUiState::new();
    state.sync(&kernel, Lang::En);
    state.select("p1");
    state.sync(&kernel, Lang::En);
    state.start_endpoint_edit(
        "p1",
        EndpointTarget::Wire(Wire::OpenAiResponses),
        "https://r.test".to_owned(),
    );
    let request = state
        .start_detection(&kernel, "p1", None)
        .expect("载荷可生成")
        .expect("有请求");
    state.apply_detection_report(
        "p1",
        request.seq,
        EndpointTab::Chat,
        Ok(vec![detection(
            "openai_chat_completions",
            true,
            "https://host.test/v1",
            "base",
        )]),
    );
    assert!(state.editing_endpoint.is_some());
    assert_eq!(state.detections.len(), 1);
    assert!(state.detection_dialog_open);

    // 切换供应商：上一个供应商的编辑值与检测记录不残留（S4）。
    state.select("p2");
    assert!(state.editing_endpoint.is_none());
    assert!(state.detections.is_empty());
    assert!(!state.detection_dialog_open);
    assert!(!state.detecting);
    assert_eq!(state.endpoint_tab, EndpointTab::Chat);
    state.sync(&kernel, Lang::En);
    assert_eq!(state.selected_id.as_deref(), Some("p2"));
    assert_eq!(state.name_draft, "Beta");
}

#[test]
fn name_commit_validations_and_buffer_kept_on_refresh() {
    let mut kernel = make_kernel(config(json!([
        {"id": "p1", "name": "Alpha"},
        {"id": "p2", "name": "Beta"}
    ])));
    let mut state = ProvidersUiState::new();
    state.sync(&kernel, Lang::En);
    state.select("p1");
    state.sync(&kernel, Lang::En);

    // 重复名称 → 恢复原值并提示。
    state.name_draft = " beta ".to_owned();
    assert_eq!(
        state.commit_name(&mut kernel),
        Some(TextKey::ProviderNameAlreadyExists)
    );
    assert_eq!(state.name_draft, "Alpha");
    // 保留名 → 提示并恢复。
    state.name_draft = "WRouter".to_owned();
    assert_eq!(
        state.commit_name(&mut kernel),
        Some(TextKey::ThisProviderNameIsReserved)
    );
    assert_eq!(state.name_draft, "Alpha");
    // 空名 → 静默恢复。
    state.name_draft = "   ".to_owned();
    assert_eq!(state.commit_name(&mut kernel), None);
    assert_eq!(state.name_draft, "Alpha");
    // 合法名称 → trim 后落库。
    state.name_draft = "  Gamma  ".to_owned();
    assert_eq!(state.commit_name(&mut kernel), None);
    assert_eq!(state.name_draft, "Gamma");
    assert_eq!(provider_of(&kernel, "p1").name.as_deref(), Some("Gamma"));

    // S2：配置刷新回包不覆盖正在输入的名称缓冲。
    state.name_draft = "Typing".to_owned();
    kernel.apply_server_config(kernel.draft().unwrap().clone());
    state.sync(&kernel, Lang::En);
    assert_eq!(state.name_draft, "Typing");
}

#[test]
fn endpoint_edit_flows_and_decision_scope_creation() {
    let mut kernel = make_kernel(config(json!([{
        "id": "p1",
        "name": "Alpha",
        "type": "openai_chat_completions",
        "api_base_url": "https://host.test/v1",
        "models": ["m1"],
        "accounts": [{"id": "a1", "api_key": "sk-account", "enabled": true}],
        "endpoints": {
            "gemini_generate_content": {"api_base_url": "https://g.test/v1beta", "urlMode": "base"}
        }
    }])));
    let mut state = ProvidersUiState::new();
    state.sync(&kernel, Lang::En);
    state.select("p1");
    state.sync(&kernel, Lang::En);

    // 默认端点：提交后归一化保存（根地址去尾斜杠）。
    state.start_endpoint_edit(
        "p1",
        EndpointTarget::Default,
        " https://new.test/v1/ ".to_owned(),
    );
    assert_eq!(state.commit_endpoint_edit(&mut kernel), None);
    assert!(state.editing_endpoint.is_none());
    assert_eq!(
        provider_of(&kernel, "p1").api_base_url.as_deref(),
        Some("https://new.test/v1")
    );

    // 默认端点与附加端点都允许清空。
    state.start_endpoint_edit("p1", EndpointTarget::Default, String::new());
    assert_eq!(state.commit_endpoint_edit(&mut kernel), None);
    assert_eq!(provider_of(&kernel, "p1").api_base_url.as_deref(), Some(""));

    state.start_endpoint_edit(
        "p1",
        EndpointTarget::Wire(Wire::GeminiGenerateContent),
        String::new(),
    );
    assert_eq!(state.commit_endpoint_edit(&mut kernel), None);
    assert!(endpoint_map(&provider_of(&kernel, "p1")).is_empty());

    // 新聊天端点：Base 归一化并落 urlMode=base。
    state.start_endpoint_edit(
        "p1",
        EndpointTarget::Wire(Wire::OpenAiResponses),
        " https://r.test/v1/ ".to_owned(),
    );
    assert_eq!(state.commit_endpoint_edit(&mut kernel), None);
    let map = endpoint_map(&provider_of(&kernel, "p1"));
    assert_eq!(
        map.get("openai_responses"),
        Some(&json!({"api_base_url": "https://r.test/v1", "urlMode": "base"}))
    );

    // 新决策端点：先弹模型范围（默认全部模型，可直接保存）。
    state.start_endpoint_edit(
        "p1",
        EndpointTarget::Wire(Wire::OpenAiDecisions),
        "https://d.test/decisions".to_owned(),
    );
    assert_eq!(state.commit_endpoint_edit(&mut kernel), None);
    let scope = state.model_scope.clone().expect("模型范围弹窗打开");
    assert!(scope.all_models);
    assert!(scope.require_selection);
    assert_eq!(
        scope.new_api_base_url.as_deref(),
        Some("https://d.test/decisions")
    );
    assert_eq!(state.apply_model_scope(&mut kernel), None);
    assert!(state.model_scope.is_none());
    let map = endpoint_map(&provider_of(&kernel, "p1"));
    assert_eq!(
        map.get("openai_decisions"),
        Some(&json!({"api_base_url": "https://d.test/decisions", "urlMode": "base"}))
    );
    assert!(
        !map["openai_decisions"]
            .as_object()
            .unwrap()
            .contains_key("models")
    );
}

#[test]
fn endpoint_edit_invalid_full_path_keeps_editing() {
    let mut kernel = make_kernel(config(json!([{
        "id": "p1",
        "name": "Interactions",
        "type": "gemini_interactions",
        "api_base_url": "https://host.test/v1/interactions?x=1",
        "urlMode": "full",
        "models": ["m1"],
        "accounts": [{"id": "a1", "api_key": "sk-account", "enabled": true}],
        "endpoints": {
            "gemini_interactions": {"api_base_url": "https://old.test/v1/interactions?x=1", "urlMode": "full"}
        }
    }])));
    let mut state = ProvidersUiState::new();
    state.sync(&kernel, Lang::En);
    state.select("p1");
    state.sync(&kernel, Lang::En);
    state.start_endpoint_edit(
        "p1",
        EndpointTarget::Wire(Wire::GeminiInteractions),
        "https://host.test/v1/other?x=1".to_owned(),
    );
    assert_eq!(
        state.commit_endpoint_edit(&mut kernel),
        Some(TextKey::GeminiInteractionsFullURLMustEndWithInteractions)
    );
    assert!(state.editing_endpoint.is_some(), "非法输入保持编辑态");
    let map = endpoint_map(&provider_of(&kernel, "p1"));
    assert_eq!(
        map.get("gemini_interactions")
            .and_then(|endpoint| endpoint.get("api_base_url")),
        Some(&json!("https://old.test/v1/interactions?x=1"))
    );
}

#[test]
fn url_mode_toggle_gemini_and_interactions() {
    let mut kernel = make_kernel(config(json!([{
        "id": "p1",
        "name": "Gemini",
        "type": "gemini_generate_content",
        "api_base_url": "https://g.test/v1beta",
        "models": ["m1"],
        "endpoints": {
            "gemini_interactions": {"api_base_url": "https://g.test/v1beta", "urlMode": "base"}
        }
    }])));
    let mut state = ProvidersUiState::new();
    state.sync(&kernel, Lang::En);
    state.select("p1");
    state.sync(&kernel, Lang::En);

    // Gemini GenerateContent 强制 Base，切换 Full 被拒且不写入。
    assert_eq!(
        state.toggle_endpoint_mode(
            &mut kernel,
            "p1",
            Wire::GeminiGenerateContent,
            true,
            ProviderUrlMode::Full
        ),
        Some(TextKey::GeminiGenerateContentEndpointsOnlySupportBaseURLMode)
    );
    assert_eq!(provider_of(&kernel, "p1").url_mode, None);

    // Interactions Base → Full 自动补 /interactions。
    assert_eq!(
        state.toggle_endpoint_mode(
            &mut kernel,
            "p1",
            Wire::GeminiInteractions,
            false,
            ProviderUrlMode::Full
        ),
        None
    );
    let map = endpoint_map(&provider_of(&kernel, "p1"));
    assert_eq!(
        map.get("gemini_interactions"),
        Some(&json!({"api_base_url": "https://g.test/v1beta/interactions", "urlMode": "full"}))
    );
}

#[test]
fn default_endpoint_confirmation_flow() {
    let mut kernel = make_kernel(config(json!([{
        "id": "p1",
        "name": "Alpha",
        "type": "openai_chat_completions",
        "api_base_url": "https://old.test/v1",
        "models": ["m1"],
        "endpoints": {
            "gemini_generate_content": {"api_base_url": "https://g.test/v1beta", "models": ["m1"], "urlMode": "base"}
        }
    }])));
    let mut state = ProvidersUiState::new();
    state.sync(&kernel, Lang::En);
    state.select("p1");
    state.sync(&kernel, Lang::En);

    assert_eq!(
        state.request_default_endpoint(&mut kernel, "p1", Wire::GeminiGenerateContent),
        None
    );
    let confirm = state.default_confirm.clone().expect("白名单端点需二次确认");
    assert_eq!(confirm.model_count, 1);
    assert!(
        kernel.take_effect(Duration::from_secs(1)).is_none(),
        "确认前不落库"
    );

    assert_eq!(state.confirm_default(&mut kernel), None);
    let provider = provider_of(&kernel, "p1");
    assert_eq!(
        provider.provider_type.as_deref(),
        Some("gemini_generate_content")
    );
    assert_eq!(provider.protocol.as_deref(), Some("gemini"));
    assert_eq!(
        provider.api_base_url.as_deref(),
        Some("https://g.test/v1beta")
    );
    assert_eq!(
        endpoint_map(&provider).get("openai_chat_completions"),
        Some(&json!({"api_base_url": "https://old.test/v1", "urlMode": "base"}))
    );
    assert!(state.default_confirm.is_none());
}

#[test]
fn model_scope_conflict_and_all_models_confirmation() {
    let mut kernel = make_kernel(config(json!([{
        "id": "p1",
        "name": "Alpha",
        "type": "openai_chat_completions",
        "api_base_url": "https://host.test/v1",
        "models": ["m1", "m2"],
        "modelWires": {"m1": "gemini_generate_content", "m2": "gemini_generate_content"},
        "endpoints": {
            "gemini_generate_content": {"api_base_url": "https://g.test/v1beta", "models": ["m1", "m2"], "urlMode": "base"},
            "openai_decisions": {"api_base_url": "https://d.test/decisions", "models": ["m1"], "urlMode": "base"}
        }
    }])));
    let mut state = ProvidersUiState::new();
    state.sync(&kernel, Lang::En);
    state.select("p1");
    state.sync(&kernel, Lang::En);

    let provider = provider_of(&kernel, "p1");
    state.open_model_scope("p1", Wire::GeminiGenerateContent, &provider);
    state.toggle_scope_model("m1", false);
    let scope = state.model_scope.clone().unwrap();
    assert_eq!(ProvidersUiState::scope_conflict_count(&provider, &scope), 1);
    assert_eq!(state.apply_model_scope(&mut kernel), None);
    let provider = provider_of(&kernel, "p1");
    assert_eq!(
        endpoint_models(&provider, Wire::GeminiGenerateContent),
        Some(vec!["m2".to_owned()])
    );
    assert_eq!(
        provider.model_wires,
        Some(json!({"m2": "gemini_generate_content"}))
    );
    assert!(state.model_scope.is_none());

    // 决策端点：勾选「全部模型」先出二次确认，再确认保存（摘掉 models 键）。
    state.open_model_scope("p1", Wire::OpenAiDecisions, &provider);
    state.toggle_scope_all(true);
    let scope = state.model_scope.clone().unwrap();
    assert!(scope.confirm_all);
    assert!(!scope.all_models);
    assert_eq!(state.confirm_scope_all(&mut kernel), None);
    let provider = provider_of(&kernel, "p1");
    assert_eq!(endpoint_models(&provider, Wire::OpenAiDecisions), None);
    assert!(state.model_scope.is_none());
}

#[test]
fn detection_gating_and_stale_results_are_dropped() {
    // 无密钥 → 提示。
    let kernel = make_kernel(config(json!([{
        "id": "p1",
        "name": "NoKey",
        "type": "openai_chat_completions",
        "api_base_url": "https://host.test/v1",
        "models": ["m1"]
    }])));
    let mut state = ProvidersUiState::new();
    state.sync(&kernel, Lang::En);
    state.select("p1");
    state.sync(&kernel, Lang::En);
    assert_eq!(
        state.start_detection(&kernel, "p1", None),
        Err(TextKey::AddAtLeastOneAPIKeyBeforeDetectingProtocols)
    );

    // 主端点为空 → 提示。
    let kernel = make_kernel(config(json!([{
        "id": "p1",
        "name": "NoUrl",
        "type": "openai_chat_completions",
        "api_base_url": "",
        "models": ["m1"],
        "accounts": [{"id": "a1", "api_key": "sk-account", "enabled": true}]
    }])));
    let mut state = ProvidersUiState::new();
    state.sync(&kernel, Lang::En);
    state.select("p1");
    state.sync(&kernel, Lang::En);
    assert_eq!(
        state.start_detection(&kernel, "p1", None),
        Err(TextKey::FillInTheDefaultEndpointAddressBeforeDetectingProtocols)
    );

    // 无模型 → 提示。
    let kernel = make_kernel(config(json!([{
        "id": "p1",
        "name": "NoModel",
        "type": "openai_chat_completions",
        "api_base_url": "https://host.test/v1",
        "models": [],
        "accounts": [{"id": "a1", "api_key": "sk-account", "enabled": true}]
    }])));
    let mut state = ProvidersUiState::new();
    state.sync(&kernel, Lang::En);
    state.select("p1");
    state.sync(&kernel, Lang::En);
    assert_eq!(
        state.start_detection(&kernel, "p1", None),
        Err(TextKey::AddAtLeastOneModelBeforeDetectingProtocols)
    );

    // 决策端点无探针模型 → 提示。
    let kernel = make_kernel(config(json!([{
        "id": "p1",
        "name": "Decision",
        "type": "openai_chat_completions",
        "api_base_url": "https://host.test/v1",
        "models": [],
        "accounts": [{"id": "a1", "api_key": "sk-account", "enabled": true}],
        "endpoints": {"openai_decisions": {"api_base_url": "https://d.test/decisions", "models": [], "urlMode": "base"}}
    }])));
    let mut state = ProvidersUiState::new();
    state.sync(&kernel, Lang::En);
    state.select("p1");
    state.sync(&kernel, Lang::En);
    state.endpoint_tab = EndpointTab::Decision;
    assert_eq!(
        state.start_detection(&kernel, "p1", None),
        Err(TextKey::NoProbeModelAvailableForDecisionEndpoint)
    );

    // 正常聊天检测：回包落地；过期 generation 与切 Tab 后的回包丢弃。
    let kernel = make_kernel(config(json!([chat_provider("p1", "Alpha")])));
    let mut state = ProvidersUiState::new();
    state.sync(&kernel, Lang::En);
    state.select("p1");
    state.sync(&kernel, Lang::En);
    let request = state.start_detection(&kernel, "p1", None).unwrap().unwrap();
    assert_eq!(request.tab, EndpointTab::Chat);
    assert!(state.detecting);
    let payload = &request.payload;
    assert_eq!(payload["kind"], json!("chat"));
    assert_eq!(payload["apiKey"], json!("sk-account"));
    assert_eq!(payload["baseUrl"], json!("https://host.test/v1"));
    assert_eq!(payload["urlMode"], json!("base"));
    state.apply_detection_report(
        "p1",
        request.seq,
        EndpointTab::Chat,
        Ok(vec![detection(
            "openai_chat_completions",
            true,
            "https://host.test/v1",
            "base",
        )]),
    );
    assert!(!state.detecting);
    assert_eq!(state.detections.len(), 1);
    assert!(state.detection_dialog_open);

    // 过期 seq 的迟到回包不重新打开弹窗。
    state.detection_dialog_open = false;
    state.apply_detection_report(
        "p1",
        request.seq - 1,
        EndpointTab::Chat,
        Ok(vec![detection(
            "openai_responses",
            true,
            "https://host.test/v1",
            "base",
        )]),
    );
    assert!(!state.detection_dialog_open);
    assert_eq!(state.detections.len(), 1);

    // 检测在途切 Tab：回包丢弃。
    let request = state.start_detection(&kernel, "p1", None).unwrap().unwrap();
    state.change_endpoint_tab(EndpointTab::Decision);
    assert!(!state.detecting);
    state.apply_detection_report(
        "p1",
        request.seq,
        EndpointTab::Chat,
        Ok(vec![detection(
            "openai_chat_completions",
            true,
            "https://host.test/v1",
            "base",
        )]),
    );
    assert!(!state.detection_dialog_open);
    assert_eq!(state.detections.len(), 1);
}

#[test]
fn apply_detection_rules_and_success_toast_after_save() {
    let mut kernel = make_kernel(config(json!([{
        "id": "p1",
        "name": "Alpha",
        "type": "openai_chat_completions",
        "api_base_url": "https://old.test/v1",
        "models": ["m1"],
        "accounts": [{"id": "a1", "api_key": "sk-account", "enabled": true}],
        "endpoints": {
            "gemini_interactions": {"api_base_url": "https://g.test/v1/interactions?x=1", "urlMode": "full"},
            "openai_decisions": {"api_base_url": "https://d.test/decisions", "models": ["m1"], "urlMode": "base"}
        }
    }])));
    let mut state = ProvidersUiState::new();
    state.sync(&kernel, Lang::En);
    state.select("p1");
    state.sync(&kernel, Lang::En);

    // 默认端点模式不一致 → 提示。
    state.detections = vec![detection(
        "openai_chat_completions",
        true,
        "https://new.test/v1/chat/completions",
        "full",
    )];
    assert_eq!(
        state.apply_detection(&mut kernel, 0),
        Some(TextKey::DetectionResultURLModeDoesNotMatchTheEndpoint)
    );
    // 决策端点未配置 → 提示。
    state.detections = vec![detection(
        "systemone",
        true,
        "https://s.test/systemone",
        "base",
    )];
    assert_eq!(
        state.apply_detection(&mut kernel, 0),
        Some(TextKey::DecisionDetectionOnlyUpdatesConfiguredEndpoints)
    );
    // 已配置附加端点模式不一致 → 提示。
    state.detections = vec![detection(
        "gemini_interactions",
        true,
        "https://g.test/v1/interactions",
        "base",
    )];
    assert_eq!(
        state.apply_detection(&mut kernel, 0),
        Some(TextKey::DetectionResultURLModeDoesNotMatchTheEndpoint)
    );

    // 默认端点应用成功：提示挂起到保存回包之后（S5）。
    state.detections = vec![detection(
        "openai_chat_completions",
        true,
        "https://new.test/v1",
        "base",
    )];
    state.detection_dialog_open = true;
    assert_eq!(state.apply_detection(&mut kernel, 0), None);
    assert!(!state.detection_dialog_open);
    assert_eq!(state.pending_toast, Some(TextKey::EndpointAppliedAndSaved));
    assert_eq!(
        provider_of(&kernel, "p1").api_base_url.as_deref(),
        Some("https://new.test/v1")
    );
    // 保存未返回前不提前消费提示。
    assert_eq!(state.pending_toast, Some(TextKey::EndpointAppliedAndSaved));
    complete_save(&mut kernel);
    assert_eq!(
        state.on_save_success(kernel.draft()),
        Some(TextKey::EndpointAppliedAndSaved)
    );
    assert_eq!(state.pending_toast, None);

    // 决策端点应用成功保留 models / urlMode。
    state.sync(&kernel, Lang::En);
    state.detections = vec![detection(
        "openai_decisions",
        true,
        "https://decision.test/decisions",
        "base",
    )];
    assert_eq!(state.apply_detection(&mut kernel, 0), None);
    let map = endpoint_map(&provider_of(&kernel, "p1"));
    assert_eq!(
        map.get("openai_decisions"),
        Some(
            &json!({"api_base_url": "https://decision.test/decisions", "models": ["m1"], "urlMode": "base"})
        )
    );
}

#[test]
fn rows_cache_filters_and_recomputes_on_change() {
    let mut kernel = make_kernel(config(json!([
        {"id": "p1", "name": "Alpha", "models": ["gpt-4o"]},
        {"id": "p2", "name": "Beta", "models": ["claude-3"]}
    ])));
    let mut state = ProvidersUiState::new();
    state.sync(&kernel, Lang::En);
    assert_eq!(state.rows().len(), 2);
    assert_eq!(state.rows()[0].name, "Alpha");

    // 输入变化后下一帧 sync 重新过滤。
    state.query = "gpt".to_owned();
    state.sync(&kernel, Lang::En);
    assert_eq!(state.rows().len(), 1);
    assert_eq!(state.rows()[0].key, "p1");
    state.query.clear();
    state.sync(&kernel, Lang::En);
    assert_eq!(state.rows().len(), 2);

    // 配置修订号变化后刷新摘要。
    kernel.edit_action(|config| {
        crate::features::providers::model::set_provider_name(config, "p2", "Gamma");
    });
    state.sync(&kernel, Lang::En);
    assert_eq!(state.rows()[1].name, "Gamma");
}
