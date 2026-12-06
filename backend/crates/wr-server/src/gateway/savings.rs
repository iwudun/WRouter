//! 缓存亲和动作解析(历史模块名 savings;仅保留粘性/前缀钉扎)。
//!
//! 规则域下线后触发链只剩**全局一层**：所有动作取自 [`SavingsConfig`]。
//! Token 压缩与响应缓存已退役，网关不再改写或重放上游响应。

use wr_infra::config::SavingsConfig;

/// 解析后的生效动作(选路/出站点的事实来源;字段均为具体值,无 None)。
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedSavings {
    pub sticky_session: bool,
    pub prefix_pin: bool,
}

impl Default for ResolvedSavings {
    fn default() -> Self {
        Self {
            sticky_session: false,
            prefix_pin: false,
        }
    }
}

/// 全局解析(20261101_02 T3-B:无规则层,`SavingsConfig` 即全部来源)。
pub fn resolve_savings(global: &SavingsConfig) -> ResolvedSavings {
    ResolvedSavings {
        sticky_session: global.sticky.enabled,
        prefix_pin: global.prefix_pin.enabled,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wr_infra::config::{SavingsPrefixPinConfig, SavingsStickyConfig};

    #[test]
    fn default_global_resolves_to_conservative_off() {
        assert_eq!(
            resolve_savings(&SavingsConfig::default()),
            ResolvedSavings::default()
        );
    }

    #[test]
    fn global_switches_drive_actions() {
        let global = SavingsConfig {
            sticky: SavingsStickyConfig {
                enabled: true,
                ttl_secs: 900,
                cache_cold_secs: 300,
            },
            prefix_pin: SavingsPrefixPinConfig { enabled: true },
        };
        let resolved = resolve_savings(&global);
        assert!(resolved.sticky_session);
        assert!(resolved.prefix_pin);
    }
}
