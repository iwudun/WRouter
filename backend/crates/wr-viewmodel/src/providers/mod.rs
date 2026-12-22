//! 供营商域纯逻辑（移植 `pages/home/shared/providers.ts`）。
//!
//! 含路由/展示选项、草稿播种、模型元数据/价格归一、凭据池辅助、可用密钥
//! 清理、命名与协议文案，以及列表/详情模型行的 memo 比较函数。
//! 异步 RPC 调用不在此层：`fetchProviderModelsForProvider` /
//! `probeProviderCandidates` 改为纯载荷构造器
//! [`provider_models_fetch_payload`] / [`probe_candidates_payload`]。

use std::collections::{HashMap, HashSet};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::common::{
    BASE36_ALPHABET, base36, js_number_str, normalize_provider_model_selector, random_base36,
};
use crate::dto::config::{AppConfig, ModelGroupConfig, ProviderProxyOverride};
use crate::dto::providers::{
    ClientFingerprintPresetInfo, GatewayProviderConfig, GatewayProviderProbeCandidate,
    GatewayProviderProbeResult, ProviderCredentialConfig, ProviderEndpointProtocol,
    ProviderUrlMode,
};
use crate::format::{DisplayCurrency, NumberUnitLocale, format_compact_number};
use crate::model_groups::{RESERVED_PROVIDER_SLUG, is_model_group_enabled};
use crate::options::{SelectOption, provider_protocol_options};
use crate::provider_endpoints::{
    find_provider_endpoint_descriptor, is_gateway_chat_protocol, provider_endpoint_descriptor,
};
use crate::proxy_presets::proxy_selection_from_override;
use crate::url::provider_url_with_default_scheme;

mod display;
mod draft;
mod metadata;
mod pricing;
mod probe;
#[cfg(test)]
mod tests;

pub use display::{
    ProviderListRow, ProviderModelRow, apply_enabled_ids, create_provider_account,
    create_provider_account_id, enabled_account_ids, enforce_single_enabled_key,
    fill_default_account_labels, format_context_window, format_cooldown_remaining,
    is_provider_name_duplicate, is_reserved_provider_name, mark_cleared_provider_api_keys,
    merge_provider_model_lists, next_provider_account_label, number_value, provider_api_key,
    provider_base_url, provider_capabilities_summary, provider_credential_accounts,
    provider_is_enabled, provider_key_mode, provider_list_item_key, provider_list_row_equal,
    provider_matches_query, provider_model_display_name, provider_model_display_title,
    provider_model_row_equal, provider_name_equals, provider_name_slug, provider_protocol_label,
    provider_protocol_path_suffix, provider_protocol_short_label, split_lines,
    translate_probe_protocol_message, translate_probe_warning, translated_provider_protocol_label,
    unique_provider_id, unique_provider_name, view_uses_internal_scroll,
};
pub use draft::{
    AddProviderDraft, ClientFingerprintOverride, ClientFingerprintSelection, ProviderKeyMode,
    client_fingerprint_override_from_selection, client_fingerprint_preset_compatible,
    client_fingerprint_selection_from_override, create_provider_draft_from_provider,
    create_route_model_options, provider_base_url_hint_key, provider_display_icon,
    provider_full_url_hint_key, provider_wire_protocol, route_target_options, to_provider_protocol,
};
use metadata::model_id_set;
pub use metadata::{
    DEFAULT_MODEL_INPUT_TYPES, DEFAULT_MODEL_OUTPUT_TYPES, apply_provider_model_metadata_patch,
    merge_model_display_names, merge_model_metadata, model_context_window_for_models,
    model_descriptions_for_models, model_display_names_for_models, model_input_types_for_models,
    model_max_output_tokens_for_models, model_metadata_for_models, normalize_model_capabilities,
    normalize_model_input_types, normalize_model_output_types, provider_model_capabilities,
    provider_model_chat_wire, provider_model_decision_flags, provider_model_input_types,
    provider_model_output_types,
};
pub use pricing::{
    convert_price_value, is_valid_model_price_entry, model_prices_for_models, provider_model_price,
};
pub use probe::{
    is_provider_probe_candidate_ready, probe_candidates_payload, provider_models_fetch_payload,
    provider_probe_api_key, provider_probe_candidates, provider_probe_has_supported_protocol,
    should_auto_probe_provider_base_url,
};
