// 聚合模型域(方案 20260905_04 M6):走现有 buildConfigUpdate + persistConfig
// 配置链路(聚合定义在 config.modelGroups 内,无需新增 RPC)。
//
// 20261129_02:「点击添加」立即创建并落库一个空目标聚合组(默认名
// 「新增聚合模型N」),随后在右侧面板里即时编辑 —— 临时草稿(新建态 +
// 点「添加」转正)已整体删除。空目标组在配置层可持久化,运行期路由编译
// 跳过它(不可调用、不影响其他组)。
//
// 2026-09-26 目标行重设计:排列顺序即优先级 —— 正式组每次落库都会把
// targets 序列化成「列表序 = 尝试序」(serializeTargetsByOrder);打开旧
// 配置时先按旧 priority 迁移(migrateTargetsByOrder)。
import { useMemo, useRef, useState } from "react";
import {
  AppConfig, AppSaveConfigOptions, ModelGroupConfig,
  createModelGroup, isDuplicateModelGroupTarget,
  migrateTargetsByOrder, modelGroupNameConflict, nextNumberedName, normalizeModelGroups,
  serializeTargetsByOrder
} from "../shared/index";

export type ModelGroupsStateOptions = {
  draftConfig: AppConfig;
  buildConfigUpdate: (mutator: (config: AppConfig) => AppConfig) => AppConfig;
  setConfigDraft: (config: AppConfig) => AppConfig;
  persistConfig: (config: AppConfig, setError: (message: string) => void, options?: AppSaveConfigOptions) => Promise<boolean>;
  setActionError: (message: string) => void;
  t: (value: string) => string;
};

export type ModelGroupDraftState = {
  draft?: ModelGroupConfig;
  /** 当前打开的正式组 id;未打开任何组时 undefined。 */
  editId?: string;
};

export function useModelGroupsState({
  draftConfig, buildConfigUpdate, setConfigDraft, persistConfig, setActionError, t
}: ModelGroupsStateOptions) {
  const [activeKey, setActiveKey] = useState<string>();
  const [groupDraftError, setGroupDraftError] = useState("");
  // 「点击添加」即时落库:同步 ref 挡住连点,避免基于同一配置快照重复建组。
  const addingGroupRef = useRef(false);

  const modelGroups = draftConfig.modelGroups ?? [];

  // 当前激活编辑器:配置里的实时对象(无单独的编辑草稿)。
  const groupDraft = useMemo<ModelGroupDraftState>(() => {
    if (!activeKey) {
      return {};
    }
    const group = modelGroups.find((item) => item.id === activeKey);
    return group ? { draft: group, editId: activeKey } : {};
  }, [activeKey, modelGroups]);

  /** 新增聚合模型(20261129_02):立即生成默认名与稳定 id、空目标落库,
   *  成功后打开该组供用户添加目标;失败由 persistConfig 回滚并报错。 */
  async function addModelGroup(): Promise<boolean> {
    if (addingGroupRef.current) {
      return false;
    }
    addingGroupRef.current = true;
    try {
      const name = nextNumberedName(
        modelGroups.map((group) => group.name),
        t("New model group")
      );
      const group = createModelGroup(name);
      const next = buildConfigUpdate((config) => {
        const groups = normalizeModelGroups(config.modelGroups);
        groups.push(group);
        config.modelGroups = groups;
        return config;
      });
      setConfigDraft(next);
      const saved = await persistConfig(next, setActionError);
      if (saved) {
        setActiveKey(group.id);
      }
      return saved;
    } finally {
      addingGroupRef.current = false;
    }
  }

  function openEditModelGroup(groupId: string) {
    if (!modelGroups.some((item) => item.id === groupId)) {
      return;
    }
    setGroupDraftError("");
    setActiveKey(groupId);
    migrateGroupTargetsOnOpen(groupId);
  }

  /** 打开编辑即迁移到「顺序即优先级」语义(2026-09-26 目标行重设计):按旧
   * priority 升序稳定排序后重新序列化,迁移后配置顺序 = 实际优先序,面板
   *  展示/拖拽才不撒谎。幂等:无差异不落库,重复点击行不重复写。 */
  function migrateGroupTargetsOnOpen(groupId: string) {
    const current = modelGroups.find((item) => item.id === groupId);
    if (!current) {
      return;
    }
    if (JSON.stringify(migrateTargetsByOrder(current)) === JSON.stringify(current.targets)) {
      return;
    }
    const next = buildConfigUpdate((config) => {
      const groups = normalizeModelGroups(config.modelGroups);
      const group = groups.find((item) => item.id === groupId);
      if (group) {
        group.targets = migrateTargetsByOrder(group);
      }
      config.modelGroups = groups;
      return config;
    });
    setConfigDraft(next);
    void persistConfig(next, setGroupDraftError);
  }

  /** 编辑既有组:直接写正式配置并即时落库(错误进面板错误区)。 */
  function mutateFormalGroup(mutator: (group: ModelGroupConfig) => void) {
    if (!activeKey || !modelGroups.some((item) => item.id === activeKey)) {
      return;
    }
    const groupId = activeKey;
    const next = buildConfigUpdate((config) => {
      const groups = normalizeModelGroups(config.modelGroups);
      const group = groups.find((item) => item.id === groupId);
      if (group) {
        mutator(group);
        // 顺序即优先级:每次落库按当前排列序重排 priority(first/sticky 逐条
        // 递增,weighted 全体同层),启用开关已移除 → 统一 enabled。
        group.targets = serializeTargetsByOrder(group.targets, group.strategy);
      }
      config.modelGroups = groups;
      return config;
    });
    setConfigDraft(next);
    void persistConfig(next, setGroupDraftError);
  }

  function updateModelGroupDraft(patch: Partial<ModelGroupConfig>) {
    if (!activeKey) {
      return;
    }
    // 正式组名称:校验通过才落库(空名/斜杠/重名会让归一化丢组或破坏解析)。
    if (patch.name !== undefined) {
      const name = patch.name.trim();
      if (!name) {
        setGroupDraftError(t("Enter a name."));
        return;
      }
      if (name.includes("/")) {
        // `Provider/model` 是显式选择器语法,聚合名带斜杠会破坏解析优先级。
        setGroupDraftError(t("Name cannot contain a slash."));
        return;
      }
      if (modelGroupNameConflict(name, modelGroups, activeKey)) {
        setGroupDraftError(t("Model group name already exists."));
        return;
      }
      patch = { ...patch, name };
    }
    mutateFormalGroup((group) => {
      Object.assign(group, patch);
    });
    setGroupDraftError("");
  }

  function updateModelGroupTarget(index: number, patch: Partial<ModelGroupConfig["targets"][number]>) {
    if (!activeKey) {
      return;
    }
    mutateFormalGroup((group) => {
      if (group.targets[index]) {
        group.targets[index] = { ...group.targets[index], ...patch };
      }
    });
  }

  function addModelGroupTarget(providerId: string, model: string) {
    if (!activeKey) {
      return;
    }
    const target = { model, providerId };
    mutateFormalGroup((group) => {
      if (!isDuplicateModelGroupTarget(group, target)) {
        group.targets = [...group.targets, target];
      }
    });
  }

  /** 「按模型名跨供应商」快捷带入:同名模型的全部提供方各加一条目标。 */
  function addModelGroupTargetsForModelName(pairs: Array<{ model: string; providerId: string }>) {
    if (!activeKey) {
      return;
    }
    mutateFormalGroup((group) => {
      const targets = [...group.targets];
      for (const pair of pairs) {
        if (!targets.some((item) => item.providerId === pair.providerId && item.model.trim().toLowerCase() === pair.model.trim().toLowerCase())) {
          targets.push({ model: pair.model, providerId: pair.providerId });
        }
      }
      group.targets = targets;
    });
  }

  function removeModelGroupTarget(index: number) {
    if (!activeKey) {
      return;
    }
    mutateFormalGroup((group) => {
      group.targets = group.targets.filter((_, position) => position !== index);
    });
  }

  /** 目标行拖拽排序(2026-09-26):整序替换,顺序即优先级(落库前由
   *  mutateFormalGroup 统一序列化)。 */
  function reorderModelGroupTargets(next: ModelGroupConfig["targets"]) {
    if (!activeKey) {
      return;
    }
    mutateFormalGroup((group) => {
      group.targets = next;
    });
  }

  function setModelGroupEnabled(groupId: string, enabled: boolean) {
    const next = buildConfigUpdate((config) => {
      const groups = normalizeModelGroups(config.modelGroups);
      const group = groups.find((item) => item.id === groupId);
      if (group) {
        group.enabled = enabled;
      }
      config.modelGroups = groups;
      return config;
    });
    setConfigDraft(next);
    void persistConfig(next, setActionError);
  }

  /** 侧栏聚合模型拖拽排序(2026-09-13):整体数组替换,随现有配置链路落库。 */
  function reorderModelGroups(next: ModelGroupConfig[]) {
    const updated = buildConfigUpdate((config) => {
      config.modelGroups = next;
      return config;
    });
    setConfigDraft(updated);
    void persistConfig(updated, setActionError);
  }

  async function removeModelGroup(groupId: string): Promise<boolean> {
    const next = buildConfigUpdate((config) => {
      config.modelGroups = normalizeModelGroups(config.modelGroups).filter((item) => item.id !== groupId);
      return config;
    });
    setConfigDraft(next);
    const saved = await persistConfig(next, setActionError);
    if (saved && activeKey === groupId) {
      setActiveKey(undefined);
      setGroupDraftError("");
    }
    return saved;
  }

  return {
    modelGroups,
    groupDraft,
    groupDraftError,
    addModelGroup,
    openEditModelGroup,
    updateModelGroupDraft,
    updateModelGroupTarget,
    addModelGroupTarget,
    addModelGroupTargetsForModelName,
    removeModelGroupTarget,
    reorderModelGroupTargets,
    setModelGroupEnabled,
    reorderModelGroups,
    removeModelGroup
  };
}