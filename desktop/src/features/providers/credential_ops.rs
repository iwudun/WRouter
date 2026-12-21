//! 供应商凭据池的纯配置逻辑（P7，方案 §11）。
//!
//! 移植 `hooks/providers-credential.ts` 与 `useProvidersState.ts` 的凭据部分：
//! 固定密钥 / 负载均衡两模式切换（各自记忆启用集合）、单次固定键切换、
//! 旧版单密钥迁移（`api_key` 写显式 `null`）、账号数组整体替换。

use serde_json::{Value, json};
use wr_viewmodel::dto::config::AppConfig;
use wr_viewmodel::dto::providers::{GatewayProviderConfig, ProviderCredentialConfig};
use wr_viewmodel::providers::{
    ProviderKeyMode, apply_enabled_ids, create_provider_account, enabled_account_ids,
    enforce_single_enabled_key, fill_default_account_labels, provider_api_key,
    provider_credential_accounts, provider_key_mode,
};

use crate::features::providers::model::{find_provider, provider_key};

fn provider_mut<'a>(config: &'a mut AppConfig, key: &str) -> Option<&'a mut GatewayProviderConfig> {
    config
        .providers
        .iter_mut()
        .enumerate()
        .find(|(index, provider)| provider_key(provider, *index) == key)
        .map(|(_, provider)| provider)
}

fn accounts_of(provider: &GatewayProviderConfig) -> Vec<ProviderCredentialConfig> {
    provider_credential_accounts(Some(provider))
}

fn write_accounts(provider: &mut GatewayProviderConfig, accounts: Vec<ProviderCredentialConfig>) {
    if accounts.is_empty() {
        provider.accounts = None;
    } else {
        provider.accounts = serde_json::to_value(&accounts).ok();
    }
}

fn memory_ids(provider: &GatewayProviderConfig) -> Vec<String> {
    provider
        .extra
        .get("balancedEnabledAccountIds")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// 固定密钥 / 负载均衡两模式切换，各自记忆启用集合。
pub fn set_provider_credential_mode(
    config: &mut AppConfig,
    key: &str,
    mode: ProviderKeyMode,
) -> bool {
    let Some(provider) = provider_mut(config, key) else {
        return false;
    };
    let accounts = accounts_of(provider);
    match mode {
        ProviderKeyMode::Fixed => {
            let enabled = enabled_account_ids(&accounts);
            provider.extra.insert(
                "balancedEnabledAccountIds".to_owned(),
                json!(enabled.clone()),
            );
            let pinned = provider
                .pinned_account_id
                .as_deref()
                .filter(|id| {
                    accounts
                        .iter()
                        .any(|account| account.id.as_deref() == Some(*id))
                })
                .map(str::to_owned);
            let target = pinned
                .or_else(|| enabled.first().cloned())
                .or_else(|| accounts.first().and_then(|account| account.id.clone()));
            if let Some(target) = target {
                let next = enforce_single_enabled_key(&accounts, &target);
                write_accounts(provider, next);
                provider.pinned_account_id = Some(target);
            }
            provider.credential_strategy = Some("first".to_owned());
        }
        ProviderKeyMode::Balanced => {
            let enabled = enabled_account_ids(&accounts);
            if let Some(first) = enabled.first() {
                provider.pinned_account_id = Some(first.clone());
            }
            let memory = memory_ids(provider);
            if !memory.is_empty() {
                let next = apply_enabled_ids(&accounts, &memory);
                write_accounts(provider, next);
            }
            provider.credential_strategy = Some("balanced".to_owned());
        }
    }
    true
}

/// 固定密钥模式：单启用 + pinned 同步，单次配置写入。
pub fn set_provider_fixed_key(config: &mut AppConfig, key: &str, account_id: &str) -> bool {
    let Some(provider) = provider_mut(config, key) else {
        return false;
    };
    let accounts = accounts_of(provider);
    if !accounts
        .iter()
        .any(|account| account.id.as_deref() == Some(account_id))
    {
        return false;
    }
    let next = enforce_single_enabled_key(&accounts, account_id);
    write_accounts(provider, next);
    provider.pinned_account_id = Some(account_id.to_owned());
    true
}

/// 旧版单密钥迁移：把 `api_key` 迁入凭据池第一行，并写显式 `null` 清空影子键；
/// 池已在但残留供应商级密钥时只清影子键。
pub fn migrate_provider_legacy_key(config: &mut AppConfig, key: &str) -> bool {
    let Some(provider) = provider_mut(config, key) else {
        return false;
    };
    let legacy_key = provider_api_key(Some(provider)).trim().to_owned();
    if legacy_key.is_empty() {
        return false;
    }
    let accounts = accounts_of(provider);
    if accounts.is_empty() {
        let mut account = create_provider_account(std::iter::empty::<&str>());
        account.api_key = Some(legacy_key);
        account.enabled = Some(true);
        write_accounts(provider, vec![account]);
    }
    provider.api_key = Some(Value::Null);
    true
}

/// 账号数组整体替换：空数组摘键，并清理悬空 pinned 引用。
pub fn set_provider_accounts(
    config: &mut AppConfig,
    key: &str,
    accounts: Vec<ProviderCredentialConfig>,
) -> bool {
    let Some(provider) = provider_mut(config, key) else {
        return false;
    };
    let pinned_dangling = provider.pinned_account_id.as_deref().is_some_and(|pinned| {
        !accounts
            .iter()
            .any(|account| account.id.as_deref() == Some(pinned))
    });
    write_accounts(provider, accounts);
    if pinned_dangling {
        provider.pinned_account_id = None;
    }
    true
}

/// 为无名称的存量密钥补默认名（`{base} N`）；有变化时写回并返回 `true`。
pub fn fill_default_labels(config: &mut AppConfig, key: &str, base: &str) -> bool {
    let Some(provider) = provider_mut(config, key) else {
        return false;
    };
    let accounts = accounts_of(provider);
    let (next, changed) = fill_default_account_labels(&accounts, base);
    if !changed {
        return false;
    }
    write_accounts(provider, next);
    true
}

/// 当前供应商的密钥模式。
pub fn key_mode(provider: &GatewayProviderConfig) -> ProviderKeyMode {
    provider_key_mode(provider.credential_strategy.as_deref())
}

/// 是否存在可用密钥（任一启用且已设密钥）；连通性检测入口条件之一。
pub fn has_usable_key(provider: &GatewayProviderConfig) -> bool {
    accounts_of(provider).iter().any(|account| {
        account.enabled != Some(false)
            && account
                .api_key
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
    })
}

/// 密钥展示掩码：保留末 4 位，其余按字符数替换为 `•`。
pub fn masked_api_key(value: Option<&str>) -> String {
    let key = value.unwrap_or("").trim();
    if key.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = key.chars().collect();
    if chars.len() > 4 {
        let suffix: String = chars[chars.len() - 4..].iter().collect();
        let masked: String = std::iter::repeat_n('•', chars.len() - 4).collect();
        format!("{masked}{suffix}")
    } else {
        std::iter::repeat_n('•', chars.len()).collect()
    }
}

/// 解析负载均衡权重：空串按 1；必须是正整数（L9，不再接受 0 与小数）。
pub fn parse_weight(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    let raw = if trimmed.is_empty() { "1" } else { trimmed };
    let Ok(value) = raw.parse::<f64>() else {
        return None;
    };
    (value.is_finite() && value >= 1.0 && value.fract() == 0.0).then_some(value)
}

/// 冷却剩余时长（毫秒）：按拉取时刻回推，随当前时刻衰减到 0。
pub fn cooldown_remaining_ms(cooldown_remaining_ms: i64, fetched_at_ms: f64, now_ms: f64) -> f64 {
    let elapsed = (now_ms - fetched_at_ms).max(0.0);
    (cooldown_remaining_ms as f64 - elapsed).max(0.0)
}

/// 凭据统计里某账号的条目是否处于冷却中（`state == "cooling"` 且剩余 > 0）。
pub fn is_cooling(
    stat: &wr_viewmodel::dto::providers::ProviderCredentialAccountStat,
    fetched_at_ms: f64,
    now_ms: f64,
) -> bool {
    stat.state == "cooling"
        && cooldown_remaining_ms(stat.cooldown_remaining_ms, fetched_at_ms, now_ms) > 0.0
}

/// 新建密钥行的默认 `enabled`：池为空或非固定模式时启用；固定模式追加的后续行停用。
pub fn new_account_enabled(account_count: usize, mode: ProviderKeyMode) -> bool {
    account_count == 0 || mode != ProviderKeyMode::Fixed
}

/// 构造「添加密钥」提交的新行（id 使用 `create_provider_account` 的随机值）。
pub fn build_new_account(
    existing: &[ProviderCredentialConfig],
    label: String,
    api_key: String,
    weight: Option<f64>,
    fixed_mode: bool,
) -> ProviderCredentialConfig {
    let used_ids = existing
        .iter()
        .filter_map(|account| account.id.clone())
        .filter(|id| !id.is_empty());
    let mut account = create_provider_account(used_ids);
    account.api_key = Some(api_key);
    account.label = Some(label);
    account.weight = Some(weight.unwrap_or(1.0));
    account.enabled = Some(new_account_enabled(
        existing.len(),
        if fixed_mode {
            ProviderKeyMode::Fixed
        } else {
            ProviderKeyMode::Balanced
        },
    ));
    account
}

/// 按 `ordered_ids` 重排账号数组（拖拽排序提交）；顺序不变时返回 `None`。
pub fn reorder_accounts(
    accounts: &[ProviderCredentialConfig],
    ordered_ids: &[String],
) -> Option<Vec<ProviderCredentialConfig>> {
    let current: Vec<String> = accounts
        .iter()
        .map(|account| account.id.clone().unwrap_or_default())
        .collect();
    if current == ordered_ids {
        return None;
    }
    let mut next = Vec::with_capacity(accounts.len());
    for id in ordered_ids {
        if let Some(account) = accounts
            .iter()
            .find(|account| account.id.as_deref() == Some(id.as_str()))
        {
            next.push(account.clone());
        }
    }
    // 不在顺序表里的账号（异常形态）按原顺序补齐，避免丢行。
    for account in accounts {
        if !next
            .iter()
            .any(|existing| existing.id.as_deref() == account.id.as_deref())
        {
            next.push(account.clone());
        }
    }
    Some(next)
}

/// 清除冷却回执判定：必须 `cleared == true` 且回执指向同一账号。
pub fn cooldown_cleared(
    result: &wr_viewmodel::dto::providers::ClearCredentialCooldownResult,
    account_id: &str,
) -> bool {
    result.cleared && result.account_id == account_id
}

/// 查某供应商（按 id/name 键）的选中供应商对象（只读）。
pub fn find<'a>(config: &'a AppConfig, key: &str) -> Option<&'a GatewayProviderConfig> {
    find_provider(config, key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config_with(providers: Value) -> AppConfig {
        serde_json::from_value(json!({ "Providers": providers })).expect("测试配置可反序列化")
    }

    #[test]
    fn masked_api_key_keeps_last_four_and_handles_short() {
        assert_eq!(
            masked_api_key(Some("sk-main-plaintext")),
            "•••••••••••••text"
        );
        assert_eq!(masked_api_key(Some(" abcd ")), "••••");
        assert_eq!(masked_api_key(Some("abc")), "•••");
        assert_eq!(masked_api_key(Some("")), "");
        assert_eq!(masked_api_key(None), "");
    }

    #[test]
    fn parse_weight_requires_positive_whole_number() {
        assert_eq!(parse_weight("7"), Some(7.0));
        assert_eq!(parse_weight(" 1 "), Some(1.0));
        assert_eq!(parse_weight(""), Some(1.0));
        assert_eq!(parse_weight("0"), None);
        assert_eq!(parse_weight("1.5"), None);
        assert_eq!(parse_weight("-2"), None);
        assert_eq!(parse_weight("abc"), None);
    }

    #[test]
    fn cooldown_remaining_decays_by_elapsed() {
        assert_eq!(cooldown_remaining_ms(45_000, 1_000.0, 1_000.0), 45_000.0);
        assert_eq!(cooldown_remaining_ms(45_000, 1_000.0, 11_000.0), 35_000.0);
        assert_eq!(cooldown_remaining_ms(45_000, 1_000.0, 90_000.0), 0.0);
        // 时钟回拨（now < fetched）不放大剩余时间。
        assert_eq!(cooldown_remaining_ms(45_000, 10_000.0, 5_000.0), 45_000.0);
    }

    #[test]
    fn credential_mode_switch_remembers_enabled_sets() {
        let mut config = config_with(json!([{
            "id": "p1",
            "credentialStrategy": "first",
            "pinnedAccountId": "a1",
            "accounts": [
                {"id": "a1", "enabled": true, "api_key": "sk-1"},
                {"id": "a2", "enabled": false, "api_key": "sk-2"},
                {"id": "a3", "enabled": false, "api_key": "sk-3"}
            ]
        }]));
        assert!(set_provider_credential_mode(
            &mut config,
            "p1",
            ProviderKeyMode::Balanced
        ));
        let provider = &config.providers[0];
        assert_eq!(provider.credential_strategy.as_deref(), Some("balanced"));
        // 首次切入保持现状开关不动（无记忆）。
        let accounts = accounts_of(provider);
        assert_eq!(accounts[0].enabled, Some(true));
        assert_eq!(accounts[1].enabled, Some(false));
        // 负载均衡下开启 a2。
        let mut enabled_accounts = accounts.clone();
        enabled_accounts[1].enabled = Some(true);
        assert!(set_provider_accounts(&mut config, "p1", enabled_accounts));
        // 切回固定：记下 balanced 启用集合 {a1,a2}；固定侧记忆 pinned=a1。
        assert!(set_provider_credential_mode(
            &mut config,
            "p1",
            ProviderKeyMode::Fixed
        ));
        let provider = &config.providers[0];
        assert_eq!(provider.credential_strategy.as_deref(), Some("first"));
        assert_eq!(provider.pinned_account_id.as_deref(), Some("a1"));
        let accounts = accounts_of(provider);
        let flags: Vec<Option<bool>> = accounts.iter().map(|account| account.enabled).collect();
        assert_eq!(flags, vec![Some(true), Some(false), Some(false)]);
        assert_eq!(memory_ids(provider), vec!["a1".to_owned(), "a2".to_owned()]);
        // 再切回负载均衡：恢复记忆 {a1,a2}。
        assert!(set_provider_credential_mode(
            &mut config,
            "p1",
            ProviderKeyMode::Balanced
        ));
        let accounts = accounts_of(&config.providers[0]);
        let flags: Vec<Option<bool>> = accounts.iter().map(|account| account.enabled).collect();
        assert_eq!(flags, vec![Some(true), Some(true), Some(false)]);
    }

    #[test]
    fn credential_mode_fixed_falls_back_to_first_key_when_pinned_missing() {
        let mut config = config_with(json!([{
            "id": "p1",
            "credentialStrategy": "balanced",
            "accounts": [
                {"id": "a1", "enabled": false, "api_key": "sk-1"},
                {"id": "a2", "enabled": true, "api_key": "sk-2"}
            ]
        }]));
        assert!(set_provider_credential_mode(
            &mut config,
            "p1",
            ProviderKeyMode::Fixed
        ));
        let provider = &config.providers[0];
        assert_eq!(provider.pinned_account_id.as_deref(), Some("a2"));
        let accounts = accounts_of(provider);
        assert_eq!(accounts[0].enabled, Some(false));
        assert_eq!(accounts[1].enabled, Some(true));
    }

    #[test]
    fn fixed_key_pick_is_single_write() {
        let mut config = config_with(json!([{
            "id": "p1",
            "credentialStrategy": "first",
            "pinnedAccountId": "a1",
            "accounts": [
                {"id": "a1", "enabled": true, "api_key": "sk-1"},
                {"id": "a2", "enabled": false, "api_key": "sk-2"}
            ]
        }]));
        assert!(set_provider_fixed_key(&mut config, "p1", "a2"));
        let provider = &config.providers[0];
        assert_eq!(provider.pinned_account_id.as_deref(), Some("a2"));
        let accounts = accounts_of(provider);
        assert_eq!(accounts[0].enabled, Some(false));
        assert_eq!(accounts[1].enabled, Some(true));
        assert!(!set_provider_fixed_key(&mut config, "p1", "missing"));
    }

    #[test]
    fn migrate_legacy_key_promotes_first_row_and_nulls_legacy() {
        let mut config = config_with(json!([{
            "id": "p1",
            "api_key": "  sk-legacy  ",
            "models": []
        }]));
        assert!(migrate_provider_legacy_key(&mut config, "p1"));
        let provider = &config.providers[0];
        assert_eq!(provider.api_key, Some(Value::Null));
        let accounts = accounts_of(provider);
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].api_key.as_deref(), Some("sk-legacy"));
        assert_eq!(accounts[0].enabled, Some(true));
        // 再调用不重复迁移。
        assert!(!migrate_provider_legacy_key(&mut config, "p1"));

        // 池已在但残留供应商级密钥：只清影子键。
        let mut config = config_with(json!([{
            "id": "p1",
            "api_key": "sk-shadow",
            "accounts": [{"id": "a1", "enabled": true, "api_key": "sk-pool"}]
        }]));
        assert!(migrate_provider_legacy_key(&mut config, "p1"));
        let provider = &config.providers[0];
        assert_eq!(provider.api_key, Some(Value::Null));
        let accounts = accounts_of(provider);
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].api_key.as_deref(), Some("sk-pool"));
    }

    #[test]
    fn set_accounts_clears_empty_and_dangling_pinned() {
        let mut config = config_with(json!([{
            "id": "p1",
            "pinnedAccountId": "a1",
            "accounts": [{"id": "a1", "enabled": true, "api_key": "sk-1"}]
        }]));
        let kept = accounts_of(&config.providers[0]);
        let remaining: Vec<ProviderCredentialConfig> = vec![];
        assert!(set_provider_accounts(&mut config, "p1", remaining));
        let provider = &config.providers[0];
        assert_eq!(provider.accounts, None);
        assert_eq!(provider.pinned_account_id, None);
        let _ = kept;
        // 删除指向 pinned 的行后 pinned 被清理。
        let mut config = config_with(json!([{
            "id": "p1",
            "pinnedAccountId": "a1",
            "accounts": [
                {"id": "a1", "enabled": true, "api_key": "sk-1"},
                {"id": "a2", "enabled": false, "api_key": "sk-2"}
            ]
        }]));
        let mut next = accounts_of(&config.providers[0]);
        next.remove(0);
        assert!(set_provider_accounts(&mut config, "p1", next));
        assert_eq!(config.providers[0].pinned_account_id, None);
    }

    #[test]
    fn fill_default_labels_backfills_by_position() {
        let mut config = config_with(json!([{
            "id": "p1",
            "accounts": [
                {"id": "a1", "enabled": true, "api_key": "sk-1"},
                {"id": "a2", "enabled": true, "label": "Backup"},
                {"id": "a3", "enabled": false}
            ]
        }]));
        assert!(fill_default_labels(&mut config, "p1", "Key"));
        let accounts = accounts_of(&config.providers[0]);
        assert_eq!(accounts[0].label.as_deref(), Some("Key 1"));
        assert_eq!(accounts[1].label.as_deref(), Some("Backup"));
        assert_eq!(accounts[2].label.as_deref(), Some("Key 3"));
        assert!(!fill_default_labels(&mut config, "p1", "Key"));
    }

    #[test]
    fn new_account_defaults_and_reorder() {
        let existing = accounts_of(
            &config_with(json!([{
                "id": "p1",
                "accounts": [
                    {"id": "a1", "enabled": true, "api_key": "sk-1", "label": "Key 1"},
                    {"id": "a2", "enabled": false, "api_key": "sk-2", "label": "Key 2"}
                ]
            }]))
            .providers[0],
        );
        let added = build_new_account(
            &existing,
            "Key 3".to_owned(),
            "sk-3".to_owned(),
            None,
            false,
        );
        assert_eq!(added.api_key.as_deref(), Some("sk-3"));
        assert_eq!(added.label.as_deref(), Some("Key 3"));
        assert_eq!(added.weight, Some(1.0));
        assert_eq!(added.enabled, Some(true));
        assert!(added.id.as_deref().unwrap_or("").starts_with("cred-"));
        assert!(!existing.iter().any(|account| account.id == added.id));
        // 固定模式追加副本行默认停用。
        let fixed = build_new_account(&existing, "Key 3".to_owned(), "sk-3".to_owned(), None, true);
        assert_eq!(fixed.enabled, Some(false));

        let mut accounts = existing.clone();
        accounts.push(added);
        let ordered: Vec<String> = vec![
            accounts[2].id.clone().unwrap(),
            accounts[0].id.clone().unwrap(),
            accounts[1].id.clone().unwrap(),
        ];
        let next = reorder_accounts(&accounts, &ordered).expect("顺序变化");
        let ids: Vec<Option<String>> = next.iter().map(|account| account.id.clone()).collect();
        assert_eq!(
            ids,
            vec![
                accounts[2].id.clone(),
                accounts[0].id.clone(),
                accounts[1].id.clone()
            ]
        );
        // 顺序未变 → 不提交。
        let same: Vec<String> = accounts
            .iter()
            .map(|account| account.id.clone().unwrap())
            .collect();
        assert!(reorder_accounts(&accounts, &same).is_none());
    }

    #[test]
    fn cooldown_cleared_requires_receipt_and_matching_account() {
        let result: wr_viewmodel::dto::providers::ClearCredentialCooldownResult =
            serde_json::from_value(json!({"accountId": "a1", "cleared": true, "providerId": "p1"}))
                .unwrap();
        assert!(cooldown_cleared(&result, "a1"));
        assert!(!cooldown_cleared(&result, "a2"));
        let failed: wr_viewmodel::dto::providers::ClearCredentialCooldownResult =
            serde_json::from_value(
                json!({"accountId": "a1", "cleared": false, "providerId": "p1"}),
            )
            .unwrap();
        assert!(!cooldown_cleared(&failed, "a1"));
    }

    #[test]
    fn key_mode_and_usable_key() {
        let provider: GatewayProviderConfig = serde_json::from_value(json!({
            "id": "p1",
            "credentialStrategy": "balanced",
            "accounts": [
                {"id": "a1", "enabled": false, "api_key": "sk-1"},
                {"id": "a2", "enabled": true, "api_key": "  "}
            ]
        }))
        .unwrap();
        assert_eq!(key_mode(&provider), ProviderKeyMode::Balanced);
        assert!(!has_usable_key(&provider));
        let provider: GatewayProviderConfig = serde_json::from_value(json!({
            "id": "p1",
            "accounts": [{"id": "a1", "enabled": true, "api_key": "sk-1"}]
        }))
        .unwrap();
        assert_eq!(key_mode(&provider), ProviderKeyMode::Fixed);
        assert!(has_usable_key(&provider));
    }
}
