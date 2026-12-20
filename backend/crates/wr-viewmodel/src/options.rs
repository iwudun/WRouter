//! 选项常量（移植 `pages/home/shared/options.ts`）。
//!
//! 文案 label 保留现版英文键（界面层经 i18n 翻译）；`provider_protocol_options`
//! 由端点描述表派生。

use crate::provider_endpoints::{chat_wire_order, provider_endpoint_descriptor};

/// 下拉选项（label 为 i18n 键或展示文本，value 为落库值）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectOption {
    pub label: String,
    pub value: String,
}

fn option(label: &str, value: &str) -> SelectOption {
    SelectOption {
        label: label.to_owned(),
        value: value.to_owned(),
    }
}

/// 时间范围预设：今天 / 7 天 / 30 天 / 全部。
pub fn usage_range_options() -> Vec<SelectOption> {
    vec![
        option("Today", "today"),
        option("7d", "7d"),
        option("30d", "30d"),
        option("All", "all"),
    ]
}

/// 供应商协议选项：`{label} ({pathHint})`。
pub fn provider_protocol_options() -> Vec<SelectOption> {
    chat_wire_order()
        .into_iter()
        .map(|wire| {
            let descriptor = provider_endpoint_descriptor(wire);
            SelectOption {
                label: format!("{} ({})", descriptor.label, descriptor.path_hint),
                value: wire.as_str().to_owned(),
            }
        })
        .collect()
}

pub fn api_key_expiration_options() -> Vec<SelectOption> {
    vec![
        option("Never", "never"),
        option("7 days", "7d"),
        option("30 days", "30d"),
        option("90 days", "90d"),
        option("Custom", "custom"),
    ]
}

pub fn quota_window_options() -> Vec<SelectOption> {
    vec![
        option("All time", "total"),
        option("per minute", "minute"),
        option("per hour", "hour"),
        option("per day", "day"),
        option("per week", "week"),
        option("per month", "month"),
    ]
}

pub fn router_fallback_mode_options() -> Vec<SelectOption> {
    vec![
        option("Off", "off"),
        option("Retry", "retry"),
        option("Fallback targets", "model-chain"),
    ]
}

/// 侧栏导航项（icon 为 P0 图标映射表里的 lucide 名）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NavigationItem {
    pub icon: &'static str,
    pub id: &'static str,
}

/// 侧栏分章。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NavigationGroup {
    pub label: &'static str,
    pub items: &'static [NavigationItem],
}

/// 侧栏分章（开始 / 概览 / 接入 / 可观测；「设置」在左下角设置区）。
pub const NAVIGATION_GROUPS: &[NavigationGroup] = &[
    NavigationGroup {
        label: "Get started",
        items: &[NavigationItem {
            icon: "rocket",
            id: "quickstart",
        }],
    },
    NavigationGroup {
        label: "Overview",
        items: &[NavigationItem {
            icon: "bar-chart-3",
            id: "usage-stats",
        }],
    },
    NavigationGroup {
        label: "Access",
        items: &[
            NavigationItem {
                icon: "layers-3",
                id: "providers",
            },
            NavigationItem {
                icon: "key-round",
                id: "api-keys",
            },
        ],
    },
    NavigationGroup {
        label: "Observability",
        items: &[NavigationItem {
            icon: "scroll-text",
            id: "call-logs",
        }],
    },
];

pub fn call_log_status_chips() -> Vec<SelectOption> {
    vec![
        option("All", "all"),
        option("Pending", "pending"),
        option("Processing", "processing"),
        option("Completed", "completed"),
        option("Failed", "failed"),
        option("Canceled", "canceled"),
    ]
}

pub fn call_log_page_size_options() -> Vec<SelectOption> {
    vec![option("25", "25"), option("50", "50"), option("100", "100")]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_protocol_options_follow_chat_wire_order() {
        let options = provider_protocol_options();
        assert_eq!(
            options.iter().map(|o| o.value.as_str()).collect::<Vec<_>>(),
            vec![
                "openai_chat_completions",
                "openai_responses",
                "anthropic_messages",
                "gemini_generate_content",
                "gemini_interactions"
            ]
        );
        assert_eq!(options[0].label, "OpenAI Chat (/chat/completions)");
        assert_eq!(options[2].label, "Anthropic (/v1/messages)");
    }

    #[test]
    fn navigation_groups_cover_four_sections() {
        let ids: Vec<&str> = NAVIGATION_GROUPS
            .iter()
            .flat_map(|group| group.items.iter().map(|item| item.id))
            .collect();
        assert_eq!(
            ids,
            vec![
                "quickstart",
                "usage-stats",
                "providers",
                "api-keys",
                "call-logs"
            ]
        );
    }
}
