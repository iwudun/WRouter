import { act, fireEvent, waitFor } from "@testing-library/react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { GatewayProviderConfig, GatewayProviderEndpointDetectionReport } from "@/contracts/app";
import { ProviderEndpointsSection } from "@/pages/home/components/providers/provider-endpoints";
import { mockWindowWr } from "../helpers/mockWindowWr";

let root: Root | null = null;
let container: HTMLElement | null = null;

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
      wire: "anthropic_messages"
    }
  ]
};

function makeProvider(overrides: Partial<GatewayProviderConfig> = {}): GatewayProviderConfig {
  return {
    accounts: [{ api_key: "sk-account", enabled: true, id: "a1", label: "Main" }],
    api_base_url: "https://example.test",
    credentialStrategy: "first",
    id: "p1",
    models: ["m1"],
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
        setProviderBaseUrl={vi.fn()}
        setProviderDefaultEndpoint={vi.fn()}
        setProviderEndpoints={vi.fn()}
        setProviderProtocol={vi.fn()}
        setProviderUrlMode={vi.fn()}
      />
    );
  });
  return notify;
}

function findButtonByText(text: string) {
  const button = Array.from(container!.querySelectorAll("button")).find(
    (element) => element.textContent?.trim() === text
  );
  expect(button, `button "${text}" not found`).toBeTruthy();
  return button!;
}

afterEach(() => {
  root?.unmount();
  root = null;
  container?.remove();
  container = null;
  document.body.innerHTML = "";
  vi.restoreAllMocks();
});

describe("ProviderEndpointsSection detection", () => {
  it("shows endpoint path suffixes only in hover titles", async () => {
    mockWindowWr({ detectProviderEndpoints: vi.fn(async () => detectionReport) });
    await mountSection(makeProvider());

    const type = container!.querySelector('[title="OpenAI Chat (/chat/completions)"]');
    expect(type).toBeTruthy();
    expect(container!.textContent).not.toContain("(/chat/completions)");

    await act(async () => {
      fireEvent.click(findButtonByText("Add endpoint"));
    });
    const menuItem = document.body.querySelector('button[title="Responses (/responses)"]');
    expect(menuItem).toBeTruthy();
    expect(menuItem!.textContent).not.toContain("(/responses)");
  });

  it("uses credential-pool key, opens the one-shot report, and shows detection time on badges", async () => {
    const detectProviderEndpoints = vi.fn(async () => detectionReport);
    mockWindowWr({ detectProviderEndpoints });
    await mountSection(makeProvider());

    await act(async () => {
      fireEvent.click(findButtonByText("Detect protocols"));
    });

    await waitFor(() => {
      expect(detectProviderEndpoints).toHaveBeenCalledWith(expect.objectContaining({ apiKey: "sk-account" }));
    });
    await waitFor(() => {
      expect(document.body.textContent).toContain("Detection results");
    });

    expect(document.body.textContent).toContain("0.17s");
    expect(Array.from(document.body.querySelectorAll("button")).some(
      (button) => button.textContent?.trim() === "View results"
    )).toBe(false);

    const badge = container!.querySelector<HTMLSpanElement>('span[title^="Detected at:"]');
    expect(badge).toBeTruthy();
    expect(badge!.title).toContain("HTTP 200");
    expect(badge!.title).not.toContain("Detection time:");
  });

  it("does not send an unauthenticated probe when no usable key exists", async () => {
    const detectProviderEndpoints = vi.fn(async () => detectionReport);
    mockWindowWr({ detectProviderEndpoints });
    const notify = await mountSection(makeProvider({ accounts: [], api_key: "" }));

    await act(async () => {
      fireEvent.click(findButtonByText("Detect protocols"));
    });

    expect(notify).toHaveBeenCalledWith("Add at least one API key before detecting protocols.");
    expect(detectProviderEndpoints).not.toHaveBeenCalled();
  });
});
