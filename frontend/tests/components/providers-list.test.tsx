import { act, fireEvent, render, screen } from "@testing-library/react";
import type { ComponentProps, ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { GatewayProviderConfig, ModelGroupConfig } from "@/contracts/app";
import { ProvidersView } from "@/pages/home/components/providers/providers-list";
import { fallbackConfig } from "@/pages/home/shared/fallbacks";
import { mockWindowWr } from "../helpers/mockWindowWr";

const reorderMock = vi.hoisted(() => ({
  current: null as null | {
    onReorder: (keys: string[]) => void;
    values: string[];
  }
}));

vi.mock("motion/react", async (importOriginal) => {
  const actual = await importOriginal<typeof import("motion/react")>();
  return {
    ...actual,
    Reorder: {
      Group: ({ children, onReorder, values }: {
        children: ReactNode;
        onReorder: (keys: string[]) => void;
        values: string[];
      }) => {
        reorderMock.current = { onReorder, values };
        return <div data-testid="reorder-group">{children}</div>;
      },
      Item: ({ children, value }: { children: ReactNode; value: string }) => (
        <div data-reorder-value={value}>{children}</div>
      )
    },
    useDragControls: () => ({ start: vi.fn() })
  };
});

vi.mock("@/pages/home/components/providers/provider-detail-panel", () => ({
  ProviderDetailPanel: () => null
}));

vi.mock("@/pages/home/components/providers/model-group-panel", () => ({
  ModelGroupPanel: () => null
}));

function makeProvider(id: string, name: string): GatewayProviderConfig {
  return {
    api_base_url: `https://${id}.test`,
    id,
    models: [`${id}-model`],
    name
  };
}

function makeGroup(id: string, name: string): ModelGroupConfig {
  return {
    id,
    name,
    targets: [{ model: "model", providerId: "p1" }]
  };
}

function makeProps(
  providers: GatewayProviderConfig[],
  modelGroups: ModelGroupConfig[] = []
): ComponentProps<typeof ProvidersView> {
  const handler = vi.fn();
  return {
    addModel: handler,
    addModels: handler,
    addModelGroup: vi.fn(async () => true),
    addModelGroupTarget: handler,
    addModelGroupTargetsForModelName: handler,
    addProvider: vi.fn(async () => true),
    checkProviderConnectivity: vi.fn(async () => ({ failed: [], passed: [], results: [] })),
    migrateProviderLegacyKey: handler,
    modelGroupDraft: {},
    modelGroupError: "",
    modelGroups,
    notify: handler,
    onOpenProxySettings: handler,
    onReorderModelGroups: vi.fn(),
    onReorderProviders: vi.fn(),
    openEditModelGroup: handler,
    pricingTarget: undefined,
    providerCreatedIndex: undefined,
    providers: providers.map((provider, index) => ({ index, provider })),
    proxyPresets: [],
    proxyUpstream: fallbackConfig.proxy.upstream,
    removeModel: handler,
    removeModelGroup: vi.fn(async () => true),
    removeModelGroupTarget: handler,
    removeProvider: handler,
    reorderModelGroupTargets: handler,
    setModelGroupEnabled: handler,
    setProviderAccounts: handler,
    setProviderBaseUrl: handler,
    setProviderClientFingerprint: handler,
    setProviderCreatedIndex: handler,
    setProviderCredentialMode: handler,
    setProviderDefaultEndpoint: handler,
    setProviderEnabled: handler,
    setProviderEndpointModels: handler,
    setProviderEndpoints: handler,
    setProviderFixedKey: handler,
    setProviderHeaders: handler,
    setProviderName: handler,
    setProviderProxy: handler,
    setProviderUrlMode: handler,
    updateModel: handler,
    updateModelGroupDraft: handler,
    updateModelGroupTarget: handler,
    usdCnyRate: 7.2
  };
}

function startReorder() {
  fireEvent.pointerDown(screen.getAllByLabelText("Drag to reorder")[0]!);
}

function applyOrder(keys: string[]) {
  expect(reorderMock.current).not.toBeNull();
  act(() => reorderMock.current!.onReorder(keys));
  fireEvent.pointerUp(window);
}

function itemValues() {
  return Array.from(document.querySelectorAll<HTMLElement>("[data-reorder-value]"))
    .map((element) => element.dataset.reorderValue);
}

beforeEach(() => {
  mockWindowWr();
  reorderMock.current = null;
});

describe("ProvidersView 侧栏拖拽排序", () => {
  it("供应商对象被保存链路克隆后，仍可连续两次拖拽", () => {
    const p1 = makeProvider("p1", "Provider 1");
    const p2 = makeProvider("p2", "Provider 2");
    const p3 = makeProvider("p3", "Provider 3");
    const props = makeProps([p1, p2, p3]);
    const { rerender } = render(<ProvidersView {...props} />);

    expect(reorderMock.current?.values).toEqual(["p1", "p2", "p3"]);
    expect(itemValues()).toEqual(["p1", "p2", "p3"]);

    startReorder();
    applyOrder(["p2", "p1", "p3"]);
    expect(props.onReorderProviders).toHaveBeenLastCalledWith([p2, p1, p3]);

    const refreshed = [p2, p1, p3].map((provider) => ({ ...provider, models: [...provider.models] }));
    rerender(<ProvidersView {...props} providers={refreshed.map((provider, index) => ({ index, provider }))} />);

    expect(reorderMock.current?.values).toEqual(["p2", "p1", "p3"]);
    expect(itemValues()).toEqual(["p2", "p1", "p3"]);

    startReorder();
    applyOrder(["p2", "p3", "p1"]);
    expect(props.onReorderProviders).toHaveBeenLastCalledWith([refreshed[0], refreshed[2], refreshed[1]]);
    expect(props.onReorderProviders).toHaveBeenCalledTimes(2);
  });

  it("聚合模型组对象刷新后，Reorder 身份仍保持稳定", () => {
    const g1 = makeGroup("g1", "Group 1");
    const g2 = makeGroup("g2", "Group 2");
    const g3 = makeGroup("g3", "Group 3");
    const props = makeProps([makeProvider("p1", "Provider 1")], [g1, g2, g3]);
    const { rerender } = render(<ProvidersView {...props} />);

    fireEvent.click(screen.getByRole("tab", { name: /Model groups/ }));
    expect(reorderMock.current?.values).toEqual(["g1", "g2", "g3"]);
    expect(itemValues()).toEqual(["g1", "g2", "g3"]);

    startReorder();
    applyOrder(["g3", "g1", "g2"]);
    expect(props.onReorderModelGroups).toHaveBeenLastCalledWith([g3, g1, g2]);

    const refreshed = [g3, g1, g2].map((group) => ({ ...group, targets: [...group.targets] }));
    rerender(<ProvidersView {...props} modelGroups={refreshed} />);

    expect(reorderMock.current?.values).toEqual(["g3", "g1", "g2"]);
    expect(itemValues()).toEqual(["g3", "g1", "g2"]);

    startReorder();
    applyOrder(["g3", "g2", "g1"]);
    expect(props.onReorderModelGroups).toHaveBeenLastCalledWith([refreshed[0], refreshed[2], refreshed[1]]);
    expect(vi.mocked(props.onReorderModelGroups).mock.calls).toEqual([
      [[g3, g1, g2]],
      [[refreshed[0], refreshed[2], refreshed[1]]]
    ]);
  });
});
