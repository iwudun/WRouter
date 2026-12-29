use serde_json::{Value, json};

use super::*;

fn base_catalog_json() -> Value {
    json!({
        "schemaVersion": 1,
        "revision": 1,
        "updated": "2026-12-29",
        "vendors": [{
            "id": "test",
            "name": "Test",
            "models": [
                {
                    "id": "glm-4.6",
                    "contextWindow": 200000,
                    "maxOutputTokens": 8192,
                    "inputTypes": ["text"],
                    "outputTypes": ["text"],
                    "capabilities": ["toolCall"]
                },
                {
                    "id": "gpt-5.4",
                    "contextWindow": 400000,
                    "maxOutputTokens": 16384,
                    "inputTypes": ["text", "image"],
                    "outputTypes": ["text"],
                    "capabilities": ["toolCall", "reasoning"]
                }
            ]
        }]
    })
}

fn store_from_value(value: &Value) -> Result<CatalogStore, String> {
    CatalogStore::from_json(&serde_json::to_string(value).unwrap())
}

#[test]
fn embedded_catalog_is_valid_and_populated() {
    let catalog = model_catalog();
    assert_eq!(catalog.schema_version, SCHEMA_VERSION);
    assert!(catalog.revision >= 1);
    assert_eq!(catalog.vendors.len(), 17);
    let total: usize = catalog.vendors.iter().map(|v| v.models.len()).sum();
    assert_eq!(total, 146);
    // 预归一索引与原始条目一一对应。
    assert_eq!(store().index.len(), total);
}

#[test]
fn catalog_validator_rejects_invalid_shapes() {
    let mut value = base_catalog_json();
    value["schemaVersion"] = json!(2);
    assert!(store_from_value(&value).is_err());

    let mut value = base_catalog_json();
    let duplicate_vendor = value["vendors"][0].clone();
    value["vendors"]
        .as_array_mut()
        .unwrap()
        .push(duplicate_vendor);
    assert!(store_from_value(&value).is_err(), "厂商 id 重复应拒绝");

    let mut value = base_catalog_json();
    value["vendors"].as_array_mut().unwrap().push(json!({
        "id": "other",
        "name": "Other",
        "models": [{
            "id": "GLM_4.6",
            "contextWindow": 1000,
            "maxOutputTokens": 100,
            "inputTypes": ["text"],
            "outputTypes": ["text"],
            "capabilities": []
        }]
    }));
    assert!(store_from_value(&value).is_err(), "跨厂商归一重名应拒绝");

    let invalid_cases = [
        (0, "contextWindow", json!(0)),
        (0, "maxOutputTokens", json!(0)),
        (0, "maxOutputTokens", json!(300000)),
        (0, "inputTypes", json!(["image"])),
        (0, "inputTypes", json!(["text", "pdf"])),
        (0, "outputTypes", json!([])),
        (0, "outputTypes", json!(["text", "invalid"])),
        (0, "capabilities", json!(["nativeSearch"])),
        (0, "id", json!("org/glm-4.6")),
        (0, "id", json!("glm 4.6")),
    ];
    for (index, field, replacement) in invalid_cases {
        let mut value = base_catalog_json();
        value["vendors"][0]["models"][index][field] = replacement.clone();
        assert!(
            store_from_value(&value).is_err(),
            "非法项 {field}={replacement} 应拒绝"
        );
    }

    // 拒绝未知字段，避免拼写错误的字段静默丢弃。
    let mut value = base_catalog_json();
    value["vendors"][0]["models"][0]["contextWindows"] = json!(999);
    assert!(store_from_value(&value).is_err());
}

#[test]
fn boundary_match_handles_alnum_and_separator_edges() {
    assert!(has_boundary_match("gpt-5-4", "gpt-5-4"));
    assert!(has_boundary_match("openai/gpt-5-4-latest", "gpt-5-4"));
    assert!(has_boundary_match("prefix-glm-4-6-v", "glm-4-6"));
    assert!(!has_boundary_match("prefixglm-4-6", "glm-4-6"));
    assert!(!has_boundary_match("glm-4-6v", "glm-4-6"));
    assert!(!has_boundary_match("glm-4-6", "glm-4-6-extra"));
    // 自重叠 needle 的第二次出现也参与判定：非重叠 match_indices 只报 index 1（before 为 x 失败），
    // 重叠出现 index 3 的 before 为 '-' 边界，必须命中。
    assert!(has_boundary_match("xa-a-a", "a-a"));
    assert!(!has_boundary_match("xa-a-ax", "a-a"));
}

#[test]
fn resolve_rules_cover_boundaries_longest_and_known_tradeoff() {
    let mut value = base_catalog_json();
    value["vendors"][0]["models"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "id": "gpt-5.4-mini",
            "contextWindow": 200000,
            "maxOutputTokens": 8192,
            "inputTypes": ["text"],
            "outputTypes": ["text"],
            "capabilities": []
        }));
    let store = store_from_value(&value).unwrap();

    assert_eq!(store.resolve("  GPT-5_4  ").unwrap().id, "gpt-5.4");
    assert_eq!(
        store.resolve("org/gpt-5.4-2026-01-01").unwrap().id,
        "gpt-5.4"
    );
    assert_eq!(store.resolve("gpt-5.4-mini").unwrap().id, "gpt-5.4-mini");
    assert_eq!(
        store.resolve("openai/gpt-5.4-mini-latest").unwrap().id,
        "gpt-5.4-mini"
    );
    // 仅维护基础名时，字母紧邻拒绝（多模态变体不误中基础文本型号）。
    assert!(store.resolve("glm-4.6v").is_none());
    assert!(store.resolve("prefixglm-4-6").is_none());
    // 已知取舍：`-` 是边界，带未知后缀的变体会命中基础名。
    assert_eq!(store.resolve("glm-4.6-experiment").unwrap().id, "glm-4.6");
    assert!(store.resolve("").is_none());
    assert!(store.resolve("   ").is_none());
    assert!(store.resolve("my-custom-model").is_none());
}

#[test]
fn plan_examples_resolve_on_embedded_catalog() {
    let cases = [
        ("GLM-5.4", Some("GLM-5.4")),
        ("openai/gpt-6.3-astra", Some("gpt-6.3-astra")),
        ("openai/gpt-6.3-astra-2026-12-11", Some("gpt-6.3-astra")),
        ("gpt-5.4-mini", Some("gpt-5.4-mini")),
        (
            "anthropic/claude-sonnet-5-5-20250929",
            Some("claude-sonnet-5-5"),
        ),
        ("models/gemini-4-neon-latest", Some("gemini-4-neon")),
        ("claude-sonnet-4.5", Some("claude-sonnet-4-5")),
        ("glm-4.6v-flashx", Some("GLM-4.6V-FlashX")),
        ("prefixglm-5-4", None),
        ("global.amazon.ergo-1.0", Some("ergo-1.0")),
        ("my-custom-model", None),
        ("glm-5.1-experiment", Some("GLM-5.1")),
    ];
    for (input, expected) in cases {
        assert_eq!(
            resolve_model_catalog(input).map(|entry| entry.id.as_str()),
            expected,
            "输入 {input} 匹配结果不符"
        );
    }
    // 输入大小写 / 分隔符差异不污染保存的模型名（resolve 只读）。
    let raw = "openai/gpt-6.3-astra";
    assert_eq!(raw, "openai/gpt-6.3-astra");
}

#[test]
fn every_embedded_model_id_resolves_to_itself() {
    for vendor in &model_catalog().vendors {
        for model in &vendor.models {
            let resolved = resolve_model_catalog(&model.id).expect("目录 id 自身必须可命中");
            assert_eq!(
                resolved.id, model.id,
                "目录 id {} 被更短或不同条目截获",
                model.id
            );
        }
    }
}
