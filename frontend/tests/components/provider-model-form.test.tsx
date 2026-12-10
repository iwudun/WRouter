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
  configuredDecisionWires?: Parameters<typeof ModelFormDialog>[0]["configuredDecisionWires"];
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
      configuredDecisionWires={overrides.configuredDecisionWires}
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

function labelWithText(text: string, parent: ParentNode = container!): HTMLLabelElement | undefined {
  return Array.from(parent.querySelectorAll("label")).find(
    (label) => label.textContent?.trim() === text
  );
}

function labelsWithText(text: string): HTMLLabelElement[] {
  return Array.from(container!.querySelectorAll("label")).filter(
    (label) => label.textContent?.trim() === text
  );
}

function sectionWithText(text: string): HTMLElement | undefined {
  return Array.from(container!.querySelectorAll<HTMLElement>('section:not([role="dialog"])')).find(
    (section) => section.textContent?.includes(text)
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
      capabilities: [],
      contextWindow: 1000000,
      inputTypes: ["text"],
      maxOutputTokens: 128000,
      outputTypes: ["text"],
      price: undefined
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

  it("聊天/决策绑定 Tab 独立编辑并同时保存", async () => {
    const onSave = vi.fn();
    await mountDialog({
      configuredDecisionWires: ["openai_decisions", "systemone"],
      configuredWires: ["openai_responses"],
      initial: {
        apiFormat: "openai_responses",
        contextWindow: 200000,
        decisionApiFormat: "openai_decisions",
        inputTypes: ["text"],
        maxOutputTokens: 8192,
        name: "m1"
      },
      mode: "edit",
      onSave
    });

    expect(container!.querySelector<HTMLSelectElement>('select[aria-label="Protocol binding"]')?.value).toBe("openai_responses");
    const tablist = container!.querySelector<HTMLElement>('[role="tablist"]')!;
    expect(tablist.parentElement?.parentElement?.textContent).toContain("Protocol binding");
    expect(tablist.parentElement?.parentElement?.className).not.toContain("justify-between");
    await act(async () => fireEvent.click(buttonWithText("Decision")!));
    const decisionSelect = container!.querySelector<HTMLSelectElement>('select[aria-label="Decision protocol binding"]')!;
    expect(decisionSelect.value).toBe("openai_decisions");
    expect(Array.from(decisionSelect.options).map((option) => option.value)).toEqual(["", "openai_decisions", "systemone"]);
    fireEvent.change(decisionSelect, { target: { value: "systemone" } });
    fireEvent.click(buttonWithText("Save")!);

    expect(onSave).toHaveBeenCalledWith("m1", expect.objectContaining({
      apiFormat: "openai_responses",
      decisionApiFormat: "systemone"
    }));
  });

  it("Gemini 两种线格式进入协议绑定下拉", async () => {
    await mountDialog({ configuredWires: ["openai_chat_completions", "gemini_generate_content", "gemini_interactions"] });
    const formatSelect = container!.querySelector<HTMLSelectElement>("select[aria-label='Protocol binding']");
    expect(formatSelect).toBeTruthy();
    expect(Array.from(formatSelect!.options).some((option) => option.value === "gemini_generate_content")).toBe(true);
    expect(Array.from(formatSelect!.options).some((option) => option.value === "gemini_interactions")).toBe(true);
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
      initial: {
        contextWindow: 200000,
        inputTypes: ["text", "image"],
        maxOutputTokens: 8192,
        metadata: { capabilities: ["reasoning", "toolCall"], outputTypes: ["image"] },
        name: "m1"
      },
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
      capabilities: ["reasoning", "toolCall"],
      contextWindow: 200000,
      inputTypes: ["text", "image"],
      maxOutputTokens: 8192,
      outputTypes: ["image"],
      price: undefined
    });
  });

  it("输入类型不再提供 PDF，输入输出选项显示对应模态图标", async () => {
    await mountDialog();
    expect(labelWithText("PDF")).toBeUndefined();

    const expectedIcons: Record<string, string> = {
      Text: "lucide-type",
      Image: "lucide-image",
      Video: "lucide-video",
      Audio: "lucide-audio-lines",
      Vector: "lucide-waypoints"
    };
    for (const [label, iconClass] of Object.entries(expectedIcons)) {
      const labels = labelsWithText(label);
      expect(labels.length).toBeGreaterThan(0);
      for (const option of labels) {
        expect(option.querySelector(`svg.${iconClass}`)).toBeTruthy();
      }
    }
  });

  it("输出类型至少选一项，能力可多选并随模型保存", async () => {
    const onSave = vi.fn();
    await mountDialog({ onSave });
    fireEvent.change(container!.querySelector<HTMLInputElement>("input[placeholder='Model name']")!, { target: { value: "m1" } });

    const outputSection = sectionWithText("Output types")!;
    const capabilitySection = sectionWithText("Model capabilities")!;
    fireEvent.click(labelWithText("Text", outputSection)!.querySelector("input")!);
    expect(buttonWithText("Add")?.disabled).toBe(true);
    expect(container!.textContent).toContain("Select at least one output type");

    fireEvent.click(labelWithText("Image", outputSection)!.querySelector("input")!);
    fireEvent.click(labelWithText("Tool calling", capabilitySection)!.querySelector("input")!);
    fireEvent.click(labelWithText("Structured output", capabilitySection)!.querySelector("input")!);
    expect(buttonWithText("Add")?.disabled).toBe(false);
    fireEvent.click(buttonWithText("Add")!);

    expect(onSave).toHaveBeenCalledWith("m1", expect.objectContaining({
      capabilities: ["toolCall", "structuredOutput"],
      outputTypes: ["image"]
    }));
  });

  it("弹窗限制最大高度，内容区可滚动，币种使用分段控件", async () => {
    await mountDialog();
    const dialog = container!.querySelector<HTMLElement>('[role="dialog"]')!;
    expect(dialog.className).toContain("max-h-[min(640px,calc(100dvh-1.5rem))]");
    expect(dialog.querySelector(".overflow-y-auto")).toBeTruthy();

    const currencyGroup = container!.querySelector<HTMLElement>('[role="group"][aria-label="Pricing"]')!;
    expect(currencyGroup.className).toContain("rounded-[7px]");
    expect(currencyGroup.className).toContain("bg-muted");
    expect(buttonWithText("CNY")?.getAttribute("aria-pressed")).toBe("true");
    expect(buttonWithText("CNY")?.className).toContain("bg-background");
    expect(container!.textContent).not.toContain("Output types hint");
    expect(container!.textContent).not.toContain("Model capabilities hint");
    expect(sectionWithText("Output types")?.querySelector('[tabindex="0"]')).toBeTruthy();
  });
});
