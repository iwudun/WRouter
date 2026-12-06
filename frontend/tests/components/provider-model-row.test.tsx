import { act } from "@testing-library/react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { GatewayProviderConfig } from "@/contracts/app";
import { ProviderModelRow } from "@/pages/home/components/providers/provider-detail-panel";

let root: Root | null = null;
let container: HTMLElement | null = null;

afterEach(() => {
  root?.unmount();
  root = null;
  container?.remove();
  container = null;
});

function rowElement(provider: GatewayProviderConfig) {
  return (
    <ProviderModelRow
      checkMode={false}
      checked={false}
      index={0}
      model="m1"
      notify={vi.fn()}
      onEditModel={vi.fn()}
      onToggleCheck={vi.fn()}
      provider={provider}
      removeModel={vi.fn()}
    />
  );
}

async function mountRow(provider: GatewayProviderConfig) {
  container = document.createElement("div");
  document.body.appendChild(container);
  root = createRoot(container);
  await act(async () => {
    root!.render(rowElement(provider));
  });
}

async function rerenderRow(provider: GatewayProviderConfig) {
  await act(async () => {
    root!.render(rowElement(provider));
  });
}

describe("ProviderModelRow 决策范围与绑定徽标", () => {
  it("按输入输出类型显示模态图标转换，并替换重复的视觉徽标", async () => {
    await mountRow({
      modelContextWindow: { m1: 512000 },
      modelInputTypes: { m1: ["text", "image"] },
      modelMaxOutputTokens: { m1: 65536 },
      modelMetadata: { m1: { outputTypes: ["text", "audio"] } },
      models: ["m1"],
      name: "P",
      type: "openai_chat_completions"
    });

    const flow = container!.querySelector('[role="img"]');
    expect(flow?.getAttribute("aria-label")).toBe("Input: Text, Image; Output: Text, Audio");
    expect(flow?.querySelectorAll("svg.lucide-type")).toHaveLength(2);
    expect(flow?.querySelector("svg.lucide-image")).toBeTruthy();
    expect(flow?.querySelector("svg.lucide-audio-lines")).toBeTruthy();
    expect(flow?.querySelector("svg.lucide-arrow-right")).toBeTruthy();
    expect(container!.textContent).not.toContain("Vision");

    const modelName = Array.from(container!.querySelectorAll("span")).find((span) => span.textContent === "P/m1");
    const card = modelName?.parentElement?.parentElement?.parentElement;
    expect(card?.className).toContain("flex-col");
    expect(card?.className).toContain("rounded-md");
    expect(modelName?.parentElement?.contains(flow)).toBe(false);

    const tokenLimits = Array.from(container!.querySelectorAll('[role="img"]'))
      .find((element) => element.getAttribute("aria-label")?.startsWith("Context window"));
    expect(tokenLimits?.getAttribute("aria-label")).toBe("Context window: 512K; Max output tokens: 65.5K");
    expect(tokenLimits?.querySelector("svg.lucide-gauge")).toBeTruthy();
    expect(tokenLimits?.querySelector("svg.lucide-square-arrow-out-up-right")).toBeTruthy();
    expect(tokenLimits?.querySelector("svg.lucide-arrow-right")).toBeTruthy();
    expect(flow?.nextElementSibling).toBe(tokenLimits);
  });

  it("始终展示供应商/模型名，不显示描述第二行", async () => {
    await mountRow({
      modelDescriptions: { m1: "Hidden model description" },
      modelDisplayNames: { m1: "Friendly Model" },
      models: ["m1"],
      name: "P",
      type: "openai_chat_completions"
    });

    expect(container!.textContent).toContain("P/m1");
    expect(container!.textContent).not.toContain("Friendly Model");
    expect(container!.textContent).not.toContain("Hidden model description");
    expect(container!.querySelector('[title="P/m1"]')).toBeTruthy();
    expect(container!.querySelector('button[aria-label="Copy model name P/m1"]')).toBeTruthy();
  });

  it("未配置输入输出类型时按文本到文本展示", async () => {
    await mountRow({
      models: ["m1"],
      name: "P",
      type: "openai_chat_completions"
    });

    const flow = container!.querySelector('[role="img"]');
    expect(flow?.getAttribute("aria-label")).toBe("Input: Text; Output: Text");
    expect(flow?.querySelectorAll("svg.lucide-type")).toHaveLength(2);
  });

  it("输出类型变化时模型行模态展示随 metadata 更新", async () => {
    const provider: GatewayProviderConfig = {
      modelMetadata: { m1: { outputTypes: ["text"] } },
      models: ["m1"],
      name: "P",
      type: "openai_chat_completions"
    };
    await mountRow(provider);
    expect(container!.querySelector('[role="img"]')?.getAttribute("aria-label")).toBe("Input: Text; Output: Text");

    await rerenderRow({
      ...provider,
      modelMetadata: { m1: { outputTypes: ["text", "image"] } }
    });
    expect(container!.querySelector('[role="img"]')?.getAttribute("aria-label")).toBe("Input: Text; Output: Text, Image");
  });

  it("最大输出未填写时只显示上下文，不显示空箭头", async () => {
    await mountRow({
      modelContextWindow: { m1: 512000 },
      models: ["m1"],
      name: "P",
      type: "openai_chat_completions"
    });

    const tokenLimits = Array.from(container!.querySelectorAll('[role="img"]'))
      .find((element) => element.getAttribute("aria-label")?.startsWith("Context window"));
    expect(tokenLimits?.getAttribute("aria-label")).toBe("Context window: 512K");
    expect(tokenLimits?.className).toContain("ml-3");
    expect(tokenLimits?.querySelector("svg.lucide-gauge")).toBeTruthy();
    expect(tokenLimits?.querySelector("svg.lucide-square-arrow-out-up-right")).toBeNull();
    expect(tokenLimits?.querySelector("svg.lucide-arrow-right")).toBeNull();
  });

  it("最大输出变化时模型卡片随 token 配置更新", async () => {
    const provider: GatewayProviderConfig = {
      modelContextWindow: { m1: 512000 },
      modelMaxOutputTokens: { m1: 65536 },
      models: ["m1"],
      name: "P",
      type: "openai_chat_completions"
    };
    await mountRow(provider);

    await rerenderRow({
      ...provider,
      modelMaxOutputTokens: { m1: 131072 }
    });
    const tokenLimits = Array.from(container!.querySelectorAll('[role="img"]'))
      .find((element) => element.getAttribute("aria-label")?.startsWith("Context window"));
    expect(tokenLimits?.getAttribute("aria-label")).toBe("Context window: 512K; Max output tokens: 131.1K");
  });

  it("同一模型可同时显示聊天协议绑定与显式决策协议绑定", async () => {
    await mountRow({
      decisionModelWires: { m1: "systemone" },
      endpoints: {
        systemone: { api_base_url: "https://host/systemone", models: ["m1"], urlMode: "base" }
      },
      modelWires: { m1: "gemini_generate_content" },
      models: ["m1"],
      name: "P",
      type: "openai_chat_completions"
    });
    expect(container!.textContent).toContain("Gemini");
    expect(container!.textContent).toContain("System One");
  });

  it("仅决策端点范围覆盖时显示弱化决策徽标", async () => {
    await mountRow({
      endpoints: {
        openai_decisions: { api_base_url: "https://host/decisions", models: ["m1"], urlMode: "base" }
      },
      models: ["m1"],
      name: "P",
      type: "openai_chat_completions"
    });
    expect(container!.textContent).toContain("Decision");
  });

  it("决策端点缺省 models 时不逐行刷徽标", async () => {
    await mountRow({
      endpoints: {
        systemone: { api_base_url: "https://host/systemone", urlMode: "base" }
      },
      models: ["m1"],
      name: "P",
      type: "openai_chat_completions"
    });
    expect(container!.textContent).not.toContain("Decision");
  });
});
