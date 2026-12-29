//! 关于子页的更新检查状态（A 档：只检查并给出下载页，不下载/不自动安装）。

use wr_viewmodel::update_check::UpdateVerdict;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateCheckPhase {
    #[default]
    Idle,
    Checking,
    UpToDate {
        latest: String,
    },
    Available {
        latest: String,
        url: String,
    },
    Failed {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UpdateCheckState {
    /// 请求序号：每次发起递增，过期回包按序号丢弃。
    pub seq: u64,
    pub phase: UpdateCheckPhase,
}

impl UpdateCheckState {
    /// 开始一次检查：递增序号并进入 `Checking`，返回本次请求序号。
    pub fn begin(&mut self) -> u64 {
        self.seq = self.seq.wrapping_add(1);
        self.phase = UpdateCheckPhase::Checking;
        self.seq
    }

    /// 落地一次检查结果；序号不匹配（过期回包）返回 `false` 且不改状态。
    pub fn apply(&mut self, seq: u64, result: Result<UpdateVerdict, String>) -> bool {
        if self.seq != seq {
            return false;
        }
        self.phase = match result {
            Ok(UpdateVerdict::UpToDate { latest }) => UpdateCheckPhase::UpToDate { latest },
            Ok(UpdateVerdict::Available { latest, url }) => {
                UpdateCheckPhase::Available { latest, url }
            }
            Err(reason) => UpdateCheckPhase::Failed { reason },
        };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_response_is_ignored_after_a_newer_request_starts() {
        let mut state = UpdateCheckState::default();
        let first = state.begin();
        assert_eq!(state.phase, UpdateCheckPhase::Checking);
        let second = state.begin();
        assert_ne!(first, second);
        assert!(!state.apply(
            first,
            Ok(UpdateVerdict::UpToDate {
                latest: "v0.3.5".to_owned()
            })
        ));
        assert_eq!(state.phase, UpdateCheckPhase::Checking);
        assert!(state.apply(
            second,
            Ok(UpdateVerdict::Available {
                latest: "v0.3.5".to_owned(),
                url: "https://github.com/iwudun/WRouter/releases/tag/v0.3.5".to_owned(),
            })
        ));
        assert_eq!(
            state.phase,
            UpdateCheckPhase::Available {
                latest: "v0.3.5".to_owned(),
                url: "https://github.com/iwudun/WRouter/releases/tag/v0.3.5".to_owned(),
            }
        );
    }

    #[test]
    fn failure_keeps_reason_and_allows_retry() {
        let mut state = UpdateCheckState::default();
        let first = state.begin();
        assert!(state.apply(first, Err("HTTP 403".to_owned())));
        assert_eq!(
            state.phase,
            UpdateCheckPhase::Failed {
                reason: "HTTP 403".to_owned()
            }
        );
        assert_eq!(state.begin(), first + 1);
        assert_eq!(state.phase, UpdateCheckPhase::Checking);
    }
}
