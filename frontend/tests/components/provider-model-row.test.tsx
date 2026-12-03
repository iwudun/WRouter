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

async function mountRow(provider: GatewayProviderConfig) {
  container = document.createElement("div");
  document.body.appendChild(container);
  root = createRoot(container);
  await act(async () => {
    root!.render(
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
  });
}

describe("ProviderModelRow 决策范围徽标", () => {
  it("同一模型可同时显示聊天协议绑定与决策徽标", async () => {
    await mountRow({
      endpoints: {
        openai_decisions: { api_base_url: "https://host/decisions", models: ["m1"], urlMode: "base" }
      },
      modelWires: { m1: "gemini_generate_content" },
      models: ["m1"],
      name: "P",
      type: "openai_chat_completions"
    });
    expect(container!.textContent).toContain("Gemini");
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
