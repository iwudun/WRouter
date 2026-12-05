// K6/K7 (方案 20260905_02;2026-09-06 四轮调整):API密钥多密钥区块组件测试
// (并入详情面板 API key 章节;健康态 stats 由面板查询后经 props 下发)。
//  - 历史数据兼容:挂载时为无名称存量密钥补默认名「密钥 N」;
//  - 徽章渲染 冷却中(剩余时间) / 正常 / 禁用;解冷却触发 stats 重取;
//  - 固定模式单启用走 setProviderFixedKey 单次写入;负载均衡自由启停;
//  - 密钥名称/密钥/权重行内编辑:眼睛切明文、保存更新、空值保留原密钥;
//  - 名称不可重名;删除/weight 提交走 setProviderAccounts。
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, waitFor } from "@testing-library/react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { GatewayProviderConfig, ProviderCredentialAccountStat, ProviderCredentialStats } from "@/contracts/app";
import { ProviderApiKeysSection } from "@/pages/home/components/providers/provider-api-keys";
import { mockWindowWr } from "../helpers/mockWindowWr";

const statsPayload: ProviderCredentialStats = {
  providers: [
    {
      providerId: "p1",
      accounts: [
        { accountId: "a1", cooldownRemainingMs: 45_000, cooldownReason: "HTTP 429", lastStatusCode: 429, state: "cooling" },
        { accountId: "a2", cooldownRemainingMs: 0, state: "ok" }
      ]
    }
  ]
};

function statsMap(payload: ProviderCredentialStats, providerId = "p1"): Map<string, ProviderCredentialAccountStat> {
  const map = new Map<string, ProviderCredentialAccountStat>();
  for (const stat of payload.providers.find((item) => item.providerId === providerId)?.accounts ?? []) {
    map.set(stat.accountId, stat);
  }
  return map;
}

const provider: GatewayProviderConfig = {
  accounts: [
    { api_key: "sk-main-plaintext", enabled: true, id: "a1", label: "Main", priority: 0, weight: 2 },
    { enabled: true, id: "a2", label: "Backup", priority: 0, weight: 1 },
    { enabled: false, id: "a3", label: "Off", priority: 0, weight: 1 }
  ],
  credentialStrategy: "first",
  id: "p1",
  models: ["model-a"],
  name: "P1"
};

function makeProps(config: GatewayProviderConfig = provider) {
  return {
    index: 0,
    notify: vi.fn(),
    onStatsRefetch: vi.fn(async () => {}),
    provider: config,
    setProviderAccounts: vi.fn(),
    setProviderFixedKey: vi.fn(),
    statsByAccountId: statsMap(statsPayload),
    statsFetchedAt: Date.now()
  };
}

let root: Root | null = null;
let container: HTMLElement | null = null;

function mountSection(props: ReturnType<typeof makeProps>) {
  mockWindowWr({
    clearCredentialCooldown: vi.fn(async () => ({ accountId: "a1", cleared: true, providerId: "p1" }))
  });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: Infinity } } });
  container = document.createElement("div");
  document.body.appendChild(container);
  root = createRoot(container);
  root.render(
    <QueryClientProvider client={client}>
      <ProviderApiKeysSection {...props} />
    </QueryClientProvider>
  );
  return container;
}

function findButtonByAriaLabel(label: string, scope: HTMLElement = container!) {
  const button = Array.from(scope.querySelectorAll<HTMLButtonElement>("button")).find(
    (element) => element.getAttribute("aria-label") === label
  );
  expect(button, `button "${label}" not found`).toBeTruthy();
  return button!;
}

function findButtonByText(text: string, scope: HTMLElement = document.body) {
  const button = Array.from(scope.querySelectorAll<HTMLButtonElement>("button")).find(
    (element) => element.textContent?.trim() === text
  );
  expect(button, `button "${text}" not found`).toBeTruthy();
  return button!;
}

function rowActionButtons(scope: HTMLElement = container!) {
  return Array.from(scope.querySelectorAll<HTMLButtonElement>("button")).filter(
    (element) => element.getAttribute("aria-label") === "API key actions"
  );
}

function findSwitch(checked: boolean, scope: HTMLElement = container!) {
  const toggle = Array.from(
    scope.querySelectorAll<HTMLInputElement>('input[role="switch"][title="Key status"]')
  ).find((element) => element.getAttribute("aria-checked") === String(checked));
  expect(toggle, `switch checked=${checked} not found`).toBeTruthy();
  return toggle!;
}

afterEach(() => {
  root?.unmount();
  root = null;
  container?.remove();
  container = null;
  document.body.innerHTML = "";
  vi.restoreAllMocks();
});

describe("ProviderApiKeysSection (K6/K7)", () => {
  it("历史数据兼容:挂载时为无名称的存量密钥补默认名「密钥 N」", async () => {
    const unlabeled: GatewayProviderConfig = {
      ...provider,
      accounts: [
        { api_key: "sk-1", enabled: true, id: "a1" },
        { enabled: true, id: "a2" },
        { enabled: false, id: "a3", label: "Backup" }
      ]
    };
    const props = makeProps(unlabeled);
    mountSection(props);
    await waitFor(() => {
      expect(props.setProviderAccounts).toHaveBeenCalled();
    });
    const filled = props.setProviderAccounts.mock.calls.at(-1)![1];
    // 测试环境语言为 en → 词条 "Key label" = "Key"。
    expect(filled.find((account: { id?: string }) => account.id === "a1").label).toBe("Key 1");
    expect(filled.find((account: { id?: string }) => account.id === "a2").label).toBe("Key 2");
    expect(filled.find((account: { id?: string }) => account.id === "a3").label).toBe("Backup");
    // (输入框回显依赖 provider prop 回流,单测 mock 不回流,不在此断言。)
  });

  it("徽章显示 冷却中(剩余时间+原因)/正常/禁用;stats 由 props 下发", async () => {
    const c = mountSection(makeProps());
    await waitFor(() => {
      expect(c.textContent).toContain("Cooling down");
      expect(c.textContent).toContain("Healthy");
    });
    // 冷却徽章带剩余时间与原因(title);禁用徽章取自配置而非 stats。
    // (状态列外层还有包裹 span,按 title 定位 Badge 本体。)
    const coolingBadge = Array.from(c.querySelectorAll("span")).find((element) =>
      element.getAttribute("title")?.includes("HTTP 429")
    );
    expect(coolingBadge?.textContent).toMatch(/Cooling down \d+:\d\d/);
    expect(c.textContent).toContain("Disabled");
  });

  it("密钥掩码居中显示并保留更长前缀", async () => {
    const c = mountSection(makeProps());

    const key = provider.accounts![0].api_key!;
    const expectedMask = `${"•".repeat(key.length - 4)}${key.slice(-4)}`;
    await waitFor(() => {
      expect(c.textContent).toContain(expectedMask);
    });
    const masked = c.querySelector('button[aria-label="Edit API key"]');
    expect(masked?.className).toContain("text-center");
    expect(masked?.textContent).toBe(expectedMask);
    expect(masked?.textContent?.length).toBe(key.length);
  });

  it("「立即解冷却」调用 clearCredentialCooldown 并触发 stats 重取", async () => {
    const props = makeProps();
    const c = mountSection(props);

    await waitFor(() => {
      expect(c.textContent).toContain("Cooling down");
    });
    fireEvent.click(rowActionButtons(c)[0]);
    fireEvent.click(findButtonByAriaLabel("Clear cooldown", document.body));

    await waitFor(() => {
      expect(props.notify).toHaveBeenCalledWith("Cooldown cleared");
    });
    expect(props.onStatsRefetch).toHaveBeenCalledTimes(1);
  });

  it("固定密钥模式单启用:走 setProviderFixedKey 单次写入(修双写覆盖);负载均衡自由启停", async () => {
    // 固定密钥(first):a3 开启 → 单次 setProviderFixedKey(a3)。
    const props = makeProps();
    const c = mountSection(props);
    await waitFor(() => {
      expect(c.querySelector('input[role="switch"]')).toBeTruthy();
    });
    fireEvent.click(findSwitch(false));
    expect(props.setProviderFixedKey).toHaveBeenCalledWith(0, "a3");

    // 负载均衡(balanced):开关只翻转本行(setProviderAccounts),不触碰固定记忆。
    const balancedProps = makeProps({ ...provider, credentialStrategy: "balanced" });
    const balancedView = mountSection(balancedProps);
    await waitFor(() => {
      expect(balancedView.querySelector('input[role="switch"]')).toBeTruthy();
    });
    fireEvent.click(findSwitch(false, balancedView));
    const balanced = balancedProps.setProviderAccounts.mock.calls.at(-1)![1];
    expect(balanced.find((account: { id?: string }) => account.id === "a3").enabled).toBe(true);
    expect(balanced.find((account: { id?: string }) => account.id === "a1").enabled).toBe(true);
    expect(balancedProps.setProviderFixedKey).not.toHaveBeenCalled();
  });

  it("密钥名称行内编辑:重名时禁止保存,合法名称直接提交", async () => {
    const props = makeProps();
    const c = mountSection(props);
    await waitFor(() => {
      expect(c.querySelectorAll('button[aria-label="Key name"]').length).toBe(3);
    });

    fireEvent.click(c.querySelectorAll('button[aria-label="Key name"]')[1]);
    const labelInput = c.querySelector<HTMLInputElement>('input[aria-label="Key name"]');
    expect(labelInput).toBeTruthy();

    const callsBefore = props.setProviderAccounts.mock.calls.length;
    fireEvent.change(labelInput!, { target: { value: "Main" } });
    expect(findButtonByAriaLabel("Save", c).disabled).toBe(true);
    expect(props.setProviderAccounts.mock.calls.length).toBe(callsBefore);

    fireEvent.change(labelInput!, { target: { value: "Spare" } });
    fireEvent.click(findButtonByAriaLabel("Save", c));
    const renamed = props.setProviderAccounts.mock.calls.at(-1)![1];
    expect(renamed.find((account: { id?: string }) => account.id === "a2").label).toBe("Spare");
  });

  it("密钥行内编辑:眼睛切明文,保存更新,空值保留原密钥", async () => {
    const props = makeProps();
    const c = mountSection(props);
    await waitFor(() => {
      expect(c.querySelector('button[aria-label="Edit API key"]')).toBeTruthy();
    });

    fireEvent.click(c.querySelector('button[aria-label="Edit API key"]')!);
    const keyInput = c.querySelector<HTMLInputElement>('input[aria-label="API key"]');
    expect(keyInput?.getAttribute("type")).toBe("password");
    fireEvent.click(findButtonByAriaLabel("Show", c));
    expect(keyInput?.getAttribute("type")).toBe("text");
    fireEvent.click(findButtonByAriaLabel("Hide", c));
    expect(keyInput?.getAttribute("type")).toBe("password");

    fireEvent.change(keyInput!, { target: { value: "sk-replaced" } });
    fireEvent.click(findButtonByAriaLabel("Save", c));
    const replaced = props.setProviderAccounts.mock.calls.at(-1)![1];
    expect(replaced.find((account: { id?: string }) => account.id === "a1").api_key).toBe("sk-replaced");

    const callsBefore = props.setProviderAccounts.mock.calls.length;
    fireEvent.click(c.querySelector('button[aria-label="Edit API key"]')!);
    const emptyKeyInput = c.querySelector<HTMLInputElement>('input[aria-label="API key"]');
    fireEvent.change(emptyKeyInput!, { target: { value: "" } });
    fireEvent.click(findButtonByAriaLabel("Save", c));
    expect(props.setProviderAccounts.mock.calls.length).toBe(callsBefore);
  });

  it("删除需确认:菜单触发,确认后才移除", async () => {
    const props = makeProps();
    const c = mountSection(props);
    await waitFor(() => {
      expect(rowActionButtons(c).length).toBe(3);
    });

    fireEvent.click(rowActionButtons(c)[0]);
    expect(document.querySelector('[role="menuitem"][aria-label="Edit API key"]')).toBeNull();
    fireEvent.click(findButtonByAriaLabel("Remove key", document.body));
    expect(props.setProviderAccounts).not.toHaveBeenCalled();
    expect(document.body.textContent).toContain("Delete this API key from the provider?");
    fireEvent.click(findButtonByText("Delete"));
    await waitFor(() => {
      expect(props.setProviderAccounts).toHaveBeenCalled();
    });
    const removed = props.setProviderAccounts.mock.calls.at(-1)![1];
    expect(removed.map((account: { id?: string }) => account.id)).toEqual(["a2", "a3"]);

    const grips = c.querySelectorAll('[aria-label="Drag to reorder"]');
    expect(grips.length).toBe(3);
  });

  it("负载均衡权重通过行内编辑提交", async () => {
    const props = makeProps({ ...provider, credentialStrategy: "balanced" });
    const c = mountSection(props);
    await waitFor(() => {
      expect(c.querySelector('button[aria-label="Weight"]')).toBeTruthy();
    });

    fireEvent.click(c.querySelector('button[aria-label="Weight"]')!);
    const weightInput = c.querySelector<HTMLInputElement>('input[aria-label="Weight"]');
    expect(weightInput).toBeTruthy();
    fireEvent.change(weightInput!, { target: { value: "7" } });
    fireEvent.click(findButtonByAriaLabel("Save", c));
    const weighted = props.setProviderAccounts.mock.calls.at(-1)![1];
    expect(weighted.find((account: { id?: string }) => account.id === "a1").weight).toBe(7);
  });
});
