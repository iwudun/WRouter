import type {
  GatewayChatProtocol,
  GatewayDecisionProtocol,
  GatewayProviderConfig,
  ProviderEndpointConfig,
  ProviderEndpointProtocol
} from "@/contracts/app";

export type EndpointKind = "chat" | "decision";

export type EndpointDescriptor = {
  wire: ProviderEndpointProtocol;
  kind: EndpointKind;
  label: string;
  pathHint: string;
  authFamily: "openai" | "anthropic" | "gemini";
  canBeDefault: boolean;
  supportsFullUrl: boolean;
  probeStrategy: "chat" | "gemini" | "gemini_interactions" | "decisions" | "systemone";
};

/** 端点菜单、默认切换、模型绑定和检测策略的唯一元数据来源。 */
export const PROVIDER_ENDPOINT_DESCRIPTORS = {
  openai_chat_completions: {
    wire: "openai_chat_completions",
    kind: "chat",
    label: "OpenAI Chat",
    pathHint: "/chat/completions",
    authFamily: "openai",
    canBeDefault: true,
    supportsFullUrl: true,
    probeStrategy: "chat"
  },
  openai_responses: {
    wire: "openai_responses",
    kind: "chat",
    label: "Responses",
    pathHint: "/responses",
    authFamily: "openai",
    canBeDefault: true,
    supportsFullUrl: true,
    probeStrategy: "chat"
  },
  anthropic_messages: {
    wire: "anthropic_messages",
    kind: "chat",
    label: "Anthropic",
    pathHint: "/v1/messages",
    authFamily: "anthropic",
    canBeDefault: true,
    supportsFullUrl: true,
    probeStrategy: "chat"
  },
  gemini_generate_content: {
    wire: "gemini_generate_content",
    kind: "chat",
    label: "Gemini",
    pathHint: "/models/{model}:generateContent",
    authFamily: "gemini",
    canBeDefault: true,
    supportsFullUrl: false,
    probeStrategy: "gemini"
  },
  gemini_interactions: {
    wire: "gemini_interactions",
    kind: "chat",
    label: "Gemini Interactions",
    pathHint: "/interactions",
    authFamily: "gemini",
    canBeDefault: true,
    supportsFullUrl: true,
    probeStrategy: "gemini_interactions"
  },
  openai_decisions: {
    wire: "openai_decisions",
    kind: "decision",
    label: "OpenAI Decisions",
    pathHint: "/decisions",
    authFamily: "openai",
    canBeDefault: false,
    supportsFullUrl: true,
    probeStrategy: "decisions"
  },
  systemone: {
    wire: "systemone",
    kind: "decision",
    label: "System One",
    pathHint: "/systemone",
    authFamily: "openai",
    canBeDefault: false,
    supportsFullUrl: true,
    probeStrategy: "systemone"
  }
} as const satisfies Record<ProviderEndpointProtocol, EndpointDescriptor>;

export const PROVIDER_ENDPOINT_DESCRIPTOR_LIST = Object.values(PROVIDER_ENDPOINT_DESCRIPTORS);
export const chatWireOrder = PROVIDER_ENDPOINT_DESCRIPTOR_LIST
  .filter((descriptor) => descriptor.kind === "chat")
  .map((descriptor) => descriptor.wire) as GatewayChatProtocol[];
export const decisionWireOrder = PROVIDER_ENDPOINT_DESCRIPTOR_LIST
  .filter((descriptor) => descriptor.kind === "decision")
  .map((descriptor) => descriptor.wire) as GatewayDecisionProtocol[];

export function isGatewayChatProtocol(value: string | undefined): value is GatewayChatProtocol {
  return Boolean(value && value in PROVIDER_ENDPOINT_DESCRIPTORS && PROVIDER_ENDPOINT_DESCRIPTORS[value as ProviderEndpointProtocol].kind === "chat");
}

export function isGatewayDecisionProtocol(value: string | undefined): value is GatewayDecisionProtocol {
  return Boolean(value && value in PROVIDER_ENDPOINT_DESCRIPTORS && PROVIDER_ENDPOINT_DESCRIPTORS[value as ProviderEndpointProtocol].kind === "decision");
}

export function providerEndpointDescriptor(wire: ProviderEndpointProtocol): EndpointDescriptor {
  return PROVIDER_ENDPOINT_DESCRIPTORS[wire];
}

/** 只有非空地址的端点才参与已配置判定、探针与路由候选。 */
export function isConfiguredProviderEndpoint(
  endpoint: ProviderEndpointConfig | undefined
): endpoint is ProviderEndpointConfig {
  return Boolean(endpoint && endpoint.api_base_url.trim());
}

/** 模型绑定下拉只使用已配置的主聊天端点与附加聊天端点，决策 wire 永不进入。 */
export function configuredProviderChatWires(provider: GatewayProviderConfig | undefined): GatewayChatProtocol[] {
  if (!provider) {
    return [];
  }
  const main = isGatewayChatProtocol(provider.type) && provider.api_base_url?.trim()
    ? provider.type
    : undefined;
  return chatWireOrder.filter((wire) => wire === main
    ? Boolean(main)
    : isConfiguredProviderEndpoint(provider.endpoints?.[wire]));
}

export function providerDecisionScope(
  provider: GatewayProviderConfig,
  model: string
): { explicit: boolean; all: boolean } {
  const decisions = decisionWireOrder
    .map((wire) => provider.endpoints?.[wire])
    .filter(isConfiguredProviderEndpoint);
  return {
    explicit: decisions.some((endpoint) => endpoint.models?.includes(model)),
    all: decisions.some((endpoint) => !endpoint.models)
  };
}
