//! 应用更新检查的壳侧落地（A 档）：发起查询、接收回包、打开 Release 页。

use super::*;
use wr_viewmodel::proxy_presets::global_upstream_proxy_url;
use wr_viewmodel::update_check::{UpdateVerdict, is_checkable_version};

use crate::features::settings::update::UpdateCheckPhase;

impl DesktopApp {
    /// 发起一次更新检查：生产走后台线程查询 GitHub；夹具只停留在 `Checking`，
    /// 由测试经 [`Self::complete_update_check`] 注入结果。
    pub(super) fn start_update_check(&mut self, seq: u64) {
        if self.ui_state.settings.update_check.seq != seq {
            return;
        }
        let current_version = self
            .state
            .app_info
            .data()
            .map(|info| info.version.trim().to_owned())
            .unwrap_or_default();
        if !is_checkable_version(&current_version) {
            self.apply_update_check_done(seq, Err("当前版本不支持检查更新".to_owned()));
            return;
        }
        if self.online_update_check {
            let proxy = self
                .state
                .config
                .draft()
                .and_then(global_upstream_proxy_url);
            crate::runtime::update::spawn(seq, self.post.clone(), proxy, current_version);
        }
    }

    /// 落地一次更新检查结果（过期序号直接丢弃）。
    pub(super) fn apply_update_check_done(
        &mut self,
        seq: u64,
        result: Result<UpdateVerdict, String>,
    ) {
        if !self.ui_state.settings.update_check.apply(seq, result) {
            log::recoverable("丢弃过期的更新检查回包");
            return;
        }
        match &self.ui_state.settings.update_check.phase {
            UpdateCheckPhase::Available { latest, .. } => {
                log::recoverable(&format!("检查更新完成: 发现新版本 {latest}"));
            }
            UpdateCheckPhase::UpToDate { .. } => {
                log::recoverable("检查更新完成: 已是最新版本");
            }
            UpdateCheckPhase::Failed { reason } => {
                log::recoverable(&format!("检查更新失败: {reason}"));
            }
            UpdateCheckPhase::Idle | UpdateCheckPhase::Checking => {}
        }
    }

    /// 测试夹具：按当前序号注入一次更新检查结果。
    pub fn complete_update_check(&mut self, result: Result<UpdateVerdict, String>) {
        let seq = self.ui_state.settings.update_check.seq;
        self.apply_update_check_done(seq, result);
    }

    /// 打开外部链接并记录轨迹（测试断言用）；失败只记日志、不打断界面。
    pub(super) fn open_external_url(&mut self, url: &str) {
        self.opened_urls.push(url.to_owned());
        if let Err(error) = (self.external_opener)(url) {
            log::recoverable(&format!("打开外链失败: {error}"));
        }
    }
}
