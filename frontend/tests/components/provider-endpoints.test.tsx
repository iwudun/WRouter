import { act, fireEvent, waitFor } from "@testing-library/react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { GatewayProviderConfig, GatewayProviderEndpointDetectionReport } from "@/contracts/app";
import { ProviderEndpointsSection } from "@/pages/home/components/providers/provider-endpoints";
import { mockWindowWr } from "../helpers/mockWindowWr";

let root: Root | null = null;
let container: HTMLElement | null = null;
let setProviderBaseUrl = vi.fn();
let setProviderDefaultEndpoint = vi.fn();
let setProviderEndpoints = vi.fn();
let setProviderEndpointModels = vi.fn();
let setProviderUrlMode = vi.fn();

const detectedAt = Date.UTC(2026, 11, 2, 12, 34, 56);

const detectionReport: GatewayProviderEndpointDetectionReport = {
  results: [
    {
      baseUrl: "https://example.test",
      detectedAt,
      durationMs: 170,
      endpoint: "https://example.test/v1/chat/completions",
      message: "HTTP 200",
      model: "m1",
      ok: true,
      status: 200,
      urlMode: "base",
      wire: "openai_chat_completions"
    },
    {
      baseUrl: "https://example.test",
      detectedAt,
      durationMs: 50,
      endpoint: "https://example.test/v1/responses",
      message: "HTTP 401: missing token",
      model: "m1",
      ok: false,
      status: 401,
      urlMode: "base",
      wire: "openai_responses"
    },
    {
      baseUrl: "https://example.test",
      detectedAt,
      durationMs: 50,
      endpoint: "https://example.test/v1/messages",
      message: "HTTP 401: missing token",
      model: "m1",
      ok: false,
      status: 401,
      urlMode: "base",
      wire: "anthropic_messages"
    },
    {
      baseUrl: "https://example.test",
      detectedAt,
      durationMs: 60,
      endpoint: "https://example.test/v1beta/models/m1:generateContent",
      message: "HTTP 200",
      model: "m1",
      ok: true,
      status: 200,
      urlMode: "base",
      wire: "gemini_generate_content"
    }
  ]
};

function makeProvider(overrides: Partial<GatewayProviderConfig> = {}): GatewayProviderConfig {
  return {
    accounts: [{ api_key: "sk-account", enabled: true, id: "a1", label: "Main" }],
    api_base_url: "https://example.test",
    credentialStrategy: "first",
    id: "p1",
    models: ["m1", "m2"],
    name: "P1",
    type: "openai_chat_completions",
    ...overrides
  };
}

async function mountSection(provider: GatewayProviderConfig, notify = vi.fn()) {
  container = document.createElement("div");
  document.body.appendChild(container);
  root = createRoot(container);
  await act(async () => {
    root!.render(
      <ProviderEndpointsSection
        index={0}
        notify={notify}
        onSpeedTest={() => undefined}
        provider={provider}
        setProviderBaseUrl={setProviderBaseUrl}
        setProviderDefaultEndpoint={setProviderDefaultEndpoint}
        setProviderEndpoints={setProviderEndpoints}
        setProviderEndpointModels={setProviderEndpointModels}
        setProviderUrlMode={setProviderUrlMode}
      />
    );
  });
  return notify;
}

function findButtonByText(text: string, parent: ParentNode = container!) {
  const button = Array.from(parent.querySelectorAll("button")).find(
    (element) => element.textContent?.trim() === text
  );
  expect(button, `button "${text}" not found`).toBeTruthy();
  return button!;
}

function tab(id: "chat" | "decision") {
  return container!.querySelector<HTMLButtonElement>(`#provider-endpoint-tab-${id}`)!;
}

function endpointRow(title: string): HTMLElement {
  const label = container!.querySelector<HTMLElement>(`[title="${title}"]`);
  expect(label, `endpoint label "${title}" not found`).toBeTruthy();
  return label!.closest<HTMLElement>(".group")!;
}

function checkboxFor(label: string) {
  const element = Array.from(document.querySelectorAll("label")).find((item) => item.textContent?.trim() === label);
  expect(element, `checkbox label "${label}" not found`).toBeTruthy();
  return element!.querySelector<HTMLInputElement>("input[type=checkbox]")!;
}

afterEach(() => {
  root?.unmount();
  root = null;
  container?.remove();
  container = null;
  document.body.innerHTML = "";
  setProviderBaseUrl = vi.fn();
  setProviderDefaultEndpoint = vi.fn();
  setProviderEndpoints = vi.fn();
  setProviderEndpointModels = vi.fn();
  setProviderUrlMode = vi.fn();
  vi.restoreAllMocks();
});

describe("ProviderEndpointsSection 聊天/决策分组", () => {
  it("默认展示聊天 Tab，使用无数字的分段控件", async () => {
    mockWindowWr();
    await mountSection(makeProvider({
      endpoints: {
        gemini_generate_content: { api_base_url: "https://gemini.test/v1beta", urlMode: "base" },
        openai_decisions: { api_base_url: "https://example.test/decisions", models: ["m1"], urlMode: "base" }
      }
    }));

    expect(tab("chat").getAttribute("aria-selected")).toBe("true");
    expect(tab("chat").textContent?.trim()).toBe("Chat");
    expect(tab("decision").textContent?.trim()).toBe("Decision");
    expect(tab("chat").parentElement?.className).toContain("bg-muted");
    expect(tab("chat").className).toContain("bg-background");
    expect(container!.textContent).toContain("OpenAI Chat");
    expect(container!.textContent).toContain("Responses");
    expect(container!.textContent).toContain("Anthropic");
    expect(container!.textContent).toContain("Gemini");
    expect(container!.textContent).toContain("Gemini Interactions");
    expect(container!.textContent).not.toContain("OpenAI Decisions");
    const rows = Array.from(container!.querySelectorAll<HTMLElement>('[role="tabpanel"] .group'));
    expect(rows).toHaveLength(5);
    expect(rows.every((row) => row.className.includes("gap-3"))).toBe(true);
    expect(rows.every((row) => row.children[0]?.className.includes("sm:w-[128px]"))).toBe(true);
    expect(rows.every((row) => row.children[0]?.className.includes("truncate") || row.children[0]?.querySelector(".truncate"))).toBe(true);
    expect(rows.every((row) => row.children[1]?.className.includes("sm:w-[96px]"))).toBe(true);
  });

  it("切换 Tab 保持五行端点区高度，且不增加说明行", async () => {
    mockWindowWr();
    await mountSection(makeProvider({
      endpoints: {
        openai_decisions: { api_base_url: "https://example.test/decisions", models: ["m1"], urlMode: "base" }
      }
    }));

    const panel = container!.querySelector<HTMLElement>('[role="tabpanel"]')!;
    expect(panel.className).toContain("h-[176px]");
    expect(panel.className).toContain("overflow-y-auto");
    await act(async () => fireEvent.click(tab("decision")));
    expect(container!.querySelector('[role="tabpanel"]')).toBe(panel);
    expect(panel.className).toContain("h-[176px]");
    expect(container!.textContent).not.toContain("Decision endpoints do not participate in default routing or model wire binding.");
  });

  it("决策 Tab 展示已有决策端点，且不提供设为默认", async () => {
    mockWindowWr();
    await mountSection(makeProvider({
      endpoints: {
        openai_decisions: { api_base_url: "https://example.test/decisions", models: ["m1"], urlMode: "base" },
        systemone: { api_base_url: "https://example.test/systemone", models: ["m2"], urlMode: "full" }
      }
    }));

    await act(async () => fireEvent.click(tab("decision")));
    expect(container!.textContent).toContain("OpenAI Decisions");
    expect(container!.textContent).toContain("System One");
    expect(container!.textContent).not.toContain("Default");
    await act(async () => fireEvent.click(container!.querySelector<HTMLButtonElement>('button[aria-label="Endpoint actions"]')!));
    expect(document.body.textContent).not.toContain("Set as default");
  });

  it("端点操作菜单不再提供删除选项", async () => {
    mockWindowWr();
    await mountSection(makeProvider({
      endpoints: {
        openai_decisions: { api_base_url: "https://example.test/decisions", models: ["m1"], urlMode: "base" }
      }
    }));

    await act(async () => fireEvent.click(tab("decision")));
    await act(async () => fireEvent.click(container!.querySelector<HTMLButtonElement>('button[aria-label="Endpoint actions"]')!));
    expect(document.body.textContent).not.toContain("Remove endpoint");
    expect(tab("decision").getAttribute("aria-selected")).toBe("true");
    expect(container!.querySelectorAll('[role="tabpanel"] .group')).toHaveLength(2);
  });

  it("完整展示所有支持端点，不再提供添加菜单", async () => {
    mockWindowWr();
    await mountSection(makeProvider());

    expect(container!.querySelectorAll('[role="tabpanel"] .group')).toHaveLength(5);
    expect(container!.textContent).not.toContain("Add chat endpoint");
    expect(container!.textContent).not.toContain("Add decision endpoint");

    await act(async () => fireEvent.click(tab("decision")));
    expect(container!.querySelectorAll('[role="tabpanel"] .group')).toHaveLength(2);
    expect(container!.textContent).toContain("OpenAI Decisions");
    expect(container!.textContent).toContain("System One");
    expect(container!.textContent).not.toContain("Gemini");
  });

  it("Base/Full 分段控件位于类型右侧、地址左侧", async () => {
    mockWindowWr();
    await mountSection(makeProvider({
      endpoints: {
        openai_responses: { api_base_url: "https://example.test/v1", urlMode: "base" }
      }
    }));
    const row = endpointRow("Responses (/responses)");
    const typeLabel = row.querySelector<HTMLElement>('[title="Responses (/responses)"]')!;
    const modeGroup = row.querySelector<HTMLElement>('[role="group"][aria-label="URL mode"]')!;
    const address = row.querySelector<HTMLButtonElement>('button[aria-label="Endpoint address"]')!;
    expect(typeLabel.compareDocumentPosition(modeGroup) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(modeGroup.compareDocumentPosition(address) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(modeGroup.className).toContain("bg-muted");
    expect(typeLabel.className).not.toContain("text-center");
    expect(address.className).toContain("text-left");
    expect(address.className).toContain("pl-[30px]");
  });

  it("主端点与附加端点都允许清空，附加空槽位不落库", async () => {
    mockWindowWr();
    await mountSection(makeProvider({
      endpoints: {
        gemini_generate_content: { api_base_url: "https://gemini.test/v1beta", urlMode: "base" }
      }
    }));

    const mainRow = endpointRow("OpenAI Chat (/chat/completions)");
    await act(async () => fireEvent.click(mainRow.querySelector<HTMLButtonElement>('button[aria-label="Default endpoint address"]')!));
    await act(async () => fireEvent.change(mainRow.querySelector<HTMLInputElement>('input[aria-label="Default endpoint address"]')!, { target: { value: "" } }));
    await act(async () => fireEvent.click(mainRow.querySelector<HTMLButtonElement>('button[aria-label="Save endpoint"]')!));
    expect(setProviderBaseUrl).toHaveBeenCalledWith(0, "");

    const geminiRow = endpointRow("Gemini (/models/{model}:generateContent)");
    await act(async () => fireEvent.click(geminiRow.querySelector<HTMLButtonElement>('button[aria-label="Endpoint address"]')!));
    await act(async () => fireEvent.change(geminiRow.querySelector<HTMLInputElement>('input[aria-label="Endpoint address"]')!, { target: { value: "" } }));
    await act(async () => fireEvent.click(geminiRow.querySelector<HTMLButtonElement>('button[aria-label="Save endpoint"]')!));
    expect(setProviderEndpoints).toHaveBeenCalledWith(0, undefined);
  });

  it("默认端点地址为空时禁用聊天协议检测", async () => {
    mockWindowWr();
    await mountSection(makeProvider({ api_base_url: "" }));
    expect(findButtonByText("Detect chat protocols").disabled).toBe(true);
  });

  it("Gemini 行显示禁用的 Base/Full 切换", async () => {
    mockWindowWr();
    await mountSection(makeProvider({
      endpoints: {
        gemini_generate_content: { api_base_url: "https://gemini.test/v1beta", models: ["m1"], urlMode: "full" }
      }
    }));

    expect(container!.textContent).toContain("Base compatibility");
    const geminiRow = endpointRow("Gemini (/models/{model}:generateContent)");
    const modeGroup = geminiRow.querySelector<HTMLElement>('[role="group"][aria-label="URL mode"]')!;
    const base = Array.from(modeGroup.querySelectorAll("button")).find((button) => button.textContent?.trim() === "Base")!;
    const full = Array.from(modeGroup.querySelectorAll("button")).find((button) => button.textContent?.trim() === "Full")!;
    expect(base.disabled).toBe(true);
    expect(full.disabled).toBe(true);
    expect(base.getAttribute("aria-pressed")).toBe("true");
    expect(full.getAttribute("aria-pressed")).toBe("false");
    expect(base.title).toBe("Gemini GenerateContent endpoints only support Base URL mode.");
    await act(async () => fireEvent.click(full));
    expect(setProviderEndpoints).not.toHaveBeenCalled();
  });

  it("模型范围弹窗通过原子 setter 写入当前端点", async () => {
    mockWindowWr();
    await mountSection(makeProvider({
      endpoints: {
        gemini_generate_content: { api_base_url: "https://gemini.test/v1beta", models: ["m1", "m2"], urlMode: "base" }
      },
      modelWires: { m1: "gemini_generate_content", m2: "gemini_generate_content" }
    }));

    await act(async () => fireEvent.click(findButtonByText("2 models")));
    expect(document.body.textContent).toContain("Model scope - Gemini");
    await act(async () => fireEvent.click(checkboxFor("m1")));
    expect(document.body.textContent).toContain("Endpoint model scope conflicts with bindings");
    await act(async () => fireEvent.click(findButtonByText("Save", document.body)));
    expect(setProviderEndpointModels).toHaveBeenCalledTimes(1);
    expect(setProviderEndpointModels).toHaveBeenCalledWith(0, "gemini_generate_content", ["m2"]);
    expect(setProviderEndpoints).not.toHaveBeenCalled();
  });

  it("决策范围弹窗按决策绑定显示冲突并原子保存", async () => {
    mockWindowWr();
    await mountSection(makeProvider({
      decisionModelWires: { m1: "openai_decisions", m2: "openai_decisions" },
      endpoints: {
        openai_decisions: { api_base_url: "https://example.test/decisions", models: ["m1", "m2"], urlMode: "base" }
      }
    }));

    await act(async () => fireEvent.click(tab("decision")));
    await act(async () => fireEvent.click(findButtonByText("2 models")));
    await act(async () => fireEvent.click(checkboxFor("m1")));
    expect(document.body.textContent).toContain("Endpoint model scope conflicts with bindings");
    await act(async () => fireEvent.click(findButtonByText("Save", document.body)));
    expect(setProviderEndpointModels).toHaveBeenCalledWith(0, "openai_decisions", ["m2"]);
  });

  it("直接填写新决策端点，默认全部模型且无需选择即可写入", async () => {
    mockWindowWr();
    await mountSection(makeProvider());
    await act(async () => fireEvent.click(tab("decision")));
    const row = endpointRow("OpenAI Decisions (/decisions)");
    await act(async () => fireEvent.click(row.querySelector<HTMLButtonElement>('button[aria-label="Endpoint address"]')!));
    const input = row.querySelector<HTMLInputElement>('input[aria-label="Endpoint address"]')!;
    await act(async () => fireEvent.change(input, { target: { value: "https://example.test/decisions" } }));
    await act(async () => fireEvent.click(row.querySelector<HTMLButtonElement>('button[aria-label="Save endpoint"]')!));

    expect(document.body.textContent).toContain("Model scope - OpenAI Decisions");
    expect(checkboxFor("All models").checked).toBe(true);
    expect(findButtonByText("Save", document.body).disabled).toBe(false);
    await act(async () => fireEvent.click(findButtonByText("Save", document.body)));
    expect(setProviderEndpoints).toHaveBeenCalledWith(0, {
      openai_decisions: { api_base_url: "https://example.test/decisions", urlMode: "base" }
    });
    expect(setProviderEndpoints.mock.calls[0]![1].openai_decisions).not.toHaveProperty("models");
  });

  it("供应商尚未添加模型时也能直接保存不限范围的决策端点", async () => {
    mockWindowWr();
    await mountSection(makeProvider({ models: [] }));
    await act(async () => fireEvent.click(tab("decision")));
    const row = endpointRow("OpenAI Decisions (/decisions)");
    await act(async () => fireEvent.click(row.querySelector<HTMLButtonElement>('button[aria-label="Endpoint address"]')!));
    const input = row.querySelector<HTMLInputElement>('input[aria-label="Endpoint address"]')!;
    await act(async () => fireEvent.change(input, { target: { value: "https://example.test/decisions" } }));
    await act(async () => fireEvent.click(row.querySelector<HTMLButtonElement>('button[aria-label="Save endpoint"]')!));

    expect(document.body.textContent).toContain("No models configured");
    expect(findButtonByText("Save", document.body).disabled).toBe(false);
    await act(async () => fireEvent.click(findButtonByText("Save", document.body)));
    expect(setProviderEndpoints).toHaveBeenCalledWith(0, {
      openai_decisions: { api_base_url: "https://example.test/decisions", urlMode: "base" }
    });
  });

  it("聊天端点菜单统一，默认端点禁用不可用操作，提升白名单端点前二次确认", async () => {
    mockWindowWr();
    await mountSection(makeProvider({
      endpoints: {
        gemini_generate_content: { api_base_url: "https://gemini.test/v1beta", models: ["m1"], urlMode: "base" }
      }
    }));

    const defaultRow = endpointRow("OpenAI Chat (/chat/completions)");
    await act(async () => fireEvent.click(defaultRow.querySelector<HTMLButtonElement>('button[aria-label="Endpoint actions"]')!));
    const defaultMenu = document.body.querySelector<HTMLElement>('[role="menu"]')!;
    const menuLabels = (menu: HTMLElement) => Array.from(menu.querySelectorAll('[role="menuitem"]')).map((item) => item.textContent?.trim());
    expect(menuLabels(defaultMenu)).toEqual(["Edit endpoint address", "Model scope", "Set as default"]);
    expect(findButtonByText("Model scope", defaultMenu).disabled).toBe(true);
    expect(findButtonByText("Set as default", defaultMenu).disabled).toBe(true);
    await act(async () => fireEvent.click(defaultRow.querySelector<HTMLButtonElement>('button[aria-label="Endpoint actions"]')!));

    const geminiRow = endpointRow("Gemini (/models/{model}:generateContent)");
    await act(async () => fireEvent.click(geminiRow.querySelector<HTMLButtonElement>('button[aria-label="Endpoint actions"]')!));
    const endpointMenu = document.body.querySelector<HTMLElement>('[role="menu"]')!;
    expect(menuLabels(endpointMenu)).toEqual(menuLabels(defaultMenu));
    expect(findButtonByText("Model scope", endpointMenu).disabled).toBe(false);
    expect(findButtonByText("Set as default", endpointMenu).disabled).toBe(false);
    await act(async () => fireEvent.click(findButtonByText("Set as default", document.body)));
    expect(document.body.textContent).toContain("Promoting endpoint drops model scope");
    expect(setProviderDefaultEndpoint).not.toHaveBeenCalled();
    await act(async () => fireEvent.click(findButtonByText("Confirm", document.body)));
    expect(setProviderDefaultEndpoint).toHaveBeenCalledWith(0, "gemini_generate_content");
  });

  it("Interactions 主端点可编辑且 Full 控件可用", async () => {
    mockWindowWr();
    await mountSection(makeProvider({
      api_base_url: "https://host/v1/interactions?alt=sse",
      protocol: "gemini",
      type: "gemini_interactions",
      urlMode: "full"
    }));
    expect(container!.textContent).not.toContain("Legacy Gemini provider type is read-only");
    const row = endpointRow("Gemini Interactions (/interactions)");
    const address = row.querySelector<HTMLButtonElement>('button[aria-label="Default endpoint address"]')!;
    expect(address.disabled).toBe(false);
    const modeGroup = row.querySelector<HTMLElement>('[role="group"][aria-label="URL mode"]')!;
    expect(Array.from(modeGroup.querySelectorAll("button")).every((button) => !button.disabled)).toBe(true);
    expect(findButtonByText("Full", modeGroup).getAttribute("aria-pressed")).toBe("true");

    await act(async () => fireEvent.click(address));
    await act(async () => fireEvent.change(row.querySelector<HTMLInputElement>('input[aria-label="Default endpoint address"]')!, {
      target: { value: "https://host/v1/interactions?alt=sse&x=1" }
    }));
    await act(async () => fireEvent.click(row.querySelector<HTMLButtonElement>('button[aria-label="Save endpoint"]')!));
    expect(setProviderBaseUrl).toHaveBeenCalledWith(0, "https://host/v1/interactions?alt=sse&x=1");
  });

  it("Interactions Base 切 Full 时自动补全 /interactions", async () => {
    mockWindowWr();
    await mountSection(makeProvider({
      endpoints: {
        gemini_interactions: { api_base_url: "https://host/v1beta", urlMode: "base" }
      }
    }));
    const row = endpointRow("Gemini Interactions (/interactions)");
    const modeGroup = row.querySelector<HTMLElement>('[role="group"][aria-label="URL mode"]')!;
    await act(async () => fireEvent.click(findButtonByText("Full", modeGroup)));
    expect(setProviderEndpoints).toHaveBeenCalledWith(0, expect.objectContaining({
      gemini_interactions: {
        api_base_url: "https://host/v1beta/interactions",
        urlMode: "full"
      }
    }));
  });

  it("Interactions Full 保存路径非法时提示且不调用 setter", async () => {
    mockWindowWr();
    const notify = vi.fn();
    await mountSection(makeProvider({
      endpoints: {
        gemini_interactions: { api_base_url: "https://host/v1/interactions?x=1", urlMode: "full" }
      }
    }), notify);
    const row = endpointRow("Gemini Interactions (/interactions)");
    await act(async () => fireEvent.click(row.querySelector<HTMLButtonElement>('button[aria-label="Endpoint address"]')!));
    await act(async () => fireEvent.change(row.querySelector<HTMLInputElement>('input[aria-label="Endpoint address"]')!, {
      target: { value: "https://host/v1/other?x=1" }
    }));
    await act(async () => fireEvent.click(row.querySelector<HTMLButtonElement>('button[aria-label="Save endpoint"]')!));
    expect(notify).toHaveBeenCalledWith("Gemini Interactions Full URL must end with /interactions.");
    expect(setProviderEndpoints).not.toHaveBeenCalled();
  });
});

describe("ProviderEndpointsSection 聊天/决策检测", () => {
  it("聊天检测携带 kind/headers，结果徽标悬停信息正确", async () => {
    const detectProviderEndpoints = vi.fn(async () => detectionReport);
    mockWindowWr({ detectProviderEndpoints });
    await mountSection(makeProvider({ headers: { "x-custom": "yes" } }));

    await act(async () => fireEvent.click(findButtonByText("Detect chat protocols")));
    await waitFor(() => expect(document.body.textContent).toContain("Detection results"));
    expect(detectProviderEndpoints).toHaveBeenCalledWith(expect.objectContaining({
      apiKey: "sk-account",
      headers: { "x-custom": "yes" },
      kind: "chat"
    }));
    const badge = container!.querySelector<HTMLSpanElement>('span[title^="Detected at:"]');
    expect(badge?.title).toContain("HTTP 200");
    expect(badge?.title).not.toContain("Detection time:");
  });

  it("决策检测只发送决策端点，并应用结果保留 models/urlMode", async () => {
    const detectProviderEndpoints = vi.fn(async () => ({
      results: [{
        baseUrl: "https://decision.test/decisions",
        detectedAt,
        durationMs: 12,
        endpoint: "https://decision.test/decisions",
        model: "m1",
        ok: true,
        status: 200,
        urlMode: "base" as const,
        wire: "openai_decisions" as const
      }]
    }));
    mockWindowWr({ detectProviderEndpoints });
    await mountSection(makeProvider({
      endpoints: {
        openai_decisions: { api_base_url: "https://old.test/decisions", models: ["m1"], urlMode: "base" }
      }
    }));

    await act(async () => fireEvent.click(tab("decision")));
    await act(async () => fireEvent.click(findButtonByText("Detect decision endpoints")));
    await waitFor(() => expect(document.body.textContent).toContain("Detection results"));
    expect(detectProviderEndpoints).toHaveBeenCalledWith(expect.objectContaining({
      endpoints: [expect.objectContaining({ wire: "openai_decisions", models: ["m1"], urlMode: "base" })],
      kind: "decision"
    }));
    await act(async () => fireEvent.click(findButtonByText("Apply and save", document.body)));
    expect(setProviderEndpoints).toHaveBeenCalledWith(0, {
      openai_decisions: {
        api_base_url: "https://decision.test/decisions",
        models: ["m1"],
        urlMode: "base"
      }
    });
  });

  it("无密钥/无模型时不发请求", async () => {
    const detectProviderEndpoints = vi.fn(async () => detectionReport);
    mockWindowWr({ detectProviderEndpoints });
    const notify = await mountSection(makeProvider({ accounts: [], api_key: "" }));
    await act(async () => fireEvent.click(findButtonByText("Detect chat protocols")));
    expect(notify).toHaveBeenCalledWith("Add at least one API key before detecting protocols.");
    expect(detectProviderEndpoints).not.toHaveBeenCalled();
  });

  it("决策端点无探针模型时不发请求", async () => {
    const detectProviderEndpoints = vi.fn(async () => detectionReport);
    mockWindowWr({ detectProviderEndpoints });
    const notify = await mountSection(makeProvider({
      endpoints: {
        openai_decisions: { api_base_url: "https://old.test/decisions", models: [], urlMode: "base" }
      },
      models: []
    }));
    await act(async () => fireEvent.click(tab("decision")));
    await act(async () => fireEvent.click(findButtonByText("Detect decision endpoints")));
    expect(notify).toHaveBeenCalledWith("No probe model available for decision endpoint.");
    expect(detectProviderEndpoints).not.toHaveBeenCalled();
  });

  it("检测在途切 Tab 后，过期响应不会重新打开弹窗", async () => {
    let resolveDetection!: (value: GatewayProviderEndpointDetectionReport) => void;
    const detectProviderEndpoints = vi.fn(() => new Promise<GatewayProviderEndpointDetectionReport>((resolve) => {
      resolveDetection = resolve;
    }));
    mockWindowWr({ detectProviderEndpoints });
    await mountSection(makeProvider({
      endpoints: {
        openai_decisions: { api_base_url: "https://old.test/decisions", models: ["m1"], urlMode: "base" }
      }
    }));

    await act(async () => fireEvent.click(findButtonByText("Detect chat protocols")));
    await act(async () => fireEvent.click(tab("decision")));
    await act(async () => resolveDetection(detectionReport));
    expect(document.body.textContent).not.toContain("Detection results");
  });
});
