// R7 split: providers domain — create, probes, delete.
//
// providers 列表来自 draftConfig（配置域），其保存/删除的乐观更新与回滚
// 由 useConfigState 的 saveMutation 承载。请求层统一走 lib/api（F2a.6）。
//
// 20261129_02:新增供应商不再走内存草稿 —— 「点击添加」立即写入配置并
// 持久化(默认名「新增供应商N」),随后在详情面板里即时编辑;保存失败由
// persistConfig 回滚并报错。草稿面板/表单已删除。
import { useRef, useState } from "react";
import {
  AppConfig, AppSaveConfigOptions,
  applyProviderModelMetadataPatch,
  createProviderDraftFromProvider,
  GatewayProviderConfig, GatewayProviderProtocol,
  mergeProviderModelLists, modelContextWindowForModels, modelDescriptionsForModels, modelDisplayNamesForModels,
  modelInputTypesForModels, modelMaxOutputTokensForModels, modelMetadataForModels, modelPricesForModels,
  nextNumberedName,
  normalizeModelInputTypes,
  ProviderConnectivityCheckReport,
  ProviderCredentialConfig, ProviderKeyMode,
  ProviderProxyOverride,
  clientFingerprintOverrideFromSelection,
  isProviderProbeCandidateReady,
  probeProxyPayload,
  providerProbeApiKey,
  providerProbeCandidates,
  proxyOverrideFromSelection,
  splitLines, toProviderProtocol,
  uniqueProviderId
} from "../shared/index";
import { api, hasBridge } from "@/lib/api";
import { normalizeProviderEndpointBaseUrl, providerEndpointUrlError, providerEndpointUrlForMode } from "@/lib/url";
import type {
  GatewayDecisionProtocol,
  ProviderClientFingerprintOverride,
  ProviderEndpointProtocol,
  ProviderModelInputType,
  ProviderModelMetadataPatch,
  ProviderModelPrice,
  ProviderUrlMode,
} from "@/contracts/app";
import { configuredProviderChatWires, decisionWireOrder, isConfiguredProviderEndpoint, isGatewayChatProtocol, providerEndpointDescriptor } from "../shared/provider-endpoints";
import {
  applyProviderAccounts, applyProviderCredentialMode, applyProviderFixedKey,
  applyProviderLegacyKeyMigration,
} from "./providers-credential";


export type ProvidersStateOptions = {
  draftConfig: AppConfig;
  t: (value: string) => string;
  buildConfigUpdate: (mutator: (config: AppConfig) => AppConfig) => AppConfig;
  setConfigDraft: (config: AppConfig) => AppConfig;
  persistConfig: (config: AppConfig, setError: (message: string) => void, options?: AppSaveConfigOptions) => Promise<boolean>;
  setActionError: (message: string) => void;
};

// Re-keys a per-model record when a model is renamed; returns the record
// untouched when the old key is absent.
function renameRecordKey<T>(record: Record<string, T> | undefined, from: string, to: string): Record<string, T> | undefined {
  if (!record || !(from in record)) {
    return record;
  }
  const next: Record<string, T> = {};
  for (const [key, value] of Object.entries(record)) {
    next[key === from ? to : key] = value;
  }
  return next;
}

/** Map the fine-grained frontend protocol to the coarse backend family the
 *  gateway understands (``provider.protocol``). */
function protocolFamily(protocol: GatewayProviderProtocol): "anthropic" | "gemini" | "openai" {
  if (protocol === "anthropic_messages") {
    return "anthropic";
  }
  return protocol === "gemini_generate_content" || protocol === "gemini_interactions" ? "gemini" : "openai";
}

function configuredChatWires(provider: GatewayProviderConfig): GatewayProviderProtocol[] {
  return configuredProviderChatWires(provider);
}

/** 清理不存在或不再被端点白名单允许的聊天绑定。 */
function pruneInvalidModelWires(provider: GatewayProviderConfig): void {
  if (!provider.modelWires) {
    return;
  }
  const allowed = new Set<string>(configuredChatWires(provider));
  const wires = { ...provider.modelWires };
  for (const [model, wire] of Object.entries(wires)) {
    const endpoint = wire ? provider.endpoints?.[wire] : undefined;
    if (!wire || !allowed.has(wire) || (endpoint?.models && !endpoint.models.includes(model))) {
      delete wires[model];
    }
  }
  provider.modelWires = Object.keys(wires).length > 0 ? wires : undefined;
}

/** 清理不存在、地址为空或模型范围不再包含目标的决策绑定。 */
function pruneInvalidDecisionModelWires(provider: GatewayProviderConfig): void {
  if (!provider.decisionModelWires) {
    return;
  }
  const allowed = new Set<string>(decisionWireOrder.filter((wire) =>
    isConfiguredProviderEndpoint(provider.endpoints?.[wire])
  ));
  const wires = { ...provider.decisionModelWires };
  for (const [model, wire] of Object.entries(wires)) {
    const endpoint = wire ? provider.endpoints?.[wire] : undefined;
    if (!wire || !allowed.has(wire) || (endpoint?.models && !endpoint.models.includes(model))) {
      delete wires[model];
    }
  }
  provider.decisionModelWires = Object.keys(wires).length > 0 ? wires : undefined;
}

function normalizeEndpoints(provider: GatewayProviderConfig): void {
  if (!provider.endpoints) {
    return;
  }
  for (const [rawWire, endpoint] of Object.entries(provider.endpoints)) {
    if (!endpoint || !isGatewayChatProtocol(rawWire) && rawWire !== "openai_decisions" && rawWire !== "systemone") {
      continue;
    }
    if (!isConfiguredProviderEndpoint(endpoint)) {
      delete provider.endpoints[rawWire as ProviderEndpointProtocol];
      continue;
    }
    const wire = rawWire as ProviderEndpointProtocol;
    const urlMode = providerEndpointDescriptor(wire).supportsFullUrl && endpoint.urlMode === "full" ? "full" : "base";
    endpoint.api_base_url = normalizeProviderEndpointBaseUrl(endpoint.api_base_url, wire, urlMode);
    endpoint.urlMode = urlMode === "full" ? "full" : "base";
  }
  if (Object.keys(provider.endpoints).length === 0) {
    provider.endpoints = undefined;
  }
}

export function useProvidersState({
  draftConfig, t,
  buildConfigUpdate, setConfigDraft, persistConfig, setActionError,
}: ProvidersStateOptions) {
  const [providerDeleteIndex, setProviderDeleteIndex] = useState<number>();
  const [providerCreatedIndex, setProviderCreatedIndex] = useState<number>();
  // 「点击添加」是即时落库动作:连点会基于同一份配置快照各建一条并互相
  // 覆盖,用一个同步 ref 挡住重入(persist 完成前不再受理)。
  const addingProviderRef = useRef(false);

  /** 新增供应商(20261129_02):立即生成默认名 + path-safe id 并持久化。
   *  端点地址保持空白，由用户在详情页按实际用途填写；后端允许未配置
   *  供应商存在，但空白主端点不会被聊天选路。 */
  async function addProvider(): Promise<boolean> {
    if (addingProviderRef.current) {
      return false;
    }
    addingProviderRef.current = true;
    try {
      const name = nextNumberedName(
        draftConfig.Providers.map((provider) => provider.name ?? ""),
        t("New provider")
      );
      const usedIds = draftConfig.Providers
        .map((provider) => provider.id)
        .filter((id): id is string => Boolean(id));
      const provider: GatewayProviderConfig = {
        enabled: true,
        id: uniqueProviderId("provider", usedIds),
        models: [],
        name,
        protocol: "openai",
        type: "openai_chat_completions"
      };
      const next = buildConfigUpdate((config) => {
        config.Providers.push(provider);
        if (!config.preferredProvider) {
          config.preferredProvider = provider.name;
        }
        return config;
      });
      setConfigDraft(next);
      const saved = await persistConfig(next, setActionError);
      if (saved) {
        setProviderCreatedIndex(next.Providers.length - 1);
      }
      return saved;
    } finally {
      addingProviderRef.current = false;
    }
  }

  async function checkProviderConnectivity(providerIndex: number, modelsToCheck?: string[]): Promise<ProviderConnectivityCheckReport> {
    const emptyReport: ProviderConnectivityCheckReport = { failed: [], passed: [], results: [] };
    const provider = draftConfig.Providers[providerIndex];
    if (!provider) {
      return emptyReport;
    }
    // 2026-09-13 回归修复:探测密钥取网关会实际使用的生效密钥 —— 纯凭据池
    // 供应商(供应商级 api_key 为空)回落 accounts 中的启用密钥,否则检测
    // 恒 401。显式传参而非塞进草稿,避免编辑保存时把账户密钥回写进
    // 供应商级 api_key。
    const draft = createProviderDraftFromProvider(provider);
    const apiKey = providerProbeApiKey(provider);
    const models = mergeProviderModelLists(
      modelsToCheck ?? mergeProviderModelLists(draft.selectedModels, splitLines(draft.modelsText))
    );
    // 2026-10-14 修复:探测协议以详情面板的当前 API 格式为唯一权威 ——
    // capabilities 播种的旧探测格式不能劫持检测端点。
    const protocols = [draft.protocol];
    const candidates = providerProbeCandidates(draft)
      .map((candidate) => ({
        ...candidate,
        protocols: candidate.protocols.filter((protocol) => protocols.includes(protocol))
      }))
      .filter((candidate) => isProviderProbeCandidateReady(candidate) && candidate.protocols.length > 0);
    if (!hasBridge()) {
      return emptyReport;
    }
    if (candidates.length === 0 || models.length === 0) {
      return emptyReport;
    }
    try {
      return await api.checkProviderConnectivity({
        apiKey,
        candidates,
        // 20261016_03:实探按当前客户端指纹走(preset 生效;passthrough
        // 在探测面无入站上下文,后端自然降级为仅注入认证;off → 不带字段)。
        clientFingerprint: clientFingerprintOverrideFromSelection(
          draft.clientFingerprintMode,
          draft.clientFingerprintPresetId
        ),
        forceRefresh: true,
        models,
        // 20260906_01 决策 #9:探针按当前代理选择走(inherit → 不带字段)。
        proxy: probeProxyPayload(proxyOverrideFromSelection(draft.proxyMode, draft.proxyPresetId)),
        protocols
      });
    } catch {
      return emptyReport;
    }
  }

  async function removeProvider(index: number): Promise<boolean> {
    const next = buildConfigUpdate((config) => {
      config.Providers.splice(index, 1);
      return config;
    });
    setConfigDraft(next);
    return persistConfig(next, setActionError);
  }

  function updateProviderModelDescription(providerIndex: number, model: string, description: string) {
    const next = buildConfigUpdate((config) => {
      const provider = config.Providers[providerIndex];
      const models = provider ? mergeProviderModelLists(provider.models) : [];
      if (!provider || !models.includes(model)) {
        return config;
      }
      const descriptions = { ...(provider.modelDescriptions ?? {}) };
      const trimmed = description.trim();
      if (trimmed) {
        descriptions[model] = trimmed;
      } else {
        delete descriptions[model];
      }
      provider.modelDescriptions = modelDescriptionsForModels(descriptions, models);
      return config;
    });
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  function updateModel(providerIndex: number, model: string, patch: { apiFormat?: GatewayProviderProtocol; contextWindow?: number; decisionApiFormat?: GatewayDecisionProtocol; inputTypes?: ProviderModelInputType[]; maxOutputTokens?: number; name?: string; price?: ProviderModelPrice } & ProviderModelMetadataPatch) {
    const next = buildConfigUpdate((config) => {
      const provider = config.Providers[providerIndex];
      const models = provider ? mergeProviderModelLists(provider.models) : [];
      if (!provider || !models.includes(model)) {
        return config;
      }
      let key = model;
      const newName = patch.name?.trim();
      if (newName && newName !== model) {
        provider.models = provider.models.map((item) => (item === model ? newName : item));
        provider.modelDescriptions = renameRecordKey(provider.modelDescriptions, model, newName);
        provider.modelDisplayNames = renameRecordKey(provider.modelDisplayNames, model, newName);
        provider.modelContextWindow = renameRecordKey(provider.modelContextWindow, model, newName);
        provider.modelInputTypes = renameRecordKey(provider.modelInputTypes, model, newName);
        provider.modelMaxOutputTokens = renameRecordKey(provider.modelMaxOutputTokens, model, newName);
        provider.modelMetadata = renameRecordKey(provider.modelMetadata, model, newName);
        provider.modelPrices = renameRecordKey(provider.modelPrices, model, newName);
        provider.modelWires = renameRecordKey(provider.modelWires, model, newName);
        provider.decisionModelWires = renameRecordKey(provider.decisionModelWires, model, newName);
        if (provider.endpoints) {
          for (const endpoint of Object.values(provider.endpoints)) {
            if (endpoint?.models) {
              endpoint.models = Array.from(new Set(endpoint.models.map((item) => item === model ? newName : item)));
            }
          }
        }
        key = newName;
      }
      if ("apiFormat" in patch) {
        const wires = { ...(provider.modelWires ?? {}) };
        if (patch.apiFormat && configuredChatWires(provider).includes(patch.apiFormat)) {
          wires[key] = patch.apiFormat;
          const endpoint = provider.endpoints?.[patch.apiFormat];
          if (endpoint?.models && !endpoint.models.includes(key)) {
            provider.endpoints = {
              ...(provider.endpoints ?? {}),
              [patch.apiFormat]: { ...endpoint, models: [...endpoint.models, key] }
            };
          }
        } else {
          delete wires[key];
        }
        provider.modelWires = Object.keys(wires).length > 0 ? wires : undefined;
      }
      if ("decisionApiFormat" in patch) {
        const wires = { ...(provider.decisionModelWires ?? {}) };
        const endpoint = patch.decisionApiFormat ? provider.endpoints?.[patch.decisionApiFormat] : undefined;
        if (patch.decisionApiFormat && isConfiguredProviderEndpoint(endpoint)) {
          wires[key] = patch.decisionApiFormat;
          if (endpoint.models && !endpoint.models.includes(key)) {
            provider.endpoints = {
              ...(provider.endpoints ?? {}),
              [patch.decisionApiFormat]: { ...endpoint, models: [...endpoint.models, key] }
            };
          }
        } else {
          delete wires[key];
        }
        provider.decisionModelWires = Object.keys(wires).length > 0 ? wires : undefined;
      }
      if (patch.contextWindow !== undefined) {
        const windows = { ...(provider.modelContextWindow ?? {}) };
        if (Number.isFinite(patch.contextWindow) && patch.contextWindow > 0) {
          windows[key] = patch.contextWindow;
        } else {
          delete windows[key];
        }
        provider.modelContextWindow = modelContextWindowForModels(windows, provider.models);
      }
      if (patch.maxOutputTokens !== undefined) {
        const limits = { ...(provider.modelMaxOutputTokens ?? {}) };
        if (Number.isFinite(patch.maxOutputTokens) && patch.maxOutputTokens > 0) {
          limits[key] = patch.maxOutputTokens;
        } else {
          delete limits[key];
        }
        provider.modelMaxOutputTokens = modelMaxOutputTokensForModels(limits, provider.models);
      }
      // 20261126_01 §7.1:价格随编辑全量提交 —— undefined = 表单里已清空
      // = 删价(摘键)。唯一调用方是模型表单保存,不存在「不编辑价格」的
      // 部分提交;编辑已定价模型时 initial.price 会播种,清空是主动行为。
      const prices = { ...(provider.modelPrices ?? {}) };
      if (patch.price) {
        prices[key] = patch.price;
      } else {
        delete prices[key];
      }
      provider.modelPrices = modelPricesForModels(prices, provider.models);
      if (patch.inputTypes !== undefined) {
        // 与默认一致(仅文本)时归一为 undefined → 摘键,配置不留噪声。
        const inputTypes = { ...(provider.modelInputTypes ?? {}) };
        const normalized = normalizeModelInputTypes(patch.inputTypes);
        if (normalized) {
          inputTypes[key] = normalized;
        } else {
          delete inputTypes[key];
        }
        provider.modelInputTypes = modelInputTypesForModels(inputTypes, provider.models);
      }
      if ("outputTypes" in patch || "capabilities" in patch) {
        const metadata = { ...(provider.modelMetadata ?? {}) };
        const nextMetadata = applyProviderModelMetadataPatch(metadata[key], {
          ...("outputTypes" in patch ? { outputTypes: patch.outputTypes } : {}),
          ...("capabilities" in patch ? { capabilities: patch.capabilities } : {}),
        });
        if (nextMetadata) {
          metadata[key] = nextMetadata;
        } else {
          delete metadata[key];
        }
        provider.modelMetadata = modelMetadataForModels(metadata, provider.models);
      }
      return config;
    });
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  /** P3:把某个已配置聊天端点提升为默认端点；旧默认降级为附加端点。 */
  function setProviderDefaultEndpoint(
    providerIndex: number,
    wire: GatewayProviderProtocol
  ) {
    const candidate = draftConfig.Providers[providerIndex]?.endpoints?.[wire];
    if (isConfiguredProviderEndpoint(candidate)) {
      const candidateMode = providerEndpointDescriptor(wire).supportsFullUrl && candidate.urlMode === "full" ? "full" : "base";
      const error = providerEndpointUrlError(candidate.api_base_url, wire, candidateMode);
      if (error) {
        setActionError(t(error));
        return;
      }
    }
    const next = buildConfigUpdate((config) => {
      const provider = config.Providers[providerIndex];
      if (!provider) {
        return config;
      }
      const current = toProviderProtocol(provider.type);
      const target = provider.endpoints?.[wire];
      // 未配置 wire 不允许“只改协议”；Interactions 与 GenerateContent 一样可提升为默认。
      if (!current || current === wire || !isConfiguredProviderEndpoint(target) || !isGatewayChatProtocol(wire)) {
        return config;
      }
      const targetUrlMode = providerEndpointDescriptor(wire).supportsFullUrl && target.urlMode === "full" ? "full" : "base";
      const endpoints = { ...(provider.endpoints ?? {}) };
      delete endpoints[wire];
      const oldUrlMode = providerEndpointDescriptor(current).supportsFullUrl && provider.urlMode === "full" ? "full" : "base";
      if (provider.api_base_url?.trim()) {
        endpoints[current] = {
          api_base_url: normalizeProviderEndpointBaseUrl(provider.api_base_url, current, oldUrlMode),
          urlMode: oldUrlMode
        };
      }
      provider.endpoints = Object.keys(endpoints).length > 0 ? endpoints : undefined;
      provider.type = wire;
      provider.protocol = protocolFamily(wire);
      provider.api_base_url = normalizeProviderEndpointBaseUrl(target.api_base_url, wire, targetUrlMode);
      provider.urlMode = targetUrlMode === "full" ? "full" : undefined;
      pruneInvalidModelWires(provider);
      return config;
    });
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  /** P3.3:模型级上游格式绑定（undefined = Auto）。绑定到附加端点时，
   *  若该端点已有 models 白名单，自动把模型补入，避免保存校验冲突。 */
  function setProviderModelWire(
    providerIndex: number,
    model: string,
    wire: GatewayProviderProtocol | undefined
  ) {
    const next = buildConfigUpdate((config) => {
      const provider = config.Providers[providerIndex];
      if (!provider || !provider.models.includes(model)) {
        return config;
      }
      if (wire && !configuredChatWires(provider).includes(wire)) {
        return config;
      }
      const wires = { ...(provider.modelWires ?? {}) };
      if (wire) {
        wires[model] = wire;
        const endpoint = provider.endpoints?.[wire];
        if (endpoint?.models && !endpoint.models.includes(model)) {
          provider.endpoints = {
            ...(provider.endpoints ?? {}),
            [wire]: { ...endpoint, models: [...endpoint.models, model] }
          };
        }
      } else {
        delete wires[model];
      }
      provider.modelWires = Object.keys(wires).length > 0 ? wires : undefined;
      return config;
    });
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  /** 模型级决策线格式绑定（undefined = direct → sibling Auto）。 */
  function setProviderDecisionModelWire(
    providerIndex: number,
    model: string,
    wire: GatewayDecisionProtocol | undefined
  ) {
    const next = buildConfigUpdate((config) => {
      const provider = config.Providers[providerIndex];
      if (!provider || !provider.models.includes(model)) {
        return config;
      }
      const endpoint = wire ? provider.endpoints?.[wire] : undefined;
      if (wire && !isConfiguredProviderEndpoint(endpoint)) {
        return config;
      }
      const wires = { ...(provider.decisionModelWires ?? {}) };
      if (wire && endpoint) {
        wires[model] = wire;
        if (endpoint.models && !endpoint.models.includes(model)) {
          provider.endpoints = {
            ...(provider.endpoints ?? {}),
            [wire]: { ...endpoint, models: [...endpoint.models, model] }
          };
        }
      } else {
        delete wires[model];
      }
      provider.decisionModelWires = Object.keys(wires).length > 0 ? wires : undefined;
      return config;
    });
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  function setProviderEnabled(providerIndex: number, enabled: boolean) {
    const next = buildConfigUpdate((config) => {
      const provider = config.Providers[providerIndex];
      if (!provider) {
        return config;
      }
      provider.enabled = enabled;
      return config;
    });
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  function setProviderBaseUrl(providerIndex: number, baseUrl: string) {
    const currentProvider = draftConfig.Providers[providerIndex];
    const currentProtocol = toProviderProtocol(currentProvider?.type);
    const urlMode = currentProtocol && providerEndpointDescriptor(currentProtocol).supportsFullUrl
      ? currentProvider?.urlMode === "full" ? "full" : "base"
      : "base";
    if (currentProtocol) {
      const error = providerEndpointUrlError(baseUrl, currentProtocol, urlMode);
      if (error) {
        setActionError(t(error));
        return;
      }
    }
    const next = buildConfigUpdate((config) => {
      const provider = config.Providers[providerIndex];
      if (!provider) {
        return config;
      }
      const protocol = toProviderProtocol(provider.type);
      if (!protocol) {
        return config;
      }
      // GenerateContent 固定 Base；Full 模式其他协议只 trim，不归一化。
      const effectiveMode = providerEndpointDescriptor(protocol).supportsFullUrl && provider.urlMode === "full" ? "full" : "base";
      provider.api_base_url = normalizeProviderEndpointBaseUrl(baseUrl, protocol, effectiveMode);
      if (!providerEndpointDescriptor(protocol).supportsFullUrl) {
        provider.urlMode = undefined;
      }
      return config;
    });
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  /** 20261014_01:详情面板 URL 模式切换(表单 TAB 的详情页对应物)。
   *  full 落 "full" 键;base 摘键(等于默认不落库)。已保存的地址不重写
   *  —— 切到 full 后再编辑输入框即按原样落库(见 setProviderBaseUrl)。 */
  function setProviderUrlMode(providerIndex: number, urlMode: ProviderUrlMode) {
    const currentProvider = draftConfig.Providers[providerIndex];
    const protocol = toProviderProtocol(currentProvider?.type);
    if (protocol && !providerEndpointDescriptor(protocol).supportsFullUrl && urlMode === "full") {
      setActionError(t("Gemini endpoints only support Base URL mode."));
      return;
    }
    if (protocol) {
      const nextUrl = providerEndpointUrlForMode(currentProvider?.api_base_url ?? "", protocol, urlMode);
      const error = providerEndpointUrlError(nextUrl, protocol, urlMode);
      if (error) {
        setActionError(t(error));
        return;
      }
    }
    const next = buildConfigUpdate((config) => {
      const provider = config.Providers[providerIndex];
      if (!provider) {
        return config;
      }
      const providerProtocol = toProviderProtocol(provider.type);
      if (!providerProtocol) {
        return config;
      }
      if (!providerEndpointDescriptor(providerProtocol).supportsFullUrl && urlMode === "full") {
        setActionError(t("Gemini endpoints only support Base URL mode."));
        return config;
      }
      provider.api_base_url = providerEndpointUrlForMode(provider.api_base_url ?? "", providerProtocol, urlMode);
      provider.urlMode = urlMode === "full" ? "full" : undefined;
      return config;
    });
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  /** P3:详情面板附加端点表（undefined/空对象 = 摘键，回落主端点）。 */
  function setProviderEndpoints(
    providerIndex: number,
    endpoints: GatewayProviderConfig["endpoints"]
  ) {
    for (const [rawWire, endpoint] of Object.entries(endpoints ?? {})) {
      if (!endpoint || !isGatewayChatProtocol(rawWire) && rawWire !== "openai_decisions" && rawWire !== "systemone") {
        continue;
      }
      const wire = rawWire as ProviderEndpointProtocol;
      const urlMode = providerEndpointDescriptor(wire).supportsFullUrl && endpoint.urlMode === "full" ? "full" : "base";
      const error = providerEndpointUrlError(endpoint.api_base_url, wire, urlMode);
      if (error) {
        setActionError(t(error));
        return;
      }
    }
    const next = buildConfigUpdate((config) => {
      const provider = config.Providers[providerIndex];
      if (!provider) {
        return config;
      }
      const configuredEndpoints = Object.fromEntries(
        Object.entries(endpoints ?? {}).filter(([, endpoint]) => isConfiguredProviderEndpoint(endpoint))
      ) as NonNullable<GatewayProviderConfig["endpoints"]>;
      provider.endpoints = Object.keys(configuredEndpoints).length > 0
        ? configuredEndpoints
        : undefined;
      normalizeEndpoints(provider);
      // 删除/移动端点后，清理指向不存在端点的模型绑定，避免保存被后端拒绝。
      pruneInvalidModelWires(provider);
      pruneInvalidDecisionModelWires(provider);
      return config;
    });
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  /** 原子更新端点模型范围，并解除被新白名单排除的模型绑定。 */
  function setProviderEndpointModels(
    providerIndex: number,
    wire: ProviderEndpointProtocol,
    models: string[] | undefined
  ) {
    const next = buildConfigUpdate((config) => {
      const provider = config.Providers[providerIndex];
      const endpoint = provider?.endpoints?.[wire];
      if (!provider || !isConfiguredProviderEndpoint(endpoint)) {
        return config;
      }
      const descriptor = providerEndpointDescriptor(wire);
      const selected = models === undefined
        ? undefined
        : Array.from(new Set(models.map((model) => model.trim()).filter(Boolean)));
      if (descriptor.kind === "decision" && selected && selected.length === 0) {
        setActionError(t("Select at least one model for a decision endpoint."));
        return config;
      }
      if (selected && selected.some((model) => !provider.models.includes(model))) {
        setActionError(t("Endpoint models must be a subset of provider models."));
        return config;
      }
      const hasSelection = Boolean(selected && selected.length > 0);
      provider.endpoints = {
        ...(provider.endpoints ?? {}),
        [wire]: {
          ...endpoint,
          ...(hasSelection && selected ? { models: selected } : {})
        }
      };
      if (!hasSelection) {
        delete provider.endpoints[wire]!.models;
      }
      pruneInvalidModelWires(provider);
      pruneInvalidDecisionModelWires(provider);
      return config;
    });
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  /** 20261016_03:详情面板自定义请求头(落 `headers` 键,后端
   *  Provider.headers 直接消费;undefined = 摘键)。 */
  function setProviderHeaders(
    providerIndex: number,
    headers: Record<string, string> | undefined
  ) {
    const next = buildConfigUpdate((config) => {
      const provider = config.Providers[providerIndex];
      if (!provider) {
        return config;
      }
      provider.headers = headers;
      return config;
    });
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  /** 20261016_03:详情面板客户端指纹切换(表单下拉的详情页对应物)。
   *  off / preset 未选到具体预设 → 摘键(等于默认不落库);后端只拒绝未知
   *  presetId,不兼容端点由运行时按线格式跳过注入。 */
  function setProviderClientFingerprint(
    providerIndex: number,
    fingerprint: ProviderClientFingerprintOverride | undefined
  ) {
    const next = buildConfigUpdate((config) => {
      const provider = config.Providers[providerIndex];
      if (!provider) {
        return config;
      }
      provider.clientFingerprint = fingerprint;
      return config;
    });
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  /** 20260906_01 §4.9b:供应商级网络代理。`undefined` = 跟随全局默认 ——
   *  直接删键(而不是写 `{mode:"inherit"}`),与后端
   *  `ProviderProxyOverride::from_value` 把 inherit 归一为 None 一致。 */
  function setProviderProxy(providerIndex: number, proxy: ProviderProxyOverride | undefined) {
    const next = buildConfigUpdate((config) => {
      const provider = config.Providers[providerIndex];
      if (!provider) {
        return config;
      }
      if (proxy) {
        provider.proxy = proxy;
      } else {
        delete provider.proxy;
      }
      return config;
    });
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  function setProviderName(providerIndex: number, name: string) {
    const next = buildConfigUpdate((config) => {
      const provider = config.Providers[providerIndex];
      if (!provider) {
        return config;
      }
      provider.name = name.trim();
      return config;
    });
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  function setProviderIcon(providerIndex: number, icon: string) {
    const next = buildConfigUpdate((config) => {
      const provider = config.Providers[providerIndex];
      if (!provider) {
        return config;
      }
      provider.icon = icon.trim() || undefined;
      return config;
    });
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  // K6 (方案 20260905_02):凭据池策略 / pinned 账号 / 账号数组编辑,走现有
  // 配置保存链路(buildConfigUpdate + persistConfig)。
  // 2026-09-06 两模式切换(固定密钥 / 负载均衡),各模式记忆自己的启用集合:
  //   固定侧记忆 = pinnedAccountId(单启用那把),负载均衡侧记忆 =
  //   balancedEnabledAccountIds(启用 id 快照)。切换时互换记忆并恢复对侧
  //   的开关状态——同侧往返恢复原状(方案 §3.6 第二轮调整 ④)。
  function setProviderCredentialMode(providerIndex: number, mode: ProviderKeyMode) {
    const next = buildConfigUpdate((config) => applyProviderCredentialMode(config, providerIndex, mode));
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  // 2026-09-06 第四轮:固定密钥模式的开关 = 单启用 + 固定侧记忆同步,**单次**
  // 配置写入。原先 accounts 与 pinnedAccountId 分两个 setter 连续调用,
  // 而 buildConfigUpdate 基于当前渲染闭包的 draftConfig 快照,第二次写会把
  // 第一次的改动覆盖回去 → 开关"点击失效,多点几次才生效"。
  function setProviderFixedKey(providerIndex: number, accountId: string) {
    const next = buildConfigUpdate((config) => applyProviderFixedKey(config, providerIndex, accountId));
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  // 2026-09-06 第五轮:详情面板统一渲染密钥列表。打开面板时把存量 legacy
  // 单密钥迁移为列表第一行(行为不变:同值密钥进池),**单次**配置写入完成
  // 「建行 + 清空 legacy」。2026-10-11 根因修复:api_key 写**显式 null**——
  // 空串在三态里是「不动 secrets」,旧写法清不掉 `provider:{id}:api_key`,
  // 读取侧(load_app_config)注水后影子键复活,「检测可用性」被它劫持
  // (池非空但供应商级仍有密钥的存量供应商一并清理)。
  function migrateProviderLegacyKey(providerIndex: number) {
    const next = buildConfigUpdate((config) => applyProviderLegacyKeyMigration(config, providerIndex));
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  function setProviderAccounts(providerIndex: number, accounts: ProviderCredentialConfig[]) {
    const next = buildConfigUpdate((config) => applyProviderAccounts(config, providerIndex, accounts));
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  /** 侧栏供应商拖拽排序(2026-09-13):整体数组替换,随现有配置链路落库。 */
  function reorderProviders(next: GatewayProviderConfig[]) {
    const updated = buildConfigUpdate((config) => {
      config.Providers = next;
      return config;
    });
    setConfigDraft(updated);
    void persistConfig(updated, setActionError);
  }

  function addModel(providerIndex: number, name: string, fields: { apiFormat?: GatewayProviderProtocol; contextWindow?: number; decisionApiFormat?: GatewayDecisionProtocol; inputTypes?: ProviderModelInputType[]; maxOutputTokens?: number; price?: ProviderModelPrice } & ProviderModelMetadataPatch) {
    const next = buildConfigUpdate((config) => {
      const provider = config.Providers[providerIndex];
      const trimmed = name.trim();
      if (!provider || !trimmed) {
        return config;
      }
      const models = mergeProviderModelLists([...provider.models, trimmed]);
      provider.models = models;
      if (fields.apiFormat && configuredChatWires(provider).includes(fields.apiFormat)) {
        const wires = { ...(provider.modelWires ?? {}), [trimmed]: fields.apiFormat };
        provider.modelWires = wires;
        const endpoint = provider.endpoints?.[fields.apiFormat];
        if (endpoint?.models && !endpoint.models.includes(trimmed)) {
          provider.endpoints = {
            ...(provider.endpoints ?? {}),
            [fields.apiFormat]: { ...endpoint, models: [...endpoint.models, trimmed] }
          };
        }
      }
      if (fields.decisionApiFormat) {
        const endpoint = provider.endpoints?.[fields.decisionApiFormat];
        if (isConfiguredProviderEndpoint(endpoint)) {
          provider.decisionModelWires = {
            ...(provider.decisionModelWires ?? {}),
            [trimmed]: fields.decisionApiFormat
          };
          if (endpoint.models && !endpoint.models.includes(trimmed)) {
            provider.endpoints = {
              ...(provider.endpoints ?? {}),
              [fields.decisionApiFormat]: { ...endpoint, models: [...endpoint.models, trimmed] }
            };
          }
        }
      }
      if (fields.contextWindow !== undefined) {
        const windows = { ...(provider.modelContextWindow ?? {}) };
        windows[trimmed] = fields.contextWindow;
        provider.modelContextWindow = modelContextWindowForModels(windows, models);
      }
      // 20261126_01 §7.1:表单价格作为新模型价格(全空 = 不落键)。
      if (fields.price !== undefined) {
        const prices = { ...(provider.modelPrices ?? {}), [trimmed]: fields.price };
        provider.modelPrices = modelPricesForModels(prices, models);
      }
      if (fields.maxOutputTokens !== undefined) {
        const limits = { ...(provider.modelMaxOutputTokens ?? {}) };
        limits[trimmed] = fields.maxOutputTokens;
        provider.modelMaxOutputTokens = modelMaxOutputTokensForModels(limits, models);
      }
      const inputTypes = normalizeModelInputTypes(fields.inputTypes);
      if (inputTypes) {
        provider.modelInputTypes = modelInputTypesForModels(
          { ...(provider.modelInputTypes ?? {}), [trimmed]: inputTypes },
          models
        );
      }
      if ("outputTypes" in fields || "capabilities" in fields) {
        const metadata = { ...(provider.modelMetadata ?? {}) };
        const nextMetadata = applyProviderModelMetadataPatch(metadata[trimmed], {
          ...("outputTypes" in fields ? { outputTypes: fields.outputTypes } : {}),
          ...("capabilities" in fields ? { capabilities: fields.capabilities } : {}),
        });
        if (nextMetadata) {
          metadata[trimmed] = nextMetadata;
        } else {
          delete metadata[trimmed];
        }
        provider.modelMetadata = modelMetadataForModels(metadata, models);
      }
      return config;
    });
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  // 20261017_01:批量添加(获取模型面板多选)。单次 buildConfigUpdate +
  // 单次 persist(循环 addModel 会写 N 次库);已存在的模型跳过,不覆盖
  // 既有元数据;元数据值作为批量默认值。全部已存在 = 无操作不落库。
  function addModels(providerIndex: number, names: string[], fields: { apiFormat?: GatewayProviderProtocol; contextWindow?: number; decisionApiFormat?: GatewayDecisionProtocol; inputTypes?: ProviderModelInputType[]; maxOutputTokens?: number; price?: ProviderModelPrice } & ProviderModelMetadataPatch) {
    let changed = false;
    const next = buildConfigUpdate((config) => {
      const provider = config.Providers[providerIndex];
      if (!provider) {
        return config;
      }
      const fresh = names
        .map((name) => name.trim())
        .filter((name) => name && !provider.models.includes(name));
      if (fresh.length === 0) {
        return config;
      }
      changed = true;
      const models = mergeProviderModelLists([...provider.models, ...fresh]);
      provider.models = models;
      if (fields.apiFormat && configuredChatWires(provider).includes(fields.apiFormat)) {
        const wires = { ...(provider.modelWires ?? {}) };
        for (const name of fresh) {
          wires[name] = fields.apiFormat;
        }
        provider.modelWires = wires;
        const endpoint = provider.endpoints?.[fields.apiFormat];
        if (endpoint?.models) {
          provider.endpoints = {
            ...(provider.endpoints ?? {}),
            [fields.apiFormat]: {
              ...endpoint,
              models: Array.from(new Set([...endpoint.models, ...fresh]))
            }
          };
        }
      }
      if (fields.decisionApiFormat) {
        const endpoint = provider.endpoints?.[fields.decisionApiFormat];
        if (isConfiguredProviderEndpoint(endpoint)) {
          const wires = { ...(provider.decisionModelWires ?? {}) };
          for (const name of fresh) {
            wires[name] = fields.decisionApiFormat;
          }
          provider.decisionModelWires = wires;
          if (endpoint.models) {
            provider.endpoints = {
              ...(provider.endpoints ?? {}),
              [fields.decisionApiFormat]: {
                ...endpoint,
                models: Array.from(new Set([...endpoint.models, ...fresh]))
              }
            };
          }
        }
      }
      if (fields.contextWindow !== undefined) {
        const windows = { ...(provider.modelContextWindow ?? {}) };
        for (const name of fresh) {
          windows[name] = fields.contextWindow;
        }
        provider.modelContextWindow = modelContextWindowForModels(windows, models);
      }
      if (fields.maxOutputTokens !== undefined) {
        const limits = { ...(provider.modelMaxOutputTokens ?? {}) };
        for (const name of fresh) {
          limits[name] = fields.maxOutputTokens;
        }
        provider.modelMaxOutputTokens = modelMaxOutputTokensForModels(limits, models);
      }
      // 20261126_01 §7.1:批量添加把表单价格应用到全部选中模型;全空则
      // 什么都不写(避免把误填价格盖到几十个模型上)。
      if (fields.price !== undefined) {
        const prices = { ...(provider.modelPrices ?? {}) };
        for (const name of fresh) {
          prices[name] = fields.price;
        }
        provider.modelPrices = modelPricesForModels(prices, models);
      }
      const inputTypes = normalizeModelInputTypes(fields.inputTypes);
      if (inputTypes) {
        const map = { ...(provider.modelInputTypes ?? {}) };
        for (const name of fresh) {
          map[name] = inputTypes;
        }
        provider.modelInputTypes = modelInputTypesForModels(map, models);
      }
      if ("outputTypes" in fields || "capabilities" in fields) {
        const metadata = { ...(provider.modelMetadata ?? {}) };
        for (const name of fresh) {
          const nextMetadata = applyProviderModelMetadataPatch(metadata[name], {
            ...("outputTypes" in fields ? { outputTypes: fields.outputTypes } : {}),
            ...("capabilities" in fields ? { capabilities: fields.capabilities } : {}),
          });
          if (nextMetadata) {
            metadata[name] = nextMetadata;
          } else {
            delete metadata[name];
          }
        }
        provider.modelMetadata = modelMetadataForModels(metadata, models);
      }
      return config;
    });
    if (!changed) {
      return;
    }
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  function removeModel(providerIndex: number, model: string) {
    const next = buildConfigUpdate((config) => {
      const provider = config.Providers[providerIndex];
      if (!provider) {
        return config;
      }
      provider.models = provider.models.filter((item) => item !== model);
      const models = mergeProviderModelLists(provider.models);
      if (provider.modelContextWindow) {
        provider.modelContextWindow = modelContextWindowForModels(provider.modelContextWindow, models);
      }
      if (provider.modelDescriptions) {
        provider.modelDescriptions = modelDescriptionsForModels(provider.modelDescriptions, models);
      }
      if (provider.modelDisplayNames) {
        provider.modelDisplayNames = modelDisplayNamesForModels(provider.modelDisplayNames, models);
      }
      if (provider.modelInputTypes) {
        provider.modelInputTypes = modelInputTypesForModels(provider.modelInputTypes, models);
      }
      if (provider.modelMaxOutputTokens) {
        provider.modelMaxOutputTokens = modelMaxOutputTokensForModels(provider.modelMaxOutputTokens, models);
      }
      if (provider.modelMetadata) {
        provider.modelMetadata = modelMetadataForModels(provider.modelMetadata, models);
      }
      if (provider.modelPrices) {
        provider.modelPrices = modelPricesForModels(provider.modelPrices, models);
      }
      if (provider.modelWires) {
        const wires = { ...provider.modelWires };
        delete wires[model];
        provider.modelWires = Object.keys(wires).length > 0 ? wires : undefined;
      }
      if (provider.decisionModelWires) {
        const wires = { ...provider.decisionModelWires };
        delete wires[model];
        provider.decisionModelWires = Object.keys(wires).length > 0 ? wires : undefined;
      }
      if (provider.endpoints) {
        for (const [wire, endpoint] of Object.entries(provider.endpoints)) {
          if (!endpoint?.models) {
            continue;
          }
          const models = endpoint.models.filter((item) => item !== model);
          if (models.length > 0) {
            endpoint.models = models;
          } else if (wire === "openai_decisions" || wire === "systemone") {
            // 决策端点不允许空白名单；最后一个模型被删时移除端点，避免落成“全部模型”。
            delete provider.endpoints[wire as ProviderEndpointProtocol];
          } else {
            delete endpoint.models;
          }
        }
        if (Object.keys(provider.endpoints).length === 0) {
          provider.endpoints = undefined;
        }
      }
      return config;
    });
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  async function confirmProviderDelete() {
    if (providerDeleteIndex === undefined) {
      return;
    }
    const index = providerDeleteIndex;
    if (await removeProvider(index)) {
      setProviderDeleteIndex(undefined);
    }
  }

  return {
    providerDeleteIndex,
    setProviderDeleteIndex,
    providerCreatedIndex,
    setProviderCreatedIndex,
    addProvider,
    checkProviderConnectivity,
    removeProvider,
    reorderProviders,
    updateProviderModelDescription,
    updateModel,
    setProviderEnabled,
    setProviderBaseUrl,
    setProviderUrlMode,
    setProviderEndpoints,
    setProviderEndpointModels,
    setProviderDefaultEndpoint,
    setProviderModelWire,
    setProviderDecisionModelWire,
    setProviderClientFingerprint,
    setProviderHeaders,
    setProviderProxy,
    setProviderName,
    setProviderIcon,
    setProviderCredentialMode,
    setProviderFixedKey,
    migrateProviderLegacyKey,
    setProviderAccounts,
    addModel,
    addModels,
    removeModel,
    confirmProviderDelete
  };
}