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
    open_sized(provider, lang, 1280.0, 820.0)
}

fn open_sized(provider: GatewayProviderConfig, lang: Lang, width: f32, height: f32) -> Open {
    let state = state_with(provider, lang);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = support::harness_sized(
        DesktopApp::for_harness_with_client(state, client.clone()),
        width,
        height,
        false,
    );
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
    assert!(h.find(Role::Label, "Model info smart-matched").is_none());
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
fn single_model_card_keeps_grid_column_width_on_wide_detail() {
    let single = open_sized(make_provider(json!({})), Lang::En, 1600.0, 900.0);
    let multiple = open_sized(
        make_provider(json!({"models": ["m1", "m2"]})),
        Lang::En,
        1600.0,
        900.0,
    );
    let single_edit = single.h.get(Role::Button, "Edit model Alpha/m1").rect();
    let first_edit = multiple.h.get(Role::Button, "Edit model Alpha/m1").rect();
    let second_edit = multiple.h.get(Role::Button, "Edit model Alpha/m2").rect();
    assert!(
        second_edit.x > first_edit.x + 100.0,
        "宽屏夹具应使用两列: first={first_edit:?} second={second_edit:?}"
    );
    assert!(
        (single_edit.x - first_edit.x).abs() < 1.0,
        "单模型应占首列而非跨满两列: single={single_edit:?} first={first_edit:?}"
    );
}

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
    assert!(h.find(Role::Label, "Model info smart-matched").is_some());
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
    assert!(h.find(Role::Label, "Model info smart-matched").is_none());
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
    assert!(h.find(Role::Label, "Model info smart-matched").is_none());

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
    assert!(h.find(Role::Label, "Model info smart-matched").is_some());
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
    assert!(has_text(h, "已智能匹配到模型信息"));
    assert!(!h.get(Role::Button, "智能配置").node.is_disabled());
    fill_input(h, "模型名称", "my-unknown-xyz");
    assert!(!has_text(h, "已智能匹配到模型信息"));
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
#[test]
fn model_form_section_tabs_sit_next_to_titles() {
    // 中文：协议绑定 / 定价分段控件紧跟标题左侧排布，不再右对齐到弹窗最右。
    let mut o = open(make_provider(json!({})), Lang::Zh);
    let h = &mut o.h;
    click_named(h, Role::Button, "编辑模型 Alpha/m1");
    h.frame();
    h.advance(std::time::Duration::from_millis(200));
    h.frame();

    let dialog = h.get(Role::Dialog, "编辑模型").rect();
    let binding_label = h.get(Role::Label, "协议绑定").rect();
    let chat = h.get(Role::RadioButton, "聊天").rect();
    let decision = h.get(Role::RadioButton, "决策").rect();
    assert!(
        chat.x >= binding_label.x + binding_label.w,
        "聊天 Tab 应在标题右侧"
    );
    assert!(
        chat.x - (binding_label.x + binding_label.w) < 60.0,
        "聊天 Tab 应挨着标题/提示图标，gap={}",
        chat.x - (binding_label.x + binding_label.w)
    );
    assert!(
        (chat.y + chat.h / 2.0 - (binding_label.y + binding_label.h / 2.0)).abs() < 6.0,
        "聊天 Tab 应与协议绑定标题同行"
    );
    assert!(
        dialog.x + dialog.w - (decision.x + decision.w) > 200.0,
        "决策 Tab 不应再贴弹窗右边缘，right_gap={}",
        dialog.x + dialog.w - (decision.x + decision.w)
    );

    let pricing_label = h.get(Role::Label, "定价").rect();
    let cny = h.get(Role::RadioButton, "人民币").rect();
    let usd = h.get(Role::RadioButton, "美元").rect();
    let cny_gap = cny.x - (pricing_label.x + pricing_label.w);
    assert!(
        (4.0..=20.0).contains(&cny_gap),
        "币种 Tab 与定价标题间距应约 8px，实测 {cny_gap}"
    );
    assert!(
        (cny.y + cny.h / 2.0 - (pricing_label.y + pricing_label.h / 2.0)).abs() < 6.0,
        "币种 Tab 应与定价标题同行"
    );
    assert!(
        dialog.x + dialog.w - (usd.x + usd.w) > 200.0,
        "美元 Tab 不应再贴弹窗右边缘，right_gap={}",
        dialog.x + dialog.w - (usd.x + usd.w)
    );

    // 英文同样左移。
    let mut o = open(make_provider(json!({})), Lang::En);
    let h = &mut o.h;
    click_named(h, Role::Button, "Edit model Alpha/m1");
    h.frame();
    let dialog = h.get(Role::Dialog, "Edit model").rect();
    let binding_label = h.get(Role::Label, "Protocol binding").rect();
    let chat = h.get(Role::RadioButton, "Chat").rect();
    assert!(chat.x > binding_label.x && chat.x - (binding_label.x + binding_label.w) < 60.0);
    let usd = h.get(Role::RadioButton, "USD").rect();
    assert!(dialog.x + dialog.w - (usd.x + usd.w) > 200.0);
}

/// 在弹窗右侧窄条中定位滚动条滑块（纯竖向连续同色的细长色块，排除输入框内部与边框），
/// 返回滑块中心 x、采样行 y、该行的水平像素宽度。
fn find_scrollbar_thumb(
    snap: &cpui::Snapshot,
    x_start: usize,
    x_end: usize,
    y0: usize,
    y1: usize,
) -> Option<(f32, usize, f32)> {
    let w = snap.width as usize;
    let px = |x: usize, y: usize| snap.pixels[y * w + x];
    // 背景色 = 采样条带内出现次数最多的颜色。
    let mut counts = std::collections::HashMap::new();
    for y in y0..y1 {
        for x in x_start..x_end {
            *counts.entry(px(x, y)).or_insert(0usize) += 1;
        }
    }
    let bg = counts.into_iter().max_by_key(|(_, n)| *n).map(|(c, _)| c)?;

    let mut best: Option<(usize, usize, f32)> = None; // (x, run_mid_y, width)
    for x in x_start..x_end {
        let mut run_start = y0;
        while run_start < y1 {
            let color = px(x, run_start);
            if color == bg {
                run_start += 1;
                continue;
            }
            let mut run_end = run_start + 1;
            while run_end < y1 && px(x, run_end) == color {
                run_end += 1;
            }
            let len = run_end - run_start;
            if len >= 40 {
                let y_mid = run_start + len / 2;
                // 滑块在垂直中段的水平截面是纯色实心；输入框内部同色宽度会达数百像素，排除。
                let mut left = x;
                while left > x_start && px(left - 1, y_mid) == color {
                    left -= 1;
                }
                let mut right = x + 1;
                while right < x_end && px(right, y_mid) == color {
                    right += 1;
                }
                let width = (right - left) as f32;
                if width <= 16.0 {
                    best = Some((left + (right - left) / 2, y_mid, width));
                }
            }
            run_start = run_end;
        }
    }
    best.map(|(x, y, width)| (x as f32, y, width))
}

#[test]
fn dialog_scrollbar_thumb_is_thin_at_rest_and_on_edge() {
    let mut o = open(make_provider(json!({})), Lang::Zh);
    let h = &mut o.h;
    click_named(h, Role::Button, "编辑模型 Alpha/m1");
    h.frame();
    h.advance(std::time::Duration::from_millis(300));
    h.frame();

    let dialog = h.get(Role::Dialog, "编辑模型").rect();
    // 先把鼠标移到弹窗内靠左位置，确保滚动条已淡入且处于非边缘悬停的常态宽度。
    h.move_to((dialog.x + dialog.w * 0.45, dialog.y + 90.0));
    h.advance(std::time::Duration::from_millis(400));
    h.frame();

    let measure = |h: &Harness<DesktopApp>| {
        let snap = h.snapshot();
        let right = dialog.x as usize + dialog.w as usize;
        let y0 = (dialog.y + 100.0) as usize;
        let y1 = (dialog.y + 420.0) as usize;
        find_scrollbar_thumb(snap, right - 42, right - 3, y0, y1)
            .expect("弹窗右侧应存在可测量的滚动条滑块")
    };

    let (x_center, y_mid, rest_w) = measure(h);
    assert!(
        (2.5..=5.2).contains(&rest_w),
        "滚动条常态宽度应约 4 逻辑像素（修复前为 6），实测 {rest_w}"
    );

    // 鼠标移入滑块所在右侧边缘：宽度平滑加宽到 6（修复前为 10）。
    h.move_to((x_center, y_mid as f32));
    h.advance(std::time::Duration::from_millis(400));
    h.frame();
    let (_, _, edge_w) = measure(h);
    assert!(
        (5.0..=7.2).contains(&edge_w),
        "滚动条悬停边缘宽度应约 6 逻辑像素（修复前为 10），实测 {edge_w}"
    );
    assert!(
        edge_w >= rest_w + 1.0,
        "边缘悬停应比常态略宽：{rest_w} -> {edge_w}"
    );
}
#[test]
fn model_form_smart_button_top_right_and_badge_beside_label_green() {
    // 供应商已有 gpt-5.4：可同时验证「命中徽标 + 重名错误」共存时 Field 原生错误仍生效。
    let mut o = open(
        make_provider(json!({"models": ["m1", "gpt-5.4"]})),
        Lang::Zh,
    );
    let h = &mut o.h;
    click_named(h, Role::Button, "添加模型");
    h.frame();
    h.advance(std::time::Duration::from_millis(200));
    h.frame();

    let dialog = h.get(Role::Dialog, "添加模型").rect();
    let smart_btn = h.get(Role::Button, "智能配置").rect();
    let close_btn = h.get(Role::Button, "关闭弹窗").rect();

    // 右上角区域：弹窗右半部、顶部标题行高度，紧挨关闭叉号左侧且垂直对齐。
    assert!(
        smart_btn.x > dialog.x + dialog.w * 0.5,
        "智能配置应在右半区"
    );
    assert!(smart_btn.y < dialog.y + 60.0, "智能配置应在顶部标题区");
    let gap_to_close = close_btn.x - (smart_btn.x + smart_btn.w);
    assert!(
        (4.0..=24.0).contains(&gap_to_close),
        "智能配置应在关闭叉号左侧且紧邻，水平间距实测 {gap_to_close}"
    );
    assert!(
        (smart_btn.y + smart_btn.h / 2.0 - (close_btn.y + close_btn.h / 2.0)).abs() < 2.0,
        "智能配置应与右上角关闭按钮同高对齐"
    );
    assert!(h.get(Role::Button, "智能配置").node.is_disabled());
    assert!(h.find(Role::Label, "已智能匹配到模型信息").is_none());

    // 禁用态 tooltip 向左弹出且不覆盖按钮/叉号。
    h.hover(Role::Button, "智能配置");
    h.advance(std::time::Duration::from_millis(400));
    h.frame();
    let tooltip_labels: Vec<_> = h
        .all(Role::Label)
        .into_iter()
        .filter(|el| el.name() == Some("根据模型名称匹配内置模型信息"))
        .collect();
    assert_eq!(tooltip_labels.len(), 1, "禁用态悬停只弹一层提示");
    let tr = tooltip_labels[0].rect();
    assert!(
        tr.x + tr.w <= smart_btn.x + 2.0,
        "tooltip 应在按钮左侧展开：tooltip.right={} btn.x={}",
        tr.x + tr.w,
        smart_btn.x
    );

    // 输入命中且非重名模型：徽标用新文案放在「模型名称」标签旁（标签行，输入框上方）。
    fill_input(h, "模型名称", "gpt-5.4-mini");
    let input_rect = h.get(Role::TextInput, "模型名称").rect();
    let badge_rect = h.get(Role::Label, "已智能匹配到模型信息").rect();
    // Field 标签文字非独立 Access 节点；「模型名称」约 52px 宽 + 8px 间距，
    // 徽标左缘应在输入框左缘右侧约 50~80px 处（紧贴标签文字而非远侧）。
    let offset_from_label_left = badge_rect.x - input_rect.x;
    assert!(
        (40.0..=85.0).contains(&offset_from_label_left),
        "徽标应紧邻「模型名称」标签文字右侧，距左缘 {offset_from_label_left}"
    );
    assert!(
        badge_rect.y + badge_rect.h <= input_rect.y + 1.0,
        "徽标应在标签行（输入框上方），badge.bottom={} input.top={}",
        badge_rect.y + badge_rect.h,
        input_rect.y
    );
    assert!(!has_text(h, "已匹配到智能配置"), "旧徽标文案不再出现");

    // 徽标渲染为绿色（success 色调：G 通道明显高于 R；中性灰徽标 G≈R 会失败）。
    let snap = h.snapshot();
    let sw = snap.width as usize;
    let x0 = (badge_rect.x + 2.0).max(0.0) as usize;
    let x1 = (badge_rect.x + badge_rect.w - 2.0) as usize;
    let y0 = (badge_rect.y + 2.0).max(0.0) as usize;
    let y1 = (badge_rect.y + badge_rect.h - 2.0) as usize;
    let (mut sum_r, mut sum_g, mut n) = (0u64, 0u64, 0u64);
    for y in y0..y1 {
        for x in x0..x1 {
            let p = snap.pixels[y * sw + x];
            sum_r += ((p >> 16) & 0xff) as u64;
            sum_g += ((p >> 8) & 0xff) as u64;
            n += 1;
        }
    }
    let avg_g_minus_r = (sum_g as f64 - sum_r as f64) / n.max(1) as f64;
    assert!(
        avg_g_minus_r >= 6.0,
        "匹配徽标应为绿色调（G-R >= 6），实测平均 G-R = {avg_g_minus_r}"
    );

    // 与重名错误同时存在：错误红字与徽标都显示，确认按钮禁用（原生 Field 错误行为保留）。
    fill_input(h, "模型名称", "gpt-5.4");
    assert!(has_text(h, "模型名称已存在。"));
    assert!(h.get(Role::Label, "已智能匹配到模型信息").rect().w > 0.0);
    assert!(h.get(Role::Button, "添加").node.is_disabled());

    // 点击右上角「智能配置」后模型名（非手改项）不变，上下文按目录写入。
    click_named(h, Role::Button, "智能配置");
    h.frame();
    assert_eq!(
        h.get(Role::TextInput, "模型名称").node.value(),
        Some("gpt-5.4")
    );
    assert_eq!(
        h.get(Role::TextInput, "上下文窗口").node.value(),
        Some("1050000")
    );
}
