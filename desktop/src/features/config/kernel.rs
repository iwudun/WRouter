//! 配置保存内核（方案 §3.2 / §7.1，修 S1、S2、S3）。
//!
//! 所有写配置的域共用这一份状态机：
//! - **两份配置**：`saved`（服务端权威）与 `draft`（带修订号的编辑副本）；
//! - **单一保存通道**：同一时刻只有一次 `saveConfig` 在途；动作型编辑立即保存，
//!   连续输入 400ms 去抖后保存；途中的新编辑只排队（修 S1：一次交互一个 RPC）；
//! - **回包不覆盖未保存编辑**：保存成功只更新 `saved`；仅当 `draft` 自本次保存后
//!   没有新修改（修订号一致）时才用回包替换 `draft`，SSE `config-changed` 触发的
//!   重取走同一规则（修 S2）；
//! - **失败处理**：动作型保存失败且没有更新编辑时把 `draft` 恢复为 `saved` 并显示
//!   原因；有更新编辑或连续输入失败时保留 `draft`、显示原因，下一次编辑时重试；
//! - **未加载即只读**：`getConfig` 成功之前 `can_edit()` 为假（修 S3），可以重试加载。
//!
//! 本模块是纯状态机：时间由调用方传入（`Duration`，生产取 `ui.elapsed()`，测试用
//! 确定性时钟），不读时钟也不碰网络；保存请求以 [`ConfigEffect::SaveConfig`] 交出。

use std::time::Duration;

use serde_json::Value;
use wr_viewmodel::config::normalize_config;
use wr_viewmodel::dto::AppConfig;
use wr_viewmodel::providers::mark_cleared_provider_api_keys;

/// 连续输入的去抖时长。
pub const SAVE_DEBOUNCE: Duration = Duration::from_millis(400);

/// 配置加载阶段。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigPhase {
    /// 尚未成功拿到 `getConfig`（首启或重试中）。
    Loading,
    /// 配置已就绪，可以编辑与保存。
    Ready,
    /// 首次加载失败（只读，可重试）。
    Failed(String),
}

/// `getConfig` 的落地结果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadOutcome {
    /// 代次已过期，丢弃。
    Ignored,
    /// 首启加载成功（或重试成功）。
    LoadedFirst,
    /// 静默刷新成功（配置已同步/保留草稿）。
    LoadedRefresh,
    /// 首次加载失败（进入只读）。
    FailedFirst(String),
    /// 静默刷新失败（保留旧配置，仅上报）。
    FailedRefresh(String),
}

/// 保存类型：动作型（立即保存、失败回滚）或连续输入（去抖、失败保留草稿）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveKind {
    Action,
    Continuous,
}

/// 外部保存通道（如 `saveApiKeys`）的乐观编辑快照：失败时回滚，成功时按修订号
/// 决定是否用回包替换草稿（S2）。
#[derive(Clone, Debug, PartialEq)]
pub struct OptimisticEdit {
    /// 编辑前的草稿修订号。
    pub base_revision: u64,
    /// 乐观编辑后的草稿修订号。
    pub revision: u64,
    /// 编辑前的草稿快照（失败回滚用）。
    pub previous: AppConfig,
}

/// 交给调用方发起一次 `saveConfig` RPC 的请求。
#[derive(Clone, Debug, PartialEq)]
pub struct SaveRequest {
    pub request_id: u64,
    pub kind: SaveKind,
    /// 已按 `mark_cleared_provider_api_keys` 处理过的完整配置载荷。
    pub config: AppConfig,
}

/// 内核向外产出的副作用。
#[derive(Clone, Debug, PartialEq)]
pub enum ConfigEffect {
    SaveConfig(SaveRequest),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SaveMode {
    /// 下一次可以保存时立刻发（动作型编辑）。
    Immediate,
    /// 到 `due` 再发（连续输入去抖）。
    Debounced { due: Duration },
}

#[derive(Clone, Debug)]
struct InFlight {
    request_id: u64,
    kind: SaveKind,
    /// 发起保存时的草稿修订号；回包到达时据此判断期间有没有新编辑。
    draft_revision: u64,
}

/// 配置保存内核。
#[derive(Debug)]
pub struct ConfigKernel {
    saved: Option<AppConfig>,
    draft: Option<AppConfig>,
    phase: ConfigPhase,
    draft_revision: u64,
    saved_revision: u64,
    load_generation: u64,
    in_flight: Option<InFlight>,
    save_mode: Option<SaveMode>,
    next_request_id: u64,
    error: Option<String>,
}

impl Default for ConfigKernel {
    fn default() -> Self {
        Self::new()
    }
}

impl ConfigKernel {
    pub fn new() -> Self {
        Self {
            saved: None,
            draft: None,
            phase: ConfigPhase::Loading,
            draft_revision: 0,
            saved_revision: 0,
            load_generation: 0,
            in_flight: None,
            save_mode: None,
            next_request_id: 0,
            error: None,
        }
    }

    /// 用给定配置构造已就绪的内核（测试与纯渲染夹具用）。
    pub fn ready(config: AppConfig) -> Self {
        let normalized = normalize_config(config);
        Self {
            saved: Some(normalized.clone()),
            draft: Some(normalized),
            phase: ConfigPhase::Ready,
            ..Self::new()
        }
    }

    pub fn phase(&self) -> &ConfigPhase {
        &self.phase
    }

    pub fn saved(&self) -> Option<&AppConfig> {
        self.saved.as_ref()
    }

    pub fn draft(&self) -> Option<&AppConfig> {
        self.draft.as_ref()
    }

    /// 最近一次保存失败的原因（成功保存或新编辑后清除）。
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn dismiss_error(&mut self) {
        self.error = None;
    }

    /// 配置已成功加载，允许编辑与保存（S3：未加载即只读）。
    pub fn can_edit(&self) -> bool {
        matches!(self.phase, ConfigPhase::Ready) && self.saved.is_some()
    }

    /// 草稿相对已保存版本是否有未落库修改。
    pub fn is_dirty(&self) -> bool {
        self.can_edit() && self.draft_revision != self.saved_revision
    }

    pub fn has_in_flight_save(&self) -> bool {
        self.in_flight.is_some()
    }

    /// 草稿修订号（界面层据其变化决定是否需要重绘）。
    pub fn revision(&self) -> u64 {
        self.draft_revision
    }

    /// 发起首次加载 / 重试加载，返回代次。
    pub fn begin_load(&mut self) -> u64 {
        self.load_generation = self.load_generation.wrapping_add(1);
        if self.saved.is_none() {
            self.phase = ConfigPhase::Loading;
        }
        self.error = None;
        self.load_generation
    }

    /// 发起静默刷新（SSE `config-changed`），返回代次；保留现有数据与草稿。
    pub fn begin_refresh(&mut self) -> u64 {
        self.load_generation = self.load_generation.wrapping_add(1);
        self.load_generation
    }

    /// 落地一次 `getConfig` 结果。
    pub fn apply_loaded(
        &mut self,
        generation: u64,
        result: Result<AppConfig, String>,
    ) -> LoadOutcome {
        if generation != self.load_generation {
            return LoadOutcome::Ignored;
        }
        match result {
            Ok(config) => {
                let normalized = normalize_config(config);
                if self.saved.is_none() {
                    self.saved = Some(normalized.clone());
                    self.draft = Some(normalized);
                    self.save_mode = None;
                    self.phase = ConfigPhase::Ready;
                    self.error = None;
                    LoadOutcome::LoadedFirst
                } else {
                    self.apply_server_config(normalized);
                    LoadOutcome::LoadedRefresh
                }
            }
            Err(message) => {
                if self.saved.is_none() {
                    self.phase = ConfigPhase::Failed(message.clone());
                    LoadOutcome::FailedFirst(message)
                } else {
                    LoadOutcome::FailedRefresh(message)
                }
            }
        }
    }

    /// 应用服务端权威配置（刷新回包）：无未保存编辑时不覆盖草稿，有未保存编辑时
    /// 只更新 `saved`（修 S2）。
    pub fn apply_server_config(&mut self, config: AppConfig) {
        let normalized = normalize_config(config);
        self.saved = Some(normalized.clone());
        if self.in_flight.is_none() && self.draft_revision == self.saved_revision {
            self.draft = Some(normalized);
        }
    }

    /// 动作型编辑（启停、增删、排序等）：乐观改草稿并立即保存。
    pub fn edit_action(&mut self, edit: impl FnOnce(&mut AppConfig)) -> bool {
        if !self.apply_edit(edit) {
            return false;
        }
        self.save_mode = Some(SaveMode::Immediate);
        true
    }

    /// 连续输入编辑（文本、数字等）：改草稿并 400ms 去抖保存。
    pub fn edit_input(&mut self, now: Duration, edit: impl FnOnce(&mut AppConfig)) -> bool {
        if !self.apply_edit(edit) {
            return false;
        }
        if !matches!(self.save_mode, Some(SaveMode::Immediate)) {
            self.save_mode = Some(SaveMode::Debounced {
                due: now + SAVE_DEBOUNCE,
            });
        }
        true
    }

    fn apply_edit(&mut self, edit: impl FnOnce(&mut AppConfig)) -> bool {
        if !self.can_edit() {
            return false;
        }
        let Some(draft) = self.draft.as_mut() else {
            return false;
        };
        edit(draft);
        let normalized = normalize_config(draft.clone());
        *self.draft.as_mut().expect("draft checked above") = normalized;
        self.draft_revision = self.draft_revision.wrapping_add(1);
        self.error = None;
        true
    }

    /// 若保存通道空闲且有待保存修改（动作型立即 / 连续输入到期），交出一次保存请求。
    pub fn take_effect(&mut self, now: Duration) -> Option<ConfigEffect> {
        if self.in_flight.is_some() || !self.can_edit() {
            return None;
        }
        if self.draft_revision == self.saved_revision {
            self.save_mode = None;
            return None;
        }
        let kind = match self.save_mode {
            Some(SaveMode::Immediate) => SaveKind::Action,
            Some(SaveMode::Debounced { due }) if now >= due => SaveKind::Continuous,
            _ => return None,
        };
        let draft = self.draft.as_ref()?;
        let saved = self.saved.as_ref()?;
        let payload = mark_cleared_provider_api_keys(draft, saved);
        self.next_request_id = self.next_request_id.wrapping_add(1);
        let request_id = self.next_request_id;
        self.in_flight = Some(InFlight {
            request_id,
            kind,
            draft_revision: self.draft_revision,
        });
        self.save_mode = None;
        Some(ConfigEffect::SaveConfig(SaveRequest {
            request_id,
            kind,
            config: payload,
        }))
    }

    /// 下一处定时唤醒时刻（去抖到期）；没有待处理定时保存时为 `None`。
    pub fn next_deadline(&self) -> Option<Duration> {
        if self.in_flight.is_some() || !self.can_edit() {
            return None;
        }
        if self.draft_revision == self.saved_revision {
            return None;
        }
        match self.save_mode {
            Some(SaveMode::Debounced { due }) => Some(due),
            _ => None,
        }
    }

    /// 外部保存通道（如 `saveApiKeys`）的乐观编辑：把编辑应用到草稿并递增修订号，
    /// 返回可交给 [`apply_optimistic_result`] 的回滚快照。不排 `saveConfig`。
    pub fn begin_optimistic_edit(
        &mut self,
        edit: impl FnOnce(&mut AppConfig),
    ) -> Option<OptimisticEdit> {
        if !self.can_edit() {
            return None;
        }
        let previous = self.draft.clone()?;
        let base_revision = self.draft_revision;
        if !self.apply_edit(edit) {
            return None;
        }
        Some(OptimisticEdit {
            base_revision,
            revision: self.draft_revision,
            previous,
        })
    }

    /// 落地一次外部保存通道的结果。
    ///
    /// - 成功：`saved` 更新为回包；期间无新编辑（修订号一致）时同步草稿（S2）。
    /// - 失败：恢复编辑前快照；若期间已有新编辑，只回滚 `APIKEYS` / `APIKEY`，
    ///   保留其他域的编辑，不把失败的密钥变更留在草稿里。
    pub fn apply_optimistic_result(
        &mut self,
        edit: &OptimisticEdit,
        result: Result<AppConfig, String>,
    ) {
        match result {
            Ok(config) => {
                let normalized = normalize_config(config);
                self.saved = Some(normalized.clone());
                self.saved_revision = edit.revision;
                if self.draft_revision == edit.revision {
                    self.draft = Some(normalized);
                    self.save_mode = None;
                }
                self.error = None;
            }
            Err(_message) => {
                if self.draft_revision == edit.revision {
                    self.draft = Some(edit.previous.clone());
                    self.draft_revision = edit.base_revision;
                    if self.draft_revision == self.saved_revision {
                        self.save_mode = None;
                    }
                } else if let Some(draft) = self.draft.as_mut() {
                    draft.api_keys = edit.previous.api_keys.clone();
                    draft.api_key = edit.previous.api_key.clone();
                }
            }
        }
    }

    /// 落地一次 `saveConfig` 结果。未知/过期 request id 返回 `false`。
    pub fn apply_save_result(
        &mut self,
        request_id: u64,
        result: Result<AppConfig, String>,
    ) -> bool {
        let Some(in_flight) = self.in_flight.take() else {
            return false;
        };
        if in_flight.request_id != request_id {
            // 不是当前在途请求：放回并忽略（单通道下正常不会发生）。
            self.in_flight = Some(in_flight);
            return false;
        }
        match result {
            Ok(config) => {
                let normalized = normalize_config(config);
                self.saved = Some(normalized.clone());
                self.saved_revision = in_flight.draft_revision;
                if self.draft_revision == self.saved_revision {
                    // 保存期间没有新编辑：用服务端回包替换草稿（含归一化结果）。
                    self.draft = Some(normalized);
                    self.save_mode = None;
                }
                // 有更新的编辑：保留草稿，排队中的保存模式不变（修 S2）。
                self.error = None;
            }
            Err(message) => {
                self.error = Some(message);
                // 失败后不自动重试：下一次编辑会重新排队。
                self.save_mode = None;
                if in_flight.kind == SaveKind::Action
                    && self.draft_revision == in_flight.draft_revision
                {
                    // 动作型且期间没有新编辑：回滚到已保存状态（修 S1 的不回滚）。
                    self.draft = self.saved.clone();
                    self.draft_revision = self.saved_revision;
                }
            }
        }
        true
    }
}

/// 测试与诊断用的适度配置样本。
pub fn sample_config(name: &str) -> AppConfig {
    normalize_config(AppConfig {
        preferred_provider: name.to_owned(),
        ..Default::default()
    })
}

/// 把任意 JSON 值解析为 `AppConfig`（`getConfig` / `saveConfig` 的回包）。
pub fn parse_config(value: &Value) -> Result<AppConfig, String> {
    serde_json::from_value::<AppConfig>(value.clone())
        .map_err(|error| format!("配置格式异常: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn t(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    fn loaded() -> ConfigKernel {
        let mut kernel = ConfigKernel::new();
        let generation = kernel.begin_load();
        assert_eq!(
            kernel.apply_loaded(generation, Ok(sample_config("alpha"))),
            LoadOutcome::LoadedFirst
        );
        kernel
    }

    fn take_save(kernel: &mut ConfigKernel, now: Duration) -> Option<SaveRequest> {
        kernel
            .take_effect(now)
            .map(|ConfigEffect::SaveConfig(request)| request)
    }

    #[test]
    fn unloaded_config_is_read_only_until_get_config_succeeds() {
        let mut kernel = ConfigKernel::new();
        assert!(!kernel.can_edit(), "加载前只读");
        assert!(!kernel.edit_action(|config| config.launch_at_login = true));
        assert!(!kernel.edit_input(t(0), |config| config.theme = "dark".to_owned()));
        assert!(take_save(&mut kernel, t(1000)).is_none());
        assert!(kernel.draft().is_none());

        let generation = kernel.begin_load();
        assert_eq!(kernel.phase(), &ConfigPhase::Loading);
        assert_eq!(
            kernel.apply_loaded(generation, Err("读取配置失败: boom".to_owned())),
            LoadOutcome::FailedFirst("读取配置失败: boom".to_owned())
        );
        assert_eq!(
            kernel.phase(),
            &ConfigPhase::Failed("读取配置失败: boom".to_owned())
        );
        assert!(!kernel.can_edit(), "加载失败仍只读（S3）");
        assert!(!kernel.edit_action(|config| config.launch_at_login = true));

        // 重试成功后可编辑。
        let generation = kernel.begin_load();
        assert_eq!(
            kernel.apply_loaded(generation, Ok(sample_config("alpha"))),
            LoadOutcome::LoadedFirst
        );
        assert!(kernel.can_edit());
        assert_eq!(kernel.draft().unwrap().preferred_provider, "alpha");
    }

    #[test]
    fn stale_load_result_is_ignored() {
        let mut kernel = ConfigKernel::new();
        let old = kernel.begin_load();
        let new = kernel.begin_load();
        assert_eq!(
            kernel.apply_loaded(old, Ok(sample_config("old"))),
            LoadOutcome::Ignored
        );
        assert!(!kernel.can_edit());
        assert_eq!(
            kernel.apply_loaded(new, Ok(sample_config("new"))),
            LoadOutcome::LoadedFirst
        );
        assert_eq!(kernel.draft().unwrap().preferred_provider, "new");
    }

    #[test]
    fn rapid_input_edits_debounce_into_one_save() {
        let mut kernel = loaded();
        assert!(kernel.edit_input(t(0), |config| config.preferred_provider = "a".to_owned()));
        assert!(take_save(&mut kernel, t(100)).is_none(), "去抖未到期不发");
        assert!(kernel.edit_input(t(200), |config| config.preferred_provider = "ab".to_owned()));
        assert!(
            take_save(&mut kernel, t(400)).is_none(),
            "新输入重置去抖计时"
        );
        assert_eq!(kernel.next_deadline(), Some(t(600)));
        let request = take_save(&mut kernel, t(600)).expect("到期只发一次保存");
        assert_eq!(request.kind, SaveKind::Continuous);
        assert_eq!(request.config.preferred_provider, "ab");
        assert!(kernel.has_in_flight_save());
        assert!(
            take_save(&mut kernel, t(601)).is_none(),
            "在途期间不并发保存"
        );
        assert!(kernel.apply_save_result(request.request_id, Ok(request.config.clone())));
        assert!(!kernel.is_dirty());
        assert!(take_save(&mut kernel, t(2000)).is_none(), "没有第二次保存");
    }

    #[test]
    fn action_edit_saves_immediately_and_only_once() {
        let mut kernel = loaded();
        assert!(kernel.edit_action(|config| config.launch_at_login = true));
        let request = take_save(&mut kernel, t(0)).expect("动作型立即保存");
        assert_eq!(request.kind, SaveKind::Action);
        assert!(request.config.launch_at_login);
        assert!(take_save(&mut kernel, t(0)).is_none(), "同一时刻只发一次");
        assert!(kernel.apply_save_result(request.request_id, Ok(request.config.clone())));
        assert!(kernel.draft().unwrap().launch_at_login);
    }

    #[test]
    fn edits_during_in_flight_save_queue_and_run_after_response() {
        let mut kernel = loaded();
        assert!(kernel.edit_action(|config| config.launch_at_login = true));
        let first = take_save(&mut kernel, t(0)).unwrap();
        assert!(kernel.edit_action(|config| config.theme = "dark".to_owned()));
        assert!(take_save(&mut kernel, t(10)).is_none(), "在途期间只排队");
        assert!(kernel.apply_save_result(first.request_id, Ok(first.config.clone())));
        assert!(kernel.is_dirty(), "排队中的编辑仍待保存");
        let second = take_save(&mut kernel, t(11)).expect("回包后立刻发排队的动作型保存");
        assert_eq!(second.config.preferred_provider, "alpha");
        assert_eq!(second.config.theme, "dark");
    }

    #[test]
    fn save_response_does_not_overwrite_newer_edits() {
        let mut kernel = loaded();
        assert!(kernel.edit_input(t(0), |config| config.preferred_provider =
            "first".to_owned()));
        let request = take_save(&mut kernel, t(400)).unwrap();
        assert_eq!(request.config.preferred_provider, "first");

        // 回包到达前用户又改了草稿（S2 场景）。
        assert!(
            kernel.edit_input(t(410), |config| config.preferred_provider =
                "second".to_owned())
        );
        let mut response = request.config.clone();
        response.preferred_provider = "first".to_owned();
        assert!(kernel.apply_save_result(request.request_id, Ok(response)));
        assert_eq!(
            kernel.draft().unwrap().preferred_provider,
            "second",
            "回包不得覆盖未保存编辑"
        );
        assert_eq!(kernel.saved().unwrap().preferred_provider, "first");
        assert!(kernel.is_dirty());
        // 新一轮去抖到期后保存的是新编辑。
        assert!(take_save(&mut kernel, t(800)).is_none());
        let next = take_save(&mut kernel, t(810)).expect("去抖后保存新编辑");
        assert_eq!(next.config.preferred_provider, "second");
    }

    #[test]
    fn server_refresh_replaces_clean_draft_but_keeps_dirty_draft() {
        let mut kernel = loaded();
        let generation = kernel.begin_refresh();
        assert_eq!(
            kernel.apply_loaded(generation, Ok(sample_config("remote1"))),
            LoadOutcome::LoadedRefresh
        );
        assert_eq!(kernel.draft().unwrap().preferred_provider, "remote1");

        assert!(kernel.edit_input(t(0), |config| config.preferred_provider =
            "local".to_owned()));
        let generation = kernel.begin_refresh();
        assert_eq!(
            kernel.apply_loaded(generation, Ok(sample_config("remote2"))),
            LoadOutcome::LoadedRefresh
        );
        assert_eq!(
            kernel.draft().unwrap().preferred_provider,
            "local",
            "有未保存编辑时刷新不覆盖草稿（S2）"
        );
        assert_eq!(kernel.saved().unwrap().preferred_provider, "remote2");
    }

    #[test]
    fn failed_action_save_rolls_back_draft_and_reports_reason() {
        let mut kernel = loaded();
        assert!(kernel.edit_action(|config| config.launch_at_login = true));
        let request = take_save(&mut kernel, t(0)).unwrap();
        assert!(
            kernel.apply_save_result(request.request_id, Err("保存被拒绝: 参数非法".to_owned()))
        );
        assert_eq!(
            kernel.draft().unwrap().launch_at_login,
            kernel.saved().unwrap().launch_at_login,
            "动作型失败且无更新编辑：回滚草稿"
        );
        assert!(!kernel.is_dirty());
        assert_eq!(kernel.error(), Some("保存被拒绝: 参数非法"));
        assert!(
            take_save(&mut kernel, t(1000)).is_none(),
            "失败后不自动重试"
        );

        // 下一次编辑会重试。
        assert!(kernel.edit_action(|config| config.launch_at_login = true));
        assert!(kernel.error().is_none(), "新编辑清除旧错误");
        assert!(take_save(&mut kernel, t(2000)).is_some());
    }

    #[test]
    fn failed_action_save_with_newer_edit_keeps_draft() {
        let mut kernel = loaded();
        assert!(kernel.edit_action(|config| config.launch_at_login = true));
        let request = take_save(&mut kernel, t(0)).unwrap();
        assert!(kernel.edit_input(t(10), |config| config.theme = "dark".to_owned()));
        assert!(kernel.apply_save_result(request.request_id, Err("保存失败".to_owned())));
        assert!(
            kernel.draft().unwrap().launch_at_login,
            "有更新编辑时保留草稿"
        );
        assert_eq!(kernel.draft().unwrap().theme, "dark");
        assert!(kernel.is_dirty());
        assert!(kernel.error().is_some());
    }

    #[test]
    fn failed_continuous_save_keeps_draft_and_retries_on_next_edit() {
        let mut kernel = loaded();
        assert!(kernel.edit_input(t(0), |config| config.preferred_provider =
            "typed".to_owned()));
        let request = take_save(&mut kernel, t(400)).unwrap();
        assert!(kernel.apply_save_result(request.request_id, Err("网络错误".to_owned())));
        assert_eq!(
            kernel.draft().unwrap().preferred_provider,
            "typed",
            "连续输入失败保留正在编辑的内容"
        );
        assert_eq!(kernel.error(), Some("网络错误"));
        assert!(take_save(&mut kernel, t(5000)).is_none(), "不自动重试");
        assert!(
            kernel.edit_input(t(5000), |config| config.preferred_provider =
                "typed2".to_owned())
        );
        let retry = take_save(&mut kernel, t(5400)).expect("下一次编辑重试保存");
        assert_eq!(retry.config.preferred_provider, "typed2");
    }

    #[test]
    fn cleared_provider_keys_are_marked_on_save_payload() {
        let mut config = sample_config("alpha");
        config
            .providers
            .push(wr_viewmodel::dto::GatewayProviderConfig {
                id: Some("p1".to_owned()),
                name: Some("P1".to_owned()),
                api_key: Some(Value::Null),
                ..Default::default()
            });
        let mut kernel = ConfigKernel::ready(config);
        assert!(kernel.edit_action(|config| config.theme = "dark".to_owned()));
        let request = take_save(&mut kernel, t(0)).unwrap();
        let value = serde_json::to_value(&request.config).unwrap();
        assert_eq!(value["Providers"][0]["api_key"], json!(null));
    }

    #[test]
    fn parse_config_reports_shape_errors() {
        let parsed = parse_config(&json!({"version": 2, "Providers": [], "APIKEYS": []})).unwrap();
        assert_eq!(parsed.version, 2);
        let error = parse_config(&json!({"Providers": "not-an-array"})).unwrap_err();
        assert!(error.contains("配置格式异常"));
    }

    fn key_value(secret: &str) -> wr_viewmodel::dto::ApiKeyConfig {
        serde_json::from_value(json!({
            "id": format!("id-{secret}"),
            "key": secret,
            "name": secret
        }))
        .expect("样本密钥可反序列化")
    }

    #[test]
    fn optimistic_external_save_syncs_draft_on_success_and_does_not_queue_save_config() {
        let mut kernel = loaded();
        let edit = kernel
            .begin_optimistic_edit(|config| config.api_keys = vec![key_value("sk-a")])
            .expect("可编辑时应能乐观编辑");
        assert!(kernel.is_dirty(), "乐观编辑已进入草稿");
        assert!(
            take_save(&mut kernel, t(0)).is_none(),
            "外部通道不排 saveConfig"
        );
        let mut response = sample_config("beta");
        response.api_keys = vec![key_value("sk-a")];
        kernel.apply_optimistic_result(&edit, Ok(response));
        assert!(!kernel.is_dirty());
        assert_eq!(kernel.saved().unwrap().preferred_provider, "beta");
        assert_eq!(kernel.draft().unwrap().api_keys.len(), 1);
    }

    #[test]
    fn optimistic_external_save_keeps_newer_edits_on_success() {
        let mut kernel = loaded();
        let edit = kernel
            .begin_optimistic_edit(|config| config.api_keys = vec![key_value("sk-a")])
            .unwrap();
        // 在途期间另一域有新编辑（S2：回包不覆盖未保存编辑）。
        assert!(kernel.edit_action(|config| config.preferred_provider = "newer".to_owned()));
        let response = sample_config("stale");
        kernel.apply_optimistic_result(&edit, Ok(response));
        assert_eq!(kernel.draft().unwrap().preferred_provider, "newer");
        assert_eq!(kernel.draft().unwrap().api_keys.len(), 1);
        assert!(kernel.is_dirty(), "新编辑仍待保存");
    }

    #[test]
    fn optimistic_external_save_failure_rolls_back_draft() {
        let mut kernel = loaded();
        let edit = kernel
            .begin_optimistic_edit(|config| config.api_keys = vec![key_value("sk-a")])
            .unwrap();
        kernel.apply_optimistic_result(&edit, Err("save failed".to_owned()));
        assert!(kernel.draft().unwrap().api_keys.is_empty(), "失败回滚草稿");
        assert!(!kernel.is_dirty());
        assert!(kernel.error().is_none(), "外部通道错误由域状态展示");
    }

    #[test]
    fn optimistic_external_save_failure_only_rolls_back_keys_for_newer_edits() {
        let mut kernel = loaded();
        let edit = kernel
            .begin_optimistic_edit(|config| config.api_keys = vec![key_value("sk-a")])
            .unwrap();
        assert!(kernel.edit_action(|config| config.preferred_provider = "newer".to_owned()));
        kernel.apply_optimistic_result(&edit, Err("save failed".to_owned()));
        assert!(kernel.draft().unwrap().api_keys.is_empty(), "密钥变更回滚");
        assert_eq!(
            kernel.draft().unwrap().preferred_provider,
            "newer",
            "其他域的新编辑保留"
        );
    }
}
