use super::super::*;

impl DesktopApp {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_rpc_call_logs(
        &mut self,
        pending: PendingRequest,
        _method: ApiMethod,
        result: Result<Value, ManagementError>,
        _now: Instant,
    ) {
        match pending {
            PendingRequest::CallLogs { seq } => {
                let parsed = match result {
                    Ok(value) => parse_dto::<CallLogPage>(ApiMethod::GetCallLogs, &value),
                    Err(error) => Err(error.reason()),
                };
                if !self.ui_state.call_logs.apply_page(seq, parsed) {
                    log::recoverable(&format!("丢弃过期的调用日志回包 (seq {seq})"));
                }
            }
            PendingRequest::LogDetail { seq } => {
                let parsed = match result {
                    Ok(value) if value.is_null() => Ok(None),
                    Ok(value) => {
                        parse_dto::<RequestLogDetail>(ApiMethod::GetRequestLogDetail, &value)
                            .map(Some)
                    }
                    Err(error) => Err(error.reason()),
                };
                if !self.ui_state.call_log_detail.apply_detail(seq, parsed) {
                    log::recoverable(&format!("丢弃过期的日志详情回包 (seq {seq})"));
                }
            }
            PendingRequest::LogTrace { seq, offset } => {
                let parsed = match result {
                    Ok(value) => {
                        parse_dto::<RequestLogTracePage>(ApiMethod::GetRequestLogTrace, &value)
                    }
                    Err(error) => Err(error.reason()),
                };
                if !self
                    .ui_state
                    .call_log_detail
                    .apply_trace(seq, offset, parsed)
                {
                    log::recoverable(&format!("丢弃过期的流事件回包 (seq {seq})"));
                }
            }
            _ => {}
        }
    }
}
