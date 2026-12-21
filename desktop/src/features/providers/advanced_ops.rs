//! 供应商高级设置（网络代理 / 客户端指纹 / 自定义请求头）的纯逻辑（P7，方案 §11）。
//!
//! 移植 `provider-proxy-field.tsx`、`provider-client-fingerprint-field.tsx`、
//! `provider-headers-editor.tsx`、`provider-advanced-settings.tsx` 的纯部分：
//! - 代理与指纹缺省即摘键；悬空的预设引用归一为跟随全局（不形成写回死循环）；
//! - 自定义请求头：键 trim，空键行剔除，全空摘键，值不 trim；同名键（大小写
//!   不敏感）就地提示且首行胜出（U3：不再静默覆盖）。

use serde_json::{Map, Value, json};
use wr_viewmodel::dto::config::{AppConfig, ProviderProxyOverride, ProxyPreset};
use wr_viewmodel::dto::providers::{
    BUILTIN_CLIENT_FINGERPRINT_PRESETS, ClientFingerprintPresetInfo, GatewayProviderConfig,
};
use wr_viewmodel::providers::{
    ClientFingerprintSelection, client_fingerprint_override_from_selection,
    client_fingerprint_selection_from_override,
};
use wr_viewmodel::proxy_presets::{
    ProxySelection, provider_proxy_override, proxy_override_from_selection, proxy_preset_address,
    proxy_selection_from_override,
};

use crate::features::providers::model::provider_key;
use crate::ui::i18n::{Lang, TextKey, t};

fn provider_mut<'a>(config: &'a mut AppConfig, key: &str) -> Option<&'a mut GatewayProviderConfig> {
    config
        .providers
        .iter_mut()
        .enumerate()
        .find(|(index, provider)| provider_key(provider, *index) == key)
        .map(|(_, provider)| provider)
}

/// 配置中的自定义代理预设列表。
pub fn provider_presets(config: &AppConfig) -> Vec<ProxyPreset> {
    config.proxy.presets.clone().unwrap_or_default()
}

/// 代理字段回读：悬空预设引用归一为跟随全局。
pub fn proxy_selection(
    provider: &GatewayProviderConfig,
    presets: &[ProxyPreset],
) -> ProxySelection {
    let normalized = provider_proxy_override(Some(provider), presets);
    proxy_selection_from_override(normalized.as_ref())
}

/// 指纹字段回读（未知预设原样显示，保存时后端门禁兜底）。
pub fn fingerprint_selection(provider: &GatewayProviderConfig) -> ClientFingerprintSelection {
    client_fingerprint_selection_from_override(provider.client_fingerprint.as_ref())
}

/// 写供应商网络代理（跟随全局 = 摘键）。
pub fn set_provider_proxy(config: &mut AppConfig, key: &str, mode: &str, preset_id: &str) -> bool {
    let Some(provider) = provider_mut(config, key) else {
        return false;
    };
    match proxy_override_from_selection(mode, preset_id) {
        Some(override_) => {
            provider.proxy = serde_json::to_value(&override_).ok();
        }
        None => {
            provider.proxy = None;
        }
    }
    true
}

/// 写供应商客户端指纹（关闭 / 未选到具体预设 = 摘键）。
pub fn set_provider_client_fingerprint(
    config: &mut AppConfig,
    key: &str,
    mode: &str,
    preset_id: &str,
) -> bool {
    let Some(provider) = provider_mut(config, key) else {
        return false;
    };
    match client_fingerprint_override_from_selection(mode, preset_id) {
        Some(override_) => {
            provider.client_fingerprint = serde_json::to_value(&override_).ok();
        }
        None => {
            provider.client_fingerprint = None;
        }
    }
    true
}

/// 写供应商自定义请求头（`None` = 摘键）。
pub fn set_provider_headers(config: &mut AppConfig, key: &str, headers: Option<Value>) -> bool {
    let Some(provider) = provider_mut(config, key) else {
        return false;
    };
    match headers {
        Some(Value::Object(map)) if !map.is_empty() => {
            provider.headers = Some(Value::Object(map));
        }
        _ => {
            provider.headers = None;
        }
    }
    true
}

/// 从 `headers` 配置读行（保持对象迭代顺序）。
pub fn headers_rows(headers: Option<&Value>) -> Vec<(String, String)> {
    headers
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .map(|(key, value)| (key.clone(), value.as_str().unwrap_or("").to_owned()))
                .collect()
        })
        .unwrap_or_default()
}

/// 行 → 落库 record：键 trim、空键行剔除、值不 trim、同名键首行胜出、全空摘键。
pub fn headers_from_rows(rows: &[(String, String)]) -> Option<Value> {
    let mut record = Map::new();
    let mut seen: Vec<String> = Vec::new();
    for (key, value) in rows {
        let key = key.trim();
        if key.is_empty() {
            continue;
        }
        let lower = key.to_ascii_lowercase();
        if seen.contains(&lower) {
            // U3：同名键后行不再静默覆盖前行（首行胜出）。
            continue;
        }
        seen.push(lower);
        record.insert(key.to_owned(), Value::String(value.clone()));
    }
    (!record.is_empty()).then_some(Value::Object(record))
}

/// 标出与前面行同名（trim + 大小写不敏感）的行（U3 就地提示）。
pub fn header_row_duplicates(rows: &[(String, String)]) -> Vec<bool> {
    let mut seen: Vec<String> = Vec::new();
    let mut flags = Vec::with_capacity(rows.len());
    for (key, _) in rows {
        let trimmed = key.trim();
        if trimmed.is_empty() {
            flags.push(false);
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        let duplicate = seen.contains(&lower);
        if !duplicate {
            seen.push(lower);
        }
        flags.push(duplicate);
    }
    flags
}

/// 自定义请求头数量（摘要用）。
pub fn headers_count(headers: Option<&Value>) -> usize {
    headers
        .and_then(Value::as_object)
        .map(|map| map.len())
        .unwrap_or(0)
}

/// 代理字段摘要（只列非默认项）。
pub fn proxy_summary(lang: Lang, mode: &str, preset_id: &str, presets: &[ProxyPreset]) -> String {
    if mode == "inherit" {
        return String::new();
    }
    if mode == "direct" {
        return format!(
            "{} {}",
            t(lang, TextKey::Proxy),
            t(lang, TextKey::DirectConnection)
        );
    }
    presets
        .iter()
        .find(|preset| preset.id == preset_id)
        .map(|preset| format!("{} {}", t(lang, TextKey::Proxy), preset.name))
        .unwrap_or_default()
}

/// 客户端指纹字段摘要。
pub fn fingerprint_summary(lang: Lang, mode: &str, preset_id: &str) -> String {
    if mode == "off" {
        return String::new();
    }
    if mode == "passthrough" {
        return format!(
            "{} {}",
            t(lang, TextKey::Fingerprint),
            t(lang, TextKey::PassThrough)
        );
    }
    BUILTIN_CLIENT_FINGERPRINT_PRESETS
        .iter()
        .find(|preset| preset.id == preset_id)
        .map(|preset| format!("{} {}", t(lang, TextKey::Fingerprint), preset.label))
        .unwrap_or_default()
}

/// 自定义请求头摘要。
pub fn headers_summary(lang: Lang, headers: Option<&Value>) -> String {
    let count = headers_count(headers);
    if count == 0 {
        String::new()
    } else {
        format!("{} ×{count}", t(lang, TextKey::Headers))
    }
}

/// 折叠区收起态摘要项（只列非默认项）。
pub fn advanced_summary_items(
    lang: Lang,
    provider: &GatewayProviderConfig,
    presets: &[ProxyPreset],
) -> Vec<String> {
    let proxy = proxy_selection(provider, presets);
    let fingerprint = fingerprint_selection(provider);
    [
        proxy_summary(lang, proxy.mode, &proxy.preset_id, presets),
        fingerprint_summary(
            lang,
            &fingerprint.client_fingerprint_mode,
            &fingerprint.client_fingerprint_preset_id,
        ),
        headers_summary(lang, provider.headers.as_ref()),
    ]
    .into_iter()
    .filter(|item| !item.is_empty())
    .collect()
}

/// 指纹预设兼容协议标签：`Anthropic / OpenAI Chat / Responses`。
pub fn fingerprint_support_label(lang: Lang, protocols: &[&str]) -> String {
    protocols
        .iter()
        .map(|protocol| match *protocol {
            "openai" => t(lang, TextKey::OpenAIChat),
            "openai_responses" => t(lang, TextKey::Responses),
            "anthropic" => t(lang, TextKey::Anthropic),
            _ => t(lang, TextKey::Gemini),
        })
        .collect::<Vec<_>>()
        .join(" / ")
}

/// 指纹下拉选项文案：`{label} (Supports ...)`。
pub fn fingerprint_preset_label(lang: Lang, preset: &ClientFingerprintPresetInfo) -> String {
    format!(
        "{} ({} {})",
        preset.label,
        t(lang, TextKey::Supports),
        fingerprint_support_label(lang, preset.compatible_protocols)
    )
}

/// 代理预设下拉选项文案：`{name} ({host}:{port})`（凭据不进入展示面）。
pub fn proxy_preset_label(preset: &ProxyPreset) -> String {
    format!("{} ({})", preset.name, proxy_preset_address(preset))
}

/// 把供应商配置的 `proxy` 原始值解析为覆盖对象（测试与工具用）。
pub fn parsed_proxy_override(provider: &GatewayProviderConfig) -> Option<ProviderProxyOverride> {
    provider
        .proxy
        .as_ref()
        .and_then(|value| serde_json::from_value(value.clone()).ok())
}

/// 构造一个独立的空 headers 值（测试与初始化用）。
pub fn empty_headers() -> Value {
    json!({})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn presets() -> Vec<ProxyPreset> {
        serde_json::from_value(json!([
            {"id": "clash", "name": "Clash 本地", "password": "", "port": 7890, "server": "127.0.0.1", "username": ""},
            {"id": "corp", "name": "公司网关", "password": "secret", "port": 8080, "server": "gw.corp", "username": "u"}
        ]))
        .unwrap()
    }

    fn provider(value: Value) -> GatewayProviderConfig {
        serde_json::from_value(value).expect("测试供应商可反序列化")
    }

    fn config_with(provider: Value) -> AppConfig {
        serde_json::from_value(json!({ "Providers": [provider] })).unwrap()
    }

    #[test]
    fn proxy_selection_normalizes_dangling_preset_to_inherit() {
        let presets = presets();
        let normal =
            provider(json!({"id": "p1", "proxy": {"mode": "preset", "presetId": "clash"}}));
        let selection = proxy_selection(&normal, &presets);
        assert_eq!(selection.mode, "preset");
        assert_eq!(selection.preset_id, "clash");
        let dangling =
            provider(json!({"id": "p1", "proxy": {"mode": "preset", "presetId": "gone"}}));
        let selection = proxy_selection(&dangling, &presets);
        assert_eq!(selection.mode, "inherit");
        assert_eq!(selection.preset_id, "");
        let direct = provider(json!({"id": "p1", "proxy": {"mode": "direct"}}));
        assert_eq!(proxy_selection(&direct, &presets).mode, "direct");
        let none = provider(json!({"id": "p1"}));
        assert_eq!(proxy_selection(&none, &presets).mode, "inherit");
    }

    #[test]
    fn set_provider_proxy_writes_and_strips_key() {
        let mut config = config_with(json!({"id": "p1"}));
        assert!(set_provider_proxy(&mut config, "p1", "direct", ""));
        assert_eq!(config.providers[0].proxy, Some(json!({"mode": "direct"})));
        assert!(set_provider_proxy(&mut config, "p1", "preset", " clash "));
        assert_eq!(
            config.providers[0].proxy,
            Some(json!({"mode": "preset", "presetId": "clash"}))
        );
        // 跟随全局 / 未选到预设 → 摘键。
        assert!(set_provider_proxy(&mut config, "p1", "inherit", ""));
        assert_eq!(config.providers[0].proxy, None);
        assert!(set_provider_proxy(&mut config, "p1", "preset", ""));
        assert_eq!(config.providers[0].proxy, None);
        assert!(!set_provider_proxy(&mut config, "missing", "direct", ""));
    }

    #[test]
    fn set_provider_client_fingerprint_writes_and_strips_key() {
        let mut config = config_with(json!({"id": "p1"}));
        assert!(set_provider_client_fingerprint(
            &mut config,
            "p1",
            "preset",
            "zcode"
        ));
        assert_eq!(
            config.providers[0].client_fingerprint,
            Some(json!({"mode": "preset", "presetId": "zcode"}))
        );
        assert!(set_provider_client_fingerprint(
            &mut config,
            "p1",
            "passthrough",
            "zcode"
        ));
        assert_eq!(
            config.providers[0].client_fingerprint,
            Some(json!({"mode": "passthrough"}))
        );
        // 关闭 / 未选到预设 → 摘键。
        assert!(set_provider_client_fingerprint(
            &mut config,
            "p1",
            "off",
            ""
        ));
        assert_eq!(config.providers[0].client_fingerprint, None);
        assert!(set_provider_client_fingerprint(
            &mut config,
            "p1",
            "preset",
            " "
        ));
        assert_eq!(config.providers[0].client_fingerprint, None);
    }

    #[test]
    fn fingerprint_selection_reads_modes() {
        let preset = provider(
            json!({"id": "p1", "clientFingerprint": {"mode": "preset", "presetId": "zcode"}}),
        );
        let selection = fingerprint_selection(&preset);
        assert_eq!(selection.client_fingerprint_mode, "preset");
        assert_eq!(selection.client_fingerprint_preset_id, "zcode");
        let pass = provider(json!({"id": "p1", "clientFingerprint": {"mode": "passthrough"}}));
        assert_eq!(
            fingerprint_selection(&pass).client_fingerprint_mode,
            "passthrough"
        );
        let none = provider(json!({"id": "p1"}));
        assert_eq!(fingerprint_selection(&none).client_fingerprint_mode, "off");
    }

    #[test]
    fn headers_rows_roundtrip_trims_keys_and_keeps_values() {
        let rows = vec![
            (" User-Agent ".to_owned(), " WRouter/test ".to_owned()),
            ("".to_owned(), "ignored".to_owned()),
            ("X-Empty".to_owned(), "".to_owned()),
        ];
        let record = headers_from_rows(&rows).expect("应得到 record");
        assert_eq!(
            record,
            json!({"User-Agent": " WRouter/test ", "X-Empty": ""})
        );
        // 全空 / 只有空键 → 摘键。
        assert_eq!(
            headers_from_rows(&[("  ".to_owned(), "x".to_owned())]),
            None
        );
        // 同名键（大小写不敏感）首行胜出。
        let dup = vec![
            ("X-Test".to_owned(), "first".to_owned()),
            ("x-test".to_owned(), "second".to_owned()),
        ];
        assert_eq!(headers_from_rows(&dup), Some(json!({"X-Test": "first"})));
        assert_eq!(header_row_duplicates(&dup), vec![false, true]);
        assert_eq!(
            header_row_duplicates(&[
                ("".to_owned(), "".to_owned()),
                ("".to_owned(), "".to_owned())
            ]),
            vec![false, false]
        );
        // 读回行保持键值。
        let rows = headers_rows(Some(&json!({"X-A": "1", "X-B": "2"})));
        assert_eq!(rows.len(), 2);
        assert_eq!(headers_count(Some(&json!({"X-A": "1"}))), 1);
        assert_eq!(headers_count(None), 0);
    }

    #[test]
    fn set_provider_headers_strips_empty() {
        let mut config = config_with(json!({"id": "p1"}));
        assert!(set_provider_headers(
            &mut config,
            "p1",
            Some(json!({"X-A": "1"}))
        ));
        assert_eq!(config.providers[0].headers, Some(json!({"X-A": "1"})));
        assert!(set_provider_headers(&mut config, "p1", None));
        assert_eq!(config.providers[0].headers, None);
        assert!(set_provider_headers(&mut config, "p1", Some(json!({}))));
        assert_eq!(config.providers[0].headers, None);
    }

    #[test]
    fn summary_items_only_show_non_defaults() {
        let lang = Lang::En;
        let defaults = provider(json!({"id": "p1"}));
        assert!(advanced_summary_items(lang, &defaults, &presets()).is_empty());

        let configured = provider(json!({
            "id": "p1",
            "proxy": {"mode": "preset", "presetId": "clash"},
            "clientFingerprint": {"mode": "preset", "presetId": "zcode"},
            "headers": {"X-A": "1", "X-B": "2"}
        }));
        let items = advanced_summary_items(lang, &configured, &presets());
        assert_eq!(
            items,
            vec![
                "Proxy Clash 本地".to_owned(),
                "Fingerprint ZCode".to_owned(),
                "Headers ×2".to_owned()
            ]
        );
        let direct = provider(json!({
            "id": "p1",
            "proxy": {"mode": "direct"},
            "clientFingerprint": {"mode": "passthrough"}
        }));
        assert_eq!(
            advanced_summary_items(lang, &direct, &presets()),
            vec![
                "Proxy Direct connection".to_owned(),
                "Fingerprint Pass through".to_owned()
            ]
        );
    }

    #[test]
    fn fingerprint_and_proxy_labels() {
        let lang = Lang::En;
        assert_eq!(
            fingerprint_preset_label(lang, &BUILTIN_CLIENT_FINGERPRINT_PRESETS[0]),
            "ZCode (Supports Anthropic / OpenAI Chat / Responses)"
        );
        assert_eq!(
            fingerprint_preset_label(lang, &BUILTIN_CLIENT_FINGERPRINT_PRESETS[1]),
            "Claude Code (Supports Anthropic)"
        );
        let list = presets();
        assert_eq!(proxy_preset_label(&list[0]), "Clash 本地 (127.0.0.1:7890)");
        assert_eq!(proxy_preset_label(&list[1]), "公司网关 (gw.corp:8080)");
        // 凭据不得出现在展示面。
        assert!(!proxy_preset_label(&list[1]).contains("secret"));
    }
}
