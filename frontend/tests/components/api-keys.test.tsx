// 路由密钥页组件测试(方案 20261205_01):
//  - 列表 9 列(密钥名称 / 路由密钥分列,过期并入状态列副行,模型限制只在设了时出现);
//  - 网关地址卡已移除(总览页已有);
//  - 有效状态(启用 / 已禁用 / 已过期 / 额度用尽)是状态列与筛选的同一口径,计数互斥;
//  - 调用 / Token / 成本列显示累计用量,设了额度则显示已用 / 限额 + 进度条;
//  - 空状态给主按钮与后果说明;搜索无结果可一键清除筛选;
//  - 弹窗没有「启用」「无限额度」开关,说明只存在于问号浮窗,速率限制已下线。
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ApiKeyLimitConfig, ApiKeyQuotaUsageEntry, AppConfig } from "@/contracts/app";
import {
  AddApiKeyDialog,
  ApiKeyCreatedDialog,
  ApiKeysView,
  EditApiKeyDialog
} from "@/pages/home/components/api-keys";
import { createApiKeyDraft, createApiKeyEditDraft } from "@/pages/home/shared/api-keys";
import { fallbackConfig } from "@/pages/home/shared/fallbacks";
import type { ApiKeyListItem } from "@/pages/home/shared/types";
import { mockWindowWr } from "../helpers/mockWindowWr";

function keyItem(options: {
  createdAt?: string;
  enabled?: boolean;
  expiresAt?: string;
  id: string;
  limits?: ApiKeyLimitConfig;
  models?: string[];
  name: string;
  secret?: string;
}): ApiKeyListItem {
  const secret = options.secret ?? `sk-${options.id}xxxxxxxxxxxxxxxxxxxxxxxx`;
  return {
    createdAt: options.createdAt ?? "2026-12-02T12:00:00.000Z",
    enabled: options.enabled ?? true,
    expiresAt: options.expiresAt,
    index: 0,
    key: {
      createdAt: options.createdAt ?? "2026-12-02T12:00:00.000Z",
      id: options.id,
      key: secret,
      name: options.name,
      ...(options.limits ? { limits: options.limits } : {}),
      ...(options.models?.length ? { models: options.models } : {})
    },
    keyValue: secret,
    limits: options.limits,
    masked: "sk-abcD******x9Qz",
    models: options.models ?? [],
    name: options.name
  };
}

function withIndexes(apiKeys: ApiKeyListItem[]): ApiKeyListItem[] {
  return apiKeys.map((apiKey, index) => ({ ...apiKey, index }));
}

function mountView(
  apiKeys: ApiKeyListItem[],
  options: {
    config?: AppConfig;
    error?: string;
    lastUsed?: Record<string, string>;
    usage?: Record<string, ApiKeyQuotaUsageEntry>;
  } = {}
) {
  const { spies } = mockWindowWr({
    getApiKeyLastUsed: vi.fn(async () => options.lastUsed ?? {}),
    getApiKeyQuotaUsage: vi.fn(async () => options.usage ?? {})
  });
  const props = {
    addApiKey: vi.fn(),
    apiKeys,
    config: options.config ?? fallbackConfig,
    editApiKey: vi.fn(),
    error: options.error ?? "",
    notify: vi.fn(),
    removeApiKey: vi.fn(),
    toggleApiKey: vi.fn()
  };
  const view = render(<ApiKeysView {...props} />);
  return { props, spies, view };
}

function chip(label: string) {
  return screen.getByRole("button", { name: new RegExp(`^${label}`) });
}

function buttonByLabel(label: string) {
  const button = screen.getByRole("button", { name: label });
  return button as HTMLButtonElement;
}

// 状态徽标(排除同名的筛选片按钮)
function statusBadges(label: string) {
  return screen.getAllByText(label).filter((element) => element.tagName !== "BUTTON");
}

function checkboxState(name: string) {
  return screen.getByRole("checkbox", { name }).getAttribute("aria-checked");
}

async function usageLoaded(spies: Record<string, { mock: { calls: { length: number } } }>) {
  await waitFor(() => expect(spies.getApiKeyQuotaUsage.mock.calls.length).toBe(1));
  await act(async () => {});
}

describe("ApiKeysView 列表结构", () => {
  it("渲染 9 列表头,密钥名称与路由密钥分列,不再有额度 / 模型 / 密钥独立列,也没有网关地址卡", async () => {
    mountView(withIndexes([keyItem({ id: "k1", name: "ZCode" })]));
    for (const header of ["Key name", "Routing key", "Status", "Calls", "Token", "Cost", "Last used", "Created"]) {
      expect(screen.getByText(header), `header "${header}"`).toBeTruthy();
    }
    for (const removed of ["Gateway endpoint", "Secret", "Quota", "Models", "Unlimited", "All models"]) {
      expect(screen.queryByText(removed), `"${removed}" should be gone`).toBeNull();
    }
    // 名称与密钥值分别位于独立列。
    expect(screen.getByText("ZCode")).toBeTruthy();
    expect(screen.getByText("sk-abcD******x9Qz")).toBeTruthy();
  });

  it("眼睛切换明文;复制写入剪贴板并提示", async () => {
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText: vi.fn(async () => {}) }
    });
    const { props } = mountView(withIndexes([keyItem({ id: "k1", name: "ZCode", secret: "sk-plain-secret-value-0001" })]));

    fireEvent.click(buttonByLabel("Show routing key"));
    expect(screen.getByText("sk-plain-secret-value-0001")).toBeTruthy();
    expect(buttonByLabel("Hide routing key")).toBeTruthy();

    fireEvent.click(buttonByLabel("Hide routing key"));
    expect(screen.queryByText("sk-plain-secret-value-0001")).toBeNull();
    expect(screen.getByText("sk-abcD******x9Qz")).toBeTruthy();

    fireEvent.click(buttonByLabel("Copy routing key"));
    await waitFor(() => expect(props.notify).toHaveBeenCalledWith("Copied routing key"));
    expect(navigator.clipboard.writeText).toHaveBeenCalledWith("sk-plain-secret-value-0001");
  });

  it("路由密钥字号提升,复制与显示按钮紧邻密钥值", () => {
    mountView(withIndexes([keyItem({ id: "k1", name: "ZCode" })]));
    const masked = screen.getByText("sk-abcD******x9Qz");
    expect(masked.className).toContain("text-data");
    const keyGroup = masked.parentElement!;
    expect(keyGroup.children).toHaveLength(3);
    expect(keyGroup.children[1].getAttribute("aria-label")).toBe("Copy routing key");
    expect(keyGroup.children[2].getAttribute("aria-label")).toBe("Show routing key");
  });

  it("最近使用与创建时间显示具体时间点,而不是相对时间", async () => {
    const createdAt = new Date(2026, 11, 2, 12, 34).toISOString();
    const lastUsed = new Date(2026, 11, 3, 9, 5).toISOString();
    const { spies } = mountView(
      withIndexes([keyItem({ createdAt, id: "k1", name: "ZCode" })]),
      { lastUsed: { k1: lastUsed } }
    );
    await usageLoaded(spies);
    expect(screen.getByText("12/2/2026")).toBeTruthy();
    expect(screen.getByText("12:34 PM")).toBeTruthy();
    expect(screen.getByText("12/3/2026")).toBeTruthy();
    expect(screen.getByText("09:05 AM")).toBeTruthy();
    expect(screen.queryByText(/just now|ago|分钟前|小时前|天前/)).toBeNull();
  });

  it("限了模型才出现计数标记;没限不占「全部模型」占位", async () => {
    mountView(withIndexes([
      keyItem({ id: "k1", name: "Open", models: [] }),
      keyItem({ id: "k2", name: "Locked", models: ["prov/m1", "prov/m2"] })
    ]));
    const badge = screen.getByText("2 models");
    expect(badge.getAttribute("title")).toBe("prov/m1\nprov/m2");
    expect(screen.queryByText("All models")).toBeNull();
  });

  it("刷新按钮同时重拉用量与最后使用", async () => {
    const { spies } = mountView(withIndexes([keyItem({ id: "k1", name: "ZCode" })]));
    await usageLoaded(spies);
    fireEvent.click(buttonByLabel("Refresh usage"));
    await waitFor(() => {
      expect(spies.getApiKeyQuotaUsage.mock.calls.length).toBe(2);
      expect(spies.getApiKeyLastUsed.mock.calls.length).toBe(2);
    });
  });
});

describe("ApiKeysView 有效状态与筛选", () => {
  function fourKeys() {
    return withIndexes([
      keyItem({ id: "k-on", name: "On Key" }),
      keyItem({ id: "k-off", name: "Off Key", enabled: false }),
      keyItem({ id: "k-old", name: "Old Key", expiresAt: "2000-01-01T00:00:00.000Z" }),
      keyItem({
        id: "k-dry",
        name: "Dry Key",
        limits: { maxCost: 1, maxCostCurrency: "USD", quotaWindowMs: 86_400_000 }
      })
    ]);
  }
  const dryUsage: Record<string, ApiKeyQuotaUsageEntry> = {
    "k-dry": { costUsd: 1, windowMs: 86_400_000 }
  };

  it("状态口径互斥:过期密钥显示「已过期」而不是「启用」,计数相加等于总数", async () => {
    mountView(fourKeys(), { usage: dryUsage });
    await screen.findByText("Quota exhausted");
    expect(statusBadges("Enabled")).toHaveLength(1);
    expect(statusBadges("Expired")).toHaveLength(1);
    expect(statusBadges("Disabled")).toHaveLength(1);
    expect(statusBadges("Quota exhausted")).toHaveLength(1);
    expect(chip("All").textContent).toBe("All4");
    expect(chip("Enabled").textContent).toBe("Enabled1");
    expect(chip("Disabled").textContent).toBe("Disabled1");
    expect(chip("Expired").textContent).toBe("Expired1");
    expect(chip("Quota exhausted").textContent).toBe("Quota exhausted1");
  });

  it("设了过期时间才显示副行;已过期的不再重复显示启用", async () => {
    mountView(withIndexes([
      keyItem({ id: "k-on", name: "On Key" }),
      keyItem({ id: "k-old", name: "Old Key", expiresAt: "2000-01-01T00:00:00.000Z" })
    ]));
    await screen.findByText("Old Key");
    const expiryLines = screen.getAllByText(/^Expires /);
    expect(expiryLines).toHaveLength(1);
  });

  it("筛选片只留对应密钥", async () => {
    mountView(fourKeys(), { usage: dryUsage });
    await screen.findByText("Quota exhausted");
    fireEvent.click(chip("Quota exhausted"));
    expect(screen.getByText("Dry Key")).toBeTruthy();
    // 被筛掉的行走退出动画,动画结束后才离开 DOM
    await waitFor(() => expect(screen.queryByText("On Key")).toBeNull());
  });

  it("搜索无结果时给「清除筛选」,点击后恢复列表", async () => {
    mountView(withIndexes([
      keyItem({ id: "k-on", name: "On Key" }),
      keyItem({ id: "k-off", name: "Off Key", enabled: false })
    ]));
    fireEvent.click(chip("Disabled"));
    expect(screen.getByText("Off Key")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Search routing keys"), { target: { value: "zzz" } });
    expect(screen.getByText("No matching routing keys")).toBeTruthy();
    fireEvent.click(screen.getByText("Clear filters"));
    expect(screen.queryByText("No matching routing keys")).toBeNull();
    expect(screen.getByText("On Key")).toBeTruthy();
  });
});

describe("ApiKeysView 用量与额度列", () => {
  it("没设额度:调用 / Token / 成本显示累计用量", async () => {
    mountView(withIndexes([keyItem({ id: "k1", name: "ZCode" })]), {
      lastUsed: { k1: "2026-12-05T11:30:00.000Z" },
      usage: { k1: { totals: { costUsd: 1.7083, requestCount: 2768, totalTokens: 5_200_000 } } }
    });
    expect(await screen.findByText("2,768")).toBeTruthy();
    expect(screen.getByText("5.2M")).toBeTruthy();
    expect(screen.getByText("¥12.30")).toBeTruthy();
    // 累计列之外不画进度条,也不显示窗口标签
    expect(document.querySelector('[style*="width:"]')).toBeNull();
    expect(screen.queryByText("All time")).toBeNull();
  });

  it("旧后端没有累计数据时显示「—」", async () => {
    mountView(withIndexes([keyItem({ id: "k1", name: "ZCode" })]));
    await screen.findByText("ZCode");
    await act(async () => {});
    expect(screen.getAllByText("—")).toHaveLength(3);
  });

  it("设了金额额度:已用 / 限额 + 进度条 + 窗口标签", async () => {
    mountView(
      withIndexes([keyItem({ id: "k1", name: "ZCode", limits: { maxCost: 17, maxCostCurrency: "CNY", quotaLifetime: true } })]),
      { usage: { k1: { costUsd: 0.4444, lifetime: true, totals: { costUsd: 0.4444, requestCount: 6, totalTokens: 9000 } } } }
    );
    expect(await screen.findByText("¥3.20")).toBeTruthy();
    expect(screen.getByText("/ ¥17.00")).toBeTruthy();
    expect(screen.getByText("All time")).toBeTruthy();
    // 已用 ¥3.19968 / 限额 ¥17 → 18.82%
    const bar = document.querySelector('[style*="width: 18.8"]') as HTMLElement;
    expect(bar).toBeTruthy();
    expect(bar.style.backgroundColor).toBe("var(--primary)");
    // Token 没设额度 → 仍显示累计用量
    expect(screen.getByText("9K")).toBeTruthy();
  });

  it("额度用尽:金额标红、进度条满格变红、状态显示「额度用尽」", async () => {
    mountView(
      withIndexes([keyItem({ id: "k1", name: "ZCode", limits: { maxCost: 1, maxCostCurrency: "USD", quotaWindowMs: 86_400_000 } })]),
      { usage: { k1: { costUsd: 1.25, windowMs: 86_400_000 } } }
    );
    expect(await screen.findByText("Quota exhausted")).toBeTruthy();
    const used = screen.getByText("$1.25");
    expect(used.className).toContain("text-[var(--status-error)]");
    const bar = document.querySelector('[style*="width: 100%"]') as HTMLElement;
    expect(bar).toBeTruthy();
    expect(bar.style.backgroundColor).toBe("var(--status-error)");
  });

  it("无效时间显示占位符", () => {
    mountView(withIndexes([keyItem({ createdAt: "not-a-date", id: "k1", name: "ZCode" })]));
    expect(screen.getAllByText("-").length).toBeGreaterThan(0);
  });
});

describe("ApiKeysView 空状态与行操作", () => {
  it("没有密钥:写明后果并给「创建路由密钥」主按钮", async () => {
    const { props } = mountView([]);
    expect(screen.getByText("No routing keys configured")).toBeTruthy();
    expect(screen.getByText("Without a routing key, the gateway rejects every client request (401).")).toBeTruthy();
    fireEvent.click(screen.getByText("Create a routing key"));
    expect(props.addApiKey).toHaveBeenCalledTimes(1);
  });

  it("启停直接触发;删除先确认", async () => {
    const { props } = mountView(withIndexes([keyItem({ id: "k1", name: "ZCode" })]));
    fireEvent.click(buttonByLabel("Disable routing key"));
    expect(props.toggleApiKey).toHaveBeenCalledWith(0);

    fireEvent.click(buttonByLabel("Edit routing key"));
    expect(props.editApiKey).toHaveBeenCalledWith(0);

    fireEvent.click(buttonByLabel("Remove routing key"));
    expect(props.removeApiKey).not.toHaveBeenCalled();
    expect(screen.getByText("Delete Routing Key")).toBeTruthy();
    fireEvent.click(screen.getByText("Delete"));
    expect(props.removeApiKey).toHaveBeenCalledWith(0);
  });

  it("保存错误显示在列表卡内", async () => {
    mountView(withIndexes([keyItem({ id: "k1", name: "ZCode" })]), { error: "save failed" });
    expect(screen.getByText("save failed")).toBeTruthy();
  });
});

describe("AddApiKeyDialog", () => {
  function mountAdd(options: { draft?: ReturnType<typeof createApiKeyDraft>; modelOptions?: string[]; saving?: boolean } = {}) {
    const props = {
      canSubmit: true,
      draft: options.draft ?? createApiKeyDraft(),
      error: "",
      modelOptions: options.modelOptions ?? ["prov/m1", "prov/m2"],
      onChange: vi.fn(),
      onClose: vi.fn(),
      onSubmit: vi.fn(),
      saving: options.saving ?? false,
      usdCnyRate: 7.2
    };
    render(<AddApiKeyDialog {...props} />);
    return props;
  }

  it("没有「启用」「无限额度」开关,也没有速率限制;说明只在问号浮窗", () => {
    mountAdd();
    expect(screen.queryByRole("switch")).toBeNull();
    for (const title of ["Basic info", "Expiration", "Quota settings", "Model restrictions"]) {
      expect(screen.getByText(title)).toBeTruthy();
    }
    for (const removed of ["Add limit", "No limits configured", "Rate limits", "Enabled", "Unlimited quota"]) {
      expect(screen.queryByText(removed), `"${removed}" should be gone`).toBeNull();
    }
    // 说明文字不直接渲染成正文,只作为问号浮窗的内容
    expect(screen.queryByText("Leave empty to allow all models")).toBeNull();
    expect(screen.getByLabelText("Leave empty to allow all models")).toBeTruthy();
    expect(screen.getByLabelText("Presets count from creation. The key stops working at the expiry time.")).toBeTruthy();
  });

  it("Token 与金额都留空即不限额:输入框以「Unlimited」占位", () => {
    mountAdd();
    const token = screen.getByLabelText("Token quota") as HTMLInputElement;
    const cost = screen.getByLabelText("Cost quota") as HTMLInputElement;
    expect(token.placeholder).toBe("Unlimited");
    expect(cost.placeholder).toBe("Unlimited");
  });

  it("额度设置三列一行，顺序为统计窗口、费用、Token", () => {
    mountAdd();
    const window = screen.getByLabelText("Statistics window");
    const cost = screen.getByLabelText("Cost quota");
    const token = screen.getByLabelText("Token quota");
    expect(window.compareDocumentPosition(cost) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(cost.compareDocumentPosition(token) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(screen.getByText("Quota settings").closest("section")?.querySelector(".sm\\:grid-cols-3")).not.toBeNull();
  });

  it("费用币种改为标题行 Tab，并按汇率转换已填金额", () => {
    const props = mountAdd({
      draft: {
        ...createApiKeyDraft(),
        quotaCost: "7.2",
        quotaCostCurrency: "CNY"
      }
    });
    expect(screen.queryByRole("combobox", { name: "Currency" })).toBeNull();
    const currency = screen.getByRole("group", { name: "Currency" });
    const cost = screen.getByLabelText("Cost quota");
    expect(cost.parentElement?.contains(currency)).toBe(true);
    expect(currency.className).toContain("absolute");
    expect(currency.className).toContain("right-1");
    expect(currency.className).toContain("p-0");
    expect(currency.textContent).toContain("CNY");
    expect(currency.textContent).toContain("USD");
    expect(screen.getByText("USD").className).toContain("h-6");
    expect(screen.getByText("CNY").className).toContain("aria-pressed:bg-primary/10");
    fireEvent.click(screen.getByText("USD"));
    expect(props.onChange).toHaveBeenLastCalledWith({ quotaCost: "1", quotaCostCurrency: "USD" });
  });

  it("过期档位是分段控件;自定义时展开时间输入", () => {
    const props = mountAdd();
    expect(screen.getByText("Never").getAttribute("aria-pressed")).toBe("true");
    fireEvent.click(screen.getByText("30 days"));
    expect(props.onChange).toHaveBeenLastCalledWith({ expirationPreset: "30d" });
    expect(screen.queryByLabelText("Expires at")).toBeNull();

    fireEvent.click(screen.getByText("Custom"));
    render(
      <AddApiKeyDialog
        canSubmit
        draft={{ ...createApiKeyDraft(), expirationPreset: "custom" }}
        error=""
        modelOptions={[]}
        onChange={vi.fn()}
        onClose={vi.fn()}
        onSubmit={vi.fn()}
        saving={false}
        usdCnyRate={7.2}
      />
    );
    expect((screen.getByLabelText("Expires at") as HTMLInputElement).type).toBe("datetime-local");
  });

  it("模型限制默认收起;展开后列出模型,模型多时才出现搜索框", () => {
    mountAdd();
    const toggle = screen.getByRole("button", { name: "Model restrictions" });
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    expect(screen.queryByLabelText("prov/m1")).toBeNull();

    fireEvent.click(toggle);
    expect(toggle.getAttribute("aria-expanded")).toBe("true");
    expect(screen.getByLabelText("prov/m1")).toBeTruthy();
    expect(screen.getByLabelText("prov/m2")).toBeTruthy();
    expect(screen.queryByLabelText("Search models")).toBeNull();
  });

  it("候选模型超过 8 个时,展开后带搜索框", () => {
    mountAdd({ modelOptions: Array.from({ length: 9 }, (_, index) => `prov/m${index}`) });
    fireEvent.click(screen.getByRole("button", { name: "Model restrictions" }));
    const search = screen.getByLabelText("Search models") as HTMLInputElement;
    fireEvent.change(search, { target: { value: "m8" } });
    expect(screen.getByLabelText("prov/m8")).toBeTruthy();
    expect(screen.queryByLabelText("prov/m7")).toBeNull();
  });

  it("提交进行中时按钮禁用", () => {
    mountAdd({ saving: true });
    expect((screen.getByText("Add") as HTMLButtonElement).disabled).toBe(true);
  });
});

describe("EditApiKeyDialog", () => {
  const key = {
    createdAt: "2026-11-05T10:00:00.000Z",
    expiresAt: "2026-12-05T10:00:00.000Z",
    id: "key_1",
    key: "sk-test",
    models: ["prov/m1", "prov/m2"],
    name: "ZCode"
  };

  it("按创建时间推断回「30 天」档位,而不是「自定义」", () => {
    render(
      <EditApiKeyDialog
        canSubmit
        draft={createApiKeyEditDraft(key)}
        error=""
        keyId="key_1"
        modelOptions={["prov/m1", "prov/m2", "prov/m3"]}
        onChange={vi.fn()}
        onClose={vi.fn()}
        onSubmit={vi.fn()}
        saving={false}
        usdCnyRate={7.2}
      />
    );
    expect(screen.getByText("30 days").getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByText("Custom").getAttribute("aria-pressed")).toBe("false");
  });

  it("已配置的事实不藏进折叠:设了模型限制时默认展开并显示数量", () => {
    render(
      <EditApiKeyDialog
        canSubmit
        draft={createApiKeyEditDraft(key)}
        error=""
        keyId="key_1"
        modelOptions={["prov/m1", "prov/m2", "prov/m3"]}
        onChange={vi.fn()}
        onClose={vi.fn()}
        onSubmit={vi.fn()}
        saving={false}
        usdCnyRate={7.2}
      />
    );
    const toggle = screen.getByRole("button", { name: "Model restrictions" });
    expect(toggle.getAttribute("aria-expanded")).toBe("true");
    expect(screen.getByText("2 models")).toBeTruthy();
    expect(checkboxState("prov/m1")).toBe("true");
    expect(checkboxState("prov/m2")).toBe("true");
    expect(checkboxState("prov/m3")).toBe("false");
  });

  it("已不存在的已选模型保留在列表里并标 amber 提示", () => {
    render(
      <EditApiKeyDialog
        canSubmit
        draft={createApiKeyEditDraft({ ...key, models: ["prov/renamed"] })}
        error=""
        keyId="key_1"
        modelOptions={["prov/m1"]}
        onChange={vi.fn()}
        onClose={vi.fn()}
        onSubmit={vi.fn()}
        saving={false}
        usdCnyRate={7.2}
      />
    );
    expect(checkboxState("prov/renamed")).toBe("true");
    expect(screen.getByText("prov/renamed").getAttribute("title")).toContain("No longer exists");
  });
});

describe("ApiKeyCreatedDialog", () => {
  it("标题只出现一次;文案与实际一致(随时可查看 / 复制)", () => {
    render(<ApiKeyCreatedDialog apiKeyName="ZCode" apiKeyValue="sk-fresh-key" onClose={vi.fn()} />);
    expect(screen.getAllByText("Routing key created")).toHaveLength(1);
    expect(screen.getByText("You can view or copy this key anytime from the list.")).toBeTruthy();
    expect(screen.queryByText(/may not be shown again/)).toBeNull();
    expect(screen.getByText("sk-fresh-key")).toBeTruthy();
  });
});

afterEach(() => {
  vi.useRealTimers();
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: undefined });
});
