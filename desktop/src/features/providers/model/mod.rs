//! 供应商域纯配置变更与校验（移植 `useProvidersState` 的列表 / 详情 / 端点部分
//! 与 `shared/provider-endpoints.ts` 的语义；不触碰界面与 I/O）。
//!
//! 全部以 `provider.id`（缺失时回落名称）定位，不依赖数组下标（修 S4）；
//! 校验只做即时提示，最终合法性以后端保存结果为准（L9）。

use serde_json::{Map, Value};
use wr_viewmodel::common::next_numbered_name;
use wr_viewmodel::dto::config::AppConfig;
use wr_viewmodel::dto::providers::{
    GatewayProviderConfig, ProviderEndpointProtocol as Wire, ProviderUrlMode,
};
use wr_viewmodel::provider_endpoints::{
    configured_provider_chat_wires, provider_endpoint_descriptor,
};
use wr_viewmodel::providers::{
    is_provider_name_duplicate, is_reserved_provider_name, provider_display_icon,
    provider_is_enabled, provider_name_equals, to_provider_protocol, unique_provider_id,
};
use wr_viewmodel::url::{
    normalize_provider_endpoint_base_url, provider_endpoint_url_error,
    provider_endpoint_url_for_mode,
};

use crate::ui::i18n::TextKey;

mod endpoint_config;
mod list_entry;
mod provider;
#[cfg(test)]
mod tests;

pub use endpoint_config::{
    effective_url_mode, endpoint_map, endpoint_models, protocol_family, remove_provider_endpoint,
    set_endpoint_api_base_url, set_endpoint_url_mode, set_provider_base_url,
    set_provider_default_endpoint, set_provider_endpoint_models, set_provider_endpoints,
    set_provider_url_mode, validate_endpoints,
};
pub use list_entry::{ProviderListEntry, provider_list_entry};
pub use provider::{
    add_provider, find_provider, provider_key, provider_keys, remove_provider, reorder_providers,
    set_provider_enabled, set_provider_icon, set_provider_name, validate_provider_name,
};
