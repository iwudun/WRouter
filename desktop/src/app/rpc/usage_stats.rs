use super::super::*;

impl DesktopApp {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_rpc_usage_stats(
        &mut self,
        pending: PendingRequest,
        _method: ApiMethod,
        result: Result<Value, ManagementError>,
        _now: Instant,
    ) {
        let PendingRequest::UsageStats { kind, seq } = pending else {
            return;
        };
        let parsed = match result {
            Ok(value) => parse_dto::<UsageStatsSnapshot>(ApiMethod::GetUsageStats, &value),
            Err(error) => Err(error.reason()),
        };
        let applied = match kind {
            UsageStatsKind::Stats => self.ui_state.usage_stats.apply_stats(seq, parsed),
            UsageStatsKind::Activity => self.ui_state.usage_stats.apply_activity(seq, parsed),
        };
        if !applied {
            log::recoverable(&format!("丢弃过期的用量统计回包 (seq {seq})"));
        }
    }
}
