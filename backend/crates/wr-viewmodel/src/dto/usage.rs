//! 用量统计契约 DTO（`getUsageStats`、`getApiKeyQuotaUsage`、
//! `getApiKeyLastUsed` 的实际回包形状）。

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// 用量汇总（`UsageTotals`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageTotals {
    #[serde(default)]
    pub avg_duration_ms: f64,
    /// `recentRequests` 行（单请求快照）不带这两个聚合字段，故可缺省。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avg_first_byte_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avg_decode_tps: Option<f64>,
    #[serde(default)]
    pub cache_ratio: f64,
    #[serde(default)]
    pub cache_tokens: i64,
    #[serde(default)]
    pub cache_write_tokens: i64,
    #[serde(default)]
    pub cost_usd: f64,
    #[serde(default)]
    pub error_count: i64,
    #[serde(default)]
    pub input_tokens: i64,
    #[serde(default)]
    pub output_tokens: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p50_first_byte_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p95_first_byte_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p50_decode_tps: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p95_decode_tps: Option<f64>,
    #[serde(default)]
    pub request_count: i64,
    #[serde(default)]
    pub success_rate: f64,
    #[serde(default)]
    pub total_tokens: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unpriced_requests: Option<i64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 时间序列点（`UsageSeriesPoint`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSeriesPoint {
    #[serde(default)]
    pub bucket: String,
    #[serde(default)]
    pub label: String,
    #[serde(flatten)]
    pub totals: UsageTotals,
}

/// 模型序列（`UsageModelSeriesEntry`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UsageModelSeriesEntry {
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub points: Vec<UsageSeriesPoint>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 对比行（`UsageComparisonRow`，排行 / 最近请求共用）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageComparisonRow {
    #[serde(default)]
    pub caption: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential_id: Option<String>,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logical_model: Option<String>,
    #[serde(default)]
    pub max_share: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(flatten)]
    pub totals: UsageTotals,
}

/// `getUsageStats` 回包（`UsageStatsSnapshot`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageStatsSnapshot {
    #[serde(default)]
    pub client_models: Vec<UsageComparisonRow>,
    #[serde(default)]
    pub generated_at: String,
    #[serde(default)]
    pub model_series: Vec<UsageModelSeriesEntry>,
    #[serde(default)]
    pub models: Vec<UsageComparisonRow>,
    #[serde(default)]
    pub provider_models: Vec<UsageComparisonRow>,
    #[serde(default)]
    pub range: String,
    #[serde(default)]
    pub recent_requests: Vec<UsageComparisonRow>,
    #[serde(default)]
    pub series: Vec<UsageSeriesPoint>,
    #[serde(default)]
    pub totals: UsageTotals,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 单密钥累计用量（`ApiKeyQuotaUsageEntry.totals`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiKeyQuotaTotals {
    #[serde(default)]
    pub cost_usd: f64,
    #[serde(default)]
    pub request_count: i64,
    #[serde(default)]
    pub total_tokens: i64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `getApiKeyQuotaUsage` 的单密钥条目。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiKeyQuotaUsageEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifetime: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_tokens: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub totals: Option<ApiKeyQuotaTotals>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_ms: Option<i64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `getApiKeyQuotaUsage` 回包：密钥 id → 条目。
pub type ApiKeyQuotaUsageMap = Map<String, Value>;

/// `getApiKeyLastUsed` 回包：密钥 id → 最近使用时间（ISO 串）。
pub type ApiKeyLastUsedMap = std::collections::BTreeMap<String, String>;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn usage_snapshot_roundtrips_full_field_sample() {
        let totals = json!({
            "avgDurationMs": 1200.5,
            "avgFirstByteMs": 300.25,
            "avgDecodeTps": 44.5,
            "cacheRatio": 0.25,
            "cacheTokens": 20,
            "cacheWriteTokens": 5,
            "costUsd": 0.0123,
            "errorCount": 1,
            "inputTokens": 100,
            "outputTokens": 50,
            "p50FirstByteMs": 280.0,
            "p95FirstByteMs": 350.0,
            "p50DecodeTps": 40.0,
            "p95DecodeTps": 60.0,
            "requestCount": 3,
            "successRate": 0.6667,
            "totalTokens": 150,
            "unpricedRequests": 0
        });
        let mut row = totals.clone();
        let obj = row.as_object_mut().unwrap();
        obj.insert("caption".into(), json!("hits"));
        obj.insert("client".into(), json!("Claude Code"));
        obj.insert("credential".into(), json!("Key One"));
        obj.insert("credentialId".into(), json!("key-1"));
        obj.insert("key".into(), json!("p1/m1"));
        obj.insert("label".into(), json!("P1 / m1"));
        obj.insert("logicalModel".into(), json!("m1"));
        obj.insert("maxShare".into(), json!(1.0));
        obj.insert("model".into(), json!("m1"));
        obj.insert("provider".into(), json!("p1"));

        let mut point = totals.clone();
        let obj = point.as_object_mut().unwrap();
        obj.insert("bucket".into(), json!("2026-12-20"));
        obj.insert("label".into(), json!("12/20"));

        let sample = json!({
            "clientModels": [row.clone()],
            "generatedAt": "2026-12-20T12:00:00Z",
            "modelSeries": [{"model": "m1", "points": [point.clone()]}],
            "models": [row.clone()],
            "providerModels": [row.clone()],
            "range": "7d",
            "recentRequests": [row.clone()],
            "series": [point.clone()],
            "totals": totals.clone()
        });
        let snapshot: UsageStatsSnapshot = serde_json::from_value(sample.clone()).unwrap();
        assert_eq!(snapshot.range, "7d");
        assert_eq!(snapshot.totals.request_count, 3);
        assert_eq!(snapshot.totals.cost_usd, 0.0123);
        assert_eq!(snapshot.series[0].bucket, "2026-12-20");
        assert_eq!(snapshot.series[0].totals.total_tokens, 150);
        assert_eq!(snapshot.models[0].label, "P1 / m1");
        assert_eq!(snapshot.models[0].totals.input_tokens, 100);
        assert_eq!(snapshot.model_series[0].points[0].label, "12/20");
        assert!(
            crate::equality::deep_equal(&serde_json::to_value(&snapshot).unwrap(), &sample),
            "反序列化 → 序列化必须逐字段等价"
        );
    }

    #[test]
    fn compare_roundtrip_is_key_order_insensitive() {
        // serde_json(preserve_order) 的 Map 相等不依赖键序；flatten 结构
        // 重新序列化会调整键序，值必须等价。
        let original = json!({"b": 1, "a": 2});
        let mut reordered = Map::new();
        reordered.insert("a".into(), json!(2));
        reordered.insert("b".into(), json!(1));
        let mut flatten_value = Map::new();
        flatten_value.insert("b".into(), json!(1));
        flatten_value.insert("a".into(), json!(2));
        assert_eq!(original, Value::Object(reordered));
        assert_eq!(original, Value::Object(flatten_value));
    }

    #[test]
    fn quota_usage_entry_roundtrips_and_omits_absent_fields() {
        let entry = json!({
            "totals": {"requestCount": 3, "totalTokens": 150, "costUsd": 0.5},
            "totalTokens": 80,
            "costUsd": 0.2,
            "windowMs": 86400000
        });
        let parsed: ApiKeyQuotaUsageEntry = serde_json::from_value(entry.clone()).unwrap();
        assert_eq!(parsed.total_tokens, Some(80));
        assert_eq!(parsed.cost_usd, Some(0.2));
        assert_eq!(parsed.window_ms, Some(86400000));
        assert_eq!(parsed.lifetime, None);
        assert_eq!(parsed.totals.as_ref().unwrap().request_count, 3);
        assert_eq!(serde_json::to_value(&parsed).unwrap(), entry);

        let lifetime = json!({"totalTokens": 10, "lifetime": true});
        let parsed: ApiKeyQuotaUsageEntry = serde_json::from_value(lifetime.clone()).unwrap();
        assert_eq!(parsed.lifetime, Some(true));
        assert_eq!(serde_json::to_value(&parsed).unwrap(), lifetime);
    }
}
