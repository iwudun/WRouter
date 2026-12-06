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
  { id: "provider-1", models: ["model-a"], name: "Provider A" }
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
    const name = screen.getByText("ZCode");
    const row = name.parentElement!;
    expect(row.children[0]).toBe(name);
    const keyGroup = row.children[1];
    expect(keyGroup.children[0].textContent).toBe("sk-quick****secret");
    expect(keyGroup.children[1].tagName).toBe("BUTTON");
    expect(row.children[2].textContent).toBe("启用");
  });

  it("模型复制按钮紧邻模型名称", () => {
    mountView();
    fireEvent.click(screen.getByRole("tab", { name: /3、获取模型/ }));
    const model = screen.getByText("Provider A/model-a");
    const row = model.parentElement!;
    expect(row.children[0]).toBe(model);
    expect(row.children[1].tagName).toBe("BUTTON");
  });
});
