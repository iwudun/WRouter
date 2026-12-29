//! P7 模型管理（L3）：模型表单（新增 / 编辑 / 校验 / 协议绑定 / 定价 / 分档）、
//! 模型行展示（模态 / Token 限制 / 绑定 / 价格）、获取模型弹窗（多选 / 搜索 /
//! 失败重试 / L8 批量入库不写虚构元数据）。

mod support;

use std::sync::{Arc, Mutex};

use cpui::Shortcut;
use cpui_test::{Harness, Role};
use serde_json::{Value, json};
use wr_viewmodel::config::normalize_config;
use wr_viewmodel::dto::providers::GatewayProviderConfig;

use support::{FakeClient, FakeRpc, client_for, harness, ready_state, shared_rpc};
use wrouter_desktop::app::{AppState, DesktopApp};
use wrouter_desktop::client::error::ManagementError;
use wrouter_desktop::client::management::{ApiMethod, ManagementApi};
use wrouter_desktop::features::config::ConfigKernel;
use wrouter_desktop::features::shell::Route;
use wrouter_desktop::ui::i18n::Lang;

fn make_provider(overrides: Value) -> GatewayProviderConfig {
    let mut base = json!({
        "id": "p1",
        "name": "Alpha",
        "type": "openai_chat_completions",
        "api_base_url": "https://host.test/v1",
        "models": ["m1"],
        "enabled": true,
        "accounts": [{"id": "a1", "api_key": "sk-account", "enabled": true, "label": "Key 1"}]
    });
    if let (Some(target), Some(extra)) = (base.as_object_mut(), overrides.as_object()) {
        for (key, value) in extra {
            if !value.is_null() {
                target.insert(key.clone(), value.clone());
            }
        }
    }
    serde_json::from_value(base).expect("测试供应商可反序列化")
}

fn state_with(provider: GatewayProviderConfig, lang: Lang) -> AppState {
    let mut state = ready_state(lang);
    let mut config = support::sample_config();
    config.api_keys = Vec::new();
    config.providers = vec![provider];
    state.config = ConfigKernel::ready(normalize_config(config));
    state
}

struct Open {
    h: Harness<DesktopApp>,
    rpc: Arc<Mutex<FakeRpc>>,
    #[allow(dead_code)]
    client: Arc<FakeClient>,
}

fn open(provider: GatewayProviderConfig, lang: Lang) -> Open {
    let state = state_with(provider, lang);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client.clone()));
    h.app.ui_state.navigate(Route::Providers);
    h.frame();
    h.frame();
    Open { h, rpc, client }
}

fn click_named(h: &mut Harness<DesktopApp>, role: Role, name: &str) {
    let element = h
        .all(role)
        .into_iter()
        .find(|element| element.name() == Some(name))
        .unwrap_or_else(|| {
            let names: Vec<String> = h
                .all(role)
                .iter()
                .filter_map(|element| element.name().map(str::to_owned))
                .collect();
            panic!("找不到 {role:?} {name}，现有={names:?}")
        });
    h.click_at(element.center());
}

fn fill_input(h: &mut Harness<DesktopApp>, name: &str, value: &str) {
    h.click(Role::TextInput, name);
    h.shortcut(Shortcut::command('a'));
    if value.is_empty() {
        h.key(cpui::Key::Backspace);
    } else {
        h.type_text(value);
    }
    h.frame();
}

fn has_text(h: &Harness<DesktopApp>, needle: &str) -> bool {
    support::labels(h)
        .iter()
        .any(|label| label.contains(needle))
        || h.all(Role::Status)
            .iter()
            .any(|element| element.name().is_some_and(|name| name.contains(needle)))
        || h.all(Role::Alert).iter().any(|element| {
            element.name().is_some_and(|name| name.contains(needle))
                || element
                    .node
                    .value()
                    .is_some_and(|value| value.contains(needle))
        })
}

fn saved_provider(h: &Harness<DesktopApp>) -> GatewayProviderConfig {
    h.app
        .state
        .config
        .saved()
        .and_then(|config| config.providers.first().cloned())
        .expect("已保存供应商存在")
}

fn choose_option(h: &mut Harness<DesktopApp>, combo: &str, option: &str) {
    h.click(Role::ComboBox, combo);
    h.click(Role::ListBoxOption, option);
    h.frame();
}

fn checkboxes_named(h: &Harness<DesktopApp>, name: &str) -> Vec<cpui_test::Element> {
    h.all(Role::CheckBox)
        .into_iter()
        .filter(|element| element.name() == Some(name))
        .collect()
}

// ---------------------------------------------------------------------------
// 模型表单（10 项）
// ---------------------------------------------------------------------------

#[test]
fn add_model_unmatched_submits_without_invented_metadata() {
    let mut o = open(make_provider(json!({})), Lang::En);
    let h = &mut o.h;
    click_named(h, Role::Button, "Add model");
    h.frame();
    assert!(h.find(Role::Dialog, "Add model").is_some());
    // 新增默认上下文 / 最大输出留空（D6），智能配置按钮无匹配时禁用。
    assert_eq!(
        h.get(Role::TextInput, "Context window").node.value(),
        Some("")
    );
    assert_eq!(
        h.get(Role::TextInput, "Max output tokens").node.value(),
        Some("")
    );
    assert!(
        h.get(Role::Button, "Smart configuration")
            .node
            .is_disabled()
    );
    assert!(
        h.find(Role::Label, "Smart configuration matched for this model")
            .is_none()
    );
    // 未填名称时不可提交。
    assert!(h.get(Role::Button, "Add").node.is_disabled());
    fill_input(h, "Model name", "m2");
    assert_eq!(
        h.get(Role::TextInput, "Context window").node.value(),
        Some("")
    );
    assert!(
        h.get(Role::Button, "Smart configuration")
            .node
            .is_disabled()
    );
    assert!(!h.get(Role::Button, "Add").node.is_disabled());
    click_named(h, Role::Button, "Add");
    h.frame();
    h.frame();
    let provider = saved_provider(h);
    assert!(provider.models_slice().contains(&"m2".to_owned()));
    assert_eq!(provider.model_context_window, None);
    assert_eq!(provider.model_max_output_tokens, None);
    assert_eq!(provider.model_input_types, None);
    assert_eq!(provider.model_metadata, None);
    assert_eq!(provider.model_prices, None);
    assert!(h.find(Role::Dialog, "Add model").is_none());
}

#[test]
fn model_form_has_no_fetch_models_entry() {
    let mut o = open(make_provider(json!({})), Lang::En);
    let h = &mut o.h;
    click_named(h, Role::Button, "Add model");
    h.frame();
    // 获取模型入口只在模型列表标题行，不在表单弹窗内。
    assert_eq!(h.all(Role::Dialog).len(), 1);
    assert!(h.find(Role::Dialog, "Add model").is_some());
}

#[test]
fn protocol_binding_shows_configured_wires_and_binds_on_add() {
    let mut o = open(
        make_provider(json!({
            "endpoints": {
                "openai_responses": {"api_base_url": "https://host.test/responses", "models": ["m1"], "urlMode": "base"}
            }
        })),
        Lang::En,
    );
    let h = &mut o.h;
    click_named(h, Role::Button, "Add model");
    h.frame();
    assert!(has_text(h, "Protocol binding"));
    // 聊天协议绑定下拉：Auto + 已配置聊天 wire。
    fill_input(h, "Model name", "m2");
    choose_option(h, "Protocol binding", "Responses");
    click_named(h, Role::Button, "Add");
    h.frame();
    h.frame();
    let provider = saved_provider(h);
    assert_eq!(
        provider.model_wires,
        Some(json!({"m2": "openai_responses"}))
    );
    // 带模型白名单的端点自动补入新模型。
    let models = provider
        .endpoints
        .as_ref()
        .and_then(|value| value.get("openai_responses"))
        .and_then(|value| value.get("models"))
        .cloned();
    assert_eq!(models, Some(json!(["m1", "m2"])));
}

#[test]
fn decision_binding_tab_edits_and_saves_independently() {
    let mut o = open(
        make_provider(json!({
            "decisionModelWires": {"m1": "systemone"},
            "endpoints": {
                "openai_responses": {"api_base_url": "https://host.test/responses", "urlMode": "base"},
                "openai_decisions": {"api_base_url": "https://host.test/decisions", "models": ["m1"], "urlMode": "base"},
                "systemone": {"api_base_url": "https://host.test/systemone", "models": ["m1"], "urlMode": "base"}
            }
        })),
        Lang::En,
    );
    let h = &mut o.h;
    click_named(h, Role::Button, "Edit model Alpha/m1");
    h.frame();
    assert!(h.find(Role::Dialog, "Edit model").is_some());
    // 聊天绑定保持原值（m1 无聊天绑定 → Auto）。
    // 切到决策 Tab，独立编辑。
    click_named(h, Role::RadioButton, "Decision");
    h.frame();
    let combo = h
        .all(Role::ComboBox)
        .into_iter()
        .find(|combo| combo.name() == Some("Decision protocol binding"))
        .expect("决策协议绑定下拉");
    h.click_at(combo.center());
    let options: Vec<String> = h
        .all(Role::ListBoxOption)
        .iter()
        .filter_map(|option| option.name().map(str::to_owned))
        .collect();
    assert!(options.contains(&"Auto".to_owned()), "选项={options:?}");
    assert!(options.contains(&"System One".to_owned()));
    assert!(options.contains(&"OpenAI Decisions".to_owned()));
    h.click(Role::ListBoxOption, "OpenAI Decisions");
    h.frame();
    click_named(h, Role::Button, "Save");
    h.frame();
    h.frame();
    let provider = saved_provider(h);
    assert_eq!(
        provider.decision_model_wires,
        Some(json!({"m1": "openai_decisions"}))
    );
    // 决策端点白名单自动补入（m1 已在 openai_decisions 白名单中，保持不重复）。
    let models = provider
        .endpoints
        .as_ref()
        .and_then(|value| value.get("openai_decisions"))
        .and_then(|value| value.get("models"))
        .cloned();
    assert_eq!(models, Some(json!(["m1"])));
}

#[test]
fn gemini_wires_appear_in_chat_binding_dropdown() {
    let mut o = open(
        make_provider(json!({
            "endpoints": {
                "gemini_generate_content": {"api_base_url": "https://gemini.test/v1beta", "urlMode": "base"},
                "gemini_interactions": {"api_base_url": "https://gemini.test/v1/interactions", "urlMode": "base"},
                "openai_decisions": {"api_base_url": "https://host.test/decisions", "urlMode": "base"}
            }
        })),
        Lang::En,
    );
    let h = &mut o.h;
    click_named(h, Role::Button, "Add model");
    h.frame();
    h.click(Role::ComboBox, "Protocol binding");
    let options: Vec<String> = h
        .all(Role::ListBoxOption)
        .iter()
        .filter_map(|option| option.name().map(str::to_owned))
        .collect();
    assert!(options.contains(&"Gemini".to_owned()), "选项={options:?}");
    assert!(options.contains(&"Gemini Interactions".to_owned()));
    assert!(!options.contains(&"OpenAI Decisions".to_owned()));
}

#[test]
fn single_endpoint_provider_still_shows_protocol_binding() {
    let mut o = open(make_provider(json!({})), Lang::En);
    let h = &mut o.h;
    click_named(h, Role::Button, "Add model");
    h.frame();
    assert!(has_text(h, "Protocol binding"));
    assert!(h.find(Role::ComboBox, "Protocol binding").is_some());
}

#[test]
fn duplicate_model_name_blocks_submit_inline() {
    let mut o = open(make_provider(json!({})), Lang::En);
    let h = &mut o.h;
    click_named(h, Role::Button, "Add model");
    h.frame();
    fill_input(h, "Model name", "m1");
    assert!(has_text(h, "Model name already exists."));
    assert!(h.get(Role::Button, "Add").node.is_disabled());
    assert_eq!(saved_provider(h).models, Some(vec!["m1".to_owned()]));
}

#[test]
fn edit_model_prefills_and_saves_under_new_name() {
    let mut o = open(
        make_provider(json!({
            "modelContextWindow": {"m1": 200000},
            "modelInputTypes": {"m1": ["text", "image"]},
            "modelMaxOutputTokens": {"m1": 8192},
            "modelMetadata": {"m1": {"capabilities": ["reasoning", "toolCall"], "outputTypes": ["image"]}},
            "modelPrices": {"m1": {"currency": "CNY", "inputPerMillion": 9, "outputPerMillion": 72}}
        })),
        Lang::En,
    );
    let h = &mut o.h;
    click_named(h, Role::Button, "Edit model Alpha/m1");
    h.frame();
    assert!(h.find(Role::Dialog, "Edit model").is_some());
    let name_input = h.get(Role::TextInput, "Model name");
    assert_eq!(name_input.node.value(), Some("m1"), "回填当前模型名");
    // 上下文 / 输出上限回填。
    assert_eq!(
        h.get(Role::TextInput, "Context window").node.value(),
        Some("200000")
    );
    assert_eq!(
        h.get(Role::TextInput, "Max output tokens").node.value(),
        Some("8192")
    );
    let input_image = checkboxes_named(h, "Image");
    assert!(
        input_image.iter().any(|element| {
            matches!(element.node.toggled(), Some(cpui::accesskit::Toggled::True))
        })
    );
    fill_input(h, "Model name", "m2");
    click_named(h, Role::Button, "Save");
    h.frame();
    h.frame();
    let provider = saved_provider(h);
    assert_eq!(provider.models, Some(vec!["m2".to_owned()]));
    assert_eq!(provider.model_context_window, Some(json!({"m2": 200000})));
    assert_eq!(provider.model_max_output_tokens, Some(json!({"m2": 8192})));
    assert_eq!(
        provider.model_input_types,
        Some(json!({"m2": ["text", "image"]}))
    );
    assert_eq!(
        provider.model_metadata,
        Some(json!({"m2": {"capabilities": ["reasoning", "toolCall"], "outputTypes": ["image"]}}))
    );
    assert!(h.find(Role::Dialog, "Edit model").is_none());
}

#[test]
fn output_types_and_capabilities_toggle_and_block_empty_output() {
    let mut o = open(make_provider(json!({})), Lang::En);
    let h = &mut o.h;
    click_named(h, Role::Button, "Add model");
    h.frame();
    // 输入类型不再提供 PDF。
    assert!(checkboxes_named(h, "PDF").is_empty());
    fill_input(h, "Model name", "m2");
    // 取消唯一的输出类型「Text」→ 提示且禁用 Add。
    let mut text_boxes = checkboxes_named(h, "Text");
    assert_eq!(text_boxes.len(), 2, "输入文本（锁定）+ 输出文本");
    let output_text = text_boxes.pop().unwrap();
    h.click_at(output_text.center());
    h.frame();
    assert!(has_text(h, "Select at least one output type"));
    assert!(h.get(Role::Button, "Add").node.is_disabled());
    // 勾选 Image 输出 + 工具调用 / 结构化输出能力。
    let images = checkboxes_named(h, "Image");
    h.click_at(images.last().unwrap().center());
    h.frame();
    click_named(h, Role::CheckBox, "Tool calling");
    h.frame();
    click_named(h, Role::CheckBox, "Structured output");
    h.frame();
    assert!(!h.get(Role::Button, "Add").node.is_disabled());
    click_named(h, Role::Button, "Add");
    h.frame();
    h.frame();
    let provider = saved_provider(h);
    assert_eq!(
        provider.model_metadata,
        Some(
            json!({"m2": {"outputTypes": ["image"], "capabilities": ["toolCall", "structuredOutput"]}})
        )
    );
}

#[test]
fn pricing_currency_switch_and_invalid_feedback() {
    let mut o = open(make_provider(json!({})), Lang::En);
    let h = &mut o.h;
    click_named(h, Role::Button, "Add model");
    h.frame();
    fill_input(h, "Model name", "m2");
    let price_inputs: Vec<cpui_test::Element> = h
        .all(Role::TextInput)
        .into_iter()
        .filter(|input| input.name() == Some("Input price"))
        .collect();
    assert!(!price_inputs.is_empty());
    assert!(
        price_inputs[0].rect().w > 100.0,
        "价格输入框不应被压成小方框: rect={:?}",
        price_inputs[0].rect()
    );
    h.click_at(price_inputs[0].center());
    h.type_text("abc");
    h.frame();
    assert!(has_text(h, "Check pricing fields"));
    assert!(h.get(Role::Button, "Add").node.is_disabled());
    fill_input(h, "Input price", "9");
    let output_inputs: Vec<cpui_test::Element> = h
        .all(Role::TextInput)
        .into_iter()
        .filter(|input| input.name() == Some("Output price"))
        .collect();
    h.click_at(output_inputs[0].center());
    h.shortcut(Shortcut::command('a'));
    h.type_text("72");
    h.frame();
    // 切币种即换数值：CNY 9 / 72 → USD 1.25 / 10。
    click_named(h, Role::RadioButton, "USD");
    h.frame();
    let inputs: Vec<String> = h
        .all(Role::TextInput)
        .iter()
        .filter(|input| input.name() == Some("Input price"))
        .filter_map(|input| input.node.value().map(str::to_owned))
        .collect();
    assert!(
        inputs.iter().any(|value| value == "1.25"),
        "inputs={inputs:?}"
    );
    click_named(h, Role::Button, "Add");
    h.frame();
    h.frame();
    let provider = saved_provider(h);
    assert_eq!(
        provider.model_prices,
        Some(json!({"m2": {"currency": "USD", "inputPerMillion": 1.25, "outputPerMillion": 10}}))
    );
}

#[test]
fn long_context_tiers_section_flags_invalid_empty_tier() {
    let mut o = open(make_provider(json!({})), Lang::En);
    let h = &mut o.h;
    click_named(h, Role::Button, "Add model");
    h.frame();
    assert!(h.find(Role::Button, "Long-context tiers").is_some());
    assert!(h.find(Role::Button, "Add tier").is_none());
    // 展开分档区并添加一个空分档（弹窗内容区可滚动，此处直接驱动状态再渲染）。
    let form = h
        .app
        .ui_state
        .providers
        .detail
        .model_form
        .as_mut()
        .expect("表单已打开");
    form.price_tiers_open = true;
    form.add_tier();
    h.frame();
    // 空分档不视为改价；填了阈值但没有任何单价覆盖 → 非法定价。
    h.app
        .ui_state
        .providers
        .detail
        .model_form
        .as_mut()
        .expect("表单仍打开")
        .price_tiers[0]
        .above_tokens = "200000".to_owned();
    h.frame();
    let draft = h.app.state.config.draft().cloned().expect("草稿存在");
    let provider = &draft.providers[0];
    let form = h
        .app
        .ui_state
        .providers
        .detail
        .model_form
        .as_ref()
        .expect("表单仍打开");
    assert!(
        form.validate(provider).price_invalid,
        "缺单价覆盖的分档视为非法定价"
    );
}

// ---------------------------------------------------------------------------
// 模型行（9 项）
// ---------------------------------------------------------------------------

#[test]
fn model_row_shows_modality_and_token_limits() {
    let o = open(
        make_provider(json!({
            "modelContextWindow": {"m1": 512000},
            "modelInputTypes": {"m1": ["text", "image"]},
            "modelMaxOutputTokens": {"m1": 65536},
            "modelMetadata": {"m1": {"outputTypes": ["text", "audio"]}}
        })),
        Lang::En,
    );
    let h = &o.h;
    assert!(
        h.find(Role::Image, "Input: Text, Image; Output: Text, Audio")
            .is_some()
    );
    assert!(
        h.find(
            Role::Image,
            "Context window: 512K; Max output tokens: 65.5K"
        )
        .is_some()
    );
    assert!(support::labels(h).iter().any(|label| label == "Alpha/m1"));
}

#[test]
fn model_row_shows_full_name_not_display_name_or_description() {
    let o = open(
        make_provider(json!({
            "modelDescriptions": {"m1": "Hidden model description"},
            "modelDisplayNames": {"m1": "Friendly Model"}
        })),
        Lang::En,
    );
    let h = &o.h;
    assert!(has_text(h, "Alpha/m1"));
    assert!(!has_text(h, "Friendly Model"));
    assert!(!has_text(h, "Hidden model description"));
}

#[test]
fn model_row_defaults_to_text_to_text() {
    let o = open(make_provider(json!({})), Lang::En);
    let h = &o.h;
    assert!(h.find(Role::Image, "Input: Text; Output: Text").is_some());
}

#[test]
fn model_row_reflects_metadata_updates() {
    let mut o = open(make_provider(json!({})), Lang::En);
    let h = &mut o.h;
    assert!(h.find(Role::Image, "Input: Text; Output: Text").is_some());
    // 外部刷新把输出类型改为 text + image。
    let mut config = h.app.state.config.draft().cloned().expect("草稿存在");
    config.providers[0].model_metadata = Some(json!({"m1": {"outputTypes": ["text", "image"]}}));
    h.app.state.config.apply_server_config(config);
    h.frame();
    assert!(
        h.find(Role::Image, "Input: Text; Output: Text, Image")
            .is_some()
    );
}

#[test]
fn model_row_context_only_hides_missing_max_output() {
    let o = open(
        make_provider(json!({"modelContextWindow": {"m1": 512000}})),
        Lang::En,
    );
    let h = &o.h;
    assert!(h.find(Role::Image, "Context window: 512K").is_some());
    assert!(!has_text(h, "→ 512K"));
}

#[test]
fn model_row_shows_chat_and_decision_bindings() {
    let o = open(
        make_provider(json!({
            "decisionModelWires": {"m1": "systemone"},
            "endpoints": {
                "systemone": {"api_base_url": "https://host.test/systemone", "models": ["m1"], "urlMode": "base"}
            },
            "modelWires": {"m1": "gemini_generate_content"}
        })),
        Lang::En,
    );
    let h = &o.h;
    assert!(has_text(h, "Gemini"));
    assert!(has_text(h, "System One"));
}

#[test]
fn model_row_decision_scope_badge_only_when_explicit() {
    let o = open(
        make_provider(json!({
            "endpoints": {
                "openai_decisions": {"api_base_url": "https://host.test/decisions", "models": ["m1"], "urlMode": "base"}
            }
        })),
        Lang::En,
    );
    assert!(
        support::labels(&o.h)
            .iter()
            .any(|label| label == "Decision"),
        "显式范围 → 模型行显示 Decision 徽标"
    );

    let o = open(
        make_provider(json!({
            "endpoints": {
                "systemone": {"api_base_url": "https://host.test/systemone", "urlMode": "base"}
            }
        })),
        Lang::En,
    );
    // 决策端点缺省 models = 全模型覆盖 → 不逐行刷徽标（只有标题栏的全模型提示）。
    assert!(
        !support::labels(&o.h)
            .iter()
            .any(|label| label == "Decision"),
        "全模型覆盖不逐行刷 Decision 徽标"
    );
    assert!(has_text(&o.h, "Decision endpoints serve all models"));
}

#[test]
fn model_row_price_badges() {
    let o = open(
        make_provider(json!({
            "modelPrices": {"m1": {"currency": "CNY", "inputPerMillion": 9, "outputPerMillion": 72}}
        })),
        Lang::En,
    );
    assert!(has_text(&o.h, "¥9 / ¥72"));

    let o = open(
        make_provider(json!({
            "models": ["m1", "m2"],
            "modelPrices": {"m2": {"currency": "USD", "inputPerMillion": 0.5, "outputPerMillion": 2}}
        })),
        Lang::En,
    );
    assert!(has_text(&o.h, "$0.5 / $2"));
    assert!(has_text(&o.h, "Unpriced"));
}

#[test]
fn model_row_copy_and_remove_flow() {
    let o = open(make_provider(json!({"models": ["m1", "m2"]})), Lang::En);
    let records = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = records.clone();
    let mut h = o.h;
    h.app.ui_state.set_clipboard(move |text| {
        sink.lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(text.to_owned());
        true
    });
    h.frame();
    let name = h.get(Role::Label, "Alpha/m1");
    let copy = h.get(Role::Button, "Copy model name Alpha/m1");
    let gap = copy.rect().x - (name.rect().x + name.rect().w);
    assert!(
        (0.0..=12.0).contains(&gap),
        "复制按钮应紧挨模型名称: model={:?} copy={:?}",
        name.rect(),
        copy.rect()
    );
    click_named(&mut h, Role::Button, "Copy model name Alpha/m1");
    h.frame();
    assert_eq!(records.lock().unwrap().clone(), vec!["Alpha/m1".to_owned()]);
    // 删除模型（无确认，保存成功提示）。
    click_named(&mut h, Role::Button, "Remove Alpha/m2");
    h.frame();
    h.frame();
    assert_eq!(saved_provider(&h).models, Some(vec!["m1".to_owned()]));
}

// ---------------------------------------------------------------------------
// 获取模型（4 项）
// ---------------------------------------------------------------------------

#[test]
fn models_fetch_lists_existing_and_bulk_adds_names_only() {
    let o = open(make_provider(json!({})), Lang::En);
    o.rpc.lock().unwrap().models_fetch = json!({"ok": true, "models": ["m1", "m2", "m3"]});
    let mut h = o.h;
    click_named(&mut h, Role::Button, "Fetch models");
    h.frame();
    h.frame();
    assert!(h.find(Role::Dialog, "Fetch models").is_some());
    assert!(has_text(&h, "Added"));
    // 未选中时确认按钮禁用。
    assert!(h.get(Role::Button, "Add model").node.is_disabled());
    let boxes = h.all(Role::CheckBox);
    assert_eq!(boxes.len(), 3);
    assert!(boxes[0].node.is_disabled(), "已存在的 m1 禁选");
    h.click_at(boxes[1].center());
    h.frame();
    let boxes = h.all(Role::CheckBox);
    h.click_at(boxes[2].center());
    h.frame();
    click_named(&mut h, Role::Button, "Add model (2)");
    h.frame();
    h.frame();
    let provider = saved_provider(&h);
    assert_eq!(
        provider.models,
        Some(vec!["m1".to_owned(), "m2".to_owned(), "m3".to_owned()])
    );
    // L8：批量入库不写虚构的上下文窗口 / 输出上限 / 能力。
    assert_eq!(provider.model_context_window, None);
    assert_eq!(provider.model_max_output_tokens, None);
    assert_eq!(provider.model_metadata, None);
    assert!(h.find(Role::Dialog, "Fetch models").is_none());
}

#[test]
fn models_fetch_select_all_only_new_and_clear() {
    let o = open(make_provider(json!({})), Lang::En);
    o.rpc.lock().unwrap().models_fetch = json!({"ok": true, "models": ["m1", "m2", "m3"]});
    let mut h = o.h;
    click_named(&mut h, Role::Button, "Fetch models");
    h.frame();
    h.frame();
    click_named(&mut h, Role::Button, "Select all");
    h.frame();
    assert!(h.find(Role::Button, "Add model (2)").is_some());
    click_named(&mut h, Role::Button, "Clear");
    h.frame();
    assert!(h.get(Role::Button, "Add model").node.is_disabled());
}

#[test]
fn models_fetch_search_filters_and_no_match_placeholder() {
    let o = open(make_provider(json!({})), Lang::En);
    o.rpc.lock().unwrap().models_fetch = json!({"ok": true, "models": ["m1", "m2"]});
    let mut h = o.h;
    click_named(&mut h, Role::Button, "Fetch models");
    h.frame();
    h.frame();
    assert_eq!(h.all(Role::CheckBox).len(), 2);
    fill_input(&mut h, "Search models", "m2");
    assert_eq!(h.all(Role::CheckBox).len(), 1);
    fill_input(&mut h, "Search models", "zz");
    assert_eq!(h.all(Role::CheckBox).len(), 0);
    assert!(has_text(&h, "No matching models"));
}

#[test]
fn models_fetch_failure_shows_reason_and_retry() {
    let state = state_with(make_provider(json!({})), Lang::En);
    let rpc = shared_rpc(&state);
    rpc.lock().unwrap().models_fetch =
        json!({"ok": false, "message": "Endpoint returned HTTP 403.", "models": []});
    let base = client_for(&rpc);
    let inner = base.clone();
    let attempts = Arc::new(Mutex::new(0usize));
    let attempts_sink = attempts.clone();
    let client = FakeClient::new(move |method, args| {
        if method == ApiMethod::FetchProviderModels {
            let mut count = attempts_sink.lock().unwrap();
            *count += 1;
            if *count == 2 {
                return Ok(json!({"ok": true, "models": ["m2"]}));
            }
            return Err(ManagementError::Rejected {
                method,
                reason: "Endpoint returned HTTP 403.".to_owned(),
            });
        }
        inner.call(method, args.to_vec())
    });
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.app.ui_state.navigate(Route::Providers);
    h.frame();
    h.frame();
    click_named(&mut h, Role::Button, "Fetch models");
    h.frame();
    h.frame();
    assert!(has_text(&h, "Endpoint returned HTTP 403."));
    click_named(&mut h, Role::Button, "Retry");
    h.frame();
    h.frame();
    assert_eq!(h.all(Role::CheckBox).len(), 1);
    assert_eq!(*attempts.lock().unwrap(), 2);
}

#[test]
fn models_fetch_save_failure_keeps_dialog_open() {
    let state = state_with(make_provider(json!({})), Lang::En);
    let rpc = shared_rpc(&state);
    rpc.lock().unwrap().models_fetch = json!({"ok": true, "models": ["m2"]});
    let base = client_for(&rpc);
    let inner = base.clone();
    let client = FakeClient::new(move |method, args| {
        if method == ApiMethod::SaveConfig {
            return Err(ManagementError::Rejected {
                method,
                reason: "save rejected".to_owned(),
            });
        }
        inner.call(method, args.to_vec())
    });
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.app.ui_state.navigate(Route::Providers);
    h.frame();
    h.frame();
    click_named(&mut h, Role::Button, "Fetch models");
    h.frame();
    h.frame();
    let boxes = h.all(Role::CheckBox);
    h.click_at(boxes[0].center());
    h.frame();
    click_named(&mut h, Role::Button, "Add model (1)");
    h.frame();
    h.frame();
    // S5：保存失败保留现场（弹窗不关），配置未落库。
    assert!(h.find(Role::Dialog, "Fetch models").is_some());
    assert_eq!(saved_provider(&h).models, Some(vec!["m1".to_owned()]));
}

#[test]
fn add_model_smart_config_auto_manual_button_and_tooltip() {
    let mut o = open(make_provider(json!({})), Lang::En);
    let h = &mut o.h;
    click_named(h, Role::Button, "Add model");
    h.frame();

    // 未匹配时按钮禁用；悬停禁用按钮显示说明 tooltip。
    assert!(
        h.get(Role::Button, "Smart configuration")
            .node
            .is_disabled()
    );
    h.hover(Role::Button, "Smart configuration");
    h.advance(std::time::Duration::from_millis(250));
    h.frame();
    let tooltip_labels: Vec<_> = h
        .all(Role::Label)
        .into_iter()
        .filter(|element| element.name() == Some("Match built-in model info by model name"))
        .collect();
    assert_eq!(
        tooltip_labels.len(),
        1,
        "禁用按钮悬停应显示且只显示一层 tooltip，实际={tooltip_labels:?}"
    );

    // 输入命中名称自动带出；价格不动。
    fill_input(h, "Model name", "gpt-5.4");
    assert_eq!(
        h.get(Role::TextInput, "Context window").node.value(),
        Some("1050000")
    );
    assert_eq!(
        h.get(Role::TextInput, "Max output tokens").node.value(),
        Some("128000")
    );
    assert!(
        h.find(Role::Label, "Smart configuration matched for this model")
            .is_some()
    );
    assert!(
        !h.get(Role::Button, "Smart configuration")
            .node
            .is_disabled()
    );
    assert_eq!(h.get(Role::TextInput, "Input price").node.value(), Some(""));

    // 手改上下文后换模型：上下文保留，最大输出随新模型更新。
    fill_input(h, "Context window", "777777");
    fill_input(h, "Model name", "claude-sonnet-4.5");
    assert_eq!(
        h.get(Role::TextInput, "Context window").node.value(),
        Some("777777")
    );
    assert_eq!(
        h.get(Role::TextInput, "Max output tokens").node.value(),
        Some("64000")
    );

    // 改名为未收录：未手改的 max 清空，手改 ctx 保留，徽标消失、按钮禁用。
    fill_input(h, "Model name", "my-custom-model");
    assert_eq!(
        h.get(Role::TextInput, "Context window").node.value(),
        Some("777777")
    );
    assert_eq!(
        h.get(Role::TextInput, "Max output tokens").node.value(),
        Some("")
    );
    assert!(
        h.find(Role::Label, "Smart configuration matched for this model")
            .is_none()
    );
    assert!(
        h.get(Role::Button, "Smart configuration")
            .node
            .is_disabled()
    );

    // 再改回命中模型并点击「智能配置」：覆盖手改值。
    fill_input(h, "Model name", "gpt-5.4-mini");
    assert_eq!(
        h.get(Role::TextInput, "Context window").node.value(),
        Some("777777")
    );
    click_named(h, Role::Button, "Smart configuration");
    h.frame();
    assert_eq!(
        h.get(Role::TextInput, "Context window").node.value(),
        Some("400000")
    );
    assert_eq!(
        h.get(Role::TextInput, "Max output tokens").node.value(),
        Some("128000")
    );

    click_named(h, Role::Button, "Add");
    h.frame();
    h.frame();
    let provider = saved_provider(h);
    assert_eq!(
        provider.model_context_window,
        Some(json!({"gpt-5.4-mini": 400000}))
    );
    assert_eq!(
        provider.model_max_output_tokens,
        Some(json!({"gpt-5.4-mini": 128000}))
    );
    assert_eq!(
        provider.model_input_types,
        Some(json!({"gpt-5.4-mini": ["text", "image"]}))
    );
    assert_eq!(
        provider.model_metadata,
        Some(json!({
            "gpt-5.4-mini": {"capabilities": ["toolCall", "reasoning", "structuredOutput", "streaming"]}
        }))
    );
    assert_eq!(provider.model_prices, None);
    assert!(h.find(Role::Dialog, "Add model").is_none());
}

#[test]
fn edit_model_smart_config_requires_click_and_cancel_keeps_saved() {
    let mut o = open(make_provider(json!({"models": ["gpt-5.4"]})), Lang::En);
    let h = &mut o.h;
    click_named(h, Role::Button, "Edit model Alpha/gpt-5.4");
    h.frame();
    assert_eq!(
        h.get(Role::TextInput, "Context window").node.value(),
        Some("")
    );
    assert!(
        !h.get(Role::Button, "Smart configuration")
            .node
            .is_disabled()
    );
    assert!(
        h.find(Role::Label, "Smart configuration matched for this model")
            .is_none()
    );

    // 编辑中改名不自动回填，按钮状态按新名称实时计算。
    fill_input(h, "Model name", "gpt-5.4-mini");
    assert_eq!(
        h.get(Role::TextInput, "Context window").node.value(),
        Some("")
    );
    assert!(
        !h.get(Role::Button, "Smart configuration")
            .node
            .is_disabled()
    );

    // 点击后覆盖草稿并显示徽标；取消不落盘。
    click_named(h, Role::Button, "Smart configuration");
    h.frame();
    assert_eq!(
        h.get(Role::TextInput, "Context window").node.value(),
        Some("400000")
    );
    assert!(
        h.find(Role::Label, "Smart configuration matched for this model")
            .is_some()
    );
    click_named(h, Role::Button, "Cancel");
    h.frame();
    assert!(h.find(Role::Dialog, "Edit model").is_none());
    assert_eq!(saved_provider(h).model_context_window, None);
    assert_eq!(
        h.app.state.config.draft().unwrap().providers[0].model_context_window,
        None
    );

    // 再次编辑按原名显式应用并保存。
    click_named(h, Role::Button, "Edit model Alpha/gpt-5.4");
    h.frame();
    assert_eq!(
        h.get(Role::TextInput, "Context window").node.value(),
        Some("")
    );
    click_named(h, Role::Button, "Smart configuration");
    h.frame();
    assert_eq!(
        h.get(Role::TextInput, "Context window").node.value(),
        Some("1050000")
    );
    click_named(h, Role::Button, "Save");
    h.frame();
    h.frame();
    assert_eq!(
        saved_provider(h).model_context_window,
        Some(json!({"gpt-5.4": 1050000}))
    );
    assert!(h.find(Role::Dialog, "Edit model").is_none());
}

#[test]
fn add_model_smart_config_labels_localized_in_zh() {
    let mut o = open(make_provider(json!({})), Lang::Zh);
    let h = &mut o.h;
    click_named(h, Role::Button, "添加模型");
    h.frame();
    assert!(h.find(Role::Button, "智能配置").is_some());
    assert!(h.get(Role::Button, "智能配置").node.is_disabled());
    fill_input(h, "模型名称", "gpt-6.3-astra");
    assert!(has_text(h, "已匹配到智能配置"));
    assert!(!h.get(Role::Button, "智能配置").node.is_disabled());
    fill_input(h, "模型名称", "my-unknown-xyz");
    assert!(!has_text(h, "已匹配到智能配置"));
    assert!(h.get(Role::Button, "智能配置").node.is_disabled());
}

#[test]
fn models_fetch_marks_catalog_rows_and_bulk_adds_metadata() {
    let o = open(
        make_provider(json!({
            "models": ["m1", "gpt-5.4"],
            "modelContextWindow": {"gpt-5.4": 50000}
        })),
        Lang::En,
    );
    o.rpc.lock().unwrap().models_fetch = json!({
        "ok": true,
        "models": ["m1", "gpt-5.4", "gpt-6.3-astra", "GLM-5.4", "custom-m"]
    });
    let mut h = o.h;
    click_named(&mut h, Role::Button, "Fetch models");
    h.frame();
    h.frame();
    assert!(h.find(Role::Dialog, "Fetch models").is_some());

    // 已添加行只标「已添加」；可添加且命中目录的行显示「智能配置」标记并落在对应模型行。
    let added_badges: Vec<_> = h
        .all(Role::Label)
        .into_iter()
        .filter(|element| element.name() == Some("Added"))
        .collect();
    assert_eq!(added_badges.len(), 2, "两个已存在模型显示已添加");
    let smart_badges: Vec<_> = h
        .all(Role::Label)
        .into_iter()
        .filter(|element| element.name() == Some("Smart configuration"))
        .collect();
    assert_eq!(
        smart_badges.len(),
        2,
        "只有命中目录且可添加的两行显示智能配置标记"
    );
    for model in ["gpt-6.3-astra", "GLM-5.4"] {
        let row_label = h.get(Role::Label, model);
        let same_row = smart_badges.iter().any(|badge| {
            (badge.rect().y + badge.rect().h / 2.0
                - (row_label.rect().y + row_label.rect().h / 2.0))
                .abs()
                < 8.0
        });
        assert!(same_row, "{model} 行内应有智能配置徽标");
    }
    for other in ["m1", "gpt-5.4", "custom-m"] {
        let row_label = h.get(Role::Label, other);
        let same_row = smart_badges.iter().any(|badge| {
            (badge.rect().y + badge.rect().h / 2.0
                - (row_label.rect().y + row_label.rect().h / 2.0))
                .abs()
                < 8.0
        });
        assert!(!same_row, "{other} 行内不应有智能配置徽标");
    }

    click_named(&mut h, Role::Button, "Select all");
    h.frame();
    click_named(&mut h, Role::Button, "Add model (3)");
    h.frame();
    h.frame();

    let provider = saved_provider(&h);
    assert_eq!(
        provider.models,
        Some(vec![
            "m1".to_owned(),
            "gpt-5.4".to_owned(),
            "gpt-6.3-astra".to_owned(),
            "GLM-5.4".to_owned(),
            "custom-m".to_owned(),
        ])
    );
    assert_eq!(
        provider.model_context_window,
        Some(json!({
            "gpt-5.4": 50000,
            "gpt-6.3-astra": 1050000,
            "GLM-5.4": 1000000
        }))
    );
    assert_eq!(
        provider.model_max_output_tokens,
        Some(json!({"gpt-6.3-astra": 128000, "GLM-5.4": 128000}))
    );
    assert_eq!(
        provider.model_input_types,
        Some(json!({
            "gpt-6.3-astra": ["text", "image"],
            "GLM-5.4": ["text", "image", "video"]
        }))
    );
    assert_eq!(
        provider.model_metadata,
        Some(json!({
            "gpt-6.3-astra": {"capabilities": ["toolCall", "reasoning", "structuredOutput", "streaming"]},
            "GLM-5.4": {"capabilities": ["toolCall", "reasoning", "structuredOutput", "streaming"]}
        }))
    );
    assert!(h.find(Role::Dialog, "Fetch models").is_none());
    // 保存后模型卡自然展示新元数据（模态图标组无障碍标签）。
    assert!(
        h.find(Role::Image, "Input: Text, Image; Output: Text")
            .is_some()
    );
    assert!(
        h.find(Role::Image, "Input: Text, Image, Video; Output: Text")
            .is_some()
    );
}
