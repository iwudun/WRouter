// 聚合模型域 hook 测试(20261129_02 重写):「点击添加」立即创建空目标组并
// 落库(默认名「新增聚合模型N」),不再有临时草稿;保留正式组编辑/删除/
// 名称校验/目标去重等既有语义。
import { act, renderHook } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import type { AppConfig, ModelGroupConfig } from "@/contracts/app";
import { useModelGroupsState } from "@/pages/home/hooks/useModelGroupsState";
import { fallbackConfig } from "@/pages/home/shared/fallbacks";

type PersistImpl = (config: AppConfig, setError: (message: string) => void) => Promise<boolean>;

function cloneConfig<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

function groupWithTargets(id: string, name: string): ModelGroupConfig {
  return {
    enabled: true,
    id,
    name,
    strategy: "first",
    targets: [{ model: "m1", providerId: "p1" }]
  };
}

function useHarness(options: {
  groups?: ModelGroupConfig[];
  persist?: PersistImpl;
  t?: (value: string) => string;
} = {}) {
  const [config, setConfig] = useState<AppConfig>(() => {
    const seeded = cloneConfig(fallbackConfig);
    if (options.groups) {
      seeded.modelGroups = cloneConfig(options.groups);
    }
    return seeded;
  });
  const [actionError, setActionError] = useState("");
  const state = useModelGroupsState({
    draftConfig: config,
    buildConfigUpdate: (mutator) => mutator(cloneConfig(config)),
    setConfigDraft: (next) => {
      setConfig(cloneConfig(next));
      return next;
    },
    persistConfig: options.persist ?? (async (next: AppConfig) => {
      setConfig(cloneConfig(next));
      return true;
    }),
    setActionError,
    t: options.t ?? ((value) => value)
  });
  return { actionError, config, ...state };
}

describe("useModelGroupsState 点击添加即建聚合模型", () => {
  it("立即创建空目标组并落库,成功后自动打开编辑", async () => {
    const persist = vi.fn(async () => true);
    const { result } = renderHook(() => useHarness({ persist }));

    let saved: boolean | undefined;
    await act(async () => {
      saved = await result.current.addModelGroup();
    });

    expect(saved).toBe(true);
    expect(persist).toHaveBeenCalledTimes(1);
    const group = result.current.modelGroups[0]!;
    expect(group.name).toBe("New model group 1");
    expect(group.targets).toEqual([]);
    expect(group.id).toMatch(/^mg-/);
    expect(result.current.groupDraft.editId).toBe(group.id);
    expect(result.current.groupDraft.draft?.name).toBe("New model group 1");
  });

  it("空目标组在后续目标操作中不被归一化丢弃", async () => {
    const { result } = renderHook(() => useHarness());

    await act(async () => {
      await result.current.addModelGroup();
    });
    act(() => {
      result.current.addModelGroupTarget("p1", "m1");
    });

    const group = result.current.modelGroups[0]!;
    expect(group.targets).toEqual([{ enabled: true, model: "m1", priority: 0, providerId: "p1" }]);
  });

  it("连续添加编号递增", async () => {
    const { result } = renderHook(() => useHarness());

    await act(async () => {
      await result.current.addModelGroup();
    });
    await act(async () => {
      await result.current.addModelGroup();
    });

    expect(result.current.modelGroups.map((group) => group.name)).toEqual([
      "New model group 1",
      "New model group 2"
    ]);
  });

  it("中文界面默认名为「新增聚合模型N」", async () => {
    const { result } = renderHook(() => useHarness({
      t: (value) => (value === "New model group" ? "新增聚合模型" : value)
    }));

    await act(async () => {
      await result.current.addModelGroup();
    });

    expect(result.current.modelGroups[0]?.name).toBe("新增聚合模型1");
  });

  it("保存失败:不打开编辑,错误透传", async () => {
    const persist = vi.fn(async (_next: AppConfig, setError: (message: string) => void) => {
      setError("save failed");
      return false;
    });
    const { result } = renderHook(() => useHarness({ persist }));

    let saved: boolean | undefined;
    await act(async () => {
      saved = await result.current.addModelGroup();
    });

    expect(saved).toBe(false);
    expect(result.current.groupDraft.draft).toBeUndefined();
    expect(result.current.actionError).toBe("save failed");
  });

  it("连点只建一组(同步重入保护)", async () => {
    const persist = vi.fn(async () => true);
    const { result } = renderHook(() => useHarness({ persist }));

    let first: Promise<boolean> | undefined;
    let second: Promise<boolean> | undefined;
    await act(async () => {
      first = result.current.addModelGroup();
      second = result.current.addModelGroup();
      await Promise.all([first, second]);
    });

    expect(await first).toBe(true);
    expect(await second).toBe(false);
    expect(persist).toHaveBeenCalledTimes(1);
    expect(result.current.modelGroups).toHaveLength(1);
  });
});

describe("useModelGroupsState 编辑既有组(即时落库)", () => {
  it("名称修改即时写配置并持久化", async () => {
    const persist = vi.fn(async () => true);
    const { result } = renderHook(() => useHarness({ groups: [groupWithTargets("g1", "alpha")], persist }));
    act(() => result.current.openEditModelGroup("g1"));
    act(() => result.current.updateModelGroupDraft({ name: "alpha-edited" }));

    expect(result.current.modelGroups[0]?.name).toBe("alpha-edited");
    // 打开即迁移目标序(1 次)+ 名称落库(1 次)。
    expect(persist).toHaveBeenCalledTimes(2);
    expect(result.current.groupDraft.draft?.name).toBe("alpha-edited");
    expect(result.current.groupDraft.editId).toBe("g1");
  });

  it("非法名称不落库:空名/斜杠/重名各自报错", () => {
    const { result } = renderHook(() => useHarness({
      groups: [groupWithTargets("g1", "alpha"), groupWithTargets("g2", "beta")]
    }));
    act(() => result.current.openEditModelGroup("g1"));

    act(() => result.current.updateModelGroupDraft({ name: "  " }));
    expect(result.current.groupDraftError).toBe("Enter a name.");
    act(() => result.current.updateModelGroupDraft({ name: "a/b" }));
    expect(result.current.groupDraftError).toBe("Name cannot contain a slash.");
    act(() => result.current.updateModelGroupDraft({ name: "BETA" }));
    expect(result.current.groupDraftError).toBe("Model group name already exists.");
    expect(result.current.modelGroups[0]?.name).toBe("alpha");
  });

  it("打开空目标组不产生迁移写入", () => {
    const persist = vi.fn(async () => true);
    const { result } = renderHook(() => useHarness({
      groups: [{ enabled: true, id: "g-empty", name: "empty", strategy: "first", targets: [] }],
      persist
    }));
    act(() => result.current.openEditModelGroup("g-empty"));
    expect(persist).not.toHaveBeenCalled();
    expect(result.current.groupDraft.draft?.targets).toEqual([]);
  });

  it("目标添加幂等去重,删除目标即时落库", () => {
    const { result } = renderHook(() => useHarness({ groups: [groupWithTargets("g1", "alpha")] }));
    act(() => result.current.openEditModelGroup("g1"));
    act(() => result.current.addModelGroupTarget("p1", "M1"));
    expect(result.current.modelGroups[0]?.targets).toHaveLength(1);
    act(() => result.current.addModelGroupTarget("p2", "m2"));
    expect(result.current.modelGroups[0]?.targets).toHaveLength(2);
    act(() => result.current.removeModelGroupTarget(0));
    expect(result.current.modelGroups[0]?.targets.map((target) => target.providerId)).toEqual(["p2"]);
  });

  it("启停与删除即时落库;删除当前编辑组清空编辑上下文", async () => {
    const { result } = renderHook(() => useHarness({ groups: [groupWithTargets("g1", "alpha")] }));
    act(() => result.current.setModelGroupEnabled("g1", false));
    expect(result.current.modelGroups[0]?.enabled).toBe(false);

    act(() => result.current.openEditModelGroup("g1"));
    let removed = false;
    await act(async () => {
      removed = await result.current.removeModelGroup("g1");
    });
    expect(removed).toBe(true);
    expect(result.current.modelGroups).toHaveLength(0);
    expect(result.current.groupDraft.draft).toBeUndefined();
  });
});