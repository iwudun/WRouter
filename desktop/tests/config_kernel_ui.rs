//! P3 配置保存内核的 L3 用例（设置域之外的最小表单）：状态机经 CPUI 最小表单
//! 驱动，修复项 S1（双写 / 不回滚）、S2（回包覆盖输入）、S3（未加载可编辑）逐条回归。

use std::time::Duration;

use cpui::accesskit::Toggled;
use cpui::{App, Key, Shortcut, Ui};
use cpui_test::{Harness, Role, Setup};
use wr_viewmodel::dto::AppConfig;

use wrouter_desktop::features::config::probe::{ProbeState, form};
use wrouter_desktop::features::config::{ConfigEffect, ConfigKernel, SaveRequest};
use wrouter_desktop::ui::{fonts, theme};

#[derive(Clone, Debug)]
enum SaveBehavior {
    AutoOk,
    AutoErr(String),
    Hold,
}

struct ProbeApp {
    kernel: ConfigKernel,
    form: ProbeState,
    save_behavior: SaveBehavior,
    save_requests: Vec<SaveRequest>,
    held_save: Option<SaveRequest>,
    load_generation: Option<u64>,
    load_started: bool,
}

fn probe_config() -> AppConfig {
    AppConfig {
        version: 2,
        ..Default::default()
    }
}

impl ProbeApp {
    fn loading() -> Self {
        Self {
            kernel: ConfigKernel::new(),
            form: ProbeState::new(),
            save_behavior: SaveBehavior::AutoOk,
            save_requests: Vec::new(),
            held_save: None,
            load_generation: None,
            load_started: false,
        }
    }

    fn loaded() -> Self {
        Self {
            kernel: ConfigKernel::ready(probe_config()),
            form: ProbeState::new(),
            save_behavior: SaveBehavior::AutoOk,
            save_requests: Vec::new(),
            held_save: None,
            load_generation: None,
            load_started: true,
        }
    }

    fn resolve_load(&mut self, result: Result<AppConfig, String>) {
        if let Some(generation) = self.load_generation.take() {
            let _ = self.kernel.apply_loaded(generation, result);
        }
    }

    fn respond_held_ok(&mut self) {
        if let Some(request) = self.held_save.take() {
            let config = request.config.clone();
            let _ = self
                .kernel
                .apply_save_result(request.request_id, Ok(config));
        }
    }

    fn flush_effects(&mut self, now: Duration) -> bool {
        let mut applied_sync = false;
        loop {
            let Some(effect) = self.kernel.take_effect(now) else {
                break;
            };
            match effect {
                ConfigEffect::SaveConfig(request) => {
                    assert!(
                        self.held_save.is_none(),
                        "同一时刻只能有一个在途保存（修 S1 双写）"
                    );
                    match &self.save_behavior {
                        SaveBehavior::AutoOk => {
                            let config = request.config.clone();
                            self.save_requests.push(request.clone());
                            applied_sync |= self
                                .kernel
                                .apply_save_result(request.request_id, Ok(config));
                        }
                        SaveBehavior::AutoErr(message) => {
                            self.save_requests.push(request.clone());
                            applied_sync |= self
                                .kernel
                                .apply_save_result(request.request_id, Err(message.clone()));
                        }
                        SaveBehavior::Hold => {
                            self.save_requests.push(request.clone());
                            self.held_save = Some(request);
                        }
                    }
                }
            }
        }
        applied_sync
    }
}

impl App for ProbeApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if !self.load_started {
            self.load_generation = Some(self.kernel.begin_load());
            self.load_started = true;
        }
        let now = ui.elapsed();
        let retry = form(ui, &mut self.form, &mut self.kernel, now);
        if retry {
            self.load_generation = Some(self.kernel.begin_load());
        }
        let applied_sync = self.flush_effects(now);
        if applied_sync {
            ui.request_repaint();
        }
        if let Some(due) = self.kernel.next_deadline() {
            ui.request_repaint_after(due.saturating_sub(now).max(Duration::from_millis(1)));
        }
    }
}

fn probe_harness(app: ProbeApp) -> Harness<ProbeApp> {
    let (theme, _) = theme::theme(false);
    Harness::with(
        Setup::new()
            .size(900.0, 600.0)
            .theme(theme)
            .fonts(fonts::font_set()),
        app,
    )
}

fn type_and_commit(h: &mut Harness<ProbeApp>, text: &str, replace: bool) {
    h.click(Role::TextInput, "Preferred provider");
    if replace {
        h.shortcut(Shortcut::command('a'));
    } else {
        h.key(Key::End);
    }
    h.type_text(text);
    h.key(Key::Enter);
}

#[test]
fn s3_unloaded_config_keeps_form_read_only_until_retry_succeeds() {
    let mut h = probe_harness(ProbeApp::loading());
    // 初始加载未返回：控件禁用。
    assert!(
        h.get(Role::TextInput, "Preferred provider")
            .node
            .is_disabled(),
        "配置未加载时输入框禁用（S3）"
    );
    assert!(
        h.get(Role::Switch, "Launch at login").node.is_disabled(),
        "配置未加载时开关禁用（S3）"
    );

    // 首次加载失败：保持只读并显示原因 + 重试。
    h.app.resolve_load(Err("读取配置失败: boom".to_owned()));
    h.frame();
    assert!(h.find(Role::Alert, "Config load failed").is_some());
    assert!(h.app.kernel.error().is_none());
    assert!(!h.app.kernel.can_edit(), "加载失败仍只读（S3）");
    assert!(
        h.get(Role::TextInput, "Preferred provider")
            .node
            .is_disabled()
    );
    assert!(h.app.save_requests.is_empty(), "只读期不得写配置");

    // 重试：进入加载态；成功后控件解禁。
    h.click(Role::Button, "Retry load");
    assert!(h.app.load_generation.is_some(), "重试发起新的 getConfig");
    assert!(
        h.get(Role::TextInput, "Preferred provider")
            .node
            .is_disabled()
    );
    let mut config = probe_config();
    config.preferred_provider = "alpha".to_owned();
    h.app.resolve_load(Ok(config));
    h.frame();
    assert!(h.app.kernel.can_edit());
    assert!(
        !h.get(Role::TextInput, "Preferred provider")
            .node
            .is_disabled()
    );
    assert!(!h.get(Role::Switch, "Launch at login").node.is_disabled());
    assert_eq!(
        h.get(Role::TextInput, "Preferred provider").node.value(),
        Some("alpha")
    );
}

#[test]
fn s1_rapid_edits_debounce_into_single_save() {
    let mut h = probe_harness(ProbeApp::loaded());
    h.app.save_behavior = SaveBehavior::Hold;

    type_and_commit(&mut h, "alpha", false);
    type_and_commit(&mut h, "beta", true);
    assert!(h.app.save_requests.is_empty(), "400ms 去抖未到期不保存");

    h.advance(Duration::from_millis(399));
    assert!(h.app.save_requests.is_empty(), "399ms 仍不保存");
    h.advance(Duration::from_millis(2));
    assert_eq!(
        h.app.save_requests.len(),
        1,
        "连续快速编辑只发一次保存（S1）"
    );
    assert_eq!(h.app.save_requests[0].config.preferred_provider, "beta");
    assert!(h.app.held_save.is_some(), "同一时刻只有一个在途保存");

    h.app.respond_held_ok();
    h.frame();
    assert_eq!(h.app.kernel.draft().unwrap().preferred_provider, "beta");
    assert!(!h.app.kernel.is_dirty());
    assert!(h.find(Role::Label, "Saved").is_some());
    h.advance(Duration::from_secs(2));
    assert_eq!(h.app.save_requests.len(), 1, "落库后不再重复保存");
}

#[test]
fn s1_action_failure_rolls_back_and_shows_reason() {
    let mut h = probe_harness(ProbeApp::loaded());
    h.app.save_behavior = SaveBehavior::AutoErr("保存被拒绝: 参数非法".to_owned());
    h.click(Role::Switch, "Launch at login");
    h.frame();
    assert_eq!(h.app.save_requests.len(), 1, "动作型编辑立即保存一次");
    assert_eq!(
        h.get(Role::Switch, "Launch at login").node.toggled(),
        Some(Toggled::False),
        "动作型保存失败且无更新编辑：回滚开关"
    );
    assert!(!h.app.kernel.draft().unwrap().launch_at_login);
    assert!(h.find(Role::Alert, "Save failed").is_some(), "显示失败原因");
    assert_eq!(h.app.kernel.error(), Some("保存被拒绝: 参数非法"));

    // 下一次编辑重试并成功。
    h.app.save_behavior = SaveBehavior::AutoOk;
    h.click(Role::Switch, "Launch at login");
    h.frame();
    assert_eq!(h.app.save_requests.len(), 2);
    assert_eq!(
        h.get(Role::Switch, "Launch at login").node.toggled(),
        Some(Toggled::True)
    );
    assert!(h.app.kernel.saved().unwrap().launch_at_login);
    assert!(h.app.kernel.error().is_none());
    assert!(h.find(Role::Alert, "Save failed").is_none());
}

#[test]
fn s2_save_response_does_not_overwrite_in_progress_edits() {
    let mut h = probe_harness(ProbeApp::loaded());
    h.app.save_behavior = SaveBehavior::Hold;

    type_and_commit(&mut h, "first", false);
    h.advance(Duration::from_millis(400));
    assert_eq!(h.app.save_requests.len(), 1);
    assert_eq!(h.app.save_requests[0].config.preferred_provider, "first");

    // 保存回包到达前继续编辑（S2 场景）。
    type_and_commit(&mut h, "second", true);
    let mut response = h.app.save_requests[0].config.clone();
    response.preferred_provider = "first".to_owned();
    let save_id = h.app.held_save.take().unwrap().request_id;
    h.app.kernel.apply_save_result(save_id, Ok(response));
    h.frame();
    assert_eq!(
        h.get(Role::TextInput, "Preferred provider").node.value(),
        Some("second"),
        "回包不得覆盖正在编辑的内容（S2）"
    );
    assert_eq!(h.app.kernel.draft().unwrap().preferred_provider, "second");
    assert_eq!(h.app.kernel.saved().unwrap().preferred_provider, "first");
    assert!(h.app.kernel.is_dirty());

    // 去抖到期后保存新编辑。
    h.app.save_behavior = SaveBehavior::AutoOk;
    h.advance(Duration::from_millis(400));
    assert_eq!(h.app.save_requests.len(), 2);
    assert_eq!(h.app.save_requests[1].config.preferred_provider, "second");
    h.frame();
    assert_eq!(h.app.kernel.saved().unwrap().preferred_provider, "second");
    assert!(!h.app.kernel.is_dirty());
}

#[test]
fn continuous_input_failure_keeps_draft_and_retries_on_next_edit() {
    let mut h = probe_harness(ProbeApp::loaded());
    h.app.save_behavior = SaveBehavior::AutoErr("网络错误".to_owned());

    type_and_commit(&mut h, "typed", false);
    h.advance(Duration::from_millis(400));
    h.frame();
    assert_eq!(h.app.save_requests.len(), 1);
    assert_eq!(
        h.get(Role::TextInput, "Preferred provider").node.value(),
        Some("typed"),
        "连续输入失败保留草稿内容（回滚会毁掉正在编辑的内容）"
    );
    assert_eq!(h.app.kernel.error(), Some("网络错误"));
    assert!(h.find(Role::Alert, "Save failed").is_some());

    h.app.save_behavior = SaveBehavior::AutoOk;
    type_and_commit(&mut h, " typed2", false);
    h.advance(Duration::from_millis(400));
    h.frame();
    assert_eq!(h.app.save_requests.len(), 2, "下一次编辑重试保存");
    assert_eq!(
        h.app.save_requests[1].config.preferred_provider,
        "typed typed2"
    );
    assert_eq!(
        h.app.kernel.saved().unwrap().preferred_provider,
        "typed typed2"
    );
    assert!(h.app.kernel.error().is_none());
    assert!(h.find(Role::Alert, "Save failed").is_none());
}
