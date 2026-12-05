import { act, fireEvent } from "@testing-library/react";
import { createRoot, type Root } from "react-dom/client";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ProviderAdvancedSettings } from "@/pages/home/components/providers/provider-advanced-settings";
import { ProviderClientFingerprintField } from "@/pages/home/components/providers/provider-client-fingerprint-field";
import { ProviderHeadersEditor } from "@/pages/home/components/providers/provider-headers-editor";
import { ProviderProxyField } from "@/pages/home/components/providers/provider-proxy-field";

let root: Root | null = null;
let container: HTMLElement | null = null;

function mount(node: ReactNode) {
  container = document.createElement("div");
  document.body.appendChild(container);
  root = createRoot(container);
  act(() => root!.render(node));
  return container;
}

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  container?.remove();
  container = null;
  vi.restoreAllMocks();
});

describe("ProviderAdvancedSettings", () => {
  it("使用卡片布局展示配置摘要，并保持展开/收起交互", () => {
    const view = mount(
      <ProviderAdvancedSettings defaultOpen summaryItems={["Proxy Direct", "Headers ×2"]}>
        <div>proxy settings</div>
        <div>fingerprint settings</div>
      </ProviderAdvancedSettings>
    );

    const trigger = view.querySelector<HTMLButtonElement>("button[aria-expanded]")!;
    const contentCard = view.querySelector<HTMLElement>(".overflow-hidden.rounded-lg");
    expect(trigger.getAttribute("aria-expanded")).toBe("true");
    expect(view.firstElementChild?.className).not.toContain("rounded-lg");
    expect(contentCard?.className).toContain("border-border/60");
    expect(view.textContent).toContain("Proxy Direct");
    expect(view.textContent).toContain("Headers ×2");
    expect(view.textContent).toContain("proxy settings");
    expect(view.textContent).toContain("fingerprint settings");

    act(() => fireEvent.click(trigger));
    expect(trigger.getAttribute("aria-expanded")).toBe("false");
    expect(view.textContent).not.toContain("proxy settings");
    expect(view.querySelector(".overflow-hidden.rounded-lg")).toBeNull();
  });

  it("收起态是无卡片标题行，展开后才显示高级设置卡片", () => {
    const view = mount(
      <ProviderAdvancedSettings summaryItems={["Proxy Direct", "Headers ×2"]}>
        <div>proxy settings</div>
      </ProviderAdvancedSettings>
    );

    const root = view.firstElementChild as HTMLElement;
    const trigger = view.querySelector<HTMLButtonElement>("button[aria-expanded]")!;
    expect(root.className).not.toContain("rounded-lg");
    expect(root.className).not.toContain("border-border/60");
    expect(root.className).not.toContain("bg-background/60");
    expect(trigger.className).toContain("py-1");
    expect(trigger.className).not.toContain("px-3");
    expect(view.textContent).toContain("Proxy Direct · Headers ×2");
    expect(view.querySelector(".overflow-hidden.rounded-lg")).toBeNull();

    act(() => fireEvent.click(trigger));
    const contentCard = view.querySelector<HTMLElement>(".overflow-hidden.rounded-lg");
    expect(contentCard?.className).toContain("border-border/60");
    expect(contentCard?.className).toContain("bg-background/60");
    expect(trigger.className).toContain("py-1");
    expect(trigger.className).not.toContain("px-3");
  });
});

describe("高级设置说明文字", () => {
  it("说明只出现在问号浮窗中，不占用正文", () => {
    const view = mount(
      <div>
        <ProviderProxyField
          mode="inherit"
          onChange={vi.fn()}
          onOpenProxySettings={vi.fn()}
          presetId=""
          presets={[]}
        />
        <ProviderClientFingerprintField
          mode="off"
          onChange={vi.fn()}
          presetId=""
        />
        <ProviderHeadersEditor headers={undefined} onChange={vi.fn()} />
      </div>
    );

    expect(view.textContent).not.toContain("Follow the global default, or choose a dedicated proxy for this provider.");
    expect(view.textContent).not.toContain("Control which client identity is sent to the upstream provider.");
    expect(view.textContent).not.toContain("Override individual headers supplied by the client fingerprint preset.");
    const helpLabels = Array.from(view.querySelectorAll("[aria-label]")).map((node) => node.getAttribute("aria-label") ?? "");
    expect(helpLabels.some((label) => label.includes("Follow the global default"))).toBe(true);
    expect(helpLabels.some((label) => label.includes("Control which client identity"))).toBe(true);
    expect(helpLabels.some((label) => label.includes("Override individual headers"))).toBe(true);
  });
});

describe("ProviderClientFingerprintField", () => {
  it("预设选项标明支持端点，并允许用户自由选择", () => {
    const onChange = vi.fn();
    const view = mount(
      <ProviderClientFingerprintField
        mode="off"
        onChange={onChange}
        presetId=""
      />
    );

    const modeSelect = view.querySelector<HTMLSelectElement>('select[aria-label="Client fingerprint"]')!;
    const presetSelect = view.querySelector<HTMLSelectElement>('select[aria-label="Fingerprint presets"]')!;
    expect(presetSelect.disabled).toBe(true);
    expect(presetSelect.selectedOptions[0]?.textContent).toBe("No fingerprint preset selected");
    const labels = Array.from(presetSelect.options).filter((option) => option.value).map((option) => option.textContent);
    expect(labels).toContain("ZCode (Supports Anthropic / OpenAI Chat / Responses)");
    expect(labels).toContain("Claude Code (Supports Anthropic)");
    expect(Array.from(presetSelect.options).filter((option) => option.value).every((option) => !option.disabled)).toBe(true);

    act(() => fireEvent.change(modeSelect, { target: { value: "preset" } }));
    expect(onChange).toHaveBeenCalledWith("preset", "zcode");
  });
});

describe("ProviderHeadersEditor", () => {
  it("展示空状态，添加行内编辑并随失焦提交", () => {
    const onChange = vi.fn();
    const view = mount(<ProviderHeadersEditor headers={undefined} onChange={onChange} />);

    expect(view.textContent).toContain("No custom headers yet.");
    expect(view.textContent).not.toContain("Add your first custom request header.");
    act(() => fireEvent.click(Array.from(view.querySelectorAll("button")).find((button) =>
      button.textContent?.trim() === "Add header"
    )!));

    const keyInput = view.querySelector<HTMLInputElement>('input[aria-label="Header name"]')!;
    const valueInput = view.querySelector<HTMLInputElement>('input[aria-label="Header value"]')!;
    expect(keyInput).toBeTruthy();
    expect(valueInput).toBeTruthy();
    expect(view.textContent).toContain("Header name");
    expect(view.textContent).toContain("Header value");

    act(() => {
      fireEvent.change(keyInput, { target: { value: "User-Agent" } });
      fireEvent.change(valueInput, { target: { value: "WRouter/test" } });
    });
    act(() => fireEvent.blur(valueInput));
    expect(onChange).toHaveBeenCalledWith({ "User-Agent": "WRouter/test" });

    act(() => root!.render(
      <ProviderHeadersEditor headers={{ "User-Agent": "WRouter/test" }} onChange={onChange} />
    ));
    act(() => fireEvent.click(Array.from(view.querySelectorAll("button")).find((button) =>
      button.getAttribute("aria-label") === "Remove User-Agent"
    )!));
    expect(onChange).toHaveBeenLastCalledWith(undefined);
  });
});
