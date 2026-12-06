// 路由密钥域 hook 测试(方案 20261205_01):
//  - Token 与金额都留空 = 不限额,不再因为「关了无限额度却没填数」而无提示地禁用提交;
//  - 提交进行中禁止重复触发;
//  - 保存失败回滚:禁用 / 删除落库失败后,草稿恢复到动作前,界面不会显示
//    「已禁用 / 已删除」而网关实际仍接受该密钥。
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, renderHook, waitFor } from "@testing-library/react";
import { useState, type ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import type { AppConfig, ApiKeyConfig } from "@/contracts/app";
import { useApiKeysState } from "@/pages/home/hooks/useApiKeysState";
import { useConfigState } from "@/pages/home/hooks/useConfigState";
import { fallbackConfig } from "@/pages/home/shared/fallbacks";
import { mockWindowWr } from "../helpers/mockWindowWr";

type PersistImpl = (apiKeys: ApiKeyConfig[], setError: (message: string) => void) => Promise<boolean>;

function cloneConfig<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

function seededConfig(apiKeys: ApiKeyConfig[]): AppConfig {
  const config = cloneConfig(fallbackConfig);
  config.APIKEYS = cloneConfig(apiKeys);
  return config;
}

const keyA: ApiKeyConfig = { createdAt: "2026-12-01T00:00:00.000Z", id: "key_a", key: "sk-plain-a", name: "Alpha" };

function useHarness(options: { apiKeys?: ApiKeyConfig[]; persist?: PersistImpl } = {}) {
  const [config, setConfig] = useState<AppConfig>(() => seededConfig(options.apiKeys ?? []));
  const state = useApiKeysState({
    draftConfig: config,
    buildConfigUpdate: (mutator) => mutator(cloneConfig(config)),
    setConfigDraft: (next) => {
      setConfig(cloneConfig(next));
      return next;
    },
    persistApiKeys: options.persist ?? (async (apiKeys, setError) => {
      setConfig((current) => ({ ...current, APIKEYS: cloneConfig(apiKeys) }));
      setError("");
      return true;
    }),
    t: (value) => value
  });
  return { config, ...state };
}

// 真实的 useConfigState + useApiKeysState 串起来:回滚逻辑在
// useConfigState.persistApiKeys 里,只测 useApiKeysState 覆盖不到。
function useRealHarness() {
  const [, setActionError] = useState("");
  const configState = useConfigState({
    formatError: (error) => (error instanceof Error ? error.message : String(error)),
    setActionError,
    t: (value) => value
  });
  const keys = useApiKeysState({
    draftConfig: configState.draftConfig,
    buildConfigUpdate: configState.buildConfigUpdate,
    setConfigDraft: configState.setConfigDraft,
    persistApiKeys: configState.persistApiKeys,
    t: (value) => value
  });
  return { configState, keys };
}

function makeWrapper() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: Infinity } }
  });
  return ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
}

describe("useApiKeysState 校验", () => {
  it("名称必填;Token 与金额都留空也能提交", () => {
    const { result } = renderHook(() => useHarness());
    act(() => result.current.openAddApiKeyDialog());
    expect(result.current.canSubmitApiKey).toBe(false);
    act(() => result.current.updateApiKeyDraft({ name: "ZCode" }));
    expect(result.current.apiKeyDraft.quotaTokens).toBe("");
    expect(result.current.apiKeyDraft.quotaCost).toBe("");
    expect(result.current.canSubmitApiKey).toBe(true);
  });

  it("自定义过期时间没填时不可提交(新建与编辑同口径)", () => {
    const { result } = renderHook(() => useHarness({ apiKeys: [keyA] }));
    act(() => result.current.openAddApiKeyDialog());
    act(() => result.current.updateApiKeyDraft({ expirationPreset: "custom", expiresAt: "  ", name: "ZCode" }));
    expect(result.current.canSubmitApiKey).toBe(false);

    act(() => result.current.openEditApiKeyDialog(0));
    act(() => result.current.updateApiKeyEditDraft({ expirationPreset: "custom", expiresAt: "" }));
    expect(result.current.canSubmitApiKeyEdit).toBe(false);
  });
});

describe("useApiKeysState 提交与落库", () => {
  it("新建:成功后关闭弹窗并带出新密钥", async () => {
    const persist = vi.fn<PersistImpl>(async () => true);
    const { result } = renderHook(() => useHarness({ persist }));
    act(() => result.current.openAddApiKeyDialog());
    act(() => result.current.updateApiKeyDraft({ name: "ZCode" }));

    await act(async () => {
      await result.current.submitApiKeyDraft();
    });

    expect(persist).toHaveBeenCalledTimes(1);
    const [saved] = persist.mock.calls[0]!;
    expect(saved).toHaveLength(1);
    expect(saved[0]).toMatchObject({ name: "ZCode", key: expect.stringMatching(/^sk-/) });
    expect(saved[0]!.limits).toBeUndefined();
    expect(result.current.apiKeyAddOpen).toBe(false);
    expect(result.current.createdApiKey?.name).toBe("ZCode");
    expect(result.current.apiKeySaving).toBe(false);
  });

  it("提交进行中:重复触发只落库一次,期间 saving 为真", async () => {
    let release!: () => void;
    const persist = vi.fn<PersistImpl>(
      () =>
        new Promise<boolean>((resolve) => {
          release = () => resolve(true);
        })
    );
    const { result } = renderHook(() => useHarness({ persist }));
    act(() => result.current.openAddApiKeyDialog());
    act(() => result.current.updateApiKeyDraft({ name: "ZCode" }));

    void result.current.submitApiKeyDraft();
    void result.current.submitApiKeyDraft();
    await waitFor(() => expect(result.current.apiKeySaving).toBe(true));
    expect(persist).toHaveBeenCalledTimes(1);

    await act(async () => {
      release();
    });
    expect(result.current.apiKeySaving).toBe(false);
    expect(result.current.createdApiKey).toBeTruthy();
  });

  it("启停 / 删除 / 编辑保存都走同一落库入口并带出新的密钥列表", async () => {
    const persist = vi.fn<PersistImpl>(async () => true);
    const { result } = renderHook(() => useHarness({ apiKeys: [keyA], persist }));

    await act(async () => {
      await result.current.toggleApiKey(0);
    });
    expect(persist.mock.calls[0]![0][0]).toMatchObject({ id: "key_a", enabled: false });

    act(() => result.current.openEditApiKeyDialog(0));
    act(() => result.current.updateApiKeyEditDraft({ name: "Renamed" }));
    await act(async () => {
      await result.current.submitApiKeyEditDraft();
    });
    expect(persist.mock.calls[1]![0][0]).toMatchObject({ id: "key_a", key: "sk-plain-a", name: "Renamed" });
    expect(result.current.apiKeyEditIndex).toBeUndefined();

    await act(async () => {
      await result.current.removeApiKey(0);
    });
    expect(persist.mock.calls[2]![0]).toEqual([]);
  });
});

describe("保存失败回滚(useConfigState.persistApiKeys)", () => {
  it("禁用落库失败:草稿恢复,密钥仍是启用,并给出错误", async () => {
    const { spies } = mockWindowWr({
      getConfig: vi.fn(async () => seededConfig([keyA])),
      saveApiKeys: vi.fn(async () => {
        throw new Error("save failed");
      }),
      saveConfig: vi.fn(async (config: AppConfig) => config)
    });
    const { result } = renderHook(() => useRealHarness(), { wrapper: makeWrapper() });
    await waitFor(() => expect(result.current.keys.apiKeys).toHaveLength(1));

    await act(async () => {
      await result.current.keys.toggleApiKey(0);
    });

    expect(spies.saveApiKeys).toHaveBeenCalledTimes(1);
    expect(result.current.keys.apiKeys).toHaveLength(1);
    expect(result.current.keys.apiKeys[0]!.enabled).toBe(true);
    expect(result.current.keys.apiKeyError).toBe("save failed");
  });

  it("禁用落库成功:列表反映已禁用", async () => {
    const { spies } = mockWindowWr({
      getConfig: vi.fn(async () => seededConfig([keyA])),
      saveApiKeys: vi.fn(async (apiKeys: ApiKeyConfig[]) => seededConfig(apiKeys))
    });
    const { result } = renderHook(() => useRealHarness(), { wrapper: makeWrapper() });
    await waitFor(() => expect(result.current.keys.apiKeys).toHaveLength(1));

    await act(async () => {
      await result.current.keys.toggleApiKey(0);
    });

    expect(spies.saveApiKeys).toHaveBeenCalledTimes(1);
    expect(result.current.keys.apiKeys[0]!.enabled).toBe(false);
    expect(result.current.keys.apiKeyError).toBe("");
  });
});
