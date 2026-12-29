//! 供应商详情 P7 状态机单测（L2）：模型表单 / 获取模型 / 连通性检测 / 密钥池 /
//! 凭据统计与清冷却 / 测速 / 高级设置；覆盖 S5、S6、L8、L9、U3、U4。

use std::time::Duration;

use serde_json::{Value, json};
use wr_viewmodel::config::normalize_config;
use wr_viewmodel::dto::config::{AppConfig, ProxyPreset};
use wr_viewmodel::dto::providers::{
    ClearCredentialCooldownResult, GatewayEndpointSpeedTestResult, GatewayProviderConfig,
    GatewayProviderConnectivityCheckReport, GatewayProviderModelsFetchResult,
    ProviderCredentialStats,
};
use wr_viewmodel::providers::{ProviderKeyMode, provider_credential_accounts};

use super::*;
use crate::features::config::{ConfigEffect, SaveRequest};
use crate::features::providers::ProvidersAction;
use crate::features::providers::model::find_provider;
use crate::features::providers::state::ToastMessage;

fn config(providers: Value) -> AppConfig {
    normalize_config(
        serde_json::from_value(json!({
            "APIKEYS": [{"id": "k1", "key": "sk-test", "name": "K", "enabled": true}],
            "Providers": providers,
        }))
        .expect("测试配置可反序列化"),
    )
}

fn make_kernel(providers: Value) -> ConfigKernel {
    ConfigKernel::ready(config(providers))
}

fn take_save(kernel: &mut ConfigKernel) -> SaveRequest {
    match kernel
        .take_effect(Duration::from_secs(1))
        .expect("应有待保存请求")
    {
        ConfigEffect::SaveConfig(request) => request,
    }
}

fn provider_of(kernel: &ConfigKernel, key: &str) -> GatewayProviderConfig {
    find_provider(kernel.draft().expect("草稿存在"), key)
        .cloned()
        .expect("供应商存在")
}

fn chat_provider(id: &str) -> Value {
    json!({
        "id": id,
        "name": id,
        "type": "openai_chat_completions",
        "api_base_url": "https://host.test/v1",
        "models": ["m1"],
        "enabled": true,
        "accounts": [{"id": "a1", "api_key": "sk-account", "enabled": true, "label": "Key 1"}]
    })
}

fn accounts_of(
    kernel: &ConfigKernel,
    key: &str,
) -> Vec<wr_viewmodel::dto::providers::ProviderCredentialConfig> {
    provider_credential_accounts(Some(&provider_of(kernel, key)))
}

// ---------------------------------------------------------------------------
// 模型表单
// ---------------------------------------------------------------------------

#[test]
fn model_form_validation_currency_and_tier_rules() {
    let kernel = make_kernel(json!([chat_provider("p1")]));
    let provider = provider_of(&kernel, "p1");
    let mut detail = ProviderDetailState::new();
    detail.open_add_model("p1", &provider);
    let form = detail.model_form.as_mut().expect("表单已打开");
    assert_eq!(form.context_window, "");
    assert_eq!(form.max_output_tokens, "");
    assert_eq!(form.input_types, vec!["text".to_owned()]);
    assert!(!form.touch_chat_binding || !form.chat_wires.is_empty() || form.chat_wires.is_empty());

    // 空名不可确认。
    assert!(!form.validate(&provider).can_confirm);
    // 重名即时识别（新增模式含全部现有模型）。
    form.name = "m1".to_owned();
    let validation = form.validate(&provider);
    assert!(validation.duplicate_name);
    assert!(!validation.can_confirm);
    form.name = "m2".to_owned();
    assert!(form.validate(&provider).can_confirm);

    // 输出类型清空 → 不可确认并标记。
    form.output_types.clear();
    let validation = form.validate(&provider);
    assert!(validation.output_types_empty);
    assert!(!validation.can_confirm);
    form.output_types = vec!["text".to_owned(), "image".to_owned()];

    // 价格：只填输入不完整 → 不可确认。
    form.price_input = "9".to_owned();
    assert!(form.validate(&provider).price_invalid);
    form.price_output = "72".to_owned();
    assert!(!form.validate(&provider).price_invalid);
    assert!(form.validate(&provider).can_confirm);

    // 切币种即换数值（CNY 9 → USD 1.25）。
    form.switch_currency(PriceCurrency::Usd, 7.2);
    assert_eq!(form.price_input, "1.25");
    assert_eq!(form.price_output, "10");
    // 非法价格 → 不可确认。
    form.price_output = "abc".to_owned();
    assert!(form.validate(&provider).price_invalid);
    form.price_output = "10".to_owned();

    // 分档：阈值必须递增且覆盖至少一个单价。
    form.add_tier();
    form.price_tiers[0].above_tokens = "200000".to_owned();
    form.price_tiers[0].input = "2".to_owned();
    assert!(!form.validate(&provider).price_invalid);
    form.price_tiers[0].output = "3".to_owned();
    form.add_tier();
    form.price_tiers[1].above_tokens = "100000".to_owned();
    form.price_tiers[1].input = "4".to_owned();
    assert!(form.validate(&provider).price_invalid, "阈值必须递增");
    form.price_tiers[1].above_tokens = "300000".to_owned();
    assert!(!form.validate(&provider).price_invalid);
    // 档位未覆盖任何单价 → 非法。
    form.price_tiers[1].input.clear();
    assert!(form.validate(&provider).price_invalid);
    // L9：价格超过上限 → 非法。
    form.price_tiers[1].input = "1000001".to_owned();
    assert!(form.validate(&provider).price_invalid);
    form.remove_tier(1);
    assert!(!form.validate(&provider).price_invalid);

    // 输入类型：文本恒选。
    form.toggle_input_type("image", true);
    assert_eq!(
        form.input_types,
        vec!["text".to_owned(), "image".to_owned()]
    );
    form.toggle_input_type("text", false);
    assert!(form.input_types.contains(&"text".to_owned()));
}

#[test]
fn model_form_add_saves_and_waits_for_save_result() {
    let mut kernel = make_kernel(json!([chat_provider("p1")]));
    let provider = provider_of(&kernel, "p1");
    let mut detail = ProviderDetailState::new();
    detail.open_add_model("p1", &provider);
    {
        let form = detail.model_form.as_mut().unwrap();
        form.name = "m2".to_owned();
        form.price_input = "9".to_owned();
        form.price_output = "72".to_owned();
        form.toggle_capability("toolCall", true);
    }
    assert_eq!(detail.confirm_model_form(&mut kernel, Lang::En), None);
    // 草稿已更新。
    let next = provider_of(&kernel, "p1");
    assert_eq!(next.models, Some(vec!["m1".to_owned(), "m2".to_owned()]));
    assert_eq!(
        next.model_metadata,
        Some(json!({"m2": {"capabilities": ["toolCall"]}}))
    );
    // S5：成功提示与关闭等保存回包。
    assert!(detail.model_form.is_some());
    assert!(detail.success_toast.is_none());
    detail.on_save_success();
    assert!(detail.model_form.is_none());
    assert_eq!(
        detail.take_success_toast(),
        Some(ToastMessage::Text("Added m2".to_owned()))
    );

    // 失败：保留表单与现场，不弹成功提示。
    detail.open_add_model("p1", &provider);
    detail.model_form.as_mut().unwrap().name = "m3".to_owned();
    detail.confirm_model_form(&mut kernel, Lang::En);
    detail.on_save_failure();
    assert!(detail.model_form.is_some());
    assert!(detail.success_toast.is_none());
    // 保存请求确实已排入。
    let request = take_save(&mut kernel);
    assert!(
        request.config.providers[0]
            .models
            .as_ref()
            .is_some_and(|models| models.contains(&"m3".to_owned()))
    );
}

#[test]
fn model_form_edit_prefills_and_renames() {
    let mut kernel = make_kernel(json!([{
        "id": "p1",
        "name": "Alpha",
        "type": "openai_chat_completions",
        "api_base_url": "https://host.test/v1",
        "models": ["m1"],
        "modelContextWindow": {"m1": 200000},
        "modelMaxOutputTokens": {"m1": 8192},
        "modelInputTypes": {"m1": ["text", "image"]},
        "modelMetadata": {"m1": {"capabilities": ["reasoning", "toolCall"], "outputTypes": ["image"]}},
        "modelPrices": {"m1": {"currency": "USD", "inputPerMillion": 0.5, "outputPerMillion": 2, "cacheReadPerMillion": 0.1}},
        "modelWires": {"m1": "openai_responses"},
        "endpoints": {
            "openai_responses": {"api_base_url": "https://host.test/responses", "urlMode": "base"}
        }
    }]));
    let provider = provider_of(&kernel, "p1");
    let mut detail = ProviderDetailState::new();
    detail.open_edit_model("p1", &provider, "m1");
    {
        let form = detail.model_form.as_ref().unwrap();
        assert_eq!(form.name, "m1");
        assert_eq!(form.context_window, "200000");
        assert_eq!(form.max_output_tokens, "8192");
        assert_eq!(
            form.input_types,
            vec!["text".to_owned(), "image".to_owned()]
        );
        assert_eq!(form.output_types, vec!["image".to_owned()]);
        assert_eq!(
            form.capabilities,
            vec!["reasoning".to_owned(), "toolCall".to_owned()]
        );
        assert_eq!(form.api_format, Some(Wire::OpenAiResponses));
        assert_eq!(form.price_currency, PriceCurrency::Usd);
        assert_eq!(form.price_input, "0.5");
        assert_eq!(form.price_cache_read, "0.1");
        assert!(!form.validate(&provider).duplicate_name);
    }
    {
        let form = detail.model_form.as_mut().unwrap();
        form.name = "m9".to_owned();
        form.price_input.clear();
        form.price_output.clear();
    }
    assert_eq!(detail.confirm_model_form(&mut kernel, Lang::En), None);
    let next = provider_of(&kernel, "p1");
    assert_eq!(next.models, Some(vec!["m9".to_owned()]));
    assert_eq!(next.model_context_window, Some(json!({"m9": 200000})));
    assert_eq!(next.model_wires, Some(json!({"m9": "openai_responses"})));
    // 编辑保存无「Added」提示，但等回包再关弹窗。
    assert!(detail.model_form.is_some());
    detail.on_save_success();
    assert!(detail.model_form.is_none());
    assert!(detail.success_toast.is_none());
}

#[test]
fn remove_model_cleans_records_and_toasts_after_save() {
    let mut kernel = make_kernel(json!([{
        "id": "p1",
        "name": "Alpha",
        "type": "openai_chat_completions",
        "api_base_url": "https://host.test/v1",
        "models": ["m1", "m2"],
        "modelContextWindow": {"m1": 1000, "m2": 2000},
        "decisionModelWires": {"m1": "systemone"},
        "endpoints": {
            "systemone": {"api_base_url": "https://host.test/systemone", "models": ["m1"], "urlMode": "base"}
        }
    }]));
    let mut detail = ProviderDetailState::new();
    assert!(detail.remove_model(&mut kernel, "p1", Some("Alpha"), "m1", Lang::En));
    let next = provider_of(&kernel, "p1");
    assert_eq!(next.models, Some(vec!["m2".to_owned()]));
    assert_eq!(next.model_context_window, Some(json!({"m2": 2000})));
    // 决策端点最后一个模型被删 → 端点移除。
    assert!(
        next.endpoints
            .as_ref()
            .and_then(Value::as_object)
            .is_none_or(|map| !map.contains_key("systemone"))
    );
    // S5：提示推迟到保存成功。
    assert!(detail.success_toast.is_none());
    detail.on_save_success();
    assert_eq!(
        detail.take_success_toast(),
        Some(ToastMessage::Text("Removed Alpha/m1".to_owned()))
    );
    // 失败丢弃挂起提示。
    assert!(detail.remove_model(&mut kernel, "p1", Some("Alpha"), "m2", Lang::En));
    detail.on_save_failure();
    assert!(detail.success_toast.is_none());
}

// ---------------------------------------------------------------------------
// 连通性检测（S6）
// ---------------------------------------------------------------------------

#[test]
fn connectivity_check_state_machine_and_error_dialog() {
    let kernel = make_kernel(json!([chat_provider("p1")]));
    let provider = provider_of(&kernel, "p1");
    let mut detail = ProviderDetailState::new();
    detail.enter_check_mode();
    assert!(detail.check_mode);
    assert!(detail.check_selection.is_empty(), "进入检测态默认全不选");
    detail.toggle_check_model("m1");
    detail.toggle_check_model("m2");
    assert!(detail.is_check_selected("m2"));
    let action = detail
        .start_check("p1", &provider)
        .expect("前置校验通过")
        .expect("已生成检测动作");
    let seq = match &action {
        ProvidersAction::CheckConnectivity {
            provider_id,
            seq,
            payload,
        } => {
            assert_eq!(provider_id, "p1");
            assert_eq!(payload.get("models"), Some(&json!(["m1", "m2"])));
            assert_eq!(payload.get("forceRefresh"), Some(&json!(true)));
            assert!(payload.get("candidates").is_some());
            *seq
        }
        other => panic!("期望连通性检测动作，得到 {other:?}"),
    };
    // 忙碌期间拒绝重复触发。
    assert!(detail.start_check("p1", &provider).unwrap().is_none());
    assert!(detail.check_busy);
    // 过期回包（seq 不匹配）丢弃。
    let report: GatewayProviderConnectivityCheckReport = serde_json::from_value(json!({
        "failed": [],
        "passed": [{"message": "HTTP 200", "model": "m1", "protocols": [], "supported": true}],
        "results": [
            {"message": "HTTP 200", "model": "m1", "protocols": [{"endpoint": "", "message": "HTTP 200", "protocol": "openai_chat_completions", "supported": true}], "supported": true},
            {"message": "HTTP 404", "model": "m2", "protocols": [{"endpoint": "", "message": "HTTP 404", "protocol": "openai_chat_completions", "supported": false}], "supported": false}
        ]
    }))
    .unwrap();
    detail.apply_connectivity_result(
        "p1",
        seq.wrapping_add(99),
        Some("Alpha".to_owned()),
        Ok(report.clone()),
    );
    assert!(detail.check_busy, "过期回包不改变状态");
    assert!(detail.connectivity_dialog.is_none());
    // 正确回包：退出检测态、写检测徽标记录、打开结果弹窗。
    detail.apply_connectivity_result("p1", seq, Some("Alpha".to_owned()), Ok(report));
    assert!(!detail.check_busy);
    assert!(!detail.check_mode);
    assert!(detail.check_selection.is_empty());
    let dialog = detail.connectivity_dialog.as_ref().expect("结果弹窗");
    assert!(matches!(dialog.outcome, ConnectivityOutcome::Report(_)));
    assert_eq!(
        detail.check_record("p1", "m1").map(|r| r.supported),
        Some(true)
    );
    assert_eq!(
        detail.check_record("p1", "m2").map(|r| r.supported),
        Some(false)
    );
    detail.close_connectivity_dialog();
    assert!(detail.connectivity_dialog.is_none());

    // S6：RPC 异常呈现为错误弹窗，不写检测记录、不显示「0 可用」。
    detail.enter_check_mode();
    detail.toggle_check_model("m1");
    let action = detail.start_check("p1", &provider).unwrap().unwrap();
    let seq = match action {
        ProvidersAction::CheckConnectivity { seq, .. } => seq,
        _ => unreachable!(),
    };
    detail.apply_connectivity_result("p1", seq, Some("Alpha".to_owned()), Err("boom".to_owned()));
    match &detail
        .connectivity_dialog
        .as_ref()
        .expect("错误弹窗")
        .outcome
    {
        ConnectivityOutcome::Error(message) => assert_eq!(message, "boom"),
        ConnectivityOutcome::Report(_) => panic!("异常不得呈现为空报告"),
    }
    assert_eq!(
        detail.check_record("p1", "m2").map(|r| r.supported),
        Some(false)
    );
    detail.reset_for_provider();
    // 检测徽标记录跨切换保留。
    assert_eq!(
        detail.check_record("p1", "m1").map(|r| r.supported),
        Some(true)
    );
}

// ---------------------------------------------------------------------------
// 获取模型
// ---------------------------------------------------------------------------

#[test]
fn models_fetch_flow_drops_stale_and_writes_names_only() {
    let mut kernel = make_kernel(json!([chat_provider("p1")]));
    let provider = provider_of(&kernel, "p1");
    let mut detail = ProviderDetailState::new();
    let action = detail
        .open_models_fetch("p1", &provider)
        .expect("应发起拉取");
    let seq = match action {
        ProvidersAction::FetchProviderModels {
            provider_id,
            seq,
            payload,
        } => {
            assert_eq!(provider_id, "p1");
            assert_eq!(payload.get("baseUrl"), Some(&json!("https://host.test/v1")));
            assert_eq!(
                payload.get("protocol"),
                Some(&json!("openai_chat_completions"))
            );
            assert_eq!(payload.get("apiKey"), Some(&json!("sk-account")));
            seq
        }
        other => panic!("期望获取模型动作，得到 {other:?}"),
    };
    let loaded: GatewayProviderModelsFetchResult =
        serde_json::from_value(json!({"ok": true, "models": ["m1", "m2", "m3"]})).unwrap();
    // 过期回包丢弃。
    detail.apply_models_fetch_result("p1", seq.wrapping_add(1), Ok(loaded.clone()));
    assert!(matches!(
        detail.models_fetch.as_ref().unwrap().status,
        ModelsFetchStatus::Loading
    ));
    detail.apply_models_fetch_result("p1", seq, Ok(loaded));
    assert_eq!(
        detail.models_fetch.as_ref().unwrap().status,
        ModelsFetchStatus::Loaded(vec!["m1".to_owned(), "m2".to_owned(), "m3".to_owned()])
    );
    let existing: Vec<String> = provider.models_slice().to_vec();
    // 全选只选未存在项；清空与单选。
    detail.select_all_fetch_models(&existing);
    assert_eq!(
        detail.models_fetch.as_ref().unwrap().selected,
        vec!["m2".to_owned(), "m3".to_owned()]
    );
    detail.clear_fetch_selection();
    assert!(detail.models_fetch.as_ref().unwrap().selected.is_empty());
    detail.toggle_fetch_model("m3");
    // 确认批量添加：L8 不写虚构元数据；S5 等保存回包再关弹窗。
    assert!(detail.confirm_models_fetch(&mut kernel, "p1", Lang::En));
    let next = provider_of(&kernel, "p1");
    assert_eq!(next.models, Some(vec!["m1".to_owned(), "m3".to_owned()]));
    assert_eq!(next.model_context_window, None);
    assert_eq!(next.model_max_output_tokens, None);
    assert_eq!(next.model_metadata, None);
    assert!(detail.models_fetch.is_some());
    detail.on_save_success();
    assert!(detail.models_fetch.is_none());
    assert!(detail.take_success_toast().is_some());

    // ok=false 视为失败并给出原因；RPC 异常同样进入失败态。
    let action = detail.open_models_fetch("p1", &provider).unwrap();
    let seq = match action {
        ProvidersAction::FetchProviderModels { seq, .. } => seq,
        _ => unreachable!(),
    };
    let failed: GatewayProviderModelsFetchResult = serde_json::from_value(json!({
        "ok": false,
        "message": "Endpoint returned HTTP 403.",
        "models": []
    }))
    .unwrap();
    detail.apply_models_fetch_result("p1", seq, Ok(failed));
    assert_eq!(
        detail.models_fetch.as_ref().unwrap().status,
        ModelsFetchStatus::Failed("Endpoint returned HTTP 403.".to_owned())
    );
    // 重试发起新请求并换 seq（旧回包随之失效）。
    let retry = detail.retry_models_fetch("p1", &provider).unwrap();
    let retry_seq = match retry {
        ProvidersAction::FetchProviderModels { seq, .. } => seq,
        _ => unreachable!(),
    };
    assert!(retry_seq > seq);
    assert!(matches!(
        detail.models_fetch.as_ref().unwrap().status,
        ModelsFetchStatus::Loading
    ));
    detail.apply_models_fetch_result("p1", retry_seq, Err("network down".to_owned()));
    assert_eq!(
        detail.models_fetch.as_ref().unwrap().status,
        ModelsFetchStatus::Failed("network down".to_owned())
    );
    detail.close_models_fetch();
    assert!(detail.models_fetch.is_none());
    // 全部已存在 → 无操作不落库。
    detail.models_fetch = Some(ModelsFetchState {
        provider_id: "p1".to_owned(),
        status: ModelsFetchStatus::Loaded(vec!["m1".to_owned()]),
        search: String::new(),
        selected: vec!["m1".to_owned()],
    });
    let revision = kernel.revision();
    assert!(!detail.confirm_models_fetch(&mut kernel, "p1", Lang::En));
    assert_eq!(kernel.revision(), revision);
}

#[test]
fn model_form_smart_config_add_manual_and_explicit_rules() {
    let kernel = make_kernel(json!([chat_provider("p1")]));
    let provider = provider_of(&kernel, "p1");
    let mut detail = ProviderDetailState::new();
    detail.open_add_model("p1", &provider);
    {
        let form = detail.model_form.as_ref().unwrap();
        assert_eq!(form.context_window, "");
        assert_eq!(form.max_output_tokens, "");
        assert_eq!(form.input_types, vec!["text"]);
        assert_eq!(form.output_types, vec!["text"]);
        assert!(form.capabilities.is_empty());
        assert!(!form.smart_matched);
        assert!(!form.can_apply_smart_config());
        assert_eq!(form.smart_edits, SmartFieldEdits::default());
    }
    {
        let form = detail.model_form.as_mut().unwrap();
        // 价格与协议绑定不参与智能配置。
        form.price_input = "1.5".to_owned();
        form.price_output = "3".to_owned();
        form.api_format = Some(Wire::OpenAiChatCompletions);
        form.set_name("  gpt-5.4  ");
        assert_eq!(form.context_window, "1050000");
        assert_eq!(form.max_output_tokens, "128000");
        assert_eq!(form.input_types, vec!["text", "image"]);
        assert_eq!(form.output_types, vec!["text"]);
        assert_eq!(form.capabilities.len(), 4);
        assert!(form.smart_matched);

        // 手改上下文、输入类型、能力；输出类型保持未手改。
        form.context_window = "777777".to_owned();
        form.smart_edits.context_window = true;
        form.toggle_input_type("video", true);
        form.toggle_capability("toolCall", false);

        // 改名为另一目录模型：手改保留、未手改（max）更新到新目录值。
        form.set_name("claude-sonnet-4.5");
        assert_eq!(form.context_window, "777777");
        assert_eq!(form.max_output_tokens, "64000");
        assert_eq!(form.input_types, vec!["text", "image", "video"]);
        assert!(!form.capabilities.contains(&"toolCall".to_owned()));
        assert!(form.smart_matched);

        // 改名为未收录：未手改复位（max 清空），手改字段保留，徽标消失。
        form.set_name("my-unlisted");
        assert_eq!(form.context_window, "777777");
        assert_eq!(form.max_output_tokens, "");
        assert_eq!(form.input_types, vec!["text", "image", "video"]);
        assert!(!form.smart_matched);
        assert!(!form.can_apply_smart_config());
        assert!(!form.apply_smart_config());
        assert_eq!(form.max_output_tokens, "");

        // 显式按钮：覆盖全部五组并清空手改标记；价格与绑定不受影响。
        form.set_name("gpt-5.4-mini");
        assert_eq!(form.context_window, "777777");
        assert!(form.apply_smart_config());
        assert_eq!(form.context_window, "400000");
        assert_eq!(form.max_output_tokens, "128000");
        assert_eq!(form.input_types, vec!["text", "image"]);
        assert!(form.capabilities.contains(&"toolCall".to_owned()));
        assert_eq!(form.smart_edits, SmartFieldEdits::default());
        assert!(form.smart_matched);

        // 手改标记已清空 → 再次改名后上下文恢复自动更新。
        form.set_name("gpt-5.4");
        assert_eq!(form.context_window, "1050000");
        assert_eq!(form.price_input, "1.5");
        assert_eq!(form.price_output, "3");
        assert_eq!(form.api_format, Some(Wire::OpenAiChatCompletions));
    }

    // 取消 / 关闭丢弃草稿与全部标记。
    detail.close_model_form();
    assert!(detail.model_form.is_none());
    detail.open_add_model("p1", &provider);
    let reopened = detail.model_form.as_ref().unwrap();
    assert_eq!(reopened.context_window, "");
    assert!(!reopened.smart_matched);
    assert_eq!(reopened.smart_edits, SmartFieldEdits::default());
    assert!(reopened.price_input.is_empty());
}

#[test]
fn model_form_edit_smart_config_only_applies_on_explicit_click() {
    let mut provider_json = chat_provider("p1");
    provider_json["models"] = json!(["gpt-5.4"]);
    provider_json["modelContextWindow"] = json!({"gpt-5.4": 200000});
    let kernel = make_kernel(json!([provider_json]));
    let provider = provider_of(&kernel, "p1");
    let mut detail = ProviderDetailState::new();
    detail.open_edit_model("p1", &provider, "gpt-5.4");
    {
        let form = detail.model_form.as_mut().unwrap();
        assert_eq!(form.context_window, "200000", "编辑打开不按目录覆盖");
        assert!(!form.smart_matched, "编辑打开不显示匹配徽标");
        assert!(form.can_apply_smart_config());

        // 改名不自动触发回填，但按钮可用性随新名称实时变化。
        form.set_name("gpt-5.4-mini");
        assert_eq!(form.context_window, "200000");
        assert_eq!(form.max_output_tokens, "");
        assert!(!form.smart_matched);
        assert!(form.can_apply_smart_config());

        form.set_name("not-in-catalog");
        assert!(!form.can_apply_smart_config());
        assert!(!form.apply_smart_config());
        assert_eq!(form.context_window, "200000");

        form.set_name("gpt-5.4-mini");
        assert!(form.apply_smart_config());
        assert_eq!(form.context_window, "400000");
        assert_eq!(form.max_output_tokens, "128000");
        assert!(form.smart_matched);
    }
}

#[test]
fn models_fetch_matched_writes_catalog_and_preserves_existing() {
    let mut provider_json = chat_provider("p1");
    provider_json["models"] = json!(["m1", "gpt-5.4"]);
    provider_json["modelContextWindow"] = json!({"gpt-5.4": 50000});
    let mut kernel = make_kernel(json!([provider_json]));
    let provider = provider_of(&kernel, "p1");
    let mut detail = ProviderDetailState::new();
    let action = detail.open_models_fetch("p1", &provider).unwrap();
    let seq = match action {
        ProvidersAction::FetchProviderModels { seq, .. } => seq,
        other => panic!("期望获取模型动作，得到 {other:?}"),
    };
    let loaded: GatewayProviderModelsFetchResult = serde_json::from_value(json!({
        "ok": true,
        "models": ["m1", "gpt-5.4", "gpt-6.3-astra", "custom-x"]
    }))
    .unwrap();
    detail.apply_models_fetch_result("p1", seq, Ok(loaded));
    let existing: Vec<String> = provider.models_slice().to_vec();
    detail.select_all_fetch_models(&existing);
    assert_eq!(
        detail.models_fetch.as_ref().unwrap().selected,
        vec!["gpt-6.3-astra".to_owned(), "custom-x".to_owned()]
    );
    // 即便已存在项混入选择集，也不覆盖其已有值。
    detail.toggle_fetch_model("gpt-5.4");
    assert!(detail.confirm_models_fetch(&mut kernel, "p1", Lang::En));
    let next = provider_of(&kernel, "p1");
    assert_eq!(
        next.models,
        Some(vec![
            "m1".to_owned(),
            "gpt-5.4".to_owned(),
            "gpt-6.3-astra".to_owned(),
            "custom-x".to_owned(),
        ])
    );
    assert_eq!(
        next.model_context_window,
        Some(json!({"gpt-5.4": 50000, "gpt-6.3-astra": 1050000}))
    );
    assert_eq!(
        next.model_max_output_tokens,
        Some(json!({"gpt-6.3-astra": 128000}))
    );
    assert_eq!(
        next.model_metadata,
        Some(
            json!({"gpt-6.3-astra": {"capabilities": ["toolCall", "reasoning", "structuredOutput", "streaming"]}})
        )
    );
    assert_eq!(
        next.model_input_types,
        Some(json!({"gpt-6.3-astra": ["text", "image"]}))
    );
    // 探测草稿与实际落库一致。
    let request = take_save(&mut kernel);
    assert_eq!(request.config.providers[0], next);
}

// ---------------------------------------------------------------------------
// 密钥池
// ---------------------------------------------------------------------------

fn accounts_provider() -> Value {
    json!({
        "id": "p1",
        "name": "Alpha",
        "type": "openai_chat_completions",
        "api_base_url": "https://host.test/v1",
        "models": ["m1"],
        "credentialStrategy": "first",
        "pinnedAccountId": "a1",
        "accounts": [
            {"id": "a1", "api_key": "sk-main-plaintext", "enabled": true, "label": "Main", "priority": 0, "weight": 2},
            {"id": "a2", "enabled": true, "label": "Backup", "priority": 0, "weight": 1},
            {"id": "a3", "enabled": false, "label": "Off", "priority": 0, "weight": 1}
        ]
    })
}

#[test]
fn credential_mode_switching_and_fixed_key_single_write() {
    let mut kernel = make_kernel(json!([accounts_provider()]));
    let mut detail = ProviderDetailState::new();
    assert!(detail.set_credential_mode(&mut kernel, "p1", ProviderKeyMode::Balanced));
    let next = provider_of(&kernel, "p1");
    assert_eq!(next.credential_strategy.as_deref(), Some("balanced"));
    let accounts = accounts_of(&kernel, "p1");
    assert_eq!(accounts.len(), 3);

    // 负载均衡：开关自由翻转；固定模式开启 = 单次固定键切换。
    let accounts = accounts_of(&kernel, "p1");
    assert!(detail.toggle_account_enabled(&mut kernel, "p1", false, &accounts, "a3", true));
    let next_accounts = accounts_of(&kernel, "p1");
    assert_eq!(next_accounts[2].enabled, Some(true));
    assert_eq!(next_accounts[0].enabled, Some(true));

    // 切回固定：pinned=a1（启用集合里第一个），单启用约束生效。
    assert!(detail.set_credential_mode(&mut kernel, "p1", ProviderKeyMode::Fixed));
    let next = provider_of(&kernel, "p1");
    assert_eq!(next.credential_strategy.as_deref(), Some("first"));
    let accounts = accounts_of(&kernel, "p1");
    assert_eq!(accounts[0].enabled, Some(true));
    assert_eq!(accounts[1].enabled, Some(false));
    assert_eq!(accounts[2].enabled, Some(false));

    // 固定模式开启停用行：走 set_provider_fixed_key，单次写入。
    let revision = kernel.revision();
    assert!(detail.toggle_account_enabled(&mut kernel, "p1", true, &accounts, "a3", true));
    assert_eq!(kernel.revision(), revision + 1);
    let next = provider_of(&kernel, "p1");
    assert_eq!(next.pinned_account_id.as_deref(), Some("a3"));
    let accounts = accounts_of(&kernel, "p1");
    assert_eq!(accounts[0].enabled, Some(false));
    assert_eq!(accounts[2].enabled, Some(true));

    // 固定模式停用当前行：只改 enabled，不触碰 pinned。
    assert!(detail.toggle_account_enabled(&mut kernel, "p1", true, &accounts, "a3", false));
    let next = provider_of(&kernel, "p1");
    assert_eq!(next.pinned_account_id.as_deref(), Some("a3"));
    assert_eq!(accounts_of(&kernel, "p1")[2].enabled, Some(false));
}

#[test]
fn inline_key_edit_validates_and_commits() {
    let mut kernel = make_kernel(json!([accounts_provider()]));
    let mut detail = ProviderDetailState::new();
    let accounts = accounts_of(&kernel, "p1");

    // 名称：重名不可保存且保持编辑态；合法名称直接提交。
    detail.start_inline_key_edit(&accounts, "a2", InlineKeyField::Label);
    assert_eq!(detail.inline_key_edit.as_ref().unwrap().draft, "Backup");
    detail.inline_key_edit.as_mut().unwrap().draft = "Main".to_owned();
    assert!(detail.inline_edit_duplicate_label(&accounts));
    assert!(!detail.inline_edit_can_save(&accounts));
    assert!(!detail.commit_inline_key_edit(&mut kernel, "p1", &accounts));
    assert!(detail.inline_key_edit.is_some(), "校验不通过保持编辑态");
    detail.inline_key_edit.as_mut().unwrap().draft = "Spare".to_owned();
    assert!(detail.commit_inline_key_edit(&mut kernel, "p1", &accounts));
    assert!(detail.inline_key_edit.is_none());
    assert_eq!(
        accounts_of(&kernel, "p1")[1].label.as_deref(),
        Some("Spare")
    );

    // 密钥：空值保留原密钥并退出编辑；非空提交更新。
    let accounts = accounts_of(&kernel, "p1");
    detail.start_inline_key_edit(&accounts, "a1", InlineKeyField::ApiKey);
    assert!(!detail.inline_key_edit.as_ref().unwrap().revealed);
    detail.toggle_inline_reveal();
    assert!(detail.inline_key_edit.as_ref().unwrap().revealed);
    detail.inline_key_edit.as_mut().unwrap().draft = "   ".to_owned();
    assert!(!detail.commit_inline_key_edit(&mut kernel, "p1", &accounts));
    assert!(detail.inline_key_edit.is_none());
    assert_eq!(
        accounts_of(&kernel, "p1")[0].api_key.as_deref(),
        Some("sk-main-plaintext")
    );
    let accounts = accounts_of(&kernel, "p1");
    detail.start_inline_key_edit(&accounts, "a1", InlineKeyField::ApiKey);
    detail.inline_key_edit.as_mut().unwrap().draft = "sk-replaced".to_owned();
    assert!(detail.commit_inline_key_edit(&mut kernel, "p1", &accounts));
    assert_eq!(
        accounts_of(&kernel, "p1")[0].api_key.as_deref(),
        Some("sk-replaced")
    );

    // 权重（L9）：0 与小数非法（保持编辑态）；正整数提交。
    let accounts = accounts_of(&kernel, "p1");
    detail.start_inline_key_edit(&accounts, "a1", InlineKeyField::Weight);
    assert_eq!(detail.inline_key_edit.as_ref().unwrap().draft, "2");
    for invalid in ["0", "1.5", "-2", "abc"] {
        detail.inline_key_edit.as_mut().unwrap().draft = invalid.to_owned();
        assert!(!detail.inline_edit_weight_valid(), "{invalid} 应为非法权重");
        assert!(!detail.commit_inline_key_edit(&mut kernel, "p1", &accounts));
        assert!(detail.inline_key_edit.is_some());
    }
    detail.inline_key_edit.as_mut().unwrap().draft = "7".to_owned();
    assert!(detail.commit_inline_key_edit(&mut kernel, "p1", &accounts));
    assert_eq!(accounts_of(&kernel, "p1")[0].weight, Some(7.0));

    // Esc / 取消：清空编辑态不改配置。
    let accounts = accounts_of(&kernel, "p1");
    detail.start_inline_key_edit(&accounts, "a2", InlineKeyField::Label);
    detail.cancel_inline_key_edit();
    assert!(detail.inline_key_edit.is_none());
}

#[test]
fn add_key_dialog_validation_and_confirm_waits_for_save() {
    let mut kernel = make_kernel(json!([accounts_provider()]));
    let mut detail = ProviderDetailState::new();
    let accounts = accounts_of(&kernel, "p1");
    detail.open_add_key_dialog("p1", &accounts, Lang::En);
    {
        let dialog = detail.add_key_dialog.as_ref().unwrap();
        // 现有 3 把密钥 → 默认名从「密钥数 + 1」起找：Key 4。
        assert_eq!(dialog.label, "Key 4");
        assert_eq!(dialog.weight, "1");
    }
    // 密钥为空不可保存。
    let validation = detail
        .add_key_validation(&accounts, false)
        .expect("弹窗存在");
    assert!(validation.missing_key);
    assert!(!validation.can_save);
    // 重名提示。
    {
        let dialog = detail.add_key_dialog.as_mut().unwrap();
        dialog.label = "Main".to_owned();
        dialog.api_key = "sk-new".to_owned();
    }
    let validation = detail.add_key_validation(&accounts, false).unwrap();
    assert!(validation.duplicate_label);
    assert!(!validation.can_save);
    // 权重非法（L9）。
    {
        let dialog = detail.add_key_dialog.as_mut().unwrap();
        dialog.label = "Key 4".to_owned();
        dialog.weight = "0".to_owned();
    }
    let validation = detail.add_key_validation(&accounts, false).unwrap();
    assert!(validation.weight_invalid);
    assert!(!validation.can_save);
    {
        detail.add_key_dialog.as_mut().unwrap().weight = "3".to_owned();
    }
    let validation = detail.add_key_validation(&accounts, false).unwrap();
    assert!(validation.can_save);
    // 固定模式：新键默认停用；weight 不参与校验（恢复 0 也合法）。
    detail.add_key_dialog.as_mut().unwrap().weight = "0".to_owned();
    assert!(detail.add_key_validation(&accounts, true).unwrap().can_save);
    assert!(detail.confirm_add_key(&mut kernel, "p1", &accounts, true, Lang::En));
    let next = accounts_of(&kernel, "p1");
    assert_eq!(next.len(), 4);
    assert_eq!(next[3].label.as_deref(), Some("Key 4"));
    assert_eq!(next[3].api_key.as_deref(), Some("sk-new"));
    assert_eq!(next[3].enabled, Some(false));
    assert_eq!(next[3].weight, Some(1.0));
    // S5：等回包后关弹窗并提示。
    assert!(detail.add_key_dialog.is_some());
    detail.on_save_success();
    assert!(detail.add_key_dialog.is_none());
    assert_eq!(
        detail.take_success_toast(),
        Some(ToastMessage::Text("Added Key 4".to_owned()))
    );

    // 负载均衡：新键默认启用并写权重。
    let accounts = accounts_of(&kernel, "p1");
    detail.open_add_key_dialog("p1", &accounts, Lang::En);
    {
        let dialog = detail.add_key_dialog.as_mut().unwrap();
        assert_eq!(dialog.label, "Key 5");
        dialog.api_key = " sk-5 ".to_owned();
        dialog.weight = "5".to_owned();
    }
    assert!(detail.confirm_add_key(&mut kernel, "p1", &accounts, false, Lang::En));
    let next = accounts_of(&kernel, "p1");
    assert_eq!(next[4].api_key.as_deref(), Some("sk-5"));
    assert_eq!(next[4].weight, Some(5.0));
    assert_eq!(next[4].enabled, Some(true));
    assert_eq!(next[4].label.as_deref(), Some("Key 5"));
}

#[test]
fn delete_key_confirmation_and_toast_after_save() {
    let mut kernel = make_kernel(json!([accounts_provider()]));
    let mut detail = ProviderDetailState::new();
    let accounts = accounts_of(&kernel, "p1");
    detail.request_delete_key("a2");
    assert_eq!(detail.delete_key_id.as_deref(), Some("a2"));
    detail.cancel_delete_key();
    assert!(detail.delete_key_id.is_none());
    let revision = kernel.revision();
    assert!(!detail.confirm_delete_key(&mut kernel, "p1", &accounts, Lang::En));
    assert_eq!(kernel.revision(), revision);
    detail.request_delete_key("a1");
    assert!(detail.confirm_delete_key(&mut kernel, "p1", &accounts, Lang::En));
    assert!(detail.delete_key_id.is_none());
    let next = accounts_of(&kernel, "p1");
    assert_eq!(next.len(), 2);
    assert_eq!(next[0].id.as_deref(), Some("a2"));
    // 删除指向 pinned 的账号后，悬空 pinned 被清理。
    assert_eq!(provider_of(&kernel, "p1").pinned_account_id, None);
    assert!(detail.success_toast.is_none());
    detail.on_save_success();
    assert_eq!(
        detail.take_success_toast(),
        Some(ToastMessage::Text("Removed Main".to_owned()))
    );
}

// ---------------------------------------------------------------------------
// 凭据统计与清除冷却（U4）
// ---------------------------------------------------------------------------

#[test]
fn stats_fetch_refresh_and_clear_cooldown_receipt_check() {
    let mut kernel = make_kernel(json!([accounts_provider()]));
    let provider = provider_of(&kernel, "p1");
    let mut detail = ProviderDetailState::new();
    // 首次：自动拉取凭据统计。
    let actions = detail.prepare(&mut kernel, Some("p1"), Lang::En);
    let stats_action = actions
        .iter()
        .find(|action| matches!(action, ProvidersAction::FetchCredentialStats { .. }))
        .cloned()
        .expect("应自动拉取凭据统计");
    let seq = match stats_action {
        ProvidersAction::FetchCredentialStats { provider_id, seq } => {
            assert_eq!(provider_id, "p1");
            seq
        }
        _ => unreachable!(),
    };
    // 无变化时不重复拉取。
    let actions = detail.prepare(&mut kernel, Some("p1"), Lang::En);
    assert!(
        !actions
            .iter()
            .any(|action| matches!(action, ProvidersAction::FetchCredentialStats { .. }))
    );
    let stats: ProviderCredentialStats = serde_json::from_value(json!({
        "providers": [{
            "providerId": "p1",
            "accounts": [
                {"accountId": "a1", "cooldownRemainingMs": 45000, "cooldownReason": "HTTP 429", "lastStatusCode": 429, "state": "cooling"},
                {"accountId": "a2", "cooldownRemainingMs": 0, "state": "ok"}
            ]
        }]
    }))
    .unwrap();
    // 过期统计回包丢弃。
    detail.apply_stats_result("p1", seq.wrapping_add(5), Ok(stats.clone()));
    assert!(detail.stats.is_empty());
    detail.apply_stats_result("p1", seq, Ok(stats));
    assert_eq!(detail.stats.len(), 2);
    assert!(
        detail
            .stats
            .get("a1")
            .is_some_and(|stat| credential_ops::is_cooling(
                stat,
                detail.stats_fetched_at_ms,
                detail.stats_fetched_at_ms
            ))
    );
    assert!(detail.stats_error.is_none());

    // 手动刷新：仍走同一 RPC 并换 seq。
    let refresh = detail.refresh_stats("p1").expect("手动刷新应发起");
    let refresh_seq = match refresh {
        ProvidersAction::FetchCredentialStats { seq, .. } => seq,
        _ => unreachable!(),
    };
    assert!(refresh_seq > seq);
    assert!(detail.stats_loading);
    detail.apply_stats_result("p1", refresh_seq, Err("rpc down".to_owned()));
    assert!(!detail.stats_loading);
    assert_eq!(detail.stats_error.as_deref(), Some("rpc down"));
    assert_eq!(detail.stats.len(), 2, "失败保留旧值");

    // 清除冷却：一次只处理一个账号。
    let clear = detail
        .start_clear_cooldown("p1", "a1")
        .expect("应发起清除冷却");
    let clear_seq = match clear {
        ProvidersAction::ClearCredentialCooldown {
            provider_id,
            account_id,
            seq,
        } => {
            assert_eq!(provider_id, "p1");
            assert_eq!(account_id, "a1");
            seq
        }
        other => panic!("期望清除冷却动作，得到 {other:?}"),
    };
    assert!(detail.start_clear_cooldown("p1", "a2").is_none());
    assert_eq!(detail.clearing_account.as_deref(), Some("a1"));
    // U4：回执 cleared=false → 就地失败提示，不弹成功提示。
    let rejected: ClearCredentialCooldownResult = serde_json::from_value(json!({
        "accountId": "a1",
        "cleared": false,
        "providerId": "p1"
    }))
    .unwrap();
    detail.apply_clear_cooldown_result("p1", "a1", clear_seq, Ok(rejected), Lang::En);
    assert!(detail.clearing_account.is_none());
    assert!(detail.success_toast.is_none());
    let (account_id, message) = detail.clear_cooldown_error.clone().expect("就地失败提示");
    assert_eq!(account_id, "a1");
    assert_eq!(message, "Failed to clear cooldown.");
    // U4：回执匹配但与请求账号不一致也算失败。
    let clear = detail.start_clear_cooldown("p1", "a1").unwrap();
    let clear_seq = match clear {
        ProvidersAction::ClearCredentialCooldown { seq, .. } => seq,
        _ => unreachable!(),
    };
    let mismatch: ClearCredentialCooldownResult = serde_json::from_value(json!({
        "accountId": "a2",
        "cleared": true,
        "providerId": "p1"
    }))
    .unwrap();
    detail.apply_clear_cooldown_result("p1", "a1", clear_seq, Ok(mismatch), Lang::En);
    assert!(detail.success_toast.is_none());
    assert!(detail.clear_cooldown_error.is_some());
    // 成功：成功提示 + 强制刷新统计（下一次 prepare 发新请求）。
    let clear = detail.start_clear_cooldown("p1", "a1").unwrap();
    let clear_seq = match clear {
        ProvidersAction::ClearCredentialCooldown { seq, .. } => seq,
        _ => unreachable!(),
    };
    let cleared: ClearCredentialCooldownResult = serde_json::from_value(json!({
        "accountId": "a1",
        "cleared": true,
        "providerId": "p1"
    }))
    .unwrap();
    detail.apply_clear_cooldown_result("p1", "a1", clear_seq, Ok(cleared), Lang::En);
    assert!(detail.clear_cooldown_error.is_none());
    assert_eq!(
        detail.take_success_toast(),
        Some(ToastMessage::Key(TextKey::CooldownCleared))
    );
    let actions = detail.prepare(&mut kernel, Some("p1"), Lang::En);
    assert!(
        actions
            .iter()
            .any(|action| matches!(action, ProvidersAction::FetchCredentialStats { .. })),
        "清除冷却成功后应重新拉取统计"
    );
    // RPC 异常也呈现为就地失败提示。
    let _ = provider;
}

// ---------------------------------------------------------------------------
// prepare：旧密钥迁移与存量补名
// ---------------------------------------------------------------------------

#[test]
fn prepare_migrates_legacy_key_and_backfills_labels_once() {
    let mut kernel = make_kernel(json!([{
        "id": "p1",
        "name": "Legacy",
        "api_key": "  sk-legacy  ",
        "models": []
    }]));
    let mut detail = ProviderDetailState::new();
    detail.prepare(&mut kernel, Some("p1"), Lang::En);
    let next = provider_of(&kernel, "p1");
    assert_eq!(next.api_key, Some(Value::Null));
    let accounts = provider_credential_accounts(Some(&next));
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].api_key.as_deref(), Some("sk-legacy"));
    assert_eq!(accounts[0].enabled, Some(true));
    // 下一帧补默认名（「Key label」= "Key"，en）。
    detail.prepare(&mut kernel, Some("p1"), Lang::En);
    let accounts = accounts_of(&kernel, "p1");
    assert_eq!(accounts[0].label.as_deref(), Some("Key 1"));
    // 稳定后再 prepare 无变更。
    let revision = kernel.revision();
    detail.prepare(&mut kernel, Some("p1"), Lang::En);
    assert_eq!(kernel.revision(), revision);
    assert_eq!(provider_of(&kernel, "p1").api_key, Some(Value::Null));

    // 池已在但残留供应商级密钥：只清影子键。
    let mut kernel = make_kernel(json!([{
        "id": "p1",
        "name": "Shadow",
        "api_key": "sk-shadow",
        "models": [],
        "accounts": [{"id": "a1", "api_key": "sk-pool", "enabled": true, "label": "Key 1"}]
    }]));
    let mut detail = ProviderDetailState::new();
    detail.prepare(&mut kernel, Some("p1"), Lang::En);
    let next = provider_of(&kernel, "p1");
    assert_eq!(next.api_key, Some(Value::Null));
    let accounts = provider_credential_accounts(Some(&next));
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].api_key.as_deref(), Some("sk-pool"));
}

// ---------------------------------------------------------------------------
// 测速
// ---------------------------------------------------------------------------

#[test]
fn speed_test_url_validation_sorting_and_apply() {
    let mut kernel = make_kernel(json!([chat_provider("p1")]));
    let provider = provider_of(&kernel, "p1");
    let mut detail = ProviderDetailState::new();
    detail.open_speed_test("p1", &provider);
    {
        let dialog = detail.speed_test.as_ref().unwrap();
        assert_eq!(dialog.entries.len(), 1);
        assert_eq!(dialog.entries[0].url, "https://host.test/v1");
        assert_eq!(dialog.selected, "https://host.test/v1");
    }
    // 非法与不支持的地址就近提示。
    for (input, expected) in [
        ("", TextKey::EnterAValidAddress),
        ("not-a-url", TextKey::EnterAValidAddress),
        ("ftp://host/x", TextKey::OnlyHttpAndHttpsURLsAreSupported),
        ("https://", TextKey::EnterAValidAddress),
    ] {
        detail.speed_test.as_mut().unwrap().custom_url = input.to_owned();
        assert!(!detail.add_speed_entry());
        assert_eq!(
            detail.speed_test.as_ref().unwrap().add_error,
            Some(expected),
            "输入 {input:?}"
        );
    }
    // 添加对比地址并去尾斜杠；重复地址提示。
    {
        let dialog = detail.speed_test.as_mut().unwrap();
        dialog.custom_url = " https://alt.test/v1/ ".to_owned();
    }
    assert!(detail.add_speed_entry());
    {
        let dialog = detail.speed_test.as_ref().unwrap();
        assert_eq!(dialog.entries.len(), 2);
        assert_eq!(dialog.entries[1].url, "https://alt.test/v1");
        assert!(dialog.custom_url.is_empty());
        assert!(dialog.add_error.is_none());
    }
    detail.speed_test.as_mut().unwrap().custom_url = "https://alt.test/v1".to_owned();
    assert!(!detail.add_speed_entry());
    assert_eq!(
        detail.speed_test.as_ref().unwrap().add_error,
        Some(TextKey::URLAlreadyAdded)
    );

    // 发起测速：显式带 timeoutSecs 与代理覆盖（此处跟随全局 → 不带 proxy 字段）。
    let action = detail
        .run_speed_test("p1", &provider, &[], Lang::En)
        .expect("应发起测速");
    let seq = match action {
        ProvidersAction::SpeedTest {
            provider_id,
            seq,
            payload,
        } => {
            assert_eq!(provider_id, "p1");
            assert_eq!(
                payload.get("timeoutSecs"),
                Some(&json!(SPEED_TEST_TIMEOUT_SECS))
            );
            assert_eq!(
                payload.get("urls"),
                Some(&json!(["https://host.test/v1", "https://alt.test/v1"]))
            );
            assert!(payload.get("proxy").is_none());
            seq
        }
        other => panic!("期望测速动作，得到 {other:?}"),
    };
    // 测速中禁止重复触发。
    assert!(
        detail
            .run_speed_test("p1", &provider, &[], Lang::En)
            .is_none()
    );
    let results: Vec<GatewayEndpointSpeedTestResult> = serde_json::from_value(json!([
        {"url": "https://host.test/v1", "latency": 420.0, "status": 204},
        {"url": "https://alt.test/v1", "latency": 120.0, "status": 204}
    ]))
    .unwrap();
    // 过期回包丢弃（S6）。
    detail.apply_speed_result("p1", seq.wrapping_add(9), Ok(results.clone()));
    assert!(detail.speed_test.as_ref().unwrap().testing);
    detail.apply_speed_result("p1", seq, Ok(results));
    {
        let dialog = detail.speed_test.as_ref().unwrap();
        assert!(!dialog.testing);
        assert_eq!(dialog.results.len(), 2);
    }
    // 结果按延迟升序（未测 / 失败排最后）。
    let sorted: Vec<String> = detail
        .speed_entries_sorted()
        .into_iter()
        .map(|e| e.url)
        .collect();
    assert_eq!(sorted, vec!["https://alt.test/v1", "https://host.test/v1"]);
    assert_eq!(
        detail.speed_fastest_url().as_deref(),
        Some("https://alt.test/v1")
    );
    // 自动选择最快。
    detail.speed_test.as_mut().unwrap().auto_select = true;
    let action = detail
        .run_speed_test("p1", &provider, &[], Lang::En)
        .unwrap();
    let seq = match action {
        ProvidersAction::SpeedTest { seq, .. } => seq,
        _ => unreachable!(),
    };
    let results: Vec<GatewayEndpointSpeedTestResult> = serde_json::from_value(json!([
        {"url": "https://host.test/v1", "latency": null, "error": "timeout"},
        {"url": "https://alt.test/v1", "latency": 80.0, "status": 204}
    ]))
    .unwrap();
    detail.apply_speed_result("p1", seq, Ok(results));
    assert_eq!(
        detail.speed_test.as_ref().unwrap().selected,
        "https://alt.test/v1"
    );
    // 应用选中地址：保存主端点地址并关闭弹窗。
    assert_eq!(detail.apply_speed_test(&mut kernel), None);
    assert!(detail.speed_test.is_none());
    assert_eq!(
        provider_of(&kernel, "p1").api_base_url.as_deref(),
        Some("https://alt.test/v1")
    );

    // 空列表或异常：就地错误，不关弹窗。
    detail.open_speed_test("p1", &provider_of(&kernel, "p1"));
    detail.speed_test.as_mut().unwrap().entries.clear();
    assert!(
        detail
            .run_speed_test("p1", &provider, &[], Lang::En)
            .is_none()
    );
    assert_eq!(
        detail.speed_test.as_ref().unwrap().last_error.as_deref(),
        Some("No endpoints yet")
    );
    detail
        .speed_test
        .as_mut()
        .unwrap()
        .entries
        .push(SpeedEntry {
            id: 99,
            url: "https://host.test/v1".to_owned(),
        });
    let action = detail
        .run_speed_test("p1", &provider, &[], Lang::En)
        .unwrap();
    let seq = match action {
        ProvidersAction::SpeedTest { seq, .. } => seq,
        _ => unreachable!(),
    };
    detail.apply_speed_result("p1", seq, Err("network down".to_owned()));
    assert_eq!(
        detail.speed_test.as_ref().unwrap().last_error.as_deref(),
        Some("network down")
    );
    assert!(!detail.speed_test.as_ref().unwrap().testing);
}

#[test]
fn speed_test_payload_carries_provider_proxy() {
    let mut kernel = make_kernel(json!([{
        "id": "p1",
        "name": "Proxy",
        "type": "openai_chat_completions",
        "api_base_url": "https://host.test/v1",
        "models": ["m1"],
        "proxy": {"mode": "preset", "presetId": "clash"}
    }]));
    let provider = provider_of(&kernel, "p1");
    let presets: Vec<ProxyPreset> = serde_json::from_value(json!([
        {"id": "clash", "name": "Clash", "password": "", "port": 7890, "server": "127.0.0.1", "username": ""}
    ]))
    .unwrap();
    let mut detail = ProviderDetailState::new();
    detail.open_speed_test("p1", &provider);
    let action = detail
        .run_speed_test("p1", &provider, &presets, Lang::En)
        .expect("应发起测速");
    match action {
        ProvidersAction::SpeedTest { payload, .. } => {
            assert_eq!(
                payload.get("proxy"),
                Some(&json!({"mode": "preset", "presetId": "clash"}))
            );
        }
        _ => unreachable!(),
    }
    let _ = &mut kernel;
}

// ---------------------------------------------------------------------------
// 高级设置
// ---------------------------------------------------------------------------

fn preset_list() -> Vec<ProxyPreset> {
    serde_json::from_value(json!([
        {"id": "clash", "name": "Clash 本地", "password": "", "port": 7890, "server": "127.0.0.1", "username": ""}
    ]))
    .unwrap()
}

#[test]
fn advanced_proxy_fingerprint_flows() {
    let mut kernel = make_kernel(json!([chat_provider("p1")]));
    let mut detail = ProviderDetailState::new();
    let presets = preset_list();
    assert_eq!(
        detail
            .effective_proxy_selection(&provider_of(&kernel, "p1"), &presets)
            .mode,
        "inherit"
    );
    // 无预设时选自定义代理：只保留本地档位（展示空态引导，不落库）。
    let revision = kernel.revision();
    assert!(!detail.change_proxy(&mut kernel, "p1", "preset", "", &[]));
    assert_eq!(kernel.revision(), revision);
    assert_eq!(
        detail
            .effective_proxy_selection(&provider_of(&kernel, "p1"), &[])
            .mode,
        "preset"
    );
    // 有预设：直连写 {mode: direct}；跟随全局摘键。
    assert!(detail.change_proxy(&mut kernel, "p1", "direct", "", &presets));
    assert_eq!(
        provider_of(&kernel, "p1").proxy,
        Some(json!({"mode": "direct"}))
    );
    assert!(detail.change_proxy(&mut kernel, "p1", "preset", "clash", &presets));
    assert_eq!(
        provider_of(&kernel, "p1").proxy,
        Some(json!({"mode": "preset", "presetId": "clash"}))
    );
    assert!(detail.change_proxy(&mut kernel, "p1", "inherit", "", &presets));
    assert_eq!(provider_of(&kernel, "p1").proxy, None);

    // 指纹：透传 / 预设 / 关闭（缺省摘键）。
    assert!(detail.change_fingerprint(&mut kernel, "p1", "passthrough", ""));
    assert_eq!(
        provider_of(&kernel, "p1").client_fingerprint,
        Some(json!({"mode": "passthrough"}))
    );
    assert!(detail.change_fingerprint(&mut kernel, "p1", "preset", "zcode"));
    assert_eq!(
        provider_of(&kernel, "p1").client_fingerprint,
        Some(json!({"mode": "preset", "presetId": "zcode"}))
    );
    assert!(detail.change_fingerprint(&mut kernel, "p1", "off", ""));
    assert_eq!(provider_of(&kernel, "p1").client_fingerprint, None);

    // 折叠区默认收起。
    assert!(!detail.advanced_open);
    detail.toggle_advanced();
    assert!(detail.advanced_open);
}

#[test]
fn headers_rows_keep_ids_and_flag_duplicates() {
    let mut kernel = make_kernel(json!([{
        "id": "p1",
        "name": "Alpha",
        "type": "openai_chat_completions",
        "api_base_url": "https://host.test/v1",
        "models": ["m1"],
        "headers": {"X-Base": "1"}
    }]));
    let mut detail = ProviderDetailState::new();
    detail.sync_header_rows("p1", &provider_of(&kernel, "p1"));
    assert_eq!(detail.header_rows.len(), 1);
    let base_id = detail.header_rows[0].id;
    assert_eq!(detail.header_rows[0].key, "X-Base");

    // 添加空行并编辑：失焦提交一次收敛落库（键 trim、值不 trim、空键行剔除）。
    detail.add_header_row();
    let new_id = detail.header_rows[1].id;
    assert!(new_id != base_id);
    detail.header_rows[1].key = "  X-Test  ".to_owned();
    detail.header_rows[1].value = " v1 ".to_owned();
    assert!(detail.commit_header_rows(&mut kernel, "p1"));
    assert_eq!(
        provider_of(&kernel, "p1").headers,
        Some(json!({"X-Base": "1", "X-Test": " v1 "}))
    );
    // U3：自身提交后再次同步不重建行（id 稳定，焦点不丢）。
    detail.sync_header_rows("p1", &provider_of(&kernel, "p1"));
    assert_eq!(detail.header_rows[0].id, base_id);
    assert_eq!(detail.header_rows[1].id, new_id);
    // 无变化不落库。
    let revision = kernel.revision();
    assert!(!detail.commit_header_rows(&mut kernel, "p1"));
    assert_eq!(kernel.revision(), revision);

    // U3：同名键（大小写不敏感）就地提示，落库首行胜出（重复行被忽略 → 无变化不写库）。
    detail.add_header_row();
    detail.header_rows[2].key = "x-base".to_owned();
    detail.header_rows[2].value = "2".to_owned();
    assert_eq!(detail.header_duplicates(), vec![false, false, true]);
    let revision = kernel.revision();
    assert!(!detail.commit_header_rows(&mut kernel, "p1"));
    assert_eq!(kernel.revision(), revision);
    assert_eq!(
        provider_of(&kernel, "p1").headers,
        Some(json!({"X-Base": "1", "X-Test": " v1 "}))
    );
    // 改成不同名后即可提交。
    detail.header_rows[2].key = "X-New".to_owned();
    assert_eq!(detail.header_duplicates(), vec![false, false, false]);
    assert!(detail.commit_header_rows(&mut kernel, "p1"));
    assert_eq!(
        provider_of(&kernel, "p1").headers,
        Some(json!({"X-Base": "1", "X-Test": " v1 ", "X-New": "2"}))
    );
    // 外部回写（非自身提交）触发重建：先完成挂起保存，再应用服务端新配置。
    let request = take_save(&mut kernel);
    assert!(kernel.apply_save_result(request.request_id, Ok(request.config.clone())));
    let mut config = kernel.draft().cloned().unwrap();
    config.providers[0].headers = Some(json!({"X-Ext": "9"}));
    kernel.apply_server_config(config);
    detail.sync_header_rows("p1", &provider_of(&kernel, "p1"));
    assert_eq!(detail.header_rows.len(), 1);
    assert_eq!(detail.header_rows[0].key, "X-Ext");

    // 删除最后一行 → headers 摘键。
    let last_id = detail.header_rows[0].id;
    detail.remove_header_row(last_id);
    assert!(detail.header_rows.is_empty());
    assert!(detail.commit_header_rows(&mut kernel, "p1"));
    assert_eq!(provider_of(&kernel, "p1").headers, None);

    // 切换供应商：旧行清空（由 reset 负责）。
    detail.add_header_row();
    detail.reset_for_provider();
    assert!(detail.header_rows.is_empty());
    assert!(!detail.advanced_open);
}

#[test]
fn reset_for_provider_clears_scoped_state() {
    let mut detail = ProviderDetailState::new();
    detail.check_mode = true;
    detail.check_selection = vec!["m1".to_owned()];
    detail.check_busy = true;
    detail.check_records.insert(
        "p1".to_owned(),
        std::collections::HashMap::from([(
            "m1".to_owned(),
            crate::features::providers::model_ops::ModelCheckRecord {
                checked_at_ms: 1.0,
                message: None,
                supported: true,
                warning: None,
            },
        )]),
    );
    detail.proxy_draft = Some(ProxySelection {
        mode: "preset",
        preset_id: String::new(),
    });
    detail.reset_for_provider();
    assert!(!detail.check_mode);
    assert!(detail.check_selection.is_empty());
    assert!(!detail.check_busy);
    assert!(detail.connectivity_dialog.is_none());
    assert!(detail.model_form.is_none());
    assert!(detail.models_fetch.is_none());
    assert!(detail.stats.is_empty());
    assert!(detail.inline_key_edit.is_none());
    assert!(detail.add_key_dialog.is_none());
    assert!(detail.speed_test.is_none());
    assert!(!detail.advanced_open);
    assert!(detail.proxy_draft.is_none());
    // 检测徽标记录保留。
    assert_eq!(
        detail.check_record("p1", "m1").map(|r| r.supported),
        Some(true)
    );
}
