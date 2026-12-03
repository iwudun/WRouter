// 添加/编辑模型弹窗(手填路径)。20261201:「获取模型」面板已移到模型列表
// 标题行(见 provider-models-fetch.test.tsx),这里钉住表单本身的行为:
//  - 新增模式默认元数据(上下文窗口 1000000 / 最大输出 128000 / 仅文本);
//  - 重名内联拦截、禁用确认按钮;
//  - 编辑模式回填并按新名称保存;
//  - 表单里不再出现「获取模型」入口。
import { act, fireEvent, waitFor } from "@testing-library/react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ModelFormDialog, type ModelFormFields } from "@/pages/home/components/providers/provider-model-form";

let root: Root | null = null;
let container: HTMLElement | null = null;

async function mountDialog(overrides: {
  configuredWires?: Parameters<typeof ModelFormDialog>[0]["configuredWires"];
  existingModels?: string[];
  initial?: Parameters<typeof ModelFormDialog>[0]["initial"];
  mode?: "add" | "edit";
  onSave?: (name: string, fields: ModelFormFields) => void;
} = {}) {
  container = document.createElement("div");
  document.body.appendChild(container);
  root = createRoot(container);
  root.render(
    <ModelFormDialog
      configuredWires={overrides.configuredWires}
      existingModels={overrides.existingModels ?? []}
      initial={overrides.initial}
      mode={overrides.mode ?? "add"}
      onClose={() => undefined}
      onSave={overrides.onSave ?? (() => undefined)}
      open
    />
  );
  // 字段在「open 上升沿」的挂载 effect 里初始化(passive effect 异步调度),
  // 挂载后必须等它跑完再交互,否则输入会被初始化重置。
  await act(async () => { await Promise.resolve(); });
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

describe("ModelFormDialog", () => {
  it("新增:默认元数据随模型名一起提交,不再提供「获取模型」入口", async () => {
    const onSave = vi.fn();
    await mountDialog({ onSave });
    expect(buttonWithText("Fetch models")).toBeUndefined();

    const nameInput = container!.querySelector<HTMLInputElement>("input[placeholder='Model name']");
    fireEvent.change(nameInput!, { target: { value: "m1" } });
    await waitFor(() => {
      expect(buttonWithText("Add")?.disabled).toBe(false);
    });
    fireEvent.click(buttonWithText("Add")!);

    expect(onSave).toHaveBeenCalledTimes(1);
    expect(onSave).toHaveBeenCalledWith("m1", {
      contextWindow: 1000000,
      inputTypes: ["text"],
      maxOutputTokens: 128000
    });
  });

  it("多协议时在表单中选择 API 格式并随模型保存", async () => {
    const onSave = vi.fn();
    await mountDialog({
      configuredWires: ["openai_chat_completions", "openai_responses"],
      onSave
    });
    const nameInput = container!.querySelector<HTMLInputElement>("input[placeholder='Model name']");
    fireEvent.change(nameInput!, { target: { value: "m1" } });
    const formatSelect = container!.querySelector<HTMLSelectElement>("select[aria-label='Protocol binding']");
    expect(formatSelect).toBeTruthy();
    fireEvent.change(formatSelect!, { target: { value: "openai_responses" } });
    fireEvent.click(buttonWithText("Add")!);
    expect(onSave).toHaveBeenCalledWith("m1", expect.objectContaining({ apiFormat: "openai_responses" }));
  });

  it("Gemini 进入协议绑定下拉", async () => {
    await mountDialog({ configuredWires: ["openai_chat_completions", "gemini_generate_content"] });
    const formatSelect = container!.querySelector<HTMLSelectElement>("select[aria-label='Protocol binding']");
    expect(formatSelect).toBeTruthy();
    expect(Array.from(formatSelect!.options).some((option) => option.value === "gemini_generate_content")).toBe(true);
    expect(Array.from(formatSelect!.options).some((option) => option.value === "openai_decisions")).toBe(false);
  });

  it("单端点供应商也显示协议绑定章节", async () => {
    await mountDialog({ configuredWires: ["openai_chat_completions"] });
    const formatSelect = container!.querySelector<HTMLSelectElement>("select[aria-label='Protocol binding']");
    expect(formatSelect).toBeTruthy();
    expect(container!.textContent).toContain("Protocol binding");
  });

  it("重名内联拦截:按钮保持禁用且显示错误", async () => {
    const onSave = vi.fn();
    await mountDialog({ existingModels: ["m1"], onSave });
    const nameInput = container!.querySelector<HTMLInputElement>("input[placeholder='Model name']");
    fireEvent.change(nameInput!, { target: { value: "m1" } });
    await waitFor(() => {
      expect(container!.textContent).toContain("Model name already exists.");
    });
    expect(buttonWithText("Add")?.disabled).toBe(true);
    expect(onSave).not.toHaveBeenCalled();
  });

  it("编辑:回填已有元数据,按新名称保存", async () => {
    const onSave = vi.fn();
    await mountDialog({
      existingModels: ["m1"],
      initial: { contextWindow: 200000, inputTypes: ["text", "image"], maxOutputTokens: 8192, name: "m1" },
      mode: "edit",
      onSave
    });
    const nameInput = container!.querySelector<HTMLInputElement>("input[placeholder='Model name']");
    expect(nameInput!.value).toBe("m1");
    fireEvent.change(nameInput!, { target: { value: "m2" } });
    await waitFor(() => {
      expect(buttonWithText("Save")?.disabled).toBe(false);
    });
    fireEvent.click(buttonWithText("Save")!);
    expect(onSave).toHaveBeenCalledWith("m2", {
      contextWindow: 200000,
      inputTypes: ["text", "image"],
      maxOutputTokens: 8192
    });
  });
});
