//! 使用统计域状态机（P8 方案 §12）：范围（today/7d/30d/all/自定义本地日
//! 区间）、密钥 / 模型 / 客户端筛选、双快照（范围快照 + 固定 30 天活跃度）、
//! 派生数据缓存（客户端归并 / 趋势 / 排行 / 筛选选项）、图表与排行选择、
//! 当日明细弹窗与自定义范围选日面板。

use chrono::{Datelike, Local, NaiveDate};
use serde_json::Value;
use wr_viewmodel::dto::usage::UsageStatsSnapshot;
use wr_viewmodel::usage::{create_empty_usage_stats, parse_usage_custom_range};
use wr_viewmodel::usage_activity::activity_date_key;
use wr_viewmodel::usage_view::{
    ClientUsageRow, RankingDimension, RankingMetric, TrendData, TrendMetric,
    aggregate_client_usage, build_trend_data, usage_activity_filter_json, usage_client_options,
    usage_model_options, usage_stats_filter_json,
};

use crate::widgets::charts::ChartKind;

/// 一次筛选变化需要重取的快照。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FetchPlan {
    pub stats: bool,
    pub activity: bool,
}

impl FetchPlan {
    pub const NONE: FetchPlan = FetchPlan {
        stats: false,
        activity: false,
    };

    pub const fn stats() -> Self {
        Self {
            stats: true,
            activity: false,
        }
    }

    pub const fn activity() -> Self {
        Self {
            stats: false,
            activity: true,
        }
    }

    pub const fn both() -> Self {
        Self {
            stats: true,
            activity: true,
        }
    }

    pub const fn any(self) -> bool {
        self.stats || self.activity
    }

    pub fn merge(self, other: Self) -> Self {
        Self {
            stats: self.stats || other.stats,
            activity: self.activity || other.activity,
        }
    }
}

/// 活动度热力图固定 53 周窗口（`ACTIVITY_WEEKS = 53`）。
pub const ACTIVITY_WEEKS: u32 = 53;
/// 活跃度快照固定范围。
pub const ACTIVITY_RANGE: &str = "30d";

/// 使用统计页界面状态（挂在 `UiState`）。
#[derive(Debug)]
pub struct UsageStatsUiState {
    pub range: String,
    pub credential: String,
    pub model: String,
    pub client: String,
    pub stats: UsageStatsSnapshot,
    pub activity: UsageStatsSnapshot,
    pub stats_loading: bool,
    pub activity_loading: bool,
    pub refresh_feedback: crate::ui::components::refresh_button::RefreshButtonState,
    pub stats_error: Option<String>,
    pub activity_error: Option<String>,
    stats_seq: u64,
    activity_seq: u64,
    stats_revision: u64,
    activity_revision: u64,
    derived_stats_revision: u64,
    derived_activity_revision: u64,
    pub client_rows: Vec<ClientUsageRow>,
    pub trend_tokens: TrendData,
    pub trend_requests: TrendData,
    pub model_options: Vec<String>,
    pub client_options: Vec<String>,
    pub metric: TrendMetric,
    pub chart_kind: ChartKind,
    pub ranking_dimension: RankingDimension,
    pub ranking_metric: RankingMetric,
    /// 当日明细弹窗的本地日键（`None` 关闭）。
    pub day_dialog: Option<String>,
    /// 自定义范围选日面板：已点的开始日。
    pub picker_pending_start: Option<String>,
    /// 选日面板当前显示的月份（`None` 表示面板未打开）。
    pub picker_month: Option<(i32, u32)>,
    /// 用量趋势自绘图表状态（`App::paint` 读取）。
    pub chart: crate::widgets::charts::TrendChartState,
}

impl Default for UsageStatsUiState {
    fn default() -> Self {
        Self::new()
    }
}

impl UsageStatsUiState {
    pub fn new() -> Self {
        let mut state = Self {
            range: "today".to_owned(),
            credential: String::new(),
            model: String::new(),
            client: String::new(),
            stats: create_empty_usage_stats("today"),
            activity: create_empty_usage_stats(ACTIVITY_RANGE),
            stats_loading: false,
            activity_loading: false,
            refresh_feedback: Default::default(),
            stats_error: None,
            activity_error: None,
            stats_seq: 0,
            activity_seq: 0,
            stats_revision: 1,
            activity_revision: 1,
            derived_stats_revision: 0,
            derived_activity_revision: 0,
            client_rows: Vec::new(),
            trend_tokens: TrendData::default(),
            trend_requests: TrendData::default(),
            model_options: Vec::new(),
            client_options: Vec::new(),
            metric: TrendMetric::Tokens,
            chart_kind: ChartKind::Area,
            ranking_dimension: RankingDimension::Models,
            ranking_metric: RankingMetric::Tokens,
            day_dialog: None,
            picker_pending_start: None,
            picker_month: None,
            chart: crate::widgets::charts::TrendChartState::default(),
        };
        state.ensure_derived();
        state
    }

    // -----------------------------------------------------------------------
    // 取数（双快照各自世代）
    // -----------------------------------------------------------------------

    pub fn begin_stats_fetch(&mut self) -> u64 {
        self.stats_seq = self.stats_seq.wrapping_add(1);
        self.stats_loading = true;
        self.stats_seq
    }

    pub fn begin_activity_fetch(&mut self) -> u64 {
        self.activity_seq = self.activity_seq.wrapping_add(1);
        self.activity_loading = true;
        self.activity_seq
    }

    pub fn apply_stats(&mut self, seq: u64, result: Result<UsageStatsSnapshot, String>) -> bool {
        if seq != self.stats_seq {
            return false;
        }
        self.stats_loading = false;
        match result {
            Ok(snapshot) => {
                self.stats_error = None;
                self.stats = snapshot;
                self.stats_revision = self.stats_revision.wrapping_add(1);
            }
            Err(message) => {
                // 失败保留旧快照并显示原因。
                self.stats_error = Some(message);
            }
        }
        self.ensure_derived();
        true
    }

    pub fn apply_activity(&mut self, seq: u64, result: Result<UsageStatsSnapshot, String>) -> bool {
        if seq != self.activity_seq {
            return false;
        }
        self.activity_loading = false;
        match result {
            Ok(snapshot) => {
                self.activity_error = None;
                self.activity = snapshot;
                self.activity_revision = self.activity_revision.wrapping_add(1);
            }
            Err(message) => {
                self.activity_error = Some(message);
            }
        }
        self.ensure_derived();
        true
    }

    /// 释放双快照与全部派生缓存，保留筛选、范围与排序选择；回到页面时
    /// 按原筛选重新取数（窗口不可见/离开页面时调用）。
    pub fn release_reclaimable(&mut self) {
        self.stats_seq = self.stats_seq.wrapping_add(1);
        self.activity_seq = self.activity_seq.wrapping_add(1);
        self.stats_loading = false;
        self.activity_loading = false;
        self.stats_error = None;
        self.activity_error = None;
        self.stats = create_empty_usage_stats(&self.range);
        self.activity = create_empty_usage_stats(ACTIVITY_RANGE);
        self.stats_revision = self.stats_revision.wrapping_add(1);
        self.activity_revision = self.activity_revision.wrapping_add(1);
        self.derived_stats_revision = 0;
        self.derived_activity_revision = 0;
        self.client_rows = Vec::new();
        self.trend_tokens = TrendData::default();
        self.trend_requests = TrendData::default();
        self.model_options = Vec::new();
        self.client_options = Vec::new();
        self.day_dialog = None;
        self.picker_pending_start = None;
        self.picker_month = None;
        self.chart = Default::default();
    }

    /// 范围快照的 RPC 参数：`[range, filter]`。
    pub fn stats_request_args(&self) -> Vec<Value> {
        vec![
            Value::String(self.range.clone()),
            usage_stats_filter_json(&self.range, &self.credential, &self.model, &self.client),
        ]
    }

    /// 活跃度快照的 RPC 参数：固定 `30d` 且只随密钥筛选。
    pub fn activity_request_args(&self) -> Vec<Value> {
        vec![
            Value::String(ACTIVITY_RANGE.to_owned()),
            usage_activity_filter_json(&self.credential),
        ]
    }

    // -----------------------------------------------------------------------
    // 派生数据缓存（快照修订号变化才重算）
    // -----------------------------------------------------------------------

    pub fn ensure_derived(&mut self) {
        if self.derived_stats_revision != self.stats_revision {
            self.client_rows = aggregate_client_usage(&self.stats.client_models);
            self.trend_tokens = build_trend_data(&self.stats.model_series, TrendMetric::Tokens);
            self.trend_requests = build_trend_data(&self.stats.model_series, TrendMetric::Requests);
            self.derived_stats_revision = self.stats_revision;
        }
        if self.derived_activity_revision != self.activity_revision {
            self.model_options = usage_model_options(&self.activity);
            self.client_options = usage_client_options(&self.activity);
            self.derived_activity_revision = self.activity_revision;
        }
    }

    pub fn trend(&self, metric: TrendMetric) -> &TrendData {
        match metric {
            TrendMetric::Tokens => &self.trend_tokens,
            TrendMetric::Requests => &self.trend_requests,
        }
    }

    // -----------------------------------------------------------------------
    // 筛选变更
    // -----------------------------------------------------------------------

    /// 切换范围（预设或 `from..to`）：只重取范围快照（活跃度固定 30 天）。
    pub fn set_range(&mut self, range: String) -> FetchPlan {
        if self.range == range {
            return FetchPlan::NONE;
        }
        self.range = range;
        FetchPlan::stats()
    }

    /// 筛选变化：密钥影响两个快照；模型 / 客户端只影响范围快照。
    pub fn set_credential(&mut self, credential: String) -> FetchPlan {
        if self.credential == credential {
            return FetchPlan::NONE;
        }
        self.credential = credential;
        FetchPlan::both()
    }

    pub fn set_model(&mut self, model: String) -> FetchPlan {
        if self.model == model {
            return FetchPlan::NONE;
        }
        self.model = model;
        FetchPlan::stats()
    }

    pub fn set_client(&mut self, client: String) -> FetchPlan {
        if self.client == client {
            return FetchPlan::NONE;
        }
        self.client = client;
        FetchPlan::stats()
    }

    /// 配置密钥列表变化 / 选项列表变化时校正筛选：
    /// - 已选密钥不在当前配置里 → 清空（重取两个快照）；
    /// - 已选模型 / 客户端从活动快照选项消失 → 清空（选项非空才判定，避免
    ///   加载间隙误清）。
    pub fn reconcile_filters(&mut self, api_key_ids: &[String]) -> FetchPlan {
        self.ensure_derived();
        let mut plan = FetchPlan::NONE;
        if !self.credential.is_empty() && !api_key_ids.iter().any(|id| id == &self.credential) {
            self.credential.clear();
            plan = plan.merge(FetchPlan::both());
        }
        if !self.model.is_empty()
            && !self.model_options.is_empty()
            && !self.model_options.iter().any(|item| item == &self.model)
        {
            self.model.clear();
            plan = plan.merge(FetchPlan::stats());
        }
        if !self.client.is_empty()
            && !self.client_options.is_empty()
            && !self.client_options.iter().any(|item| item == &self.client)
        {
            self.client.clear();
            plan = plan.merge(FetchPlan::stats());
        }
        plan
    }

    // -----------------------------------------------------------------------
    // 图表 / 排行选择
    // -----------------------------------------------------------------------

    pub fn set_metric(&mut self, metric: TrendMetric) {
        self.metric = metric;
    }

    pub fn set_chart_kind(&mut self, kind: ChartKind) {
        self.chart_kind = kind;
    }

    /// 切换排行维度：客户端维度没有性能榜（首字 / 解码），自动回落到 Token。
    pub fn set_ranking_dimension(&mut self, dimension: RankingDimension) {
        if dimension == RankingDimension::Clients && !self.ranking_metric.client_available() {
            self.ranking_metric = RankingMetric::Tokens;
        }
        self.ranking_dimension = dimension;
    }

    pub fn set_ranking_metric(&mut self, metric: RankingMetric) {
        if self.ranking_dimension == RankingDimension::Clients && !metric.client_available() {
            return;
        }
        self.ranking_metric = metric;
    }

    // -----------------------------------------------------------------------
    // 当日明细弹窗
    // -----------------------------------------------------------------------

    pub fn open_day_dialog(&mut self, date_key: String) {
        self.day_dialog = Some(date_key);
    }

    pub fn close_day_dialog(&mut self) {
        self.day_dialog = None;
    }

    // -----------------------------------------------------------------------
    // 自定义范围选日面板
    // -----------------------------------------------------------------------

    pub fn picker_open_month(&mut self, today: NaiveDate) -> (i32, u32) {
        if let Some(month) = self.picker_month {
            return month;
        }
        let anchor = parse_usage_custom_range(&self.range)
            .and_then(|(_, to)| wr_viewmodel::usage::parse_usage_day_key(&to))
            .unwrap_or(today);
        let month = (anchor.year(), anchor.month());
        self.picker_month = Some(month);
        month
    }

    pub fn picker_close(&mut self) {
        self.picker_month = None;
        self.picker_pending_start = None;
    }

    pub fn picker_shift_month(&mut self, delta: i32) {
        if let Some((year, month)) = self.picker_month {
            let total = year * 12 + (month as i32 - 1) + delta;
            let next_year = total.div_euclid(12);
            let next_month = (total.rem_euclid(12) + 1) as u32;
            self.picker_month = Some((next_year, next_month));
        }
    }

    /// 点击某一天：第一下记开始日、第二下完成区间（自动按先后排序）。
    /// 返回完成的 `from..to` 范围串。
    pub fn pick_day(&mut self, day_key: &str) -> Option<String> {
        match self.picker_pending_start.take() {
            None => {
                self.picker_pending_start = Some(day_key.to_owned());
                None
            }
            Some(start) => {
                let (from, to) = if start.as_str() <= day_key {
                    (start, day_key.to_owned())
                } else {
                    (day_key.to_owned(), start)
                };
                Some(wr_viewmodel::usage::encode_usage_custom_range(&from, &to))
            }
        }
    }
}

/// 当前本地日期（选日面板 / 快捷区间用；测试可按需替换 today 参数）。
pub fn local_today() -> NaiveDate {
    Local::now().date_naive()
}

/// 某个本地日期的日键 `YYYY-MM-DD`。
pub fn day_key(date: NaiveDate) -> String {
    activity_date_key(date)
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod state_tests;
