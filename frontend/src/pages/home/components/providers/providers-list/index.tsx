import { useEffect, useMemo, useState } from "react";
import { motion, Reorder } from "motion/react";
import { CircleAlert, Layers3, Plus, Search, Server, Trash2, X } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Dialog, DialogBody, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import type { GatewayDecisionProtocol, GatewayProviderConfig, ProviderModelInputType, ProviderModelMetadata, ProviderModelPrice } from "@/contracts/app";
import {
  GatewayProviderProtocol, ModelGroupConfig,
  ProviderConnectivityCheckReport, ProviderCredentialConfig, ProviderKeyMode,
  ProviderClientFingerprintOverride, ProviderProxyOverride, ProviderUrlMode, ProxyPreset,
  ProxyUpstreamConfig, globalProxySummary, type ProviderPricingTarget,
  providerMatchesQuery, providerModelInputTypes, providerProxyOverride, providerProxySummary,
  configuredProviderChatWires, decisionWireOrder, isConfiguredProviderEndpoint, resolvedProxyIconMode, useAppText,
} from "../../../shared/index";
import { ProviderDetailPanel } from "../provider-detail-panel";
import { ModelFormDialog, createDefaultModelFields, type ModelFormFields } from "../provider-model-form";
import type { ModelCheckRecord } from "../provider-connectivity";
import { ModelGroupPanel } from "../model-group-panel";
import {
  ModelGroupListRow, ProviderListRow,
  type ModelGroupDraftView,
} from "./rows";

export { providerListRowEqual } from "./rows";
export type { ModelGroupDraftView } from "./rows";

// 20261107_01 W5-6:侧栏行与比较函数移入 `rows.tsx`,本文件只保留视图骨架。
// 20261129_02:供应商/聚合模型改为页面顶部 Tab 分区;新增即落库(默认名
// 「新增供应商N」/「新增聚合模型N」),草稿态与临时行整体删除。

type ProvidersTab = "providers" | "groups";

// Reorder 以 value 的严格相等匹配条目;配置保存会克隆对象,因此排序身份
// 必须使用稳定 key,不能沿用 provider/group 引用。
const providerReorderKey = (provider: GatewayProviderConfig) => provider.id || provider.name;

function reorderItemsByKey<T>(items: T[], keys: string[], keyOf: (item: T) => string): T[] {
  const byKey = new Map(items.map((item) => [keyOf(item), item]));
  return keys.flatMap((key) => {
    const item = byKey.get(key);
    return item === undefined ? [] : [item];
  });
}

export function ProvidersView({
  addModel, addModels, addModelGroup, addProvider, checkProviderConnectivity, notify,
  providers, providerCreatedIndex, setProviderCreatedIndex,
  pricingTarget, onPricingTargetConsumed,
  removeModel, removeProvider, onReorderProviders, onReorderModelGroups,
  setProviderBaseUrl,
  setProviderCredentialMode,
  setProviderClientFingerprint,
  setProviderHeaders,
  setProviderUrlMode,
  setProviderEndpoints,
  setProviderEndpointModels,
  setProviderDefaultEndpoint,
  setProviderEnabled, setProviderFixedKey, migrateProviderLegacyKey, setProviderAccounts,
  setProviderProxy, setProviderName, updateModel,
  onOpenProxySettings, proxyPresets, proxyUpstream, usdCnyRate,
  modelGroups, modelGroupDraft, modelGroupError,
  openEditModelGroup, updateModelGroupDraft, updateModelGroupTarget, addModelGroupTarget,
  addModelGroupTargetsForModelName, removeModelGroupTarget, reorderModelGroupTargets,
  setModelGroupEnabled, removeModelGroup
}: {
  addModel: (providerIndex: number, name: string, fields: ModelFormFields) => void;
  /** 20261017_01:批量添加(获取模型面板多选),单次落库。 */
  addModels: (providerIndex: number, names: string[], fields: ModelFormFields) => void;
  /** 20261129_02:点击添加即创建并落库空目标聚合组,成功后自动打开编辑。 */
  addModelGroup: () => Promise<boolean>;
  /** 20261129_02:点击添加即创建并落库供应商(默认名 + 唯一 id + 占位 URL)。 */
  addProvider: () => Promise<boolean>;
  checkProviderConnectivity: (providerIndex: number, models?: string[]) => Promise<ProviderConnectivityCheckReport>;
  notify: (message: string) => void;
  providers: Array<{ provider: GatewayProviderConfig; index: number }>;
  providerCreatedIndex?: number;
  pricingTarget?: ProviderPricingTarget;
  onPricingTargetConsumed?: () => void;
  removeModel: (providerIndex: number, model: string) => void;
  removeProvider: (index: number) => void;
  /** 侧栏供应商拖拽排序(2026-09-13):拖完一次性提交整序。 */
  onReorderProviders: (next: GatewayProviderConfig[]) => void;
  setProviderBaseUrl: (providerIndex: number, baseUrl: string) => void;
  /** 20261014_01:URL 模式切换(full 落键,base 摘键)。 */
  setProviderUrlMode: (providerIndex: number, urlMode: ProviderUrlMode) => void;
  setProviderEndpoints: (
    providerIndex: number,
    endpoints: GatewayProviderConfig["endpoints"]
  ) => void;
  setProviderEndpointModels: (
    providerIndex: number,
    wire: import("@/contracts/app").ProviderEndpointProtocol,
    models: string[] | undefined
  ) => void;
  setProviderDefaultEndpoint: (
    providerIndex: number,
    wire: GatewayProviderProtocol
  ) => void;
  /** 20261016_03:客户端指纹切换(undefined = 关闭,删掉键)。 */
  setProviderClientFingerprint: (
    providerIndex: number,
    fingerprint: ProviderClientFingerprintOverride | undefined
  ) => void;
  /** 20261016_03:自定义请求头(undefined = 摘键)。 */
  setProviderHeaders: (providerIndex: number, headers: Record<string, string> | undefined) => void;
  setProviderCreatedIndex: (index: number | undefined) => void;
  setProviderCredentialMode: (providerIndex: number, mode: ProviderKeyMode) => void;
  setProviderEnabled: (providerIndex: number, enabled: boolean) => void;
  setProviderFixedKey: (providerIndex: number, accountId: string) => void;
  migrateProviderLegacyKey: (providerIndex: number) => void;
  setProviderAccounts: (providerIndex: number, accounts: ProviderCredentialConfig[]) => void;
  setProviderName: (providerIndex: number, name: string) => void;
  /** 20260906_01 §4.9b:供应商级网络代理(undefined = 跟随全局默认)。 */
  setProviderProxy: (providerIndex: number, proxy: ProviderProxyOverride | undefined) => void;
  /** 20260906_01 验收 #5:预设列表为空时跳转设置页代理分区。 */
  onOpenProxySettings: () => void;
  proxyPresets: ProxyPreset[];
  /** 全局汇率(模型弹窗币种切换换算;20261126_01)。 */
  usdCnyRate: number;
  proxyUpstream: ProxyUpstreamConfig;
  updateModel: (providerIndex: number, model: string, patch: ModelFormFields & { name?: string }) => void;
  // ---- 聚合模型(20260905_04 M6)----
  modelGroups: ModelGroupConfig[];
  modelGroupDraft: ModelGroupDraftView;
  modelGroupError: string;
  openEditModelGroup: (groupId: string) => void;
  updateModelGroupDraft: (patch: Partial<ModelGroupConfig>) => void;
  updateModelGroupTarget: (index: number, patch: Partial<ModelGroupConfig["targets"][number]>) => void;
  addModelGroupTarget: (providerId: string, model: string) => void;
  addModelGroupTargetsForModelName: (pairs: Array<{ model: string; providerId: string }>) => void;
  removeModelGroupTarget: (index: number) => void;
  /** 目标行拖拽排序(2026-09-26):整序替换,顺序即优先级。 */
  reorderModelGroupTargets: (next: ModelGroupConfig["targets"]) => void;
  setModelGroupEnabled: (groupId: string, enabled: boolean) => void;
  /** 侧栏聚合模型拖拽排序(2026-09-13):拖完一次性提交整序。 */
  onReorderModelGroups: (next: ModelGroupConfig[]) => void;
  removeModelGroup: (groupId: string) => Promise<boolean>;
}) {
  const t = useAppText();
  const [activeTab, setActiveTab] = useState<ProvidersTab>("providers");
  const [query, setQuery] = useState("");
  // 供应商选中按 index(列表重排后保持同一供应商);聚合模型的选中态由
  // hook 的 editId(当前打开的组)直接表达,不再维护第二份 selection。
  const [selectedProvider, setSelectedProvider] = useState<number>();
  const [addModelOpen, setAddModelOpen] = useState(false);
  const [groupDeleteId, setGroupDeleteId] = useState<string>();
  // 20261201:人工检测结果按供应商(+模型)记在内存,供模型行「可用/不可用」
  // 徽标使用;切换供应商/标签页不丢,重开应用清零(检测是即时动作)。
  const [checkRecords, setCheckRecords] = useState<Record<string, Record<string, ModelCheckRecord>>>({});
  const normalizedQuery = query.trim().toLowerCase();
  // 侧栏拖拽排序(2026-09-13,API 密钥条目同款机制):拖拽期间只在本地
  // 顺序态实时重排(配置零写入),pointerup 一次性提交;搜索过滤时隐藏
  // 手柄(过滤视图内拖拽的落位映射有歧义,不做)。
  const [providerOrder, setProviderOrder] = useState<GatewayProviderConfig[]>();
  const [draggingProvider, setDraggingProvider] = useState<GatewayProviderConfig>();
  const [groupOrder, setGroupOrder] = useState<ModelGroupConfig[]>();
  const [draggingGroup, setDraggingGroup] = useState<ModelGroupConfig>();
  const queryActive = normalizedQuery !== "";
  const providerItems = useMemo(() => providers.map(({ provider }) => provider), [providers]);
  const providerList = providerOrder ?? providerItems;
  const groupList = groupOrder ?? modelGroups;
  const providerReorderValues = useMemo(() => providerList.map(providerReorderKey), [providerList]);
  const groupReorderValues = useMemo(() => groupList.map((group) => group.id), [groupList]);
  // 拖拽期间行仍按原始 index 高亮/选中(视觉重排不改 index,避免选中态跳动)。
  const providerIndexById = useMemo(() => {
    const map = new Map<GatewayProviderConfig, number>();
    providerItems.forEach((provider, index) => {
      if (!map.has(provider)) {
        map.set(provider, index);
      }
    });
    return map;
  }, [providerItems]);
  const visibleProviders = useMemo(
    () => providerList
      .map((provider) => ({ provider, index: providerIndexById.get(provider) ?? -1 }))
      .filter(({ provider, index }) => index >= 0 && providerMatchesQuery(provider, normalizedQuery)),
    [normalizedQuery, providerIndexById, providerList]
  );
  const visibleGroups = useMemo(
    () =>
      groupList.filter(
        (group) =>
          !normalizedQuery ||
          group.name.toLowerCase().includes(normalizedQuery) ||
          group.targets.some((target) => target.model.toLowerCase().includes(normalizedQuery))
      ),
    [groupList, normalizedQuery]
  );

  function commitProviderOrder(next: GatewayProviderConfig[]) {
    const changed = next.length !== providerItems.length
      || next.some((provider, position) => provider !== providerItems[position]);
    if (!changed) {
      return;
    }
    // 选中是 index 基:重排后把选中指向同一供应商的新位置。
    if (selectedProvider !== undefined) {
      const current = providers[selectedProvider]?.provider;
      const newIndex = next.indexOf(current);
      if (current && newIndex >= 0 && newIndex !== selectedProvider) {
        setSelectedProvider(newIndex);
      }
    }
    onReorderProviders(next);
  }

  function commitGroupOrder(next: ModelGroupConfig[]) {
    const changed = next.length !== modelGroups.length
      || next.some((group, position) => group !== modelGroups[position]);
    if (changed) {
      onReorderModelGroups(next);
    }
  }

  // 拖拽结束提交(motion 拖拽由内部指针驱动):window pointerup/cancel 收口,
  // 本地顺序与配置顺序不同才写一次;拖回原位不产生写入。
  useEffect(() => {
    if (!draggingProvider && !draggingGroup) {
      return;
    }
    const commit = () => {
      if (providerOrder) {
        commitProviderOrder(providerOrder);
      }
      if (groupOrder) {
        commitGroupOrder(groupOrder);
      }
      setProviderOrder(undefined);
      setDraggingProvider(undefined);
      setGroupOrder(undefined);
      setDraggingGroup(undefined);
    };
    window.addEventListener("pointerup", commit);
    window.addEventListener("pointercancel", commit);
    return () => {
      window.removeEventListener("pointerup", commit);
      window.removeEventListener("pointercancel", commit);
    };
    // 依赖随每次实时重排变化:重挂监听保证闭包拿到最新顺序(对齐 API 密钥列表)。
  }, [draggingProvider, draggingGroup, providerOrder, groupOrder]);
  // 列表变化后清掉失效选中(删除/过滤);列表非空且未选中时自动选第一个。
  useEffect(() => {
    setSelectedProvider((current) => {
      if (providers.length === 0) {
        return undefined;
      }
      return current === undefined || !providers[current] ? 0 : current;
    });
  }, [providers]);

  // 新增供应商保存成功后选中新条目。
  useEffect(() => {
    if (providerCreatedIndex === undefined) {
      return;
    }
    setSelectedProvider(providerCreatedIndex);
    setProviderCreatedIndex(undefined);
  }, [providerCreatedIndex, setProviderCreatedIndex]);

  const selected = selectedProvider !== undefined ? providers[selectedProvider] : undefined;
  const groupDeleteItem = modelGroups.find((group) => group.id === groupDeleteId);
  const configuredWires = useMemo(
    () => configuredProviderChatWires(selected?.provider),
    [selected?.provider]
  );
  const configuredDecisionWires = useMemo(
    () => decisionWireOrder.filter((wire) => isConfiguredProviderEndpoint(selected?.provider.endpoints?.[wire])),
    [selected?.provider]
  );

  const [editTarget, setEditTarget] = useState<{
    apiFormat?: GatewayProviderProtocol;
    contextWindow?: number;
    decisionApiFormat?: GatewayDecisionProtocol;
    inputTypes: ProviderModelInputType[];
    maxOutputTokens?: number;
    metadata?: ProviderModelMetadata;
    model: string;
    price?: ProviderModelPrice;
    providerIndex: number;
  }>();

  function openEditModel(provider: GatewayProviderConfig, providerIndex: number, model: string) {
    setEditTarget({
      apiFormat: provider.modelWires?.[model],
      contextWindow: provider.modelContextWindow?.[model],
      decisionApiFormat: provider.decisionModelWires?.[model],
      inputTypes: providerModelInputTypes(provider, model),
      maxOutputTokens: provider.modelMaxOutputTokens?.[model],
      metadata: provider.modelMetadata?.[model],
      model,
      price: provider.modelPrices?.[model],
      providerIndex
    });
  }

  // 从调用日志「去定价」跳入:选中对应供应商并直接打开模型价格弹窗。
  useEffect(() => {
    if (!pricingTarget) {
      return;
    }
    const providerIndex = providers.findIndex(({ provider }) =>
      (pricingTarget.providerId ? provider.id === pricingTarget.providerId : false) ||
      (pricingTarget.providerName ? provider.name === pricingTarget.providerName : false)
    );
    if (providerIndex >= 0) {
      const provider = providers[providerIndex].provider;
      const model = provider.models.find((name) =>
        name === pricingTarget.model || name.endsWith(`/${pricingTarget.model}`)
      );
      setSelectedProvider(providerIndex);
      setActiveTab("providers");
      setQuery("");
      if (model) {
        openEditModel(provider, providerIndex, model);
      }
    }
    onPricingTargetConsumed?.();
  }, [pricingTarget, providers, onPricingTargetConsumed]);

  function closeEditModel() {
    setEditTarget(undefined);
  }

  function saveEditModel(name: string, fields: ModelFormFields) {
    if (!editTarget) {
      return;
    }
    updateModel(editTarget.providerIndex, editTarget.model, { name, ...fields });
    closeEditModel();
  }

  function openAddModel() {
    setAddModelOpen(true);
  }

  function saveAddModel(name: string, fields: ModelFormFields) {
    if (selectedProvider === undefined) {
      return;
    }
    addModel(selectedProvider, name, fields);
    notify(`${t("Added")} ${name}`);
    setAddModelOpen(false);
  }

  // 20261201:「获取模型」多选直接入库(addModels 单次落库),元数据用默认值,
  // 用户后续在「编辑模型」里补充;已存在的模型由弹窗禁选、hook 再兜底跳过。
  function saveFetchedModels(names: string[]) {
    if (selectedProvider === undefined) {
      return;
    }
    addModels(selectedProvider, names, createDefaultModelFields());
    notify(`${t("Added")} ${names.length}`);
  }

  async function confirmGroupDelete() {
    if (!groupDeleteId) {
      return;
    }
    if (await removeModelGroup(groupDeleteId)) {
      notify(t("Model group deleted"));
    }
    setGroupDeleteId(undefined);
  }

  /** 页面顶部 Tab:切换时清空搜索(两个列表的过滤语义不同),并确保
   *  聚合模型页有可编辑的组时自动打开第一个。 */
  function selectTab(next: ProvidersTab) {
    if (next === activeTab) {
      return;
    }
    setActiveTab(next);
    setQuery("");
    if (next === "groups" && !modelGroupDraft.draft && modelGroups.length > 0) {
      openEditModelGroup(modelGroups[0].id);
    }
  }

  async function handleAdd() {
    setQuery("");
    if (activeTab === "providers") {
      await addProvider();
    } else {
      await addModelGroup();
    }
  }

  const addLabel = activeTab === "providers" ? t("Add provider") : t("Add model group");
  const searchLabel = activeTab === "providers" ? t("Search providers and models") : t("Search model groups");

  const tabButtonClass = (active: boolean) => cn(
    "relative flex h-10 items-center gap-1.5 border-b-2 px-3 text-body font-medium outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring/30",
    active ? "border-primary text-foreground" : "border-transparent text-muted-foreground hover:text-foreground"
  );
  const tabCountClass = (active: boolean) => cn(
    "rounded-full px-1.5 py-0 text-caption tabular-nums",
    active ? "bg-primary/10 text-primary" : "bg-muted text-muted-foreground"
  );

  return (
    <div className="flex h-full min-h-0 min-w-0 flex-col">
      {/* 20261104_01:恢复卡片壳 —— 此前为「透出背景」整页摊在页面底色上
          (无边框、无卡片底色),现在 master-detail 回到有边框的卡片容器里;
          左右两栏之间仍用 1px 分隔线分区。 */}
      <motion.div
        animate={{ opacity: 1 }}
        className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-lg border border-border bg-card text-card-foreground shadow-card"
        data-module="providers-card"
        initial={{ opacity: 0 }}
        transition={{ duration: 0.15 }}
      >
        <div
          aria-label={t("Model management sections")}
          className="flex h-10 shrink-0 items-stretch gap-1 border-b border-border/60 px-2"
          role="tablist"
        >
          {(["providers", "groups"] as const).map((tab) => {
            const active = activeTab === tab;
            const count = tab === "providers" ? providers.length : modelGroups.length;
            return (
              <button
                aria-controls="providers-tabpanel"
                aria-selected={active}
                className={tabButtonClass(active)}
                id={`providers-tab-${tab}`}
                key={tab}
                onClick={() => selectTab(tab)}
                role="tab"
                type="button"
              >
                {tab === "providers" ? t("Providers") : t("Model groups")}
                <span className={tabCountClass(active)}>{count}</span>
              </button>
            );
          })}
        </div>
        <div
          aria-labelledby={`providers-tab-${activeTab}`}
          className="flex min-h-0 min-w-0 flex-1"
          id="providers-tabpanel"
          role="tabpanel"
        >
        <div className="flex w-[320px] min-w-0 shrink-0 flex-col border-r border-border/60">
          <div className="flex h-12 shrink-0 items-center gap-2 border-b border-border/60 px-3">
            <div className="relative min-w-0 flex-1">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 z-[1] h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input
                aria-label={searchLabel}
                className="pl-8"
                onChange={(event) => setQuery(event.target.value)}
                placeholder={searchLabel}
                value={query}
              />
            </div>
            <Button
              aria-label={addLabel}
              className="h-8 w-8 shrink-0 p-0"
              onClick={() => void handleAdd()}
              title={addLabel}
              type="button"
            >
              <Plus className="h-4 w-4" />
            </Button>
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto p-2">
            {activeTab === "providers" ? (
              <>
                {providers.length === 0 ? (
                  <div className="rounded-lg border border-dashed border-border bg-muted/30 px-3 py-10 text-center">
                    <Server className="mx-auto mb-2 h-7 w-7 text-muted-foreground/40" />
                    <div className="text-body text-muted-foreground">{t("No providers configured")}</div>
                    <div className="mt-1 text-caption text-muted-foreground/60">{t("Click Add to create one")}</div>
                  </div>
                ) : null}
                {providers.length > 0 && visibleProviders.length === 0 ? (
                  <div className="rounded-lg border border-dashed border-border bg-muted/30 px-3 py-10 text-center text-body text-muted-foreground">{t("No matching providers and models")}</div>
                ) : null}
                {visibleProviders.length > 0 ? (
                  <Reorder.Group
                    axis="y"
                    as="div"
                    className="space-y-0.5"
                    onReorder={(keys) => setProviderOrder(reorderItemsByKey(providerItems, keys, providerReorderKey))}
                    values={providerReorderValues}
                  >
                    {visibleProviders.map(({ provider, index }) => {
                      // 生效覆盖:预设已被删时归一为 undefined(= 跟随全局默认),
                      // 与后端 ProviderProxyOverride::from_value 同口径。
                      const override = providerProxyOverride(provider, proxyPresets);
                      // 2026-09-13:跟随全局默认也显示图标 —— 解析默认策略的出口形态
                      // (预设缺失按直连);摘要文案同步展开默认策略,用户不用猜。
                      const summary = providerProxySummary(override, proxyPresets, t);
                      return (
                        <ProviderListRow
                          dragging={draggingProvider === provider}
                          index={index}
                          key={provider.id || provider.name || `provider-${index}`}
                          modelCount={provider.models?.length ?? 0}
                          provider={provider}
                          proxyLabel={
                            override
                              ? summary
                              : `${summary} · ${globalProxySummary(proxyUpstream, proxyPresets, t)}`
                          }
                          proxyOverride={resolvedProxyIconMode(override, proxyUpstream, proxyPresets)}
                          reorderValue={providerReorderKey(provider)}
                          selected={selectedProvider === index}
                          showDragHandle={!queryActive}
                          onDragStart={() => setDraggingProvider(provider)}
                          onSelect={(selectedIndex) => {
                            setSelectedProvider(selectedIndex);
                          }}
                        />
                      );
                    })}
                  </Reorder.Group>
                ) : null}
              </>
            ) : (
              <>
                {modelGroups.length === 0 ? (
                  <div className="rounded-lg border border-dashed border-border bg-muted/30 px-3 py-6 text-center">
                    <Layers3 className="mx-auto mb-2 h-6 w-6 text-muted-foreground/40" />
                    <div className="text-body text-muted-foreground">{t("No model groups configured")}</div>
                    <div className="mt-1 text-caption text-muted-foreground/60">
                      {t("Combine models from multiple providers behind one callable name.")}
                    </div>
                    <Button className="mt-3" onClick={() => void addModelGroup()} size="sm" type="button" variant="ghost">
                      <Plus className="h-3.5 w-3.5" />
                      {t("Add model group")}
                    </Button>
                  </div>
                ) : null}
                {modelGroups.length > 0 && visibleGroups.length === 0 ? (
                  <div className="px-2 py-2 text-caption text-muted-foreground/70">{t("No matching model groups")}</div>
                ) : null}
                <Reorder.Group
                  axis="y"
                  as="div"
                  className="space-y-0.5"
                  onReorder={(keys) => setGroupOrder(reorderItemsByKey(modelGroups, keys, (group) => group.id))}
                  values={groupReorderValues}
                >
                  {visibleGroups.map((group) => (
                    <ModelGroupListRow
                      dragging={draggingGroup === group}
                      group={group}
                      key={group.id}
                      reorderValue={group.id}
                      selected={modelGroupDraft.editId === group.id}
                      showDragHandle={!queryActive}
                      onDragStart={() => setDraggingGroup(group)}
                      onSelect={() => {
                        openEditModelGroup(group.id);
                      }}
                      onToggleEnabled={(enabled) => setModelGroupEnabled(group.id, enabled)}
                    />
                  ))}
                </Reorder.Group>
              </>
            )}
          </div>
        </div>

        <div className="min-w-0 flex-1">
          {activeTab === "providers" ? (
            selected ? (
              <ProviderDetailPanel
                addFetchedModels={saveFetchedModels}
                addModel={openAddModel}
                checkProviderConnectivity={checkProviderConnectivity}
                checkRecords={checkRecords[selected.provider.id || selected.provider.name]}
                index={selected.index}
                notify={notify}
                onEditModel={openEditModel}
                onRecordCheckResults={(records) => {
                  const key = selected.provider.id || selected.provider.name;
                  setCheckRecords((current) => ({
                    ...current,
                    [key]: { ...current[key], ...records }
                  }));
                }}
                onOpenProxySettings={onOpenProxySettings}
                provider={selected.provider}
                providers={providers}
                removeModel={removeModel}
                removeProvider={removeProvider}
                setProviderBaseUrl={setProviderBaseUrl}
                setProviderUrlMode={setProviderUrlMode}
                setProviderEndpoints={setProviderEndpoints}
                setProviderEndpointModels={setProviderEndpointModels}
                setProviderDefaultEndpoint={setProviderDefaultEndpoint}
                setProviderClientFingerprint={setProviderClientFingerprint}
                setProviderHeaders={setProviderHeaders}
                setProviderCredentialMode={setProviderCredentialMode}
                setProviderEnabled={setProviderEnabled}
                setProviderName={setProviderName}
                setProviderFixedKey={setProviderFixedKey}
                migrateProviderLegacyKey={migrateProviderLegacyKey}
                setProviderProxy={setProviderProxy}
                setProviderAccounts={setProviderAccounts}
                proxyPresets={proxyPresets}
              />
            ) : (
              <div className="flex h-full min-h-0 flex-col items-center justify-center gap-2 px-6 text-center">
                <Server className="h-8 w-8 text-muted-foreground/40" />
                <div className="text-body text-muted-foreground">{t("Select a provider to view details")}</div>
              </div>
            )
          ) : modelGroupDraft.draft ? (
            <ModelGroupPanel
              draft={modelGroupDraft.draft}
              error={modelGroupError}
              groups={modelGroups}
              onChange={updateModelGroupDraft}
              onDelete={() => modelGroupDraft.editId && setGroupDeleteId(modelGroupDraft.editId)}
              onAddTarget={addModelGroupTarget}
              onReorderTargets={reorderModelGroupTargets}
              onQuickAdd={addModelGroupTargetsForModelName}
              onRemoveTarget={removeModelGroupTarget}
              onToggleEnabled={(enabled) => {
                // 启停即时落库(与名称/策略/目标一致)。
                updateModelGroupDraft({ enabled });
              }}
              onUpdateTarget={updateModelGroupTarget}
              providers={providers.map(({ provider }) => provider)}
            />
          ) : (
            <div className="flex h-full min-h-0 flex-col items-center justify-center gap-2 px-6 text-center">
              <Layers3 className="h-8 w-8 text-muted-foreground/40" />
              <div className="text-body text-muted-foreground">{t("Select a model group to view details")}</div>
            </div>
          )}
        </div>

        <ModelFormDialog
          configuredDecisionWires={configuredDecisionWires}
          configuredWires={configuredWires}
          existingModels={selected?.provider.models ?? []}
          mode="add"
          onClose={() => setAddModelOpen(false)}
          onSave={saveAddModel}
          open={addModelOpen}
          usdCnyRate={usdCnyRate}
        />
        <ModelFormDialog
          configuredDecisionWires={configuredDecisionWires}
          configuredWires={configuredWires}
          existingModels={selected?.provider.models ?? []}
          mode="edit"
          initial={editTarget ? {
            apiFormat: editTarget.apiFormat,
            contextWindow: editTarget.contextWindow,
            decisionApiFormat: editTarget.decisionApiFormat,
            inputTypes: editTarget.inputTypes,
            maxOutputTokens: editTarget.maxOutputTokens,
            metadata: editTarget.metadata,
            name: editTarget.model,
            price: editTarget.price
          } : undefined}
          onClose={closeEditModel}
          onSave={saveEditModel}
          open={Boolean(editTarget)}
          usdCnyRate={usdCnyRate}
        />
        {groupDeleteItem ? (
          <DeleteModelGroupDialog
            group={groupDeleteItem}
            onClose={() => setGroupDeleteId(undefined)}
            onConfirm={confirmGroupDelete}
          />
        ) : null}
        </div>
      </motion.div>
    </div>
  );
}

// 删除聚合模型确认对话框(与 DeleteProviderDialog 同范式)。
export function DeleteModelGroupDialog({
  group,
  onClose,
  onConfirm
}: {
  group: ModelGroupConfig;
  onClose: () => void;
  onConfirm: () => void;
}) {
  const t = useAppText();
  return (
    <Dialog onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-w-[520px]">
        <DialogHeader>
          <div className="min-w-0">
            <DialogTitle>{t("Delete model group")}</DialogTitle>
          </div>
          <Button aria-label={t("Close dialog")} onClick={onClose} size="iconSm" title={t("Close")} type="button" variant="ghost">
            <X className="h-4 w-4" />
          </Button>
        </DialogHeader>

        <DialogBody>
          <div className="rounded-md border border-destructive/30 bg-destructive/5 px-3 py-2.5">
            <div className="flex items-start gap-2 text-body font-medium text-destructive">
              <CircleAlert className="mt-0.5 h-3.5 w-3.5 shrink-0" />
              <span>{t("Delete this model group from the configuration?")}</span>
            </div>
            <div className="mt-2 space-y-1 text-caption text-muted-foreground">
              <div className="truncate">
                <span className="font-medium text-foreground">{t("Name")}:</span> {group.name}
              </div>
              <div>
                <span className="font-medium text-foreground">{t("Targets")}:</span>{" "}
                {group.targets.map((target) => `${target.providerId}/${target.model}`).join(", ")}
              </div>
              <div>{t("Clients calling this aggregate name will stop resolving.")}</div>
            </div>
          </div>
        </DialogBody>

        <DialogFooter>
          <Button autoFocus onClick={onClose} type="button" variant="outline">
            {t("Cancel")}
          </Button>
          <Button onClick={onConfirm} type="button" variant="destructive">
            <Trash2 className="h-4 w-4" />
            {t("Delete")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}