//! 供应商端点元数据（移植 `pages/home/shared/provider-endpoints.ts`）。
//!
//! 端点菜单、默认切换、模型绑定和检测策略的唯一元数据来源。

use serde_json::Value;

use crate::dto::providers::{GatewayProviderConfig, ProviderEndpointProtocol as Wire};

/// 端点类别。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndpointKind {
    Chat,
    Decision,
}

/// 端点描述（`EndpointDescriptor`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndpointDescriptor {
    pub wire: Wire,
    pub kind: EndpointKind,
    pub label: &'static str,
    pub path_hint: &'static str,
    pub auth_family: &'static str,
    pub can_be_default: bool,
    pub supports_full_url: bool,
    pub probe_strategy: &'static str,
}

const DESCRIPTORS: [EndpointDescriptor; 7] = [
    EndpointDescriptor {
        wire: Wire::OpenAiChatCompletions,
        kind: EndpointKind::Chat,
        label: "OpenAI Chat",
        path_hint: "/chat/completions",
        auth_family: "openai",
        can_be_default: true,
        supports_full_url: true,
        probe_strategy: "chat",
    },
    EndpointDescriptor {
        wire: Wire::OpenAiResponses,
        kind: EndpointKind::Chat,
        label: "Responses",
        path_hint: "/responses",
        auth_family: "openai",
        can_be_default: true,
        supports_full_url: true,
        probe_strategy: "chat",
    },
    EndpointDescriptor {
        wire: Wire::AnthropicMessages,
        kind: EndpointKind::Chat,
        label: "Anthropic",
        path_hint: "/v1/messages",
        auth_family: "anthropic",
        can_be_default: true,
        supports_full_url: true,
        probe_strategy: "chat",
    },
    EndpointDescriptor {
        wire: Wire::GeminiGenerateContent,
        kind: EndpointKind::Chat,
        label: "Gemini",
        path_hint: "/models/{model}:generateContent",
        auth_family: "gemini",
        can_be_default: true,
        supports_full_url: false,
        probe_strategy: "gemini",
    },
    EndpointDescriptor {
        wire: Wire::GeminiInteractions,
        kind: EndpointKind::Chat,
        label: "Gemini Interactions",
        path_hint: "/interactions",
        auth_family: "gemini",
        can_be_default: true,
        supports_full_url: true,
        probe_strategy: "gemini_interactions",
    },
    EndpointDescriptor {
        wire: Wire::OpenAiDecisions,
        kind: EndpointKind::Decision,
        label: "OpenAI Decisions",
        path_hint: "/decisions",
        auth_family: "openai",
        can_be_default: false,
        supports_full_url: true,
        probe_strategy: "decisions",
    },
    EndpointDescriptor {
        wire: Wire::SystemOne,
        kind: EndpointKind::Decision,
        label: "System One",
        path_hint: "/systemone",
        auth_family: "openai",
        can_be_default: false,
        supports_full_url: true,
        probe_strategy: "systemone",
    },
];

/// 全部端点描述（按 `PROVIDER_ENDPOINT_DESCRIPTORS` 声明顺序）。
pub fn provider_endpoint_descriptor_list() -> &'static [EndpointDescriptor] {
    &DESCRIPTORS
}

/// 聊天 wire 顺序。
pub fn chat_wire_order() -> Vec<Wire> {
    DESCRIPTORS
        .iter()
        .filter(|descriptor| descriptor.kind == EndpointKind::Chat)
        .map(|descriptor| descriptor.wire)
        .collect()
}

/// 决策 wire 顺序。
pub fn decision_wire_order() -> Vec<Wire> {
    DESCRIPTORS
        .iter()
        .filter(|descriptor| descriptor.kind == EndpointKind::Decision)
        .map(|descriptor| descriptor.wire)
        .collect()
}

/// 取端点描述；未知 wire 回落 `None`。
pub fn find_provider_endpoint_descriptor(wire: &str) -> Option<&'static EndpointDescriptor> {
    Wire::parse(wire).map(provider_endpoint_descriptor)
}

/// `providerEndpointDescriptor(wire)`。
pub fn provider_endpoint_descriptor(wire: Wire) -> &'static EndpointDescriptor {
    DESCRIPTORS
        .iter()
        .find(|descriptor| descriptor.wire == wire)
        .expect("全部 wire 都有描述")
}

pub fn is_gateway_chat_protocol(value: Option<&str>) -> Option<Wire> {
    value.and_then(Wire::parse).filter(|wire| wire.is_chat())
}

pub fn is_gateway_decision_protocol(value: Option<&str>) -> Option<Wire> {
    value
        .and_then(Wire::parse)
        .filter(|wire| wire.is_decision())
}

/// 只有非空 `api_base_url` 的端点才参与已配置判定、探针与路由候选。
pub fn is_configured_provider_endpoint(endpoint: Option<&Value>) -> bool {
    endpoint
        .and_then(|value| value.get("api_base_url"))
        .and_then(Value::as_str)
        .is_some_and(|url| !url.trim().is_empty())
}

/// 模型绑定下拉只使用已配置的主聊天端点与附加聊天端点，决策 wire 永不进入。
pub fn configured_provider_chat_wires(provider: &GatewayProviderConfig) -> Vec<Wire> {
    let main = match is_gateway_chat_protocol(provider.provider_type.as_deref()) {
        Some(wire)
            if provider
                .api_base_url
                .as_deref()
                .is_some_and(|url| !url.trim().is_empty()) =>
        {
            Some(wire)
        }
        _ => None,
    };
    chat_wire_order()
        .into_iter()
        .filter(|wire| {
            if Some(*wire) == main {
                true
            } else {
                is_configured_provider_endpoint(
                    provider
                        .endpoints
                        .as_ref()
                        .and_then(|endpoints| endpoints.get(wire.as_str())),
                )
            }
        })
        .collect()
}

/// 决策端点作用域（`providerDecisionScope`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecisionScope {
    pub explicit: bool,
    pub all: bool,
}

/// 模型在决策端点上的覆盖范围：`explicit` = 某端点显式列出该模型，
/// `all` = 某端点未写 `models`（覆盖全部模型）。
pub fn provider_decision_scope(provider: &GatewayProviderConfig, model: &str) -> DecisionScope {
    let endpoints: Vec<&Value> = decision_wire_order()
        .into_iter()
        .filter_map(|wire| {
            provider
                .endpoints
                .as_ref()
                .and_then(|e| e.get(wire.as_str()))
        })
        .filter(|endpoint| is_configured_provider_endpoint(Some(endpoint)))
        .collect();
    let explicit = endpoints.iter().any(|endpoint| {
        endpoint
            .get("models")
            .and_then(Value::as_array)
            .is_some_and(|models| models.iter().any(|item| item.as_str() == Some(model)))
    });
    let all = endpoints
        .iter()
        .any(|endpoint| endpoint.get("models").is_none_or(Value::is_null));
    DecisionScope { explicit, all }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn provider(value: Value) -> GatewayProviderConfig {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn interactions_descriptor_supports_default_and_full_url() {
        let descriptor = provider_endpoint_descriptor(Wire::GeminiInteractions);
        assert_eq!(descriptor.auth_family, "gemini");
        assert!(descriptor.can_be_default);
        assert_eq!(descriptor.label, "Gemini Interactions");
        assert_eq!(descriptor.path_hint, "/interactions");
        assert_eq!(descriptor.probe_strategy, "gemini_interactions");
        assert!(descriptor.supports_full_url);
    }

    #[test]
    fn configured_chat_wires_exclude_decision_wires() {
        let provider = provider(json!({
            "api_base_url": "https://host",
            "endpoints": {
                "gemini_generate_content": {"api_base_url": "https://gemini.test/v1beta", "urlMode": "base"},
                "gemini_interactions": {"api_base_url": "https://gemini.test/v1/interactions?alt=sse", "urlMode": "full"},
                "openai_decisions": {"api_base_url": "https://host/decisions", "urlMode": "base", "models": ["m1"]},
                "systemone": {"api_base_url": "https://host/systemone", "urlMode": "full"}
            },
            "models": ["m1"],
            "name": "P",
            "type": "openai_chat_completions"
        }));
        assert_eq!(
            configured_provider_chat_wires(&provider),
            vec![
                Wire::OpenAiChatCompletions,
                Wire::GeminiGenerateContent,
                Wire::GeminiInteractions
            ]
        );
        assert_eq!(
            provider_decision_scope(&provider, "m1"),
            DecisionScope {
                explicit: true,
                all: true
            }
        );
    }

    #[test]
    fn decision_scope_all_when_models_omitted() {
        let provider = provider(json!({
            "api_base_url": "https://host",
            "endpoints": {"openai_decisions": {"api_base_url": "https://host/d"}},
            "models": [],
            "name": "D"
        }));
        assert_eq!(
            provider_decision_scope(&provider, "unknown"),
            DecisionScope {
                explicit: false,
                all: true
            }
        );
    }
}
