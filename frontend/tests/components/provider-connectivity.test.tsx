// 20261201:检测选模型改到模型列表原地多选,弹窗只负责展示结果。
// 覆盖:
//  - 结果弹窗列出可用/不可用两组模型;
//  - 模型名回显不一致(2026-12-01 降级)只作为警告展示,不影响「可用」;
//  - 报告 → 模型行徽标记录(聚合多协议结果、保留警告)。
import { act } from "@testing-library/react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  ProviderConnectivityResultDialog,
  modelCheckRecordsFromReport
} from "@/pages/home/components/providers/provider-connectivity";
import type { ProviderConnectivityCheckReport } from "@/pages/home/shared/types";

const report: ProviderConnectivityCheckReport = {
  failed: [
    {
      message: "HTTP 404",
      model: "model-b",
      protocols: [
        {
          endpoint: "https://example.test/v1/chat/completions",
          message: "HTTP 404",
          protocol: "openai_chat_completions",
          status: 404,
          supported: false
        }
      ],
      supported: false
    }
  ],
  passed: [
    {
      message: "HTTP 200",
      model: "model-a",
      protocols: [
        {
          endpoint: "https://example.test/v1/chat/completions",
          message: "HTTP 200",
          protocol: "openai_chat_completions",
          status: 200,
          supported: true,
          usage: { completion_tokens: 1, prompt_tokens: 3 },
          warning: "Upstream echoed model 'alias-a' instead of requested 'model-a'."
        }
      ],
      supported: true
    }
  ],
  results: []
};

let root: Root | null = null;
let container: HTMLElement | null = null;

afterEach(() => {
  root?.unmount();
  root = null;
  container?.remove();
  container = null;
  document.body.innerHTML = "";
});

describe("ProviderConnectivityResultDialog", () => {
  it("按可用/不可用分组展示,名称回显不一致以警告呈现且仍判可用", async () => {
    container = document.createElement("div");
    document.body.appendChild(container);
    root = createRoot(container);
    const onClose = vi.fn();
    await act(async () => {
      root!.render(
        <ProviderConnectivityResultDialog
          onClose={onClose}
          open
          providerName="Provider A"
          result={report}
        />
      );
    });

    const text = container.textContent ?? "";
    expect(text).toContain("Check results");
    expect(text).toContain("Available models");
    expect(text).toContain("Unavailable models");
    expect(text).toContain("model-a");
    expect(text).toContain("model-b");
    // 警告(模板被翻译成两段,不再是后端原始整句)。
    expect(text).toContain("Upstream echoed model alias-a");
    expect(text).toContain("instead of requested model-a");
    // 警告不改变「可用」判定:model-a 仍出现在可用组里。
    expect(text).toContain("1 Available");
    expect(text).toContain("1 Unavailable");
  });
});

describe("modelCheckRecordsFromReport", () => {
  it("逐模型生成徽标记录:任一协议通过即可用,保留警告与检测时间", () => {
    const checkedAt = "2026-12-01T08:00:00.000Z";
    const records = modelCheckRecordsFromReport(
      {
        failed: [],
        passed: [],
        results: [
          {
            message: "Model not available",
            model: "model-a",
            protocols: [{ endpoint: "", message: "Model not available", protocol: "openai_chat_completions", supported: false }],
            supported: false
          },
          {
            message: "HTTP 200",
            model: "model-a",
            protocols: [{ endpoint: "", message: "HTTP 200", protocol: "anthropic_messages", supported: true }],
            supported: true
          },
          {
            message: "HTTP 404",
            model: "model-b",
            protocols: [{ endpoint: "", message: "HTTP 404", protocol: "openai_chat_completions", supported: false }],
            supported: false
          }
        ]
      },
      checkedAt
    );
    expect(records["model-a"]).toMatchObject({ checkedAt, supported: true });
    expect(records["model-b"]).toMatchObject({ checkedAt, supported: false });
  });
});
