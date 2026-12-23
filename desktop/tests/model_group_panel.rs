//! P5 聚合模型编辑面板（L3，移植 `model-group-panel.test.tsx` 13 项 +
//! L5 缺陷回归）：聚合名 / 路由策略 / 目标模型池（拖拽手柄、权重、状态圆点、
//! 定时落库）、快捷添加弹窗、自定义添加草稿行、供应商变更草稿态。

mod support;

use cpui::Key;
use cpui_test::{Harness, Role};
use serde_json::json;
use wr_viewmodel::config::normalize_config;
use wr_viewmodel::dto::config::{ModelGroupConfig, ModelGroupTarget};
use wr_viewmodel::dto::providers::GatewayProviderConfig;

use support::{client_for, harness, ready_state, shared_rpc};
use wrouter_desktop::app::{AppState, DesktopApp};
use wrouter_desktop::features::config::ConfigKernel;
use wrouter_desktop::features::shell::{ModelManagementTab, Route};
use wrouter_desktop::ui::i18n::Lang;

fn provider(id: &str, name: &str, models: &[&str]) -> GatewayProviderConfig {
    serde_json::from_value(json!({
        "id": id,
        "name": name,
        "models": models,
    }))
    .expect("测试供应商可反序列化")
}

fn target(provider_id: &str, model: &str) -> ModelGroupTarget {
    ModelGroupTarget {
        model: model.to_owned(),
        provider_id: provider_id.to_owned(),
        ..Default::default()
    }
}

fn group(id: &str, name: &str, targets: Vec<ModelGroupTarget>) -> ModelGroupConfig {
    ModelGroupConfig {
        id: id.to_owned(),
        name: name.to_owned(),
        enabled: Some(true),
        strategy: Some("first".to_owned()),
        targets,
        ..Default::default()
    }
}

fn default_providers() -> Vec<GatewayProviderConfig> {
    vec![
        provider("p1", "Primary", &["gpt-4o", "m1"]),
        provider("p2", "Secondary", &["gpt-4o"]),
    ]
}

fn default_group() -> ModelGroupConfig {
    group(
        "g1",
        "smart-router",
        vec![target("p1", "gpt-4o"), target("p2", "gpt-4o")],
    )
}

fn model_state(
    providers: Vec<GatewayProviderConfig>,
    groups: Vec<ModelGroupConfig>,
    lang: Lang,
) -> AppState {
    let mut state = ready_state(lang);
    let mut config = support::sample_config();
    config.providers = providers;
    config.api_keys = Vec::new();
    config.model_groups = groups;
    state.config = ConfigKernel::ready(normalize_config(config));
    state
}

fn open(state: AppState) -> Harness<DesktopApp> {
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.app.ui_state.navigate(Route::Providers);
    h.app.ui_state.model_management_tab = ModelManagementTab::ModelGroups;
    h.frame();
    h.frame();
    h
}

fn buttons_named(h: &Harness<DesktopApp>, name: &str) -> usize {
    h.all(Role::Button)
        .into_iter()
        .filter(|button| button.name() == Some(name))
        .count()
}

fn click_button_nth(h: &mut Harness<DesktopApp>, name: &str, nth: usize) {
    let element = h
        .all(Role::Button)
        .into_iter()
        .filter(|button| button.name() == Some(name))
        .nth(nth)
        .unwrap_or_else(|| panic!("找不到第 {nth} 个按钮 {name}"));
    h.click_at(element.center());
}

fn combo_nth(h: &Harness<DesktopApp>, name: &str, nth: usize) -> cpui_test::Element {
    h.all(Role::ComboBox)
        .into_iter()
        .filter(|combo| combo.name() == Some(name))
        .nth(nth)
        .unwrap_or_else(|| {
            panic!(
                "找不到第 {nth} 个下拉 {name}，现有={:?}",
                h.all(Role::ComboBox)
                    .iter()
                    .filter_map(|combo| combo.name().map(str::to_owned))
                    .collect::<Vec<_>>()
            )
        })
}

fn choose_combo_nth(h: &mut Harness<DesktopApp>, name: &str, nth: usize, option: &str) {
    let element = combo_nth(h, name, nth);
    h.click_at(element.center());
    h.click(Role::ListBoxOption, option);
    h.frame();
}

fn fill_input_nth(h: &mut Harness<DesktopApp>, name: &str, nth: usize, value: &str) {
    let element = h
        .all(Role::TextInput)
        .into_iter()
        .filter(|input| input.name() == Some(name))
        .nth(nth)
        .unwrap_or_else(|| panic!("找不到第 {nth} 个输入框 {name}"));
    h.click_at(element.center());
    h.shortcut(cpui::Shortcut::command('a'));
    h.type_text(value);
}

fn fill(h: &mut Harness<DesktopApp>, name: &str, value: &str) {
    h.click(Role::TextInput, name);
    h.shortcut(cpui::Shortcut::command('a'));
    h.type_text(value);
}

// ---------------------------------------------------------------------------
// 编辑模式（即时落库）10 项
// ---------------------------------------------------------------------------

#[test]
fn renders_group_name_and_target_rows() {
    let h = open(model_state(
        default_providers(),
        vec![default_group()],
        Lang::En,
    ));
    let name_input = h.get(Role::TextInput, "Group name");
    assert_eq!(name_input.node.value(), Some("smart-router"));
    assert_eq!(buttons_named(&h, "Remove target"), 2);
}

#[test]
fn group_name_has_readonly_prefix_and_sections_are_routing_strategy_and_target_pool() {
    let h = open(model_state(
        default_providers(),
        vec![default_group()],
        Lang::En,
    ));
    assert!(support::has_label(&h, "WRouter"), "只读 WRouter 前缀");
    assert!(support::has_label(&h, "Routing strategy"));
    assert!(support::has_label(&h, "Target model pool"));
    for removed in [
        "Target models",
        "Strategy",
        "Aggregate strategy",
        "Routing targets",
        "Routing model list",
    ] {
        assert!(
            !support::has_label(&h, removed),
            "旧章节名不再出现: {removed}"
        );
    }
}

#[test]
fn priority_has_no_number_input_and_weight_commits_on_blur_or_enter() {
    let state = model_state(default_providers(), vec![default_group()], Lang::En);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client.clone()));
    h.app.ui_state.navigate(Route::Providers);
    h.app.ui_state.model_management_tab = ModelManagementTab::ModelGroups;
    h.frame();
    h.frame();

    assert_eq!(buttons_named(&h, "Priority"), 0, "优先级不再有数字输入");
    assert!(
        support::has_label(&h, "Load balancing weight"),
        "权重标签恒显示"
    );
    let weights = h
        .all(Role::TextInput)
        .into_iter()
        .filter(|input| input.name() == Some("Load balancing weight"))
        .count();
    assert_eq!(weights, 2, "每个目标行一个权重输入");

    let saves_before = client.count(ApiMethod::SaveConfig);
    fill_input_nth(&mut h, "Load balancing weight", 0, "5");
    assert_eq!(
        client.count(ApiMethod::SaveConfig),
        saves_before,
        "逐键输入不落库（失焦 / 回车才提交）"
    );
    h.key(Key::Tab);
    h.frame();
    assert_eq!(client.count(ApiMethod::SaveConfig), saves_before + 1);
    let saved = h.app.state.config.saved().unwrap();
    assert_eq!(saved.model_groups[0].targets[0].weight, Some(5.0));
}

use wrouter_desktop::client::management::ApiMethod;

#[test]
fn duplicate_targets_are_disabled_at_option_level_across_providers_allowed() {
    let draft = group(
        "g1",
        "smart-router",
        vec![
            target("p1", "gpt-4o"),
            target("p1", "m1"),
            target("p2", "gpt-4o"),
        ],
    );
    let mut h = open(model_state(default_providers(), vec![draft], Lang::En));

    // 行 2（p1/m1）：同供应商 p1 的 gpt-4o 已被行 1 占用 → 选项禁用；自身 m1 可选。
    let row2 = combo_nth(&h, "Model", 1);
    h.click_at(row2.center());
    let gpt = h.get(Role::ListBoxOption, "gpt-4o");
    let m1 = h.get(Role::ListBoxOption, "m1");
    assert!(gpt.node.is_disabled(), "重复模型在选项级禁用");
    assert!(!m1.node.is_disabled(), "自身当前模型可选");
    h.key(Key::Escape);
    h.frame();

    // 行 3（p2/gpt-4o）：跨供应商同名不受限。
    let row3 = combo_nth(&h, "Model", 2);
    h.click_at(row3.center());
    let gpt_cross = h.get(Role::ListBoxOption, "gpt-4o");
    assert!(!gpt_cross.node.is_disabled(), "跨供应商同名不受限");
}

#[test]
fn custom_add_appends_unsaved_rows_and_removes_them() {
    let state = model_state(default_providers(), vec![default_group()], Lang::En);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client.clone()));
    h.app.ui_state.navigate(Route::Providers);
    h.app.ui_state.model_management_tab = ModelManagementTab::ModelGroups;
    h.frame();
    h.frame();
    let saves_before = client.count(ApiMethod::SaveConfig);

    h.click(Role::Button, "Custom add");
    h.click(Role::Button, "Custom add");
    assert_eq!(buttons_named(&h, "Remove target"), 4, "追加两条未保存行");
    assert_eq!(
        h.app.ui_state.model_groups.drafts.len(),
        2,
        "未保存行只存在于界面草稿"
    );
    assert_eq!(
        client.count(ApiMethod::SaveConfig),
        saves_before,
        "未选齐不落库"
    );

    click_button_nth(&mut h, "Remove target", 3);
    h.frame();
    click_button_nth(&mut h, "Remove target", 2);
    h.frame();
    assert_eq!(buttons_named(&h, "Remove target"), 2);
    assert!(h.app.ui_state.model_groups.drafts.is_empty());
}

#[test]
fn quick_add_dialog_selects_all_providers_and_adds_checked_subset() {
    let draft = group("g1", "smart-router", vec![target("p1", "gpt-4o")]);
    let mut h = open(model_state(default_providers(), vec![draft], Lang::En));
    h.click(Role::Button, "Quick add");
    h.frame();
    assert!(h.find(Role::Dialog, "Quick add target models").is_some());
    assert!(support::has_label(
        &h,
        "Pick a model name and check the providers to add; one target will be added per checked provider."
    ));
    choose_combo_nth(&mut h, "Select model", 0, "gpt-4o");
    let primary = h.get(Role::CheckBox, "Primary");
    let secondary = h.get(Role::CheckBox, "Secondary");
    assert!(format!("{:?}", primary.node.toggled()).contains("True"));
    assert!(format!("{:?}", secondary.node.toggled()).contains("True"));
    // 取消勾选 Primary → 只添加 Secondary。
    h.click(Role::CheckBox, "Primary");
    h.frame();
    h.click(Role::Button, "Add");
    h.frame();
    assert!(h.find(Role::Dialog, "Quick add target models").is_none());
    let saved = h.app.state.config.saved().unwrap();
    let targets = &saved.model_groups[0].targets;
    assert_eq!(targets.len(), 2);
    assert_eq!(targets[1].provider_id, "p2");
    assert_eq!(targets[1].model, "gpt-4o");
}

#[test]
fn availability_dot_marks_missing_provider_and_model() {
    let draft = group(
        "g1",
        "smart-router",
        vec![
            target("ghost", "m1"),
            target("p1", "gone"),
            target("p1", "m1"),
        ],
    );
    let h = open(model_state(default_providers(), vec![draft], Lang::En));
    assert_eq!(
        support::labels(&h)
            .iter()
            .filter(|label| label.as_str() == "Warning")
            .count(),
        2,
        "失效行带琥珀警示，labels={:?}",
        support::labels(&h)
    );
    // 失效目标的现值保留在选项里（供应商下拉如实显示 ghost / 模型下拉显示 gone）。
    let ghost_provider = combo_nth(&h, "Provider", 0);
    assert_eq!(ghost_provider.node.value(), Some("ghost"));
    let gone_model = combo_nth(&h, "Model", 1);
    assert_eq!(gone_model.node.value(), Some("gone"));
    let ok_provider = combo_nth(&h, "Provider", 2);
    assert_eq!(ok_provider.node.value(), Some("Primary"));
}

#[test]
fn header_has_enable_toggle_and_delete_without_save_or_cancel() {
    let h = open(model_state(
        default_providers(),
        vec![default_group()],
        Lang::En,
    ));
    assert!(support::has_label(&h, "WRouter/smart-router"));
    assert!(h.find(Role::Button, "Enabled").is_some());
    assert!(h.find(Role::Button, "Disabled").is_some());
    assert!(h.find(Role::Button, "Delete model group").is_some());
    assert!(h.find(Role::Button, "Save").is_none());
    assert!(h.find(Role::Button, "Cancel").is_none());
}

#[test]
fn duplicate_group_name_conflict_is_flagged_live() {
    let groups = vec![
        default_group(),
        group("g2", "beta", vec![target("p1", "m1")]),
    ];
    let mut h = open(model_state(default_providers(), groups, Lang::En));
    assert!(!support::has_label(&h, "Model group name already exists."));
    fill(&mut h, "Group name", "BETA");
    assert!(
        support::has_label(&h, "Model group name already exists."),
        "重名即时提示（未提交也跟随输入），labels={:?}",
        support::labels(&h)
    );
}

#[test]
fn group_name_commits_on_enter_with_new_name() {
    let state = model_state(default_providers(), vec![default_group()], Lang::En);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.app.ui_state.navigate(Route::Providers);
    h.app.ui_state.model_management_tab = ModelManagementTab::ModelGroups;
    h.frame();
    h.frame();

    fill(&mut h, "Group name", "renamed-group");
    assert_eq!(
        h.app.state.config.draft().unwrap().model_groups[0].name,
        "smart-router",
        "未提交前不落库"
    );
    h.key(Key::Enter);
    h.frame();
    let saved = h.app.state.config.saved().unwrap();
    assert_eq!(saved.model_groups[0].name, "renamed-group");
    assert!(support::has_label(&h, "WRouter/renamed-group"));
}

#[test]
fn removes_target_row_and_toggles_group_enabled() {
    let state = model_state(default_providers(), vec![default_group()], Lang::En);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.app.ui_state.navigate(Route::Providers);
    h.app.ui_state.model_management_tab = ModelManagementTab::ModelGroups;
    h.frame();
    h.frame();

    click_button_nth(&mut h, "Remove target", 1);
    h.frame();
    let saved = h.app.state.config.saved().unwrap();
    assert_eq!(saved.model_groups[0].targets.len(), 1, "删除目标即时落库");
    assert_eq!(saved.model_groups[0].targets[0].provider_id, "p1");

    h.click(Role::Button, "Disabled");
    h.frame();
    let saved = h.app.state.config.saved().unwrap();
    assert_eq!(saved.model_groups[0].enabled, Some(false), "启停即时落库");
}

// ---------------------------------------------------------------------------
// 空目标组（1 项）与删除按钮（1 项）
// ---------------------------------------------------------------------------

#[test]
fn empty_target_group_renders_hint_and_keeps_editor_controls() {
    let draft = group("g1", "smart-router", vec![]);
    let h = open(model_state(default_providers(), vec![draft], Lang::En));
    assert!(support::has_label(&h, "No target models yet"));
    assert!(h.find(Role::Button, "Delete model group").is_some());
    assert!(h.find(Role::Button, "Enabled").is_some());
    assert!(h.find(Role::Button, "Disabled").is_some());
}

#[test]
fn delete_button_is_always_shown_and_asks_for_confirmation() {
    let state = model_state(default_providers(), vec![default_group()], Lang::En);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.app.ui_state.navigate(Route::Providers);
    h.app.ui_state.model_management_tab = ModelManagementTab::ModelGroups;
    h.frame();
    h.frame();
    assert!(h.find(Role::Button, "Delete model group").is_some());
    h.click(Role::Button, "Delete model group");
    h.frame();
    assert!(
        h.find(Role::Dialog, "Delete model group").is_some(),
        "删除前二次确认"
    );
    h.click(Role::Button, "Delete");
    h.frame();
    let saved = h.app.state.config.saved().unwrap();
    assert!(saved.model_groups.is_empty(), "确认后删除落库");
    assert!(support::has_label(&h, "No model groups configured"));
}

// ---------------------------------------------------------------------------
// 缺陷回归 L5：只改供应商时行进入未选齐草稿态，选齐模型后才落库
// ---------------------------------------------------------------------------

#[test]
fn l5_changing_provider_keeps_row_as_draft_until_model_chosen() {
    let providers = vec![
        provider("p1", "Primary", &["gpt-4o", "m1"]),
        provider("p2", "Secondary", &["gpt-4o"]),
        provider("p3", "Third", &["gpt-4o", "m3"]),
    ];
    let state = model_state(providers, vec![default_group()], Lang::En);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client.clone()));
    h.app.ui_state.navigate(Route::Providers);
    h.app.ui_state.model_management_tab = ModelManagementTab::ModelGroups;
    h.frame();
    h.frame();
    let saves_before = client.count(ApiMethod::SaveConfig);

    // 只改行 1 的供应商：行保留并进入未选齐草稿态，不落库。
    choose_combo_nth(&mut h, "Provider", 0, "Third");
    assert_eq!(
        client.count(ApiMethod::SaveConfig),
        saves_before,
        "只改供应商不写配置"
    );
    assert_eq!(buttons_named(&h, "Remove target"), 2, "行没有被删掉");
    assert_eq!(combo_nth(&h, "Provider", 0).node.value(), Some("Third"));
    assert_eq!(
        combo_nth(&h, "Model", 0).node.value(),
        Some("Select model"),
        "模型未选齐"
    );
    let draft = h.app.state.config.draft().unwrap();
    assert_eq!(
        draft.model_groups[0].targets[0].provider_id, "p1",
        "配置仍保留原目标，直到选齐模型"
    );

    // 选齐模型后才落库：原位置替换为 p3/m3，保留后续行优先级。
    choose_combo_nth(&mut h, "Model", 0, "m3");
    assert_eq!(client.count(ApiMethod::SaveConfig), saves_before + 1);
    let saved = h.app.state.config.saved().unwrap();
    let targets = &saved.model_groups[0].targets;
    assert_eq!(targets.len(), 2);
    assert_eq!(targets[0].provider_id, "p3");
    assert_eq!(targets[0].model, "m3");
    assert_eq!(targets[0].priority, Some(0));
    assert_eq!(targets[1].provider_id, "p2");
    assert_eq!(targets[1].priority, Some(1));
    assert!(
        h.app.ui_state.model_groups.drafts.is_empty(),
        "落库后清掉草稿行"
    );
}

#[test]
fn drag_reorder_target_rows_commits_new_order() {
    let state = model_state(default_providers(), vec![default_group()], Lang::En);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client.clone()));
    h.app.ui_state.navigate(Route::Providers);
    h.app.ui_state.model_management_tab = ModelManagementTab::ModelGroups;
    h.frame();
    h.frame();

    // 两个目标行的拖拽手柄位置：用行内 Provider 下拉中心上方一点作为抓取点
    // （下拉是控件，不触发拖拽；行容器背景区域才是拖拽起点）。
    let row0 = combo_nth(&h, "Provider", 0);
    let row1 = combo_nth(&h, "Provider", 1);
    let from = (row0.rect().x - 6.0, row0.center().1);
    let to = (row1.rect().x - 6.0, row1.rect().y + row1.rect().h + 2.0);
    h.drag_at(from, to);
    h.frame();
    h.frame();
    let draft = h.app.state.config.draft().unwrap();
    let targets = &draft.model_groups[0].targets;
    if targets[0].provider_id == "p2" {
        assert_eq!(targets[0].priority, Some(0));
        assert_eq!(targets[1].provider_id, "p1");
        assert_eq!(targets[1].priority, Some(1));
        assert!(client.count(ApiMethod::SaveConfig) >= 1);
    } else {
        panic!(
            "拖拽后顺序应改变，实际 targets={:?}（from={from:?} to={to:?}）",
            targets
                .iter()
                .map(|target| (target.provider_id.clone(), target.priority))
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn group_list_row_matches_provider_row_style_and_right_actions_toggle() {
    let state = model_state(default_providers(), vec![default_group()], Lang::En);
    let rpc = shared_rpc(&state);
    let client = client_for(&rpc);
    let mut h = harness(DesktopApp::for_harness_with_client(state, client));
    h.app.ui_state.navigate(Route::Providers);
    h.app.ui_state.model_management_tab = ModelManagementTab::ModelGroups;
    h.frame();
    h.frame();

    let row = h.get(Role::Button, "WRouter/smart-router · Enabled");
    let copy = h.get(Role::Button, "Copy");
    let toggle = h.get(Role::Button, "Disable");
    let rect = row.rect();
    assert!(
        (rect.h - 44.0).abs() <= 1.0,
        "聚合模型行高度应与供应商行一致（44）：{rect:?}"
    );
    let copy_center = copy.center();
    let toggle_center = toggle.center();
    assert!(
        copy_center.0 > rect.x + rect.w,
        "复制按钮应位于主内容右侧：copy={copy_center:?} row={rect:?}"
    );
    assert!(
        toggle_center.0 > copy_center.0,
        "启停点应位于复制按钮右侧：copy={copy_center:?} toggle={toggle_center:?}"
    );
    assert!(
        (toggle_center.1 - (rect.y + rect.h / 2.0)).abs() <= 1.0,
        "启停点应与行垂直居中：toggle={toggle_center:?} row={rect:?}"
    );

    // 自定义启停点保持点击可用并即时落库。
    h.click_at(toggle_center);
    h.frame();
    h.frame();
    assert_eq!(
        h.app.state.config.saved().unwrap().model_groups[0].enabled,
        Some(false)
    );
    assert!(
        h.find(Role::Button, "WRouter/smart-router · Disabled")
            .is_some()
    );
    assert!(h.find(Role::Button, "Enable").is_some());
}
