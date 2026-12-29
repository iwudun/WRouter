//! 类型化路由与侧栏导航（方案 §3.2 / §7.1）：跨视图跳转参数显式化，
//! 侧栏分章沿用 `wr_viewmodel::options::NAVIGATION_GROUPS`（开始 / 概览 / 接入 / 可观测）。

use crate::ui::i18n::TextKey;

/// 设置子页。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SettingsPage {
    #[default]
    General,
    About,
    Gateway,
    Network,
    RoutingFallback,
    CallLogs,
    Data,
}

pub struct SettingsGroupDef {
    pub label_key: TextKey,
    pub pages: &'static [SettingsPage],
}

impl SettingsPage {
    pub const ALL: [SettingsPage; 7] = [
        SettingsPage::General,
        SettingsPage::Gateway,
        SettingsPage::Network,
        SettingsPage::RoutingFallback,
        SettingsPage::CallLogs,
        SettingsPage::Data,
        SettingsPage::About,
    ];

    /// 侧栏分组（五组）：「关于」作为最后一组排在列表末尾，不单独钉在窗口底部。
    pub const GROUPS: [SettingsGroupDef; 5] = [
        SettingsGroupDef {
            label_key: TextKey::SettingsGroupApp,
            pages: &[SettingsPage::General],
        },
        SettingsGroupDef {
            label_key: TextKey::SettingsGroupConnection,
            pages: &[SettingsPage::Gateway, SettingsPage::Network],
        },
        SettingsGroupDef {
            label_key: TextKey::SettingsGroupRequestHandling,
            pages: &[SettingsPage::RoutingFallback],
        },
        SettingsGroupDef {
            label_key: TextKey::SettingsLogsData,
            pages: &[SettingsPage::CallLogs, SettingsPage::Data],
        },
        SettingsGroupDef {
            label_key: TextKey::SettingsAbout,
            pages: &[SettingsPage::About],
        },
    ];

    pub const fn title_key(self) -> TextKey {
        match self {
            SettingsPage::General => TextKey::SettingsGeneral,
            SettingsPage::About => TextKey::SettingsAbout,
            SettingsPage::Gateway => TextKey::SettingsGateway,
            SettingsPage::Network => TextKey::SettingsNetwork,
            SettingsPage::RoutingFallback => TextKey::SettingsRoutingFallback,
            SettingsPage::CallLogs => TextKey::NavCallLogs,
            SettingsPage::Data => TextKey::SettingsDataManagement,
        }
    }

    /// P0 图标映射表里的 lucide 名。
    pub const fn icon(self) -> &'static str {
        match self {
            SettingsPage::General => "Settings",
            SettingsPage::About => "Info",
            SettingsPage::Gateway => "Server",
            SettingsPage::Network => "Network",
            SettingsPage::RoutingFallback => "RefreshCw",
            SettingsPage::CallLogs => "ScrollText",
            SettingsPage::Data => "Database",
        }
    }
}

/// 侧栏首页导航项（顺序与 `NAVIGATION_GROUPS` 一致）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NavId {
    Quickstart,
    UsageStats,
    Providers,
    ApiKeys,
    CallLogs,
}

/// 侧栏分章。
pub struct NavGroupDef {
    pub label_key: TextKey,
    pub items: &'static [NavId],
}

impl NavId {
    pub const GROUPS: [NavGroupDef; 4] = [
        NavGroupDef {
            label_key: TextKey::GetStarted,
            items: &[NavId::Quickstart],
        },
        NavGroupDef {
            label_key: TextKey::Overview,
            items: &[NavId::UsageStats],
        },
        NavGroupDef {
            label_key: TextKey::Access,
            items: &[NavId::Providers, NavId::ApiKeys],
        },
        NavGroupDef {
            label_key: TextKey::Observability,
            items: &[NavId::CallLogs],
        },
    ];

    pub fn route(self) -> Route {
        match self {
            NavId::Quickstart => Route::Quickstart,
            NavId::UsageStats => Route::UsageStats,
            NavId::Providers => Route::Providers,
            NavId::ApiKeys => Route::ApiKeys,
            NavId::CallLogs => Route::CallLogs,
        }
    }

    pub const fn title_key(self) -> TextKey {
        match self {
            NavId::Quickstart => TextKey::NavQuickstart,
            NavId::UsageStats => TextKey::NavUsageStats,
            NavId::Providers => TextKey::NavProviders,
            NavId::ApiKeys => TextKey::NavApiKeys,
            NavId::CallLogs => TextKey::NavCallLogs,
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            NavId::Quickstart => "Rocket",
            NavId::UsageStats => "BarChart3",
            NavId::Providers => "Layers3",
            NavId::ApiKeys => "KeyRound",
            NavId::CallLogs => "ScrollText",
        }
    }
}

/// 当前视图。跨视图参数显式化（日志详情带请求 ID）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Route {
    #[default]
    Quickstart,
    UsageStats,
    Providers,
    ApiKeys,
    CallLogs,
    CallLogDetail {
        request_id: String,
    },
    Settings(SettingsPage),
}

impl Route {
    pub fn is_settings(&self) -> bool {
        matches!(self, Route::Settings(_))
    }

    pub fn active_nav(&self) -> Option<NavId> {
        match self {
            Route::Quickstart => Some(NavId::Quickstart),
            Route::UsageStats => Some(NavId::UsageStats),
            Route::Providers => Some(NavId::Providers),
            Route::ApiKeys => Some(NavId::ApiKeys),
            Route::CallLogs | Route::CallLogDetail { .. } => Some(NavId::CallLogs),
            Route::Settings(_) => None,
        }
    }

    pub fn title_key(&self) -> TextKey {
        match self {
            Route::Quickstart => TextKey::NavQuickstart,
            Route::UsageStats => TextKey::NavUsageStats,
            Route::Providers => TextKey::NavProviders,
            Route::ApiKeys => TextKey::NavApiKeys,
            Route::CallLogs => TextKey::NavCallLogs,
            Route::CallLogDetail { .. } => TextKey::NavCallLogDetail,
            Route::Settings(page) => page.title_key(),
        }
    }

    pub fn icon(&self) -> &'static str {
        match self {
            Route::Quickstart => NavId::Quickstart.icon(),
            Route::UsageStats => NavId::UsageStats.icon(),
            Route::Providers => NavId::Providers.icon(),
            Route::ApiKeys => NavId::ApiKeys.icon(),
            Route::CallLogs => NavId::CallLogs.icon(),
            Route::CallLogDetail { .. } => "FileText",
            Route::Settings(page) => page.icon(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav_groups_match_sidebar_sections() {
        let ids: Vec<NavId> = NavId::GROUPS
            .iter()
            .flat_map(|group| group.items.iter().copied())
            .collect();
        assert_eq!(
            ids,
            vec![
                NavId::Quickstart,
                NavId::UsageStats,
                NavId::Providers,
                NavId::ApiKeys,
                NavId::CallLogs
            ]
        );
    }

    #[test]
    fn settings_groups_cover_all_pages_in_order() {
        let pages: Vec<SettingsPage> = SettingsPage::GROUPS
            .iter()
            .flat_map(|group| group.pages.iter().copied())
            .collect();
        assert_eq!(pages, SettingsPage::ALL.to_vec());
        assert_eq!(pages.len(), 7, "七个子页各出现一次，不重复不遗漏");
        assert_eq!(SettingsPage::default(), SettingsPage::General);
        assert_eq!(
            SettingsPage::GROUPS[0].pages,
            &[SettingsPage::General],
            "应用组只保留常规（费用展示已并入常规）"
        );
        assert_eq!(
            SettingsPage::GROUPS.last().unwrap().label_key,
            TextKey::SettingsAbout,
            "最后一组为「关于」分组"
        );
        assert_eq!(
            SettingsPage::GROUPS.last().unwrap().pages,
            &[SettingsPage::About]
        );
        assert_eq!(
            SettingsPage::GROUPS[..4]
                .iter()
                .flat_map(|group| group.pages.iter())
                .filter(|page| **page == SettingsPage::About)
                .count(),
            0,
            "关于页不在前四个功能分组内"
        );
    }

    #[test]
    fn detail_route_highlights_call_logs_nav() {
        assert_eq!(
            Route::CallLogDetail {
                request_id: "req-1".to_owned()
            }
            .active_nav(),
            Some(NavId::CallLogs)
        );
        assert_eq!(Route::Quickstart.active_nav(), Some(NavId::Quickstart));
        assert_eq!(Route::Settings(SettingsPage::About).active_nav(), None);
    }
}
