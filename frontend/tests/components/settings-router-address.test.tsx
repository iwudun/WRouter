import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { RuntimeControl } from "@/contracts/app";
import { ServerSettingsSection } from "@/pages/home/components/settings/settings";
import { fallbackConfig } from "@/pages/home/shared/fallbacks";
import { appCopy } from "@/pages/home/shared/i18n";
import { mockWindowWr } from "../helpers/mockWindowWr";

function control(overrides: Partial<RuntimeControl> = {}): RuntimeControl {
  return {
    canExit: true,
    canPause: true,
    exitAction: "stopService",
    gatewayEnabled: true,
    gatewayEndpoint: "http://127.0.0.1:3460",
    gatewayAddressSource: "config",
    gatewayState: "running",
    managedBy: "systemd",
    managementEndpoint: "http://127.0.0.1:3462",
    restartHint: "systemctl --user start wrouter.service",
    ...overrides
  };
}

function mount(overrides: Record<string, unknown> = {}) {
  const client = new QueryClient({ defaultOptions: { queries: { gcTime: Infinity, retry: false } } });
  const spies = mockWindowWr({
    getRuntimeControl: vi.fn(async () => control()),
    saveConfig: vi.fn(async () => fallbackConfig),
    ...overrides
  }).spies;
  const notify = vi.fn();
  render(
    <QueryClientProvider client={client}>
      <ServerSettingsSection config={fallbackConfig} copy={appCopy.zh} notify={notify} />
    </QueryClientProvider>
  );
  return { notify, spies };
}

afterEach(() => {
  delete window.wr;
  vi.useRealTimers();
});

describe("ServerSettingsSection 监听地址", () => {
  it("输入只改本地草稿，不触发 saveConfig", async () => {
    vi.useFakeTimers();
    const { spies } = mount();
    await act(async () => {});
    fireEvent.change(screen.getByLabelText("主机"), { target: { value: "127.0.0.2" } });
    fireEvent.change(screen.getByLabelText("端口"), { target: { value: "3461" } });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(500);
    });
    expect(spies.saveConfig).not.toHaveBeenCalled();
  });

  it("点击应用调用专用 RPC，并刷新配置与运行态", async () => {
    const applyGatewayAddress = vi.fn(async () => ({
      gatewayAddressSource: "config" as const,
      gatewayEndpoint: "http://127.0.0.1:3461",
      managementEndpoint: "http://127.0.0.1:3462",
      ok: true,
      state: "running" as const
    }));
    const { notify } = mount({ applyGatewayAddress });
    await screen.findByDisplayValue("127.0.0.1");
    fireEvent.change(screen.getByLabelText("主机"), { target: { value: "127.0.0.1" } });
    fireEvent.change(screen.getByLabelText("端口"), { target: { value: "3461" } });
    fireEvent.click(screen.getByRole("button", { name: "应用地址" }));
    await waitFor(() => expect(applyGatewayAddress).toHaveBeenCalledWith({ host: "127.0.0.1", port: 3461 }));
    await waitFor(() => expect(notify).toHaveBeenCalledWith("监听地址已应用"));
  });

  it("放弃修改只恢复本地草稿，不调用应用或保存", async () => {
    const { spies } = mount();
    await screen.findByDisplayValue("127.0.0.1");
    fireEvent.change(screen.getByLabelText("端口"), { target: { value: "3461" } });
    fireEvent.click(screen.getByRole("button", { name: "放弃修改" }));
    expect((screen.getByLabelText("端口") as HTMLInputElement).value).toBe("3460");
    expect(spies.applyGatewayAddress).not.toHaveBeenCalled();
    expect(spies.saveConfig).not.toHaveBeenCalled();
  });

  it("环境变量固定地址时禁用编辑与应用", async () => {
    mount({ getRuntimeControl: vi.fn(async () => control({ gatewayAddressSource: "env" })) });
    await screen.findByText("当前网关地址由环境变量固定，请修改启动配置后重启");
    expect((screen.getByLabelText("主机") as HTMLInputElement).disabled).toBe(true);
    expect((screen.getByLabelText("端口") as HTMLInputElement).disabled).toBe(true);
    expect((screen.getByRole("button", { name: "应用地址" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("应用失败保留输入并显示错误", async () => {
    const applyGatewayAddress = vi.fn(async () => { throw new Error("port in use"); });
    mount({ applyGatewayAddress });
    await screen.findByDisplayValue("127.0.0.1");
    fireEvent.change(screen.getByLabelText("端口"), { target: { value: "3461" } });
    fireEvent.click(screen.getByRole("button", { name: "应用地址" }));
    expect(await screen.findByRole("alert")).toBeTruthy();
    expect((screen.getByLabelText("端口") as HTMLInputElement).value).toBe("3461");
  });
});
