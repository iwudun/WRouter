import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { QuickstartView } from "@/pages/home/components/quickstart";
import { AppI18nContext } from "@/pages/home/shared/i18n";
import { appCopy } from "@/pages/home/shared/i18n";
import type { ApiKeyListItem } from "@/pages/home/shared/types";
import type { GatewayProviderConfig } from "@/contracts/app";

const apiKey: ApiKeyListItem = {
  createdAt: "2026-12-02T12:00:00.000Z",
  enabled: true,
  index: 0,
  key: {
    createdAt: "2026-12-02T12:00:00.000Z",
    enabled: true,
    id: "key-1",
    key: "sk-quickstart-secret",
    name: "ZCode"
  },
  keyValue: "sk-quickstart-secret",
  masked: "sk-quick****secret",
  models: [],
  name: "ZCode"
};

const providers: GatewayProviderConfig[] = [
  {
    id: "provider-1",
    modelContextWindow: { "model-a": 512000 },
    modelInputTypes: { "model-a": ["text", "image"] },
    modelMaxOutputTokens: { "model-a": 65536 },
    modelMetadata: { "model-a": { outputTypes: ["text"] } },
    modelPrices: { "model-a": { currency: "CNY", inputPerMillion: 1, outputPerMillion: 2 } },
    models: ["model-a"],
    name: "Provider A"
  },
  { id: "provider-2", models: ["model-b"], name: "Provider B" }
];

function mountView() {
  const props = {
    apiKeys: [apiKey],
    endpoint: "http://127.0.0.1:3460",
    onOpenApiKeys: vi.fn(),
    onOpenCallLogs: vi.fn(),
    onOpenProviders: vi.fn(),
    onOpenSettings: vi.fn(),
    providers,
    running: true
  };
  render(
    <AppI18nContext.Provider value={appCopy.zh}>
      <QuickstartView {...props} />
    </AppI18nContext.Provider>
  );
  return props;
}

describe("QuickstartView", () => {
  it("顶部三张卡片的管理按钮分别跳转地址、密钥与模型页面", () => {
    const props = mountView();
    fireEvent.click(screen.getByRole("button", { name: "管理地址" }));
    fireEvent.click(screen.getByRole("button", { name: "管理密钥" }));
    fireEvent.click(screen.getByRole("button", { name: "管理模型" }));
    expect(props.onOpenSettings).toHaveBeenCalledTimes(1);
    expect(props.onOpenApiKeys).toHaveBeenCalledTimes(1);
    expect(props.onOpenProviders).toHaveBeenCalledTimes(1);
  });

  it("网关地址与协议端点的复制按钮紧邻对应内容", () => {
    mountView();
    const endpointLabel = screen.getByText("网关地址");
    const endpointGroup = endpointLabel.parentElement!.lastElementChild!;
    expect(endpointGroup.children[0].textContent).toBe("http://127.0.0.1:3460");
    expect(endpointGroup.children[1].tagName).toBe("BUTTON");

    const protocol = screen.getByText("POST http://127.0.0.1:3460/v1/chat/completions");
    const protocolGroup = protocol.parentElement!;
    expect(protocolGroup.children[0]).toBe(protocol);
    expect(protocolGroup.children[1].tagName).toBe("BUTTON");
  });

  it("路由密钥显示在条目中间,启用徽章在右边,复制按钮紧邻密钥", () => {
    mountView();
    fireEvent.click(screen.getByRole("tab", { name: /2、获取路由密钥/ }));
    expect(screen.queryByRole("button", { name: "前往路由密钥" })).toBeNull();
    const name = screen.getByText("ZCode");
    const row = name.parentElement!;
    expect(row.className).toContain("grid-cols-[minmax(0,1fr)_minmax(0,2fr)_minmax(0,1fr)]");
    expect(row.children[0]).toBe(name);
    const keyGroup = row.children[1];
    expect(keyGroup.className).toContain("justify-center");
    expect(keyGroup.children[0].textContent).toBe("sk-quick****secret");
    expect(keyGroup.children[1].tagName).toBe("BUTTON");
    expect(row.children[2].textContent).toBe("启用");
    expect(row.children[2].className).toContain("justify-self-end");
  });

  it("模型页不显示复制全部和前往模型管理按钮", () => {
    mountView();
    fireEvent.click(screen.getByRole("tab", { name: /3、获取模型/ }));
    expect(screen.queryByRole("button", { name: "复制全部" })).toBeNull();
    expect(screen.queryByRole("button", { name: "前往模型管理" })).toBeNull();
  });

  it("模型页按供应商双栏展示，可切换且复制完整模型名", () => {
    mountView();
    fireEvent.click(screen.getByRole("tab", { name: /3、获取模型/ }));
    expect(screen.getByText("模型 · 2")).toBeTruthy();

    const providerList = screen.getByLabelText("供应商");
    expect(providerList.parentElement?.className).toContain("sm:grid-cols-[240px_minmax(0,1fr)]");
    expect(screen.queryByText("Provider A · 1")).toBeNull();
    const providerA = screen.getByRole("button", { name: /Provider A/ });
    const providerB = screen.getByRole("button", { name: /Provider B/ });
    expect(providerA.getAttribute("aria-pressed")).toBe("true");
    expect(providerB.getAttribute("aria-pressed")).toBe("false");

    const modelA = screen.getByText("Provider A/model-a");
    expect(modelA.getAttribute("title")).toBe("Provider A/model-a");
    expect(screen.queryByText("model-b")).toBeNull();

    fireEvent.click(providerB);
    expect(providerB.getAttribute("aria-pressed")).toBe("true");
    expect(screen.queryByText("Provider A/model-a")).toBeNull();
    const modelB = screen.getByText("Provider B/model-b");
    expect(modelB.getAttribute("title")).toBe("Provider B/model-b");
  });

  it("局域网端点列表展示在网关地址下方，0.0.0.0 回落为本机回环", () => {
    render(
      <AppI18nContext.Provider value={appCopy.zh}>
        <QuickstartView
          apiKeys={[apiKey]}
          endpoint="http://0.0.0.0:3460"
          networkEndpoints={[
            { address: "192.168.1.10", interfaceName: "以太网", endpoint: "http://192.168.1.10:3460" }
          ]}
          onOpenApiKeys={vi.fn()}
          onOpenCallLogs={vi.fn()}
          onOpenProviders={vi.fn()}
          onOpenSettings={vi.fn()}
          providers={providers}
          running
        />
      </AppI18nContext.Provider>
    );
    expect(screen.getByText("http://127.0.0.1:3460")).toBeTruthy();
    expect(screen.queryByText("http://0.0.0.0:3460")).toBeNull();
    expect(screen.getByText("局域网地址")).toBeTruthy();
    expect(screen.getByText("http://192.168.1.10:3460")).toBeTruthy();
    expect(screen.getByText("以太网")).toBeTruthy();
  });

  it("模型条目复用管理页卡片布局与元信息，但只保留复制操作", () => {
    mountView();
    fireEvent.click(screen.getByRole("tab", { name: /3、获取模型/ }));
    const model = screen.getByText("Provider A/model-a");
    const row = model.parentElement!;
    const card = row.parentElement!;
    expect(row.children[0]).toBe(model);
    expect(row.children[1].tagName).toBe("BUTTON");
    expect(row.className).toContain("flex-1");
    expect(model.className).not.toContain("flex-1");
    expect(card.className).toContain("flex-col");
    expect(card.className).toContain("min-h-[76px]");
    expect(card.parentElement?.className).toContain("@min-[520px]:grid-cols-2");
    expect(screen.getByRole("img", { name: "输入: 文本, 图片; 输出: 文本" })).toBeTruthy();
    expect(screen.getByRole("img", { name: "上下文窗口: 51.2万; 最大输出 Token: 6.6万" })).toBeTruthy();
    expect(screen.getByText("¥1 / ¥2")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /编辑模型/ })).toBeNull();
    expect(screen.queryByRole("button", { name: /移除/ })).toBeNull();
  });
});
