//! 设置域的界面本地状态（S8：草稿与弹窗状态归属域状态，切换子页不丢）。

use std::collections::{BTreeMap, HashSet};

use serde_json::{Map, Value};
use wr_viewmodel::dto::config::ProxyPreset;
use wr_viewmodel::dto::providers::{ProxyPresetTestResult, ProxyPresetTestTargetResult};

use crate::features::settings::update::UpdateCheckState;
use crate::ui::feedback::CopiedFeedback;
use crate::ui::i18n::TextKey;

/// 导出流程状态（「导出数据」入口在数据管理页）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ExportState {
    #[default]
    Idle,
    Fetching,
    Choosing,
    Canceled,
    Written(String),
    Failed(String),
}

/// 带本地缓冲的文本输入：连续输入先改本地文本，合法时再进配置草稿；
/// 外部回包/刷新只同步「未被用户改动」的缓冲（S2 / U2）。
#[derive(Debug, Default)]
pub struct DraftText {
    pub text: String,
    /// 用户已改动但尚未结束编辑（失焦/提交）；期间不被外部值覆盖。
    pub dirty: bool,
    /// 就地校验错误（无效输入提示，不写配置）。
    pub error: Option<TextKey>,
}

impl DraftText {
    /// 从权威值同步：正在编辑（dirty）时不覆盖用户输入。
    pub fn sync(&mut self, value: impl Into<String>) {
        if !self.dirty {
            self.text = value.into();
            self.error = None;
        }
    }

    /// 用户输入变化。
    pub fn edit(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.dirty = true;
    }

    /// 结束编辑并把显示归一为提交值。
    pub fn finish_edit(&mut self, value: impl Into<String>) {
        self.text = value.into();
        self.dirty = false;
        self.error = None;
    }
}

/// 单个代理预设的「测试代理」状态。
#[derive(Debug, Clone, Default)]
pub struct PresetTestState {
    pub seq: u64,
    pub preset_id: String,
    pub busy: bool,
    pub result: Option<ProxyPresetTestResult>,
    pub error: Option<String>,
}

/// 新增 / 编辑代理的弹窗草稿（按 id 键控，不保留下标）。
#[derive(Debug, Clone)]
pub struct ProxyDraftState {
    pub id: String,
    pub is_new: bool,
    pub name: String,
    pub server: String,
    pub port_text: String,
    pub username: String,
    pub password: String,
    pub extra: Map<String, Value>,
    pub test: PresetTestState,
}

impl ProxyDraftState {
    pub fn from_preset(preset: &ProxyPreset, is_new: bool) -> Self {
        Self {
            id: preset.id.clone(),
            is_new,
            name: preset.name.clone(),
            server: preset.server.clone(),
            port_text: if preset.port != 0 {
                preset.port.to_string()
            } else {
                String::new()
            },
            username: preset.username.clone(),
            password: preset.password.clone(),
            extra: preset.extra.clone(),
            test: PresetTestState::default(),
        }
    }

    /// 把表单文本还原为待校验的预设（端口非法时落到 0，由 `proxy_preset_issue` 提示）。
    pub fn to_preset(&self) -> ProxyPreset {
        let port = self
            .port_text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .map(|value| value.trunc() as i64)
            .unwrap_or(0);
        ProxyPreset {
            id: self.id.clone(),
            name: self.name.clone(),
            password: self.password.clone(),
            port,
            server: self.server.clone(),
            username: self.username.clone(),
            extra: self.extra.clone(),
        }
    }
}

/// 批量「检测可用性」弹窗状态（勾选列表 + 按「代理 × 目标」顺序逐个探测）。
#[derive(Debug, Default)]
pub struct ProxyCheckState {
    pub open: bool,
    pub busy: bool,
    pub selection: Vec<String>,
    pub target_selection: Vec<String>,
    /// 已完成的检测结果：preset id → 各目标结果。
    pub results: BTreeMap<String, Vec<ProxyPresetTestTargetResult>>,
    /// 待跑队列（preset id, url）；当前任务由 `queue_index` 指向。
    pub queue: Vec<(String, String)>,
    pub queue_index: usize,
    pub cancel_requested: bool,
    pub seq: u64,
}

impl ProxyCheckState {
    /// 清空并关闭（取消位保留给在途回包判断，调用方会递增 `seq` 使其作废）。
    pub fn close(&mut self) {
        if self.busy {
            self.cancel_requested = true;
        }
        self.open = false;
        self.busy = false;
        self.queue.clear();
        self.queue_index = 0;
    }
}

/// 设置域的全部界面本地状态（挂在 `UiState` 上，跨子页切换保留）。
#[derive(Debug, Default)]
pub struct SettingsUiState {
    /// 监听地址本地草稿（不直接触发 saveConfig，由「应用地址」提交）。
    pub host_draft: String,
    pub port_draft: String,
    pub address_draft_dirty: bool,
    /// 上一次与草稿同步的配置 (host, port)；用于识别外部配置变化。
    pub address_synced: Option<(String, i64)>,
    /// 外部网关地址单选组当前键（空串 = 自动推荐；CPUI radio 组以字段地址为组键）。
    pub external_selection_key: String,
    /// 当前显示「已复制」的条目（同一时刻只有一个）。
    pub copied: Option<CopiedFeedback>,
    /// 退出 / 停止服务二次确认弹窗。
    pub exit_confirm_open: bool,
    /// 新增 / 编辑代理弹窗草稿（`None` 为关闭）。
    pub proxy_draft: Option<ProxyDraftState>,
    /// 删除代理二次确认（按 id 键控）。
    pub proxy_pending_delete: Option<String>,
    /// 批量检测可用性弹窗。
    pub proxy_check: ProxyCheckState,
    /// 检测目标卡展开状态。
    pub proxy_targets_open: bool,
    pub proxy_target_draft: String,
    pub proxy_target_issue: Option<TextKey>,
    /// 列表内已显示明文的代理密码（按预设 id）。
    pub revealed_presets: HashSet<String>,
    /// 数值/多行文本的本地缓冲。
    pub ttl_text: DraftText,
    pub retry_text: DraftText,
    pub fallback_models_text: DraftText,
    pub retention_text: DraftText,
    pub rate_text: DraftText,
    /// 全局 IP 黑名单多行文本（`security.blockedIps`）。
    pub ip_blacklist_text: DraftText,
    /// 代理测试（单测 + 批量）统一序号源。
    pub next_test_seq: u64,
    /// 关于子页的更新检查状态。
    pub update_check: UpdateCheckState,
}

impl SettingsUiState {
    pub fn next_test_seq(&mut self) -> u64 {
        self.next_test_seq = self.next_test_seq.wrapping_add(1);
        self.next_test_seq
    }
}
