use super::*;

// ---------------------------------------------------------------------------
// 常用展示辅助
// ---------------------------------------------------------------------------

/// 供应商行在列表里的展示快照（状态变化时计算并缓存）。
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderListEntry {
    pub key: String,
    pub name: String,
    pub icon: String,
    pub enabled: bool,
    pub model_count: usize,
    pub base_url: String,
    pub proxy_label: String,
    pub proxy_icon: &'static str,
}

pub fn provider_list_entry(
    provider: &GatewayProviderConfig,
    index: usize,
    config: &AppConfig,
    translate: &dyn Fn(&str) -> String,
) -> ProviderListEntry {
    use wr_viewmodel::proxy_presets::{
        global_proxy_summary, provider_proxy_override, provider_proxy_summary,
        resolved_proxy_icon_mode,
    };
    let presets = config.proxy.presets.as_deref().unwrap_or(&[]);
    let upstream = config.proxy.upstream.clone().unwrap_or_default();
    let override_ = provider_proxy_override(Some(provider), presets);
    let summary = provider_proxy_summary(override_.as_ref(), presets, translate);
    let proxy_label = match override_ {
        Some(_) => summary,
        None => format!(
            "{} · {}",
            summary,
            global_proxy_summary(&upstream, presets, translate)
        ),
    };
    let proxy_icon = resolved_proxy_icon_mode(override_.as_ref(), &upstream, presets);
    ProviderListEntry {
        key: provider_key(provider, index),
        name: provider.name.clone().unwrap_or_default(),
        icon: provider_display_icon(provider),
        enabled: provider_is_enabled(provider),
        model_count: provider.models_slice().len(),
        base_url: wr_viewmodel::providers::provider_base_url(provider),
        proxy_label,
        proxy_icon,
    }
}
