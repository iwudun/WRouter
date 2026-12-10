// 供应商域 hook 测试(20261129_02 重写):「点击添加」立即创建并持久化
// (默认名/唯一 id/占位 URL),没有草稿生命周期;并覆盖详情面板的探测、
// URL 模式、批量加模型等既有语义。
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, renderHook } from "@testing-library/react";
import { useState, type ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import type { AppConfig, GatewayProviderConfig } from "@/contracts/app";
import { useProvidersState } from "@/pages/home/hooks/useProvidersState";
import { fallbackConfig } from "@/pages/home/shared/fallbacks";
import { appCopy } from "@/pages/home/shared/i18n";
import { mockWindowWr } from "../helpers/mockWindowWr";

type PersistImpl = (config: AppConfig, setError: (message: string) => void) => Promise<boolean>;

function cloneConfig(config: AppConfig): AppConfig {
  return JSON.parse(JSON.stringify(config)) as AppConfig;
}

function seedProvider(overrides: Partial<GatewayProviderConfig> = {}): GatewayProviderConfig {
  return {
    api_base_url: "https://api.example.com/v1",
    id: "p1",
    models: ["m1"],
    name: "P1",
    protocol: "openai",
    type: "openai_chat_completions",
    ...overrides
  };
}

function useHarness(options: {
  config?: Partial<AppConfig>;
  persist?: PersistImpl;
  t?: (value: string) => string;
} = {}) {
  const [config, setConfig] = useState<AppConfig>(() => {
    const seeded = cloneConfig(fallbackConfig);
    if (options.config) {
      Object.assign(seeded, cloneConfig(options.config as AppConfig));
    }
    return seeded;
  });
  const [actionError, setActionError] = useState("");
  const state = useProvidersState({
    draftConfig: config,
    t: options.t ?? ((value) => value),
    buildConfigUpdate: (mutator) => mutator(cloneConfig(config)),
    setConfigDraft: (next) => {
      setConfig(cloneConfig(next));
      return next;
    },
    persistConfig: options.persist ?? (async (next: AppConfig) => {
      setConfig(cloneConfig(next));
      return true;
    }),
    setActionError
  });
  return { actionError, config, ...state };
}

function makeWrapper() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: Infinity } }
  });
  return ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
}

describe("useProvidersState 点击添加即建供应商", () => {
  it("立即写入配置并持久化:默认名/唯一 id/空端点/空模型", async () => {
    mockWindowWr();
    const persist = vi.fn(async () => true);
    const { result } = renderHook(() => useHarness({ persist }), { wrapper: makeWrapper() });

    let saved: boolean | undefined;
    await act(async () => {
      saved = await result.current.addProvider();
    });

    expect(saved).toBe(true);
    expect(persist).toHaveBeenCalledTimes(1);
    const provider = result.current.config.Providers[0]!;
    expect(provider.name).toBe("New provider 1");
    expect(provider.id).toBe("provider");
    expect(provider.api_base_url).toBeUndefined();
    expect(provider.endpoints).toBeUndefined();
    expect(provider.models).toEqual([]);
    expect(provider.enabled).toBe(true);
    expect(result.current.providerCreatedIndex).toBe(0);
  });

  it("连续添加编号递增,id 不重复", async () => {
    mockWindowWr();
    const { result } = renderHook(() => useHarness(), { wrapper: makeWrapper() });

    await act(async () => {
      await result.current.addProvider();
    });
    await act(async () => {
      await result.current.addProvider();
    });

    const [first, second] = result.current.config.Providers;
    expect(first?.name).toBe("New provider 1");
    expect(second?.name).toBe("New provider 2");
    expect(first?.id).toBe("provider");
    expect(second?.id).toBe("provider-2");
  });

  it("中文界面默认名为「新增供应商N」", async () => {
    mockWindowWr();
    const { result } = renderHook(
      () => useHarness({ t: (value) => (value === "New provider" ? "新增供应商" : value) }),
      { wrapper: makeWrapper() }
    );

    await act(async () => {
      await result.current.addProvider();
    });

    expect(result.current.config.Providers[0]?.name).toBe("新增供应商1");
  });

  it("保存失败:不选中新条目,错误透传", async () => {
    mockWindowWr();
    const persist = vi.fn(async (_next: AppConfig, setError: (message: string) => void) => {
      setError("save failed");
      return false;
    });
    const { result } = renderHook(() => useHarness({ persist }), { wrapper: makeWrapper() });

    let saved: boolean | undefined;
    await act(async () => {
      saved = await result.current.addProvider();
    });

    expect(saved).toBe(false);
    expect(result.current.providerCreatedIndex).toBeUndefined();
    expect(result.current.actionError).toBe("save failed");
  });

  it("连点只建一条(同步重入保护)", async () => {
    mockWindowWr();
    const persist = vi.fn(async () => true);
    const { result } = renderHook(() => useHarness({ persist }), { wrapper: makeWrapper() });

    let first: Promise<boolean> | undefined;
    let second: Promise<boolean> | undefined;
    await act(async () => {
      first = result.current.addProvider();
      second = result.current.addProvider();
      await Promise.all([first, second]);
    });

    expect(await first).toBe(true);
    expect(await second).toBe(false);
    expect(persist).toHaveBeenCalledTimes(1);
    expect(result.current.config.Providers).toHaveLength(1);
  });
});

describe("useProvidersState 详情面板检测", () => {
  // 2026-10-14 回归:检测协议必须以当前 API 格式为唯一权威,不被
  // capabilities 里旧探测遗留的格式劫持(否则换格式后检测恒失败)。
  it("按当前所选 API 格式探测", async () => {
    const { wr } = mockWindowWr();
    let captured: {
      candidates?: Array<{ baseUrl?: string; protocols?: string[] }>;
      protocols?: string[];
    } | undefined;
    wr.checkProviderConnectivity = vi.fn((request: never) => {
      captured = request as unknown as typeof captured;
      return Promise.resolve({ failed: [], passed: [], results: [], probe: undefined });
    }) as never;

    const { result } = renderHook(() => useHarness({
      config: {
        Providers: [seedProvider({
          api_base_url: "https://api.deepseek.com/anthropic",
          capabilities: [{ baseUrl: "https://api.deepseek.com", type: "openai_chat_completions" }],
          models: ["deepseek-flash"],
          name: "DeepSeek",
          protocol: "anthropic",
          type: "anthropic_messages"
        })]
      }
    }), { wrapper: makeWrapper() });

    await act(async () => {
      await result.current.checkProviderConnectivity(0);
    });

    expect(captured?.protocols).toEqual(["anthropic_messages"]);
    expect(captured?.candidates?.[0]?.protocols).toEqual(["anthropic_messages"]);
    expect(captured?.candidates?.[0]?.baseUrl).toBe("https://api.deepseek.com/anthropic");
  });

  it("无供应商/无模型时返回空报告且不调桥", async () => {
    const { wr } = mockWindowWr();
    const check = vi.fn();
    wr.checkProviderConnectivity = check as never;
    const { result } = renderHook(() => useHarness(), { wrapper: makeWrapper() });

    await act(async () => {
      const report = await result.current.checkProviderConnectivity(0);
      expect(report).toEqual({ failed: [], passed: [], results: [] });
    });
    expect(check).not.toHaveBeenCalled();
  });
});

describe("useProvidersState URL 模式与批量加模型", () => {
  it("full 模式原样落库并写 urlMode;base 模式归一化且摘键", () => {
    mockWindowWr();
    const { result } = renderHook(() => useHarness({ config: { Providers: [seedProvider()] } }), { wrapper: makeWrapper() });

    act(() => result.current.setProviderUrlMode(0, "full"));
    expect(result.current.config.Providers[0]!.urlMode).toBe("full");
    act(() => result.current.setProviderBaseUrl(0, "https://gw.example.com/llm/claude/?edition=us"));
    expect(result.current.config.Providers[0]!.api_base_url).toBe("https://gw.example.com/llm/claude/?edition=us");

    act(() => result.current.setProviderUrlMode(0, "base"));
    expect(result.current.config.Providers[0]!.urlMode).toBeUndefined();
    act(() => result.current.setProviderBaseUrl(0, "https://api.example.com/v1/"));
    expect(result.current.config.Providers[0]!.api_base_url).toBe("https://api.example.com/v1");
  });

  it("附加端点空槽位在保存前清理，空映射摘键", () => {
    mockWindowWr();
    const { result } = renderHook(() => useHarness({ config: { Providers: [seedProvider()] } }), { wrapper: makeWrapper() });

    act(() => result.current.setProviderEndpoints(0, {
      gemini_generate_content: { api_base_url: "https://gemini.test/v1beta", urlMode: "base" },
      openai_responses: { api_base_url: "   ", urlMode: "base" }
    }));
    expect(result.current.config.Providers[0]!.endpoints).toEqual({
      gemini_generate_content: { api_base_url: "https://gemini.test/v1beta", urlMode: "base" }
    });

    act(() => result.current.setProviderEndpoints(0, {
      openai_responses: { api_base_url: "", urlMode: "base" }
    }));
    expect(result.current.config.Providers[0]!.endpoints).toBeUndefined();
  });

  it("空白主端点提升附加端点时不生成空旧主端点", () => {
    mockWindowWr();
    const { result } = renderHook(() => useHarness({
      config: {
        Providers: [seedProvider({
          api_base_url: "",
          endpoints: {
            gemini_generate_content: { api_base_url: "https://gemini.test/v1beta", urlMode: "base" }
          }
        })]
      }
    }), { wrapper: makeWrapper() });

    act(() => result.current.setProviderDefaultEndpoint(0, "gemini_generate_content"));
    const provider = result.current.config.Providers[0]!;
    expect(provider.type).toBe("gemini_generate_content");
    expect(provider.api_base_url).toBe("https://gemini.test/v1beta");
    expect(provider.endpoints).toBeUndefined();
  });

  // 20261017_01:批量添加 —— 单次落库、跳过已存在、元数据只落在新增模型。
  it("addModels 批量落库", () => {
    mockWindowWr();
    const persist = vi.fn(async () => true);
    const { result } = renderHook(
      () => useHarness({ config: { Providers: [seedProvider()] }, persist }),
      { wrapper: makeWrapper() }
    );

    act(() => result.current.addModels(0, ["m1", "m2", "m3"], {
      capabilities: ["toolCall"],
      contextWindow: 200000,
      inputTypes: ["text", "image"],
      maxOutputTokens: 64000,
      outputTypes: ["text", "image"]
    }));

    const provider = result.current.config.Providers[0]!;
    expect(provider.models).toEqual(["m1", "m2", "m3"]);
    expect(provider.modelContextWindow).toEqual({ m2: 200000, m3: 200000 });
    expect(provider.modelMaxOutputTokens).toEqual({ m2: 64000, m3: 64000 });
    expect(provider.modelInputTypes).toEqual({ m2: ["text", "image"], m3: ["text", "image"] });
    expect(provider.modelMetadata).toEqual({
      m2: { capabilities: ["toolCall"], outputTypes: ["text", "image"] },
      m3: { capabilities: ["toolCall"], outputTypes: ["text", "image"] }
    });
    expect(persist).toHaveBeenCalledTimes(1);

    act(() => result.current.addModels(0, ["m2"], {
      contextWindow: 1,
      inputTypes: ["text"],
      maxOutputTokens: 1
    }));
    expect(persist).toHaveBeenCalledTimes(1);
    expect(result.current.config.Providers[0]!.modelContextWindow).toEqual({ m2: 200000, m3: 200000 });
  });
});

describe("useProvidersState 模型输出类型与能力元数据", () => {
  it("updateModel 合并新字段并保留已有元数据，默认值摘键", () => {
    mockWindowWr();
    const { result } = renderHook(() => useHarness({
      config: {
        Providers: [seedProvider({
          modelMetadata: {
            m1: { capabilities: ["toolCall"], outputTypes: ["text"], supportsReasoningSummaries: true }
          }
        })]
      }
    }), { wrapper: makeWrapper() });

    act(() => result.current.updateModel(0, "m1", {
      capabilities: ["reasoning"],
      outputTypes: ["image"]
    }));
    expect(result.current.config.Providers[0]?.modelMetadata?.m1).toEqual({
      capabilities: ["reasoning"],
      outputTypes: ["image"],
      supportsReasoningSummaries: true
    });

    act(() => result.current.updateModel(0, "m1", { capabilities: [], outputTypes: ["text"] }));
    expect(result.current.config.Providers[0]?.modelMetadata?.m1).toEqual({ supportsReasoningSummaries: true });
  });

  it("元数据全空时删除条目，重命名同步模型键", () => {
    mockWindowWr();
    const { result } = renderHook(() => useHarness({
      config: { Providers: [seedProvider()] }
    }), { wrapper: makeWrapper() });

    act(() => result.current.updateModel(0, "m1", { capabilities: [], outputTypes: ["text"] }));
    expect(result.current.config.Providers[0]?.modelMetadata).toBeUndefined();

    act(() => result.current.updateModel(0, "m1", {
      capabilities: ["toolCall"],
      name: "m2",
      outputTypes: ["image"]
    }));
    expect(result.current.config.Providers[0]?.models).toEqual(["m2"]);
    expect(result.current.config.Providers[0]?.modelMetadata).toEqual({
      m2: { capabilities: ["toolCall"], outputTypes: ["image"] }
    });
  });

  it("addModel 写入非默认元数据，默认值不落库", () => {
    mockWindowWr();
    const { result } = renderHook(() => useHarness({
      config: { Providers: [seedProvider()] }
    }), { wrapper: makeWrapper() });

    act(() => result.current.addModel(0, "m2", { capabilities: [], outputTypes: ["text"] }));
    expect(result.current.config.Providers[0]?.modelMetadata).toBeUndefined();

    act(() => result.current.addModel(0, "m3", { capabilities: ["streaming"], outputTypes: ["video"] }));
    expect(result.current.config.Providers[0]?.modelMetadata).toEqual({
      m3: { capabilities: ["streaming"], outputTypes: ["video"] }
    });
  });
});

describe("useProvidersState 聊天/决策端点与 Gemini", () => {
  it("默认切换只接受已配置端点，旧主降级保留地址/模式，Gemini 提升强制 Base", () => {
    mockWindowWr();
    const { result } = renderHook(() => useHarness({
      config: {
        Providers: [seedProvider({
          api_base_url: "https://old.example/custom?v=1",
          endpoints: {
            gemini_generate_content: {
              api_base_url: "https://gemini.example/gateway/v1beta/models/gemini-2.5-pro:generateContent",
              models: ["m1"],
              urlMode: "full"
            }
          },
          modelWires: { m1: "gemini_generate_content" },
          urlMode: "full"
        })]
      }
    }), { wrapper: makeWrapper() });

    act(() => result.current.setProviderDefaultEndpoint(0, "openai_responses"));
    expect(result.current.config.Providers[0]?.type).toBe("openai_chat_completions");

    act(() => result.current.setProviderDefaultEndpoint(0, "gemini_generate_content"));
    const provider = result.current.config.Providers[0]!;
    expect(provider.type).toBe("gemini_generate_content");
    expect(provider.protocol).toBe("gemini");
    expect(provider.api_base_url).toBe("https://gemini.example/gateway/v1beta");
    expect(provider.urlMode).toBeUndefined();
    expect(provider.endpoints?.gemini_generate_content).toBeUndefined();
    expect(provider.endpoints?.openai_chat_completions).toEqual({
      api_base_url: "https://old.example/custom?v=1",
      urlMode: "full"
    });
    expect(provider.modelWires?.m1).toBe("gemini_generate_content");
  });

  it("preset 允许切换到不兼容端点，由运行时跳过指纹注入", () => {
    mockWindowWr();
    const { result } = renderHook(() => useHarness({
      config: {
        Providers: [seedProvider({
          clientFingerprint: { mode: "preset", presetId: "claude-code" },
          endpoints: {
            gemini_generate_content: { api_base_url: "https://gemini.example/v1beta", urlMode: "base" }
          }
        })]
      }
    }), { wrapper: makeWrapper() });

    act(() => result.current.setProviderDefaultEndpoint(0, "gemini_generate_content"));
    expect(result.current.config.Providers[0]?.type).toBe("gemini_generate_content");
    expect(result.current.actionError).toBe("");
  });

  it("模型范围 setter 单次写入白名单并原子解除冲突绑定", () => {
    mockWindowWr();
    const persist = vi.fn(async () => true);
    const { result } = renderHook(() => useHarness({
      config: {
        Providers: [seedProvider({
          endpoints: {
            gemini_generate_content: { api_base_url: "https://gemini.example/v1beta", models: ["m1", "m2"], urlMode: "base" }
          },
          modelWires: { m1: "gemini_generate_content", m2: "gemini_generate_content" },
          models: ["m1", "m2"]
        })]
      },
      persist
    }), { wrapper: makeWrapper() });

    act(() => result.current.setProviderEndpointModels(0, "gemini_generate_content", ["m2"]));
    const provider = result.current.config.Providers[0]!;
    expect(provider.endpoints?.gemini_generate_content?.models).toEqual(["m2"]);
    expect(provider.modelWires).toEqual({ m2: "gemini_generate_content" });
    expect(persist).toHaveBeenCalledTimes(1);
  });

  it("聊天端点清空模型范围时删除 models 键并保留合法绑定", () => {
    mockWindowWr();
    const { result } = renderHook(() => useHarness({
      config: {
        Providers: [seedProvider({
          endpoints: {
            gemini_generate_content: { api_base_url: "https://gemini.example/v1beta", models: ["m1"], urlMode: "base" }
          },
          modelWires: { m1: "gemini_generate_content" }
        })]
      }
    }), { wrapper: makeWrapper() });

    act(() => result.current.setProviderEndpointModels(0, "gemini_generate_content", []));
    expect(result.current.config.Providers[0]?.endpoints?.gemini_generate_content?.models).toBeUndefined();
    expect(result.current.config.Providers[0]?.modelWires?.m1).toBe("gemini_generate_content");

    act(() => result.current.setProviderEndpointModels(0, "gemini_generate_content", ["m1"]));
    act(() => result.current.setProviderEndpointModels(0, "gemini_generate_content", undefined));
    expect(result.current.config.Providers[0]?.endpoints?.gemini_generate_content?.models).toBeUndefined();
  });

  it("决策端点允许 undefined=全部模型，但拒绝空数组", () => {
    mockWindowWr();
    const { result } = renderHook(() => useHarness({
      config: {
        Providers: [seedProvider({
          endpoints: {
            openai_decisions: { api_base_url: "https://host/decisions", models: ["m1"], urlMode: "base" }
          }
        })]
      }
    }), { wrapper: makeWrapper() });

    act(() => result.current.setProviderEndpointModels(0, "openai_decisions", []));
    expect(result.current.config.Providers[0]?.endpoints?.openai_decisions?.models).toEqual(["m1"]);
    expect(result.current.actionError).toBe("Select at least one model for a decision endpoint.");

    act(() => result.current.setProviderEndpointModels(0, "openai_decisions", undefined));
    expect(result.current.config.Providers[0]?.endpoints?.openai_decisions?.models).toBeUndefined();
  });

  it("模型重命名/删除同步所有端点白名单", () => {
    mockWindowWr();
    const { result } = renderHook(() => useHarness({
      config: {
        Providers: [seedProvider({
          endpoints: {
            gemini_generate_content: { api_base_url: "https://gemini.example/v1beta", models: ["m1", "m2"], urlMode: "base" },
            openai_decisions: { api_base_url: "https://host/decisions", models: ["m1", "m2"], urlMode: "base" }
          },
          modelWires: { m1: "gemini_generate_content" },
          decisionModelWires: { m1: "openai_decisions" },
          models: ["m1", "m2"]
        })]
      }
    }), { wrapper: makeWrapper() });

    act(() => result.current.updateModel(0, "m1", { name: "m3", inputTypes: ["text"] }));
    expect(result.current.config.Providers[0]?.endpoints?.gemini_generate_content?.models).toEqual(["m3", "m2"]);
    expect(result.current.config.Providers[0]?.endpoints?.openai_decisions?.models).toEqual(["m3", "m2"]);
    expect(result.current.config.Providers[0]?.modelWires).toEqual({ m3: "gemini_generate_content" });
    expect(result.current.config.Providers[0]?.decisionModelWires).toEqual({ m3: "openai_decisions" });

    act(() => result.current.removeModel(0, "m2"));
    expect(result.current.config.Providers[0]?.endpoints?.gemini_generate_content?.models).toEqual(["m3"]);
    expect(result.current.config.Providers[0]?.endpoints?.openai_decisions?.models).toEqual(["m3"]);
  });

  it("绑定 Gemini 时自动补入已有端点白名单", () => {
    mockWindowWr();
    const { result } = renderHook(() => useHarness({
      config: {
        Providers: [seedProvider({
          endpoints: {
            gemini_generate_content: { api_base_url: "https://gemini.example/v1beta", models: ["m1"], urlMode: "base" }
          },
          models: ["m1", "m2"]
        })]
      }
    }), { wrapper: makeWrapper() });

    act(() => result.current.setProviderModelWire(0, "m2", "gemini_generate_content"));
    expect(result.current.config.Providers[0]?.modelWires?.m2).toBe("gemini_generate_content");
    expect(result.current.config.Providers[0]?.endpoints?.gemini_generate_content?.models).toEqual(["m1", "m2"]);
  });

  it("决策绑定自动补入端点白名单，并与聊天绑定并存", () => {
    mockWindowWr();
    const { result } = renderHook(() => useHarness({
      config: {
        Providers: [seedProvider({
          endpoints: {
            openai_decisions: { api_base_url: "https://host/decisions", models: ["m1"], urlMode: "base" },
            openai_responses: { api_base_url: "https://host/v1", models: ["m2"], urlMode: "base" }
          },
          modelWires: { m2: "openai_responses" },
          models: ["m1", "m2"]
        })]
      }
    }), { wrapper: makeWrapper() });

    act(() => result.current.setProviderDecisionModelWire(0, "m2", "openai_decisions"));
    expect(result.current.config.Providers[0]?.decisionModelWires).toEqual({ m2: "openai_decisions" });
    expect(result.current.config.Providers[0]?.modelWires).toEqual({ m2: "openai_responses" });
    expect(result.current.config.Providers[0]?.endpoints?.openai_decisions?.models).toEqual(["m1", "m2"]);
  });

  it("决策端点范围变化原子清理失效决策绑定", () => {
    mockWindowWr();
    const { result } = renderHook(() => useHarness({
      config: {
        Providers: [seedProvider({
          decisionModelWires: { m2: "openai_decisions" },
          endpoints: {
            openai_decisions: { api_base_url: "https://host/decisions", models: ["m1", "m2"], urlMode: "base" }
          },
          models: ["m1", "m2"]
        })]
      }
    }), { wrapper: makeWrapper() });

    act(() => result.current.setProviderEndpointModels(0, "openai_decisions", ["m1"]));
    expect(result.current.config.Providers[0]?.decisionModelWires).toBeUndefined();
  });

  it("删除决策端点只清理对应决策绑定", () => {
    mockWindowWr();
    const { result } = renderHook(() => useHarness({
      config: {
        Providers: [seedProvider({
          decisionModelWires: { m1: "openai_decisions" },
          endpoints: {
            openai_decisions: { api_base_url: "https://host/decisions", models: ["m1"], urlMode: "base" }
          },
          modelWires: { m1: "openai_chat_completions" }
        })]
      }
    }), { wrapper: makeWrapper() });

    act(() => result.current.setProviderEndpoints(0, {}));
    expect(result.current.config.Providers[0]?.decisionModelWires).toBeUndefined();
    expect(result.current.config.Providers[0]?.modelWires).toEqual({ m1: "openai_chat_completions" });
  });

  it("Interactions 可提升为默认，保留 Full query 并使用 Gemini 家族", () => {
    mockWindowWr();
    const { result } = renderHook(() => useHarness({
      config: {
        Providers: [seedProvider({
          endpoints: {
            gemini_interactions: {
              api_base_url: "https://gemini.example/gateway/v1/interactions?alt=sse",
              urlMode: "full"
            }
          },
          modelWires: { m1: "gemini_interactions" }
        })]
      }
    }), { wrapper: makeWrapper() });

    act(() => result.current.setProviderDefaultEndpoint(0, "gemini_interactions"));
    const provider = result.current.config.Providers[0]!;
    expect(provider.type).toBe("gemini_interactions");
    expect(provider.protocol).toBe("gemini");
    expect(provider.api_base_url).toBe("https://gemini.example/gateway/v1/interactions?alt=sse");
    expect(provider.urlMode).toBe("full");
    expect(provider.endpoints?.gemini_interactions).toBeUndefined();
    expect(provider.endpoints?.openai_chat_completions?.api_base_url).toBe("https://api.example.com/v1");
    expect(provider.modelWires?.m1).toBe("gemini_interactions");
  });

  it("Interactions 主端点 Full 保存拒绝错误路径和 fragment", () => {
    mockWindowWr();
    const { result } = renderHook(() => useHarness({
      config: { Providers: [seedProvider({ type: "gemini_interactions", protocol: "gemini", urlMode: "full" })] }
    }), { wrapper: makeWrapper() });

    act(() => result.current.setProviderBaseUrl(0, "https://host/v1/other"));
    expect(result.current.actionError).toBe("Gemini Interactions Full URL must end with /interactions.");
    expect(result.current.config.Providers[0]?.api_base_url).toBe("https://api.example.com/v1");

    act(() => result.current.setProviderBaseUrl(0, "https://host/v1/interactions#part"));
    expect(result.current.actionError).toBe("Gemini Interactions Full URL cannot include a fragment.");
    expect(result.current.config.Providers[0]?.api_base_url).toBe("https://api.example.com/v1");
  });

  it("Interactions 附加端点 Base 归一化，Full 校验失败时不写入", () => {
    mockWindowWr();
    const { result } = renderHook(() => useHarness({
      config: { Providers: [seedProvider()] }
    }), { wrapper: makeWrapper() });

    act(() => result.current.setProviderEndpoints(0, {
      gemini_interactions: { api_base_url: "https://host/gateway/v1beta/interactions", urlMode: "base" }
    }));
    expect(result.current.config.Providers[0]?.endpoints?.gemini_interactions).toEqual({
      api_base_url: "https://host/gateway/v1beta",
      urlMode: "base"
    });

    act(() => result.current.setProviderEndpoints(0, {
      gemini_interactions: { api_base_url: "https://host/v1/other", urlMode: "full" }
    }));
    expect(result.current.actionError).toBe("Gemini Interactions Full URL must end with /interactions.");
    expect(result.current.config.Providers[0]?.endpoints?.gemini_interactions?.api_base_url).toBe("https://host/gateway/v1beta");
  });

  it("Interactions 模型绑定与端点删除清理按聊天 wire 处理", () => {
    mockWindowWr();
    const { result } = renderHook(() => useHarness({
      config: {
        Providers: [seedProvider({
          endpoints: {
            gemini_interactions: { api_base_url: "https://host/v1/interactions", models: ["m1"], urlMode: "full" }
          },
          models: ["m1", "m2"]
        })]
      }
    }), { wrapper: makeWrapper() });

    act(() => result.current.setProviderModelWire(0, "m2", "gemini_interactions"));
    expect(result.current.config.Providers[0]?.modelWires?.m2).toBe("gemini_interactions");
    expect(result.current.config.Providers[0]?.endpoints?.gemini_interactions?.models).toEqual(["m1", "m2"]);

    act(() => result.current.setProviderEndpoints(0, {}));
    expect(result.current.config.Providers[0]?.modelWires).toBeUndefined();
  });
});

// appCopy 仅用于确认 zh 文案里存在默认名 key(防止漏翻译)。
describe("i18n 默认名文案", () => {
  it("copyZh 提供「新增供应商」", () => {
    expect(appCopy.zh.text["New provider"]).toBe("新增供应商");
    expect(appCopy.zh.text["New model group"]).toBe("新增聚合模型");
  });
});