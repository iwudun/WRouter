use super::types::ONE_DAY_MS;
use super::utils::parse_js_date_ms;
use super::*;
use serde_json::json;

fn key_with_limits(limits: Value, extra: Value) -> ApiKeyConfig {
    let mut base = json!({
        "createdAt": "2026-11-29T00:00:00Z",
        "id": "key_1",
        "key": "sk-test",
        "name": "Key One",
        "limits": limits,
    });
    if let (Some(target), Some(extra_map)) = (base.as_object_mut(), extra.as_object()) {
        for (key, value) in extra_map {
            target.insert(key.clone(), value.clone());
        }
    }
    serde_json::from_value(base).expect("测试密钥配置可反序列化")
}

fn usage(cost_usd: Option<f64>, total_tokens: Option<f64>) -> ApiKeyQuotaUsageEntry {
    ApiKeyQuotaUsageEntry {
        cost_usd,
        total_tokens,
        extra: Map::new(),
    }
}

fn approx(left: Option<f64>, right: f64) {
    let left = left.expect("比例应存在");
    assert!((left - right).abs() < 1e-9, "{left} ≉ {right}");
}

#[test]
fn total_window_edit_and_submit() {
    let draft = create_api_key_edit_draft(&key_with_limits(
        json!({"maxTokens": 1000, "quotaLifetime": true}),
        json!({}),
    ));
    assert_eq!(draft.quota_window, QuotaWindowChoice::Total);
    assert_eq!(draft.quota_tokens, "1000");

    let mut draft = create_api_key_draft();
    draft.quota_tokens = "1000".to_owned();
    draft.quota_window = QuotaWindowChoice::Total;
    let limits = api_key_limits_from_draft(&draft).expect("应产生额度");
    assert_eq!(limits.quota_lifetime, Some(true));
    assert_eq!(limits.quota_window_ms, None);
    assert_eq!(limits.max_tokens, Some(1000));

    let mut draft = create_api_key_draft();
    draft.quota_tokens = String::new();
    draft.quota_cost = "10".to_owned();
    draft.quota_window = QuotaWindowChoice::Total;
    let limits = api_key_limits_from_draft(&draft).expect("应产生额度");
    assert_eq!(limits.quota_lifetime, Some(true));
    assert_eq!(limits.max_cost, Some(10.0));
    assert_eq!(limits.max_tokens, None);
}

#[test]
fn cost_limits_draft_pipeline() {
    let mut draft = create_api_key_draft();
    draft.quota_cost = "12.5".to_owned();
    draft.quota_cost_currency = DisplayCurrency::Usd;
    let limits = api_key_limits_from_draft(&draft).expect("应产生额度");
    assert_eq!(limits.max_cost, Some(12.5));
    assert_eq!(limits.max_cost_currency.as_deref(), Some("USD"));
    assert_eq!(limits.quota_window_ms, Some(86_400_000));

    let draft = create_api_key_edit_draft(&key_with_limits(
        json!({"maxCost": 100, "maxCostCurrency": "CNY", "quotaWindowMs": 86_400_000}),
        json!({}),
    ));
    assert_eq!(draft.quota_cost, "100");
    assert_eq!(draft.quota_cost_currency, DisplayCurrency::Cny);
    let limits = api_key_limits_from_draft(&draft).expect("应产生额度");
    assert_eq!(limits.max_cost, Some(100.0));
    assert_eq!(limits.max_cost_currency.as_deref(), Some("CNY"));

    assert_eq!(api_key_limits_from_draft(&create_api_key_draft()), None);

    let mut invalid = create_api_key_draft();
    invalid.quota_cost = "-5".to_owned();
    assert_eq!(api_key_limits_from_draft(&invalid), None);
    invalid.quota_cost = "abc".to_owned();
    assert_eq!(api_key_limits_from_draft(&invalid), None);
}

#[test]
fn normalize_limits_whitelist() {
    let limits = normalize_api_key_limits(Some(
        &json!({"maxCost": 7.5, "maxCostCurrency": "USD", "quotaLifetime": true}),
    ))
    .expect("有效额度");
    assert!(crate::equality::deep_equal(
        &serde_json::to_value(&limits).unwrap(),
        &json!({"maxCost": 7.5, "maxCostCurrency": "USD", "quotaLifetime": true})
    ));

    let usd =
        normalize_api_key_limits(Some(&json!({"maxCost": 1, "maxCostCurrency": "usd"}))).unwrap();
    assert_eq!(usd.max_cost_currency.as_deref(), Some("USD"));
    let eur =
        normalize_api_key_limits(Some(&json!({"maxCost": 1, "maxCostCurrency": "EUR"}))).unwrap();
    assert_eq!(eur.max_cost_currency.as_deref(), Some("CNY"));
    let missing = normalize_api_key_limits(Some(&json!({"maxCost": 1}))).unwrap();
    assert_eq!(missing.max_cost_currency.as_deref(), Some("CNY"));

    assert_eq!(
        normalize_api_key_limits(Some(&json!({"maxCost": -1}))),
        None
    );
    let string_number = normalize_api_key_limits(Some(&json!({"maxCost": "3.5"}))).unwrap();
    assert_eq!(string_number.max_cost, Some(3.5));
    assert_eq!(
        normalize_api_key_limits(Some(&json!({"maxTokens": -9, "quotaLifetime": "yes"}))),
        None
    );

    assert_eq!(
        normalize_api_key_limits(Some(&json!({
            "rpm": 60, "rph": 100, "tpm": 5000, "tph": 10_000, "tpd": 50_000,
            "rpd": 9, "maxRequests": 5, "windowMs": 60_000, "ipm": 3
        }))),
        None
    );
    let kept = normalize_api_key_limits(Some(
        &json!({"rpm": 60, "maxTokens": 1000, "quotaWindowMs": 3_600_000}),
    ))
    .unwrap();
    assert!(crate::equality::deep_equal(
        &serde_json::to_value(&kept).unwrap(),
        &json!({"maxTokens": 1000, "quotaWindowMs": 3_600_000})
    ));
}

#[test]
fn quota_meter_reads_window_usage_and_labels() {
    assert_eq!(
        api_key_quota_meter(
            None,
            Some(&usage(Some(1.0), Some(1.0))),
            ApiKeyQuotaMetric::Tokens,
            7.2
        ),
        None
    );
    let tokens_only =
        serde_json::from_value::<ApiKeyLimitConfig>(json!({"maxTokens": 100})).unwrap();
    assert_eq!(
        api_key_quota_meter(Some(&tokens_only), None, ApiKeyQuotaMetric::Cost, 7.2),
        None
    );

    let limits = serde_json::from_value::<ApiKeyLimitConfig>(
        json!({"maxTokens": 10_000, "quotaWindowMs": 3_600_000}),
    )
    .unwrap();
    let meter = api_key_quota_meter(
        Some(&limits),
        Some(&usage(Some(0.0), Some(3000.0))),
        ApiKeyQuotaMetric::Tokens,
        7.2,
    )
    .expect("应产生计量");
    assert_eq!(meter.limit, 10_000.0);
    approx(meter.ratio, 0.3);
    assert_eq!(meter.used, Some(3000.0));
    assert_eq!(meter.window_label, "per hour");

    let limits = serde_json::from_value::<ApiKeyLimitConfig>(
        json!({"maxCost": 10, "maxCostCurrency": "USD", "quotaLifetime": true}),
    )
    .unwrap();
    let meter = api_key_quota_meter(
        Some(&limits),
        Some(&usage(Some(4.0), Some(0.0))),
        ApiKeyQuotaMetric::Cost,
        7.2,
    )
    .expect("应产生计量");
    assert_eq!(meter.limit, 10.0);
    approx(meter.ratio, 0.4);
    assert_eq!(meter.used, Some(4.0));
    assert_eq!(meter.window_label, "All time");

    let limits = serde_json::from_value::<ApiKeyLimitConfig>(
        json!({"maxCost": 72, "maxCostCurrency": "CNY"}),
    )
    .unwrap();
    let meter = api_key_quota_meter(
        Some(&limits),
        Some(&usage(Some(3.6), None)),
        ApiKeyQuotaMetric::Cost,
        7.2,
    )
    .expect("应产生计量");
    assert_eq!(meter.limit, 72.0);
    approx(meter.ratio, 0.36);
    assert_eq!(meter.used, Some(3.6));
    assert_eq!(meter.window_label, "per day");
    let fallback_rate = api_key_quota_meter(
        Some(&limits),
        Some(&usage(Some(3.6), None)),
        ApiKeyQuotaMetric::Cost,
        0.0,
    )
    .expect("应产生计量");
    approx(fallback_rate.ratio, 0.36);

    let limits = serde_json::from_value::<ApiKeyLimitConfig>(json!({"maxCost": 10})).unwrap();
    let totals_only = ApiKeyQuotaUsageEntry {
        cost_usd: None,
        total_tokens: None,
        extra: Map::new(),
    };
    let meter = api_key_quota_meter(
        Some(&limits),
        Some(&totals_only),
        ApiKeyQuotaMetric::Cost,
        7.2,
    )
    .expect("应产生计量");
    assert_eq!(meter.limit, 10.0);
    assert_eq!(meter.ratio, None);
    assert_eq!(meter.used, None);
    assert_eq!(meter.window_label, "per day");
}

#[test]
fn quota_exhausted_and_effective_status() {
    let limits = serde_json::from_value::<ApiKeyLimitConfig>(
        json!({"maxCost": 72, "maxCostCurrency": "CNY", "quotaLifetime": true}),
    )
    .unwrap();
    assert!(!api_key_quota_exhausted(
        Some(&limits),
        Some(&usage(Some(9.99), None)),
        7.2
    ));
    assert!(api_key_quota_exhausted(
        Some(&limits),
        Some(&usage(Some(10.0), None)),
        7.2
    ));
    assert!(api_key_quota_exhausted(
        Some(&limits),
        Some(&usage(Some(10.0), None)),
        0.0
    ));
    let usd_limits = serde_json::from_value::<ApiKeyLimitConfig>(
        json!({"maxCost": 1, "maxCostCurrency": "USD"}),
    )
    .unwrap();
    assert!(api_key_quota_exhausted(
        Some(&usd_limits),
        Some(&usage(Some(1.0), None)),
        7.2
    ));

    let lifetime_tokens = serde_json::from_value::<ApiKeyLimitConfig>(
        json!({"maxTokens": 100, "quotaLifetime": true}),
    )
    .unwrap();
    assert!(api_key_quota_exhausted(
        Some(&lifetime_tokens),
        Some(&usage(None, Some(100.0))),
        7.2
    ));
    let window_tokens = serde_json::from_value::<ApiKeyLimitConfig>(
        json!({"maxTokens": 100, "quotaWindowMs": 86_400_000}),
    )
    .unwrap();
    assert!(!api_key_quota_exhausted(
        Some(&window_tokens),
        Some(&usage(None, Some(500.0))),
        7.2
    ));
    assert!(!api_key_quota_exhausted(Some(&lifetime_tokens), None, 7.2));

    let exhausted_usage = usage(Some(10.0), None);
    let exhausted_limits = serde_json::from_value::<ApiKeyLimitConfig>(
        json!({"maxCost": 72, "maxCostCurrency": "CNY"}),
    )
    .unwrap();
    let past = "2000-01-01T00:00:00.000Z";
    assert_eq!(
        api_key_effective_status(
            false,
            Some(past),
            Some(&exhausted_limits),
            Some(&exhausted_usage),
            7.2
        ),
        ApiKeyEffectiveStatus::Disabled
    );
    assert_eq!(
        api_key_effective_status(
            true,
            Some(past),
            Some(&exhausted_limits),
            Some(&exhausted_usage),
            7.2
        ),
        ApiKeyEffectiveStatus::Expired
    );
    assert_eq!(
        api_key_effective_status(
            true,
            None,
            Some(&exhausted_limits),
            Some(&exhausted_usage),
            7.2
        ),
        ApiKeyEffectiveStatus::Exhausted
    );
    assert_eq!(
        api_key_effective_status(true, None, Some(&exhausted_limits), None, 7.2),
        ApiKeyEffectiveStatus::Enabled
    );
    assert_eq!(
        api_key_effective_status(true, None, None, None, 7.2),
        ApiKeyEffectiveStatus::Enabled
    );
}

#[test]
fn inferred_expiration_preset_from_created_delta() {
    let created = "2026-11-05T10:00:00.000Z";
    let with_created = |expires_at: Option<&str>| ApiKeyConfig {
        created_at: Some(created.to_owned()),
        expires_at: expires_at.map(str::to_owned),
        ..Default::default()
    };
    assert_eq!(
        inferred_api_key_expiration_preset(&with_created(Some("2026-11-12T10:00:00.000Z"))),
        Some(ApiKeyExpirationPreset::Days7)
    );
    assert_eq!(
        inferred_api_key_expiration_preset(&with_created(Some("2026-12-05T10:00:00.000Z"))),
        Some(ApiKeyExpirationPreset::Days30)
    );
    assert_eq!(
        inferred_api_key_expiration_preset(&with_created(Some("2027-02-03T10:00:00.000Z"))),
        Some(ApiKeyExpirationPreset::Days90)
    );
    assert_eq!(
        inferred_api_key_expiration_preset(&with_created(Some("2026-12-31T00:00:00.000Z"))),
        None
    );
    let legacy = ApiKeyConfig {
        created_at: Some("1970-01-01T00:00:00.000Z".to_owned()),
        expires_at: Some("2026-12-05T10:00:00.000Z".to_owned()),
        ..Default::default()
    };
    assert_eq!(inferred_api_key_expiration_preset(&legacy), None);
    assert_eq!(
        inferred_api_key_expiration_preset(&with_created(None)),
        None
    );
}

#[test]
fn edit_draft_echoes_expiration_preset() {
    let created_expires = json!({
        "createdAt": "2026-11-05T10:00:00.000Z",
        "expiresAt": "2026-12-05T10:00:00.000Z",
    });
    assert_eq!(
        create_api_key_edit_draft(&key_with_limits(json!({}), created_expires.clone()))
            .expiration_preset,
        ApiKeyExpirationPreset::Days30
    );
    assert_eq!(
        create_api_key_edit_draft(&key_with_limits(
            json!({}),
            json!({
                "createdAt": "2026-11-05T10:00:00.000Z",
                "expiresAt": "2026-12-31T00:00:00.000Z",
            })
        ))
        .expiration_preset,
        ApiKeyExpirationPreset::Custom
    );
    assert_eq!(
        create_api_key_edit_draft(&key_with_limits(json!({}), json!({}))).expiration_preset,
        ApiKeyExpirationPreset::Never
    );
}

#[test]
fn expires_at_draft_keeps_existing_when_preset_unchanged() {
    let current = key_with_limits(
        json!({}),
        json!({
            "createdAt": "2026-11-05T10:00:00.000Z",
            "expiresAt": "2026-12-05T10:00:00.000Z",
        }),
    );
    let mut draft = create_api_key_draft();
    draft.expiration_preset = ApiKeyExpirationPreset::Days30;
    assert_eq!(
        expires_at_from_api_key_draft(&draft, Some(&current)).as_deref(),
        Some("2026-12-05T10:00:00.000Z")
    );
    draft.expiration_preset = ApiKeyExpirationPreset::Never;
    assert_eq!(expires_at_from_api_key_draft(&draft, Some(&current)), None);

    let before = Utc::now().timestamp_millis();
    draft.expiration_preset = ApiKeyExpirationPreset::Days7;
    let renewed = expires_at_from_api_key_draft(&draft, Some(&current)).expect("应生成新过期时间");
    let renewed_ms = parse_js_date_ms(&renewed).expect("生成值可解析");
    assert!(renewed_ms >= before + 7 * ONE_DAY_MS - 1000);
    let fresh = expires_at_from_api_key_draft(&draft, None).expect("应生成新过期时间");
    let fresh_ms = parse_js_date_ms(&fresh).expect("生成值可解析");
    assert!(fresh_ms >= before + 7 * ONE_DAY_MS - 1000);
}

#[test]
fn editing_drops_retired_rate_limits_and_keeps_identity() {
    let current = key_with_limits(
        json!({
            "rpm": 60, "tpm": 5000, "maxRequests": 5, "windowMs": 60_000,
            "maxCost": 10, "quotaLifetime": true
        }),
        json!({
            "createdAt": "2026-11-05T10:00:00.000Z",
            "expiresAt": "2026-12-05T10:00:00.000Z",
        }),
    );
    let mut draft = create_api_key_edit_draft(&current);
    draft.name = "Renamed".to_owned();
    let saved = update_api_key_editable_config(&current, &draft);
    let limits = saved.limits.clone().expect("应保留额度");
    assert!(crate::equality::deep_equal(
        &serde_json::to_value(&limits).unwrap(),
        &json!({"maxCost": 10, "maxCostCurrency": "CNY", "quotaLifetime": true})
    ));
    assert_eq!(saved.created_at, current.created_at);
    assert_eq!(saved.id.as_deref(), Some("key_1"));
    assert_eq!(saved.key.as_deref(), Some("sk-test"));
    assert_eq!(saved.name.as_deref(), Some("Renamed"));
    assert_eq!(
        saved.expires_at.as_deref(),
        Some("2026-12-05T10:00:00.000Z")
    );
    assert_eq!(saved.models, None);
}

fn key_with_quota_window(quota_window_ms: Option<i64>) -> ApiKeyConfig {
    ApiKeyConfig {
        id: Some("key_1".to_owned()),
        key: Some("sk-test".to_owned()),
        name: Some("Key One".to_owned()),
        created_at: Some("2026-11-05T00:00:00Z".to_owned()),
        limits: Some(ApiKeyLimitConfig {
            max_tokens: Some(1000),
            quota_window_ms,
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[test]
fn quota_window_presets_map_one_to_one() {
    assert_eq!(
        quota_window_preset_from_ms(Some(QUOTA_WINDOW_MS.minute)),
        Some(QuotaWindowPreset::Minute)
    );
    assert_eq!(
        quota_window_preset_from_ms(Some(QUOTA_WINDOW_MS.hour)),
        Some(QuotaWindowPreset::Hour)
    );
    assert_eq!(
        quota_window_preset_from_ms(Some(QUOTA_WINDOW_MS.day)),
        Some(QuotaWindowPreset::Day)
    );
    assert_eq!(
        quota_window_preset_from_ms(Some(QUOTA_WINDOW_MS.week)),
        Some(QuotaWindowPreset::Week)
    );
    assert_eq!(
        quota_window_preset_from_ms(Some(QUOTA_WINDOW_MS.month)),
        Some(QuotaWindowPreset::Month)
    );
    assert_eq!(quota_window_preset_from_ms(Some(7_200_000)), None);
    assert_eq!(quota_window_preset_from_ms(Some(90_000)), None);
    assert_eq!(quota_window_preset_from_ms(None), None);

    assert_eq!(
        quota_window_ms_from_preset(QuotaWindowPreset::Minute),
        60_000
    );
    assert_eq!(
        quota_window_ms_from_preset(QuotaWindowPreset::Hour),
        3_600_000
    );
    assert_eq!(
        quota_window_ms_from_preset(QuotaWindowPreset::Day),
        86_400_000
    );
    assert_eq!(
        quota_window_ms_from_preset(QuotaWindowPreset::Week),
        604_800_000
    );
    assert_eq!(
        quota_window_ms_from_preset(QuotaWindowPreset::Month),
        2_592_000_000
    );
}

#[test]
fn quota_window_edit_roundtrip_preserves_unknown_values() {
    let draft = create_api_key_edit_draft(&key_with_quota_window(Some(QUOTA_WINDOW_MS.week)));
    assert_eq!(
        draft.quota_window,
        QuotaWindowChoice::Preset(QuotaWindowPreset::Week)
    );
    assert_eq!(draft.quota_window_custom_ms, None);
    assert_eq!(
        api_key_limits_from_draft(&draft).and_then(|limits| limits.quota_window_ms),
        Some(604_800_000)
    );

    let draft = create_api_key_edit_draft(&key_with_quota_window(Some(QUOTA_WINDOW_MS.month)));
    assert_eq!(
        draft.quota_window,
        QuotaWindowChoice::Preset(QuotaWindowPreset::Month)
    );
    assert_eq!(
        api_key_limits_from_draft(&draft).and_then(|limits| limits.quota_window_ms),
        Some(2_592_000_000)
    );

    let draft = create_api_key_edit_draft(&key_with_quota_window(Some(7_200_000)));
    assert_eq!(draft.quota_window, QuotaWindowChoice::Custom);
    assert_eq!(draft.quota_window_custom_ms, Some(7_200_000));
    let limits = api_key_limits_from_draft(&draft).expect("应保留额度");
    assert_eq!(limits.quota_window_ms, Some(7_200_000));
    assert_ne!(limits.quota_window_ms, Some(QUOTA_WINDOW_MS.day));
    assert_eq!(limits.max_tokens, Some(1000));

    let mut switched = create_api_key_edit_draft(&key_with_quota_window(Some(7_200_000)));
    switched.quota_window = QuotaWindowChoice::Preset(QuotaWindowPreset::Week);
    switched.quota_window_custom_ms = None;
    assert_eq!(
        api_key_limits_from_draft(&switched).and_then(|limits| limits.quota_window_ms),
        Some(604_800_000)
    );

    let draft = create_api_key_edit_draft(&key_with_quota_window(None));
    assert_eq!(
        draft.quota_window,
        QuotaWindowChoice::Preset(QuotaWindowPreset::Day)
    );
    assert_eq!(draft.quota_window_custom_ms, None);
    assert_eq!(
        api_key_limits_from_draft(&draft).and_then(|limits| limits.quota_window_ms),
        Some(86_400_000)
    );
}

#[test]
fn format_quota_window_duration_handles_whole_units_and_remainders() {
    assert_eq!(format_quota_window_duration(Some(7_200_000)), "2h");
    assert_eq!(format_quota_window_duration(Some(5_400_000)), "90m");
    assert_eq!(format_quota_window_duration(Some(90_000)), "90000ms");
    assert_eq!(format_quota_window_duration(Some(1_500)), "1500ms");
    assert_eq!(format_quota_window_duration(None), "");
}

#[test]
fn normalize_keys_applies_defaults_and_dedupes() {
    let values = json!([
        " sk-one ",
        {"id": "custom", "key": "sk-two", "name": " Second ", "models": [" m1 ", "m1", ""], "enabled": false},
        {"value": "sk-treble", "APIKEY": "sk-ignored"},
        {"key": "sk-one"},
        {"key": "   "}
    ]);
    let keys = normalize_api_keys(&values, Some("sk-legacy"));
    let key_values: Vec<&str> = keys
        .iter()
        .map(|key| key.key.as_deref().unwrap_or(""))
        .collect();
    assert_eq!(
        key_values,
        vec!["sk-one", "sk-two", "sk-treble", "sk-legacy"]
    );
    assert_eq!(
        keys[0].created_at.as_deref(),
        Some("1970-01-01T00:00:00.000Z")
    );
    assert_eq!(keys[0].id.as_deref(), Some("key-1"));
    assert_eq!(keys[0].name.as_deref(), Some("Routing Key 1"));
    assert_eq!(keys[1].id.as_deref(), Some("custom"));
    assert_eq!(keys[1].name.as_deref(), Some("Second"));
    assert_eq!(keys[1].enabled, Some(false));
    assert_eq!(keys[1].models, Some(vec!["m1".to_owned()]));
    assert_eq!(keys[2].id.as_deref(), Some("key-3"));
    assert_eq!(keys[3].id.as_deref(), Some("key-6"));
}

#[test]
fn key_list_mask_query_and_generation() {
    let config = AppConfig {
        api_keys: vec![
            serde_json::from_value(json!({
                "id": "key_1",
                "key": "sk-1234567890abcdef",
                "name": "",
                "createdAt": "2026-01-01T00:00:00.000Z"
            }))
            .unwrap(),
        ],
        ..Default::default()
    };
    let list = create_api_key_list(&config);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "Routing Key 1");
    assert_eq!(list[0].masked, "sk-123******cdef");
    assert!(api_key_matches_query(&list[0], ""));
    assert!(api_key_matches_query(&list[0], "routing"));
    assert!(!api_key_matches_query(&list[0], "missing"));
    assert_eq!(mask_api_key("short"), "****");

    let generated = create_generated_api_key(&create_api_key_draft());
    let value = generated.key.clone().unwrap();
    assert!(value.starts_with("sk-"));
    assert_eq!(value.len(), 3 + 32);
    assert!(generated.id.clone().unwrap().starts_with("key_"));
    assert!(generated.limits.is_none());
    assert_eq!(generated.created_at.as_deref().map(str::len), Some(24));

    let draft = create_api_key_draft();
    let parsed = chrono::NaiveDateTime::parse_from_str(&draft.expires_at, "%Y-%m-%dT%H:%M");
    assert!(parsed.is_ok(), "默认草稿过期时间应为 datetime-local 形态");
    let parsed = parsed.unwrap();
    let days = (parsed.date() - Local::now().date_naive()).num_days();
    assert!((29..=31).contains(&days), "应约为 30 天后，实际 {days}");
}

#[test]
fn allowed_source_normalizes_and_roundtrips_through_draft() {
    fn find<'a>(keys: &'a [ApiKeyConfig], id: &str) -> &'a ApiKeyConfig {
        keys.iter()
            .find(|key| key.id.as_deref() == Some(id))
            .expect("key should exist")
    }

    // 归一化：合法值保留（trim + 忽略大小写），缺失 / 未知取值归一为全部。
    let keys = normalize_api_keys(
        &json!([
            {"id": "k-local", "key": "sk-1", "allowedSource": "local"},
            {"id": "k-external", "key": "sk-2", "allowedSource": " EXTERNAL "},
            {"id": "k-all", "key": "sk-3"},
            {"id": "k-unknown", "key": "sk-4", "allowedSource": "lan"}
        ]),
        None,
    );
    assert_eq!(
        find(&keys, "k-local").allowed_source.as_deref(),
        Some("local")
    );
    assert_eq!(
        find(&keys, "k-external").allowed_source.as_deref(),
        Some("external")
    );
    assert_eq!(find(&keys, "k-all").allowed_source, None);
    assert_eq!(find(&keys, "k-unknown").allowed_source, None);

    // 编辑回填 + 改档 + 清回全部。
    let mut draft = create_api_key_edit_draft(find(&keys, "k-local"));
    assert_eq!(draft.allowed_source, Some(crate::RequestSource::Local));
    draft.allowed_source = Some(crate::RequestSource::External);
    let updated = update_api_key_editable_config(find(&keys, "k-local"), &draft);
    assert_eq!(updated.allowed_source.as_deref(), Some("external"));
    draft.allowed_source = None;
    let cleared = update_api_key_editable_config(find(&keys, "k-local"), &draft);
    assert_eq!(cleared.allowed_source, None);

    // 新建草稿默认全部；选定来源后生成条目写入 allowedSource。
    let mut add_draft = create_api_key_draft();
    assert_eq!(add_draft.allowed_source, None);
    assert_eq!(add_draft.allowed_ips, "");
    add_draft.allowed_source = Some(crate::RequestSource::Local);
    add_draft.allowed_ips = "10.0.0.1, 10.118.0.0/16 10.0.0.1".to_owned();
    let generated = create_generated_api_key(&add_draft);
    assert_eq!(generated.allowed_source.as_deref(), Some("local"));
    assert_eq!(
        generated.allowed_ips,
        Some(vec!["10.0.0.1".to_owned(), "10.118.0.0/16".to_owned()])
    );

    // 编辑回填 allowedIps 文本；非法输入不会写入配置。
    let with_ips = normalize_api_keys(
        &json!([{"id": "k-ips", "key": "sk-ips", "allowedIps": ["10.118.0.0/16", "192.168.1.7"]}]),
        None,
    );
    let edit = create_api_key_edit_draft(find(&with_ips, "k-ips"));
    assert_eq!(edit.allowed_ips, "10.118.0.0/16, 192.168.1.7");
    assert!(parse_allowed_ips("not-an-ip").is_none());
    let mut bad = edit.clone();
    bad.allowed_ips = "not-an-ip".to_owned();
    assert_eq!(
        update_api_key_editable_config(find(&with_ips, "k-ips"), &bad).allowed_ips,
        None
    );

    // 列表项暴露来源与 IP 白名单。
    let config = AppConfig {
        api_keys: keys,
        ..Default::default()
    };
    let list = create_api_key_list(&config);
    let item = list
        .iter()
        .find(|item| item.key.id.as_deref() == Some("k-external"))
        .unwrap();
    assert_eq!(item.allowed_source, Some(crate::RequestSource::External));
    let ips_item = create_api_key_list(&AppConfig {
        api_keys: with_ips,
        ..Default::default()
    });
    assert_eq!(
        ips_item[0].allowed_ips,
        vec!["10.118.0.0/16", "192.168.1.7"]
    );
}
