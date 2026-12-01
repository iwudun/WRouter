// 20261201:模型列表标题行「获取模型」弹窗。打开即拉上游列表,搜索/多选
// 后批量入库(默认元数据由宿主补),已存在的模型禁选并标「已添加」。
import { act, fireEvent, waitFor } from "@testing-library/react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ProviderModelsFetchDialog } from "@/pages/home/components/providers/provider-models-fetch";

let root: Root | null = null;
let container: HTMLElement | null = null;

async function mountDialog(overrides: {
  existingModels?: string[];
  fetchModels?: () => Promise<string[]>;
  onAddModels?: (names: string[]) => void;
} = {}) {
  container = document.createElement("div");
  document.body.appendChild(container);
  root = createRoot(container);
  await act(async () => {
    root!.render(
      <ProviderModelsFetchDialog
        existingModels={overrides.existingModels ?? []}
        fetchModels={overrides.fetchModels ?? (async () => [])}
        onAddModels={overrides.onAddModels ?? (() => undefined)}
        onClose={() => undefined}
        open
      />
    );
  });
  return container;
}

afterEach(() => {
  if (root) {
    root.unmount();
    root = null;
  }
  container?.remove();
  container = null;
  vi.restoreAllMocks();
});

function buttonWithText(text: string): HTMLButtonElement | undefined {
  return Array.from(container!.querySelectorAll("button")).find(
    (button) => button.textContent?.trim() === text
  );
}

function checkboxes(): HTMLInputElement[] {
  return Array.from(container!.querySelectorAll<HTMLInputElement>("div.max-h-72 input[type=\"checkbox\"]"));
}

describe("ProviderModelsFetchDialog", () => {
  it("打开即拉取列表;已存在模型禁选并标已添加;多选后批量添加", async () => {
    const onAddModels = vi.fn();
    const fetchModels = vi.fn(async () => ["m1", "m2", "m3"]);
    await mountDialog({ existingModels: ["m1"], fetchModels, onAddModels });

    await waitFor(() => {
      expect(checkboxes()).toHaveLength(3);
    });
    expect(fetchModels).toHaveBeenCalledTimes(1);
    expect(checkboxes()[0]!.disabled).toBe(true);
    expect(container!.textContent).toContain("Added");
    // 未选中时确认按钮禁用。
    expect(buttonWithText("Add model")?.disabled).toBe(true);

    fireEvent.click(checkboxes()[1]!);
    fireEvent.click(checkboxes()[2]!);
    const bulk = buttonWithText("Add model (2)");
    expect(bulk).toBeDefined();
    fireEvent.click(bulk!);
    expect(onAddModels).toHaveBeenCalledWith(["m2", "m3"]);
  });

  it("Select all 只选未存在项,Clear 清空", async () => {
    await mountDialog({ existingModels: ["m1"], fetchModels: async () => ["m1", "m2", "m3"] });
    await waitFor(() => {
      expect(checkboxes()).toHaveLength(3);
    });
    fireEvent.click(buttonWithText("Select all")!);
    expect(buttonWithText("Add model (2)")).toBeDefined();
    fireEvent.click(buttonWithText("Clear")!);
    expect(buttonWithText("Add model")?.disabled).toBe(true);
  });

  it("搜索过滤 + 无匹配占位", async () => {
    await mountDialog({ fetchModels: async () => ["m1", "m2"] });
    await waitFor(() => {
      expect(checkboxes()).toHaveLength(2);
    });
    const search = container!.querySelector<HTMLInputElement>("input[placeholder='Search models']");
    fireEvent.change(search!, { target: { value: "m2" } });
    await waitFor(() => {
      expect(checkboxes()).toHaveLength(1);
    });
    fireEvent.change(search!, { target: { value: "zz" } });
    await waitFor(() => {
      expect(container!.textContent).toContain("No matching models");
    });
  });

  it("获取失败展示原因并可重试", async () => {
    const fetchModels = vi
      .fn<() => Promise<string[]>>()
      .mockRejectedValueOnce(new Error("Endpoint returned HTTP 403."))
      .mockResolvedValueOnce(["m1"]);
    await mountDialog({ fetchModels });
    await waitFor(() => {
      expect(container!.textContent).toContain("Endpoint returned HTTP 403.");
    });
    fireEvent.click(buttonWithText("Retry")!);
    await waitFor(() => {
      expect(checkboxes()).toHaveLength(1);
    });
    expect(fetchModels).toHaveBeenCalledTimes(2);
  });
});
