//! 使用统计视图的派生数据（P8）：客户端用量归并、趋势图数据、7 指标 ×
//! 2 维度排行榜、当日模型明细与筛选参数（移植 `dashboard/usage-stats/*`）。

use serde_json::{Map, Value};

use crate::datetime::parse_datetime;
use crate::dto::usage::{UsageComparisonRow, UsageModelSeriesEntry, UsageStatsSnapshot};
use crate::usage_activity::activity_date_key;

// ---------------------------------------------------------------------------
// 筛选参数（getUsageStats 的 period 与 filter）
// ---------------------------------------------------------------------------

/// 统计快照筛选：`today` 固定带 `includeProxy`；空串表示的筛选项不写入。
pub fn usage_stats_filter_json(range: &str, credential: &str, model: &str, client: &str) -> Value {
    let mut map = Map::new();
    if range == "today" {
        map.insert("includeProxy".to_owned(), Value::Bool(true));
    }
    if !credential.is_empty() {
        map.insert(
            "credential".to_owned(),
            Value::String(credential.to_owned()),
        );
    }
    if !model.is_empty() {
        map.insert("model".to_owned(), Value::String(model.to_owned()));
    }
    if !client.is_empty() {
        map.insert("client".to_owned(), Value::String(client.to_owned()));
    }
    Value::Object(map)
}

/// 活跃度快照筛选：固定 30 天且只随密钥筛选。
pub fn usage_activity_filter_json(credential: &str) -> Value {
    let mut map = Map::new();
    if !credential.is_empty() {
        map.insert(
            "credential".to_owned(),
            Value::String(credential.to_owned()),
        );
    }
    Value::Object(map)
}

// ---------------------------------------------------------------------------
// 客户端用量归并（aggregateClientUsage）
// ---------------------------------------------------------------------------

/// 按纯 client 归并后的用量行（同一客户端的多模型 / 多供应商行合成一条）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClientUsageRow {
    pub cache_ratio: f64,
    pub cache_tokens: i64,
    pub client: String,
    pub cost_usd: f64,
    pub error_count: i64,
    pub input_tokens: i64,
    pub models: Vec<String>,
    pub request_count: i64,
    pub total_tokens: i64,
    pub unpriced_requests: i64,
}

/// 把后端 `clientModels` 三元组行按纯 client 归并；缓存率口径同旧实现
/// （`cacheTokens / inputTokens`）。
pub fn aggregate_client_usage(rows: &[UsageComparisonRow]) -> Vec<ClientUsageRow> {
    let mut out: Vec<ClientUsageRow> = Vec::new();
    for row in rows {
        let client = row.client.clone().unwrap_or_default();
        if client.is_empty() {
            continue;
        }
        let index = match out.iter().position(|item| item.client == client) {
            Some(index) => index,
            None => {
                out.push(ClientUsageRow {
                    client: client.clone(),
                    ..Default::default()
                });
                out.len() - 1
            }
        };
        let acc = &mut out[index];
        acc.request_count += row.totals.request_count;
        acc.error_count += row.totals.error_count;
        acc.total_tokens += row.totals.total_tokens;
        acc.input_tokens += row.totals.input_tokens;
        acc.cache_tokens += row.totals.cache_tokens;
        acc.cost_usd += row.totals.cost_usd;
        acc.unpriced_requests += row.totals.unpriced_requests.unwrap_or(0);
        let prefix = format!("{client} / ");
        let model_label = match row.label.strip_prefix(&prefix) {
            Some(rest) => rest.to_owned(),
            None => row.model.clone().unwrap_or_default(),
        };
        if !model_label.is_empty() && !acc.models.contains(&model_label) {
            acc.models.push(model_label);
        }
    }
    for acc in &mut out {
        acc.cache_ratio = if acc.input_tokens > 0 {
            acc.cache_tokens as f64 / acc.input_tokens as f64
        } else {
            0.0
        };
        acc.models.sort_by_key(|a| a.to_lowercase());
    }
    out
}

/// 模型筛选下拉选项：活动快照的 `models[].label` 去重排序（作为筛选值）。
pub fn usage_model_options(activity: &UsageStatsSnapshot) -> Vec<String> {
    let mut labels: Vec<String> = Vec::new();
    for row in &activity.models {
        if !row.label.is_empty() && !labels.contains(&row.label) {
            labels.push(row.label.clone());
        }
    }
    labels.sort_by_key(|a| a.to_lowercase());
    labels
}

/// 调用方筛选下拉选项：活动快照 `clientModels[].client` 去重排序。
pub fn usage_client_options(activity: &UsageStatsSnapshot) -> Vec<String> {
    let mut clients: Vec<String> = Vec::new();
    for row in &activity.client_models {
        if let Some(client) = row.client.as_deref()
            && !client.is_empty()
            && !clients.iter().any(|item| item == client)
        {
            clients.push(client.to_owned());
        }
    }
    clients.sort_by_key(|a| a.to_lowercase());
    clients
}

// ---------------------------------------------------------------------------
// 趋势图数据（buildTrendData）
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrendMetric {
    Tokens,
    Requests,
}

impl TrendMetric {
    pub const ALL: [TrendMetric; 2] = [TrendMetric::Tokens, TrendMetric::Requests];
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrendModel {
    /// `MODEL_PALETTE` 下标（0..6 循环）。
    pub color_index: usize,
    pub key: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrendRow {
    pub bucket: String,
    pub label: String,
    /// 与 [`TrendData::models`] 等长，缺省补 0。
    pub values: Vec<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrendData {
    pub models: Vec<TrendModel>,
    pub rows: Vec<TrendRow>,
}

/// 把 `modelSeries` 排成按模型分列的堆叠数据；桶按字典序排序、缺省值补 0
/// （否则面积图会跨缺口连线）。
pub fn build_trend_data(model_series: &[UsageModelSeriesEntry], metric: TrendMetric) -> TrendData {
    let models: Vec<TrendModel> = model_series
        .iter()
        .enumerate()
        .map(|(index, entry)| TrendModel {
            color_index: index % 6,
            key: format!("m{index}"),
            name: entry.model.clone(),
        })
        .collect();
    let mut rows: Vec<TrendRow> = Vec::new();
    for (model_index, entry) in model_series.iter().enumerate() {
        for point in &entry.points {
            let row_index = match rows.iter().position(|row| row.bucket == point.bucket) {
                Some(index) => index,
                None => {
                    rows.push(TrendRow {
                        bucket: point.bucket.clone(),
                        label: point.label.clone(),
                        values: vec![0.0; models.len()],
                    });
                    rows.len() - 1
                }
            };
            let value = match metric {
                TrendMetric::Tokens => point.totals.total_tokens as f64,
                TrendMetric::Requests => point.totals.request_count as f64,
            };
            rows[row_index].values[model_index] += value;
        }
    }
    rows.sort_by(|a, b| a.bucket.cmp(&b.bucket));
    TrendData { models, rows }
}

// ---------------------------------------------------------------------------
// 排行榜（ranking-card）
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RankingMetric {
    Tokens,
    Requests,
    Cost,
    FirstByte,
    Decode,
    Cache,
    Failures,
}

impl RankingMetric {
    pub const ALL: [RankingMetric; 7] = [
        RankingMetric::Tokens,
        RankingMetric::Requests,
        RankingMetric::Cost,
        RankingMetric::FirstByte,
        RankingMetric::Decode,
        RankingMetric::Cache,
        RankingMetric::Failures,
    ];

    /// 客户端维度没有性能榜（首字 / 解码）。
    pub const fn client_available(self) -> bool {
        !matches!(self, RankingMetric::FirstByte | RankingMetric::Decode)
    }

    fn value_of(self, row: &RankingRow) -> f64 {
        match self {
            RankingMetric::Tokens => row.total_tokens as f64,
            RankingMetric::Requests => row.request_count as f64,
            RankingMetric::Cost => row.cost_usd,
            RankingMetric::FirstByte => row.p50_first_byte_ms.unwrap_or(0.0),
            RankingMetric::Decode => row.avg_decode_tps,
            RankingMetric::Cache => row.cache_ratio,
            RankingMetric::Failures => row.error_count as f64,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RankingDimension {
    Models,
    Clients,
}

/// 排行榜行（模型维度来自 `stats.models`，客户端维度来自按 client 归并行）。
#[derive(Clone, Debug, PartialEq)]
pub struct RankingRow {
    pub key: String,
    pub name: String,
    pub title: String,
    pub total_tokens: i64,
    pub request_count: i64,
    pub error_count: i64,
    pub success_rate: f64,
    pub cache_ratio: f64,
    pub cache_tokens: i64,
    pub input_tokens: i64,
    pub cost_usd: f64,
    pub unpriced_requests: i64,
    pub avg_decode_tps: f64,
    pub p50_first_byte_ms: Option<f64>,
    pub p95_first_byte_ms: Option<f64>,
    pub p50_decode_tps: Option<f64>,
    pub p95_decode_tps: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RankingView {
    /// 当前指标下参与排行的行（已按指标方向排序）。
    pub rows: Vec<RankingRow>,
    /// 有请求的行数（`activeCount`；空态文案分流用）。
    pub active_count: usize,
}

fn ranking_source_rows(
    stats: &UsageStatsSnapshot,
    client_rows: &[ClientUsageRow],
    dimension: RankingDimension,
) -> Vec<RankingRow> {
    match dimension {
        RankingDimension::Models => stats
            .models
            .iter()
            .map(|row| RankingRow {
                key: row.key.clone(),
                name: row.label.clone(),
                title: row.label.clone(),
                total_tokens: row.totals.total_tokens,
                request_count: row.totals.request_count,
                error_count: row.totals.error_count,
                success_rate: row.totals.success_rate,
                cache_ratio: row.totals.cache_ratio,
                cache_tokens: row.totals.cache_tokens,
                input_tokens: row.totals.input_tokens,
                cost_usd: row.totals.cost_usd,
                unpriced_requests: row.totals.unpriced_requests.unwrap_or(0),
                avg_decode_tps: row.totals.avg_decode_tps.unwrap_or(0.0),
                p50_first_byte_ms: row.totals.p50_first_byte_ms,
                p95_first_byte_ms: row.totals.p95_first_byte_ms,
                p50_decode_tps: row.totals.p50_decode_tps,
                p95_decode_tps: row.totals.p95_decode_tps,
            })
            .collect(),
        RankingDimension::Clients => client_rows
            .iter()
            .map(|row| RankingRow {
                key: row.client.clone(),
                name: row.client.clone(),
                title: if row.models.is_empty() {
                    row.client.clone()
                } else {
                    format!("{} · {}", row.client, row.models.join(" · "))
                },
                total_tokens: row.total_tokens,
                request_count: row.request_count,
                error_count: row.error_count,
                success_rate: if row.request_count > 0 {
                    (row.request_count - row.error_count) as f64 / row.request_count as f64
                } else {
                    0.0
                },
                cache_ratio: row.cache_ratio,
                cache_tokens: row.cache_tokens,
                input_tokens: row.input_tokens,
                cost_usd: row.cost_usd,
                unpriced_requests: row.unpriced_requests,
                avg_decode_tps: 0.0,
                p50_first_byte_ms: None,
                p95_first_byte_ms: None,
                p50_decode_tps: None,
                p95_decode_tps: None,
            })
            .collect(),
    }
}

/// 计算某维度 × 某指标下的排行（过滤 → 排序规则与旧组件一致）。
pub fn ranking_view(
    stats: &UsageStatsSnapshot,
    client_rows: &[ClientUsageRow],
    dimension: RankingDimension,
    metric: RankingMetric,
) -> RankingView {
    let client_mode = dimension == RankingDimension::Clients;
    let source = ranking_source_rows(stats, client_rows, dimension);
    let active_count = source.iter().filter(|row| row.request_count > 0).count();
    let mut rows: Vec<RankingRow> = source
        .into_iter()
        .filter(|row| {
            if row.request_count <= 0 {
                return false;
            }
            match metric {
                RankingMetric::Tokens => row.total_tokens > 0,
                RankingMetric::Requests => true,
                RankingMetric::Cost => row.unpriced_requests < row.request_count,
                RankingMetric::FirstByte => {
                    !client_mode && row.p50_first_byte_ms.unwrap_or(0.0) > 0.0
                }
                RankingMetric::Decode => !client_mode && row.avg_decode_tps > 0.0,
                RankingMetric::Cache => row.input_tokens > 0,
                RankingMetric::Failures => row.error_count > 0,
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        let a_value = metric.value_of(a);
        let b_value = metric.value_of(b);
        let primary = if metric == RankingMetric::FirstByte {
            a_value.total_cmp(&b_value)
        } else {
            b_value.total_cmp(&a_value)
        };
        primary
            .then_with(|| b.request_count.cmp(&a.request_count))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    RankingView { rows, active_count }
}

// ---------------------------------------------------------------------------
// 活跃度当日模型明细（activity 日弹窗）
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct DayModelRow {
    pub label: String,
    pub request_count: i64,
    pub total_tokens: i64,
}

/// `modelSeries` 的点按本地日历日归组（键与活跃度格子一致）。
pub fn day_models_for(model_series: &[UsageModelSeriesEntry], date_key: &str) -> Vec<DayModelRow> {
    let mut rows = Vec::new();
    for entry in model_series {
        for point in &entry.points {
            let Some(datetime) = parse_datetime(&point.bucket) else {
                continue;
            };
            if activity_date_key(datetime.date_naive()) == date_key {
                rows.push(DayModelRow {
                    label: entry.model.clone(),
                    request_count: point.totals.request_count,
                    total_tokens: point.totals.total_tokens,
                });
            }
        }
    }
    rows
}

/// 当日模型明细按 Token 降序、请求数降序取前 `limit` 条。
pub fn top_day_models(mut rows: Vec<DayModelRow>, limit: usize) -> Vec<DayModelRow> {
    rows.sort_by(|a, b| {
        b.total_tokens
            .cmp(&a.total_tokens)
            .then_with(|| b.request_count.cmp(&a.request_count))
    });
    rows.truncate(limit);
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::usage::{UsageSeriesPoint, UsageTotals};
    use serde_json::json;

    fn totals() -> UsageTotals {
        UsageTotals {
            request_count: 1,
            error_count: 0,
            input_tokens: 100,
            output_tokens: 50,
            total_tokens: 150,
            cost_usd: 0.01,
            success_rate: 1.0,
            cache_ratio: 0.0,
            cache_tokens: 0,
            ..Default::default()
        }
    }

    fn client_row(
        client: Option<&str>,
        label: &str,
        model: Option<&str>,
        totals: UsageTotals,
    ) -> UsageComparisonRow {
        UsageComparisonRow {
            caption: label.to_owned(),
            client: client.map(str::to_owned),
            key: label.to_owned(),
            label: label.to_owned(),
            model: model.map(str::to_owned),
            provider: Some("provider-a".to_owned()),
            totals,
            ..Default::default()
        }
    }

    #[test]
    fn client_usage_merges_rows_and_builds_model_titles() {
        let rows: Vec<UsageComparisonRow> = vec![
            client_row(
                Some("Claude Code"),
                "Claude Code / provider-a/model-a",
                Some("model-a"),
                totals(),
            ),
            client_row(
                Some("Claude Code"),
                "Claude Code / provider-a/model-b",
                Some("model-b"),
                UsageTotals {
                    request_count: 2,
                    error_count: 1,
                    input_tokens: 600,
                    total_tokens: 900,
                    cost_usd: 0.02,
                    cache_tokens: 200,
                    unpriced_requests: Some(1),
                    ..Default::default()
                },
            ),
            client_row(
                Some("curl"),
                "curl / provider-b/model-c",
                Some("model-c"),
                totals(),
            ),
            client_row(None, "orphan", None, totals()),
        ];
        let merged = aggregate_client_usage(&rows);
        assert_eq!(merged.len(), 2);
        let claude = &merged[0];
        assert_eq!(claude.client, "Claude Code");
        assert_eq!(claude.request_count, 3);
        assert_eq!(claude.error_count, 1);
        assert_eq!(claude.total_tokens, 1050);
        assert_eq!(claude.input_tokens, 700);
        assert_eq!(claude.cache_tokens, 200);
        assert_eq!(claude.unpriced_requests, 1);
        assert!((claude.cache_ratio - 200.0 / 700.0).abs() < 1e-12);
        assert_eq!(
            claude.models,
            vec!["provider-a/model-a", "provider-a/model-b"]
        );
        assert_eq!(merged[1].client, "curl");
    }

    #[test]
    fn trend_data_sorts_buckets_and_zero_fills_every_model() {
        let series: Vec<UsageModelSeriesEntry> = serde_json::from_value(json!([
            {"model": "model-a", "points": [
                {"bucket": "2026-08-09", "label": "08-09", "requestCount": 5, "totalTokens": 750},
                {"bucket": "2026-08-08", "label": "08-08", "requestCount": 3, "totalTokens": 450}
            ]},
            {"model": "model-b", "points": [
                {"bucket": "2026-08-08", "label": "08-08", "requestCount": 1, "totalTokens": 150}
            ]}
        ]))
        .unwrap();
        let tokens = build_trend_data(&series, TrendMetric::Tokens);
        assert_eq!(tokens.models.len(), 2);
        assert_eq!(tokens.models[0].color_index, 0);
        assert_eq!(tokens.models[1].color_index, 1);
        assert_eq!(tokens.rows.len(), 2);
        assert_eq!(tokens.rows[0].bucket, "2026-08-08");
        assert_eq!(tokens.rows[0].values, vec![450.0, 150.0]);
        assert_eq!(tokens.rows[1].values, vec![750.0, 0.0], "缺省补 0");

        let requests = build_trend_data(&series, TrendMetric::Requests);
        assert_eq!(requests.rows[0].values, vec![3.0, 1.0]);
        assert_eq!(requests.rows[1].values, vec![5.0, 0.0]);
    }

    fn ranking_stats() -> UsageStatsSnapshot {
        serde_json::from_value(json!({
            "clientModels": [
                {"client": "Claude Code", "label": "Claude Code / p/model-a", "model": "model-a", "key": "a",
                 "requestCount": 6, "errorCount": 1, "inputTokens": 600, "outputTokens": 300,
                 "totalTokens": 900, "costUsd": 0.02, "cacheTokens": 200, "cacheRatio": 0.3333,
                 "successRate": 0.833, "unpricedRequests": 0},
                {"client": "Claude Code", "label": "Claude Code / p/model-b", "model": "model-b", "key": "b",
                 "requestCount": 2, "errorCount": 0, "inputTokens": 100, "outputTokens": 0,
                 "totalTokens": 100, "costUsd": 0.005, "cacheTokens": 0, "cacheRatio": 0,
                 "successRate": 1, "unpricedRequests": 1},
                {"client": "curl", "label": "curl / p/model-c", "model": "model-c", "key": "c",
                 "requestCount": 4, "errorCount": 0, "inputTokens": 400, "outputTokens": 0,
                 "totalTokens": 400, "costUsd": 0.001, "cacheTokens": 0, "cacheRatio": 0,
                 "successRate": 1, "unpricedRequests": 0}
            ],
            "models": [
                {"label": "model-a", "key": "model-a", "requestCount": 8, "errorCount": 1,
                 "inputTokens": 800, "outputTokens": 400, "totalTokens": 1200, "costUsd": 0.03,
                 "cacheRatio": 0.25, "cacheTokens": 200, "avgDecodeTps": 40,
                 "p50FirstByteMs": 100, "p95FirstByteMs": 300, "p50DecodeTps": 35, "p95DecodeTps": 60,
                 "successRate": 0.875, "unpricedRequests": 0},
                {"label": "model-b", "key": "model-b", "requestCount": 2, "errorCount": 0,
                 "inputTokens": 200, "outputTokens": 100, "totalTokens": 300, "costUsd": 0.01,
                 "cacheRatio": 0, "cacheTokens": 0, "avgDecodeTps": 60,
                 "p50FirstByteMs": 70, "p95FirstByteMs": 120, "p50DecodeTps": 55, "p95DecodeTps": 80,
                 "successRate": 1, "unpricedRequests": 1},
                {"label": "model-c", "key": "model-c", "requestCount": 1, "errorCount": 0,
                 "inputTokens": 5000, "outputTokens": 0, "totalTokens": 5000, "costUsd": 0.001,
                 "cacheRatio": 0, "cacheTokens": 0, "avgDecodeTps": 0,
                 "p50FirstByteMs": 0, "p95FirstByteMs": 0, "p50DecodeTps": 0, "p95DecodeTps": 0,
                 "successRate": 1, "unpricedRequests": 1}
            ],
            "range": "7d"
        }))
        .unwrap()
    }

    #[test]
    fn ranking_sorting_and_metric_filters_match_old_rules() {
        let stats = ranking_stats();
        let clients = aggregate_client_usage(&stats.client_models);
        let names = |view: &RankingView| -> Vec<String> {
            view.rows.iter().map(|row| row.name.clone()).collect()
        };

        let tokens = ranking_view(
            &stats,
            &clients,
            RankingDimension::Models,
            RankingMetric::Tokens,
        );
        assert_eq!(names(&tokens), vec!["model-c", "model-a", "model-b"]);
        assert_eq!(tokens.active_count, 3);

        let requests = ranking_view(
            &stats,
            &clients,
            RankingDimension::Models,
            RankingMetric::Requests,
        );
        assert_eq!(names(&requests), vec!["model-a", "model-b", "model-c"]);

        // 首字延迟升序（最快在前），解码速度降序。
        let first_byte = ranking_view(
            &stats,
            &clients,
            RankingDimension::Models,
            RankingMetric::FirstByte,
        );
        assert_eq!(names(&first_byte), vec!["model-b", "model-a"]);
        let decode = ranking_view(
            &stats,
            &clients,
            RankingDimension::Models,
            RankingMetric::Decode,
        );
        assert_eq!(names(&decode), vec!["model-b", "model-a"]);

        // 费用榜剔除全未定价（model-c），部分未定价保留。
        let cost = ranking_view(
            &stats,
            &clients,
            RankingDimension::Models,
            RankingMetric::Cost,
        );
        assert_eq!(names(&cost), vec!["model-a", "model-b"]);
        assert_eq!(cost.rows[1].unpriced_requests, 1);

        // 失败榜只收有失败的行。
        let failures = ranking_view(
            &stats,
            &clients,
            RankingDimension::Models,
            RankingMetric::Failures,
        );
        assert_eq!(names(&failures), vec!["model-a"]);

        // 客户端维度：按归并后的用量排序，性能指标不参与。
        let client_tokens = ranking_view(
            &stats,
            &clients,
            RankingDimension::Clients,
            RankingMetric::Tokens,
        );
        assert_eq!(names(&client_tokens), vec!["Claude Code", "curl"]);
        assert_eq!(client_tokens.rows[0].total_tokens, 1000);
        let client_first_byte = ranking_view(
            &stats,
            &clients,
            RankingDimension::Clients,
            RankingMetric::FirstByte,
        );
        assert!(client_first_byte.rows.is_empty());
        assert_eq!(client_first_byte.active_count, 2);
    }

    #[test]
    fn ranking_empty_views_keep_active_count() {
        let mut stats = ranking_stats();
        stats.models.retain(|row| row.totals.request_count == 0);
        let clients = aggregate_client_usage(&stats.client_models);
        let view = ranking_view(
            &stats,
            &clients,
            RankingDimension::Models,
            RankingMetric::Tokens,
        );
        assert!(view.rows.is_empty());
        assert_eq!(view.active_count, 0);
    }

    #[test]
    fn filters_and_options_follow_protocol() {
        assert_eq!(
            usage_stats_filter_json("today", "k1", "model-a", "ZCode"),
            json!({"includeProxy": true, "credential": "k1", "model": "model-a", "client": "ZCode"})
        );
        assert_eq!(usage_stats_filter_json("7d", "", "", ""), json!({}));
        assert_eq!(
            usage_activity_filter_json("k1"),
            json!({"credential": "k1"})
        );
        assert_eq!(usage_activity_filter_json(""), json!({}));

        let stats = ranking_stats();
        assert_eq!(
            usage_model_options(&stats),
            vec!["model-a", "model-b", "model-c"]
        );
        assert_eq!(usage_client_options(&stats), vec!["Claude Code", "curl"]);
    }

    #[test]
    fn day_models_are_grouped_by_local_date_and_sorted() {
        let series: Vec<UsageModelSeriesEntry> = serde_json::from_value(json!([
            {"model": "model-a", "points": [
                {"bucket": "2026-08-08", "label": "08-08", "requestCount": 3, "totalTokens": 450},
                {"bucket": "2026-08-09", "label": "08-09", "requestCount": 5, "totalTokens": 750}
            ]},
            {"model": "model-b", "points": [
                {"bucket": "2026-08-08", "label": "08-08", "requestCount": 2, "totalTokens": 900}
            ]}
        ]))
        .unwrap();
        let rows = day_models_for(&series, "2026-08-08");
        assert_eq!(rows.len(), 2);
        let top = top_day_models(rows, 2);
        assert_eq!(top.len(), 2);
        assert_eq!(top[0].label, "model-b");
        assert_eq!(top[0].total_tokens, 900);
        assert_eq!(top[1].label, "model-a");
        assert_eq!(top[1].total_tokens, 450);
        assert!(day_models_for(&series, "2026-08-10").is_empty());
    }

    #[test]
    fn trend_row_point_defaults() {
        let point = UsageSeriesPoint::default();
        assert_eq!(point.totals.total_tokens, 0);
    }
}
