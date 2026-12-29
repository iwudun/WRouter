//! 模型编辑与模型列表的纯配置逻辑（P7，方案 §11）。
//!
//! 移植 `useProvidersState.ts` 的 `addModel` / `addModels` / `updateModel` /
//! `removeModel` 与 `provider-connectivity.ts` 的 `modelCheckRecordsFromReport`，
//! 并按 P7 语义修正：
//! - 「获取模型」批量入库对命中内置模型目录的模型写入目录事实，未命中只写名称（延续 L8：不写无依据值）；
//! - 价格输入即时校验但以后端为最终权威（L9）；
//! - 连通性检测载荷显式携带代理覆盖与客户端指纹（跟随全局 / 关闭时不带字段）。

use serde_json::{Map, Value, json};
use wr_viewmodel::dto::config::AppConfig;
use wr_viewmodel::dto::providers::{
    GatewayProviderConfig, GatewayProviderConnectivityCheckReport, ProviderEndpointProtocol as Wire,
};
use wr_viewmodel::provider_endpoints::{
    EndpointKind, configured_provider_chat_wires, decision_wire_order,
    is_configured_provider_endpoint, provider_endpoint_descriptor,
};
use wr_viewmodel::providers::{
    apply_provider_model_metadata_patch, client_fingerprint_override_from_selection,
    create_provider_draft_from_provider, is_provider_probe_candidate_ready,
    model_context_window_for_models, model_input_types_for_models,
    model_max_output_tokens_for_models, model_metadata_for_models, model_prices_for_models,
    normalize_model_capabilities, normalize_model_input_types, normalize_model_output_types,
    provider_probe_api_key, provider_probe_candidates,
};
use wr_viewmodel::proxy_presets::{probe_proxy_payload, proxy_override_from_selection};

use crate::features::providers::model::{find_provider, provider_key};
use crate::features::providers::model_catalog;

mod add_remove;
mod metadata;
mod payload;
mod price;
#[cfg(test)]
mod tests;

pub use add_remove::{add_model, add_models, remove_model, update_model};
pub use metadata::{
    ModelFields, binding_wire_options, decision_serves_all_models, json_string, model_chat_wire,
    model_decision_flags, model_initial_bindings, model_initial_capabilities,
    model_initial_input_types, model_initial_output_types, model_initial_price, model_modalities,
    model_name_taken, provider_by_key,
};
pub use payload::{ModelCheckRecord, build_connectivity_payload, model_check_records_from_report};
pub use price::{
    MAX_PRICE_PER_MILLION, PriceField, convert_price_text, json_number, parse_price_field,
};
