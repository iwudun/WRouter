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
    gatewayBindHost: "127.0.0.1",
    gatewayEnabled: true,
    gatewayEndpoint: "http://127.0.0.1:3460",
    gatewayAddressSource: "config",
    gatewayState: "running",
    managedBy: "systemd",
    managementEndpoint: "http://127.0.0.1:3462",
    networkEndpoints: [],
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

  it("开启允许局域网访问直接应用 0.0.0.0", async () => {
    const applyGatewayAddress = vi.fn(async () => ({
      gatewayAddressSource: "config" as const,
      gatewayBindHost: "0.0.0.0",
      gatewayEndpoint: "http://127.0.0.1:3460",
      managementEndpoint: "http://127.0.0.1:3462",
      networkEndpoints: [],
      ok: true,
      state: "running" as const
    }));
    mount({ applyGatewayAddress });
    const toggle = screen.getByRole("switch", { name: "允许局域网访问" });
    await waitFor(() => expect((toggle as HTMLInputElement).disabled).toBe(false));
    expect((toggle as HTMLInputElement).checked).toBe(false);
    fireEvent.click(toggle);
    await waitFor(() => expect(applyGatewayAddress).toHaveBeenCalledWith({ host: "0.0.0.0", port: 3460 }));
  });

  it("局域网开启时展示局域网地址与接入引导，并可关闭回 127.0.0.1", async () => {
    const applyGatewayAddress = vi.fn(async () => ({
      gatewayAddressSource: "config" as const,
      gatewayBindHost: "127.0.0.1",
      gatewayEndpoint: "http://127.0.0.1:3460",
      managementEndpoint: "http://127.0.0.1:3462",
      networkEndpoints: [],
      ok: true,
      state: "running" as const
    }));
    mount({
      applyGatewayAddress,
      getRuntimeControl: vi.fn(async () => control({
        gatewayBindHost: "0.0.0.0",
        networkEndpoints: [
          { address: "192.168.1.10", interfaceName: "以太网", endpoint: "http://192.168.1.10:3460" }
        ]
      }))
    });
    expect(await screen.findByText("http://192.168.1.10:3460")).toBeTruthy();
    const toggle = screen.getByRole("switch", { name: "允许局域网访问" });
    expect((toggle as HTMLInputElement).checked).toBe(true);
    expect(screen.getByText("局域网地址")).toBeTruthy();
    expect(screen.getByText(/curl http:\/\/192\.168\.1\.10:3460\/health/)).toBeTruthy();

    fireEvent.click(toggle);
    await waitFor(() => expect(applyGatewayAddress).toHaveBeenCalledWith({ host: "127.0.0.1", port: 3460 }));
  });

  it("局域网开启但没有可用地址时给出提示", async () => {
    mount({
      getRuntimeControl: vi.fn(async () => control({ gatewayBindHost: "0.0.0.0", networkEndpoints: [] }))
    });
    expect(await screen.findByText("未检测到可用的局域网地址，请检查主机的网络连接。")).toBeTruthy();
  });
});
