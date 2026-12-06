import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { AppConfig } from "@/contracts/app";
import { SettingsView } from "@/pages/home/components/settings";
import { fallbackConfig, fallbackInfo } from "@/pages/home/shared/fallbacks";
import { appCopy } from "@/pages/home/shared/i18n";
import type { SettingsPageId } from "@/pages/home/shared/types";
import { mockWindowWr } from "../helpers/mockWindowWr";

function mount(page: SettingsPageId, config: AppConfig = fallbackConfig) {
  mockWindowWr();
  const client = new QueryClient({ defaultOptions: { queries: { gcTime: Infinity, retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <SettingsView
        appInfo={fallbackInfo}
        config={config}
        copy={appCopy.zh}
        languagePreference="system"
        numberUnitPreference="system"
        launchAtLogin={false}
        notify={vi.fn()}
        onChangeLaunchAtLogin={vi.fn()}
        onChangeObservability={vi.fn()}
        onChangeProxy={vi.fn()}
        onChangeLanguage={vi.fn()}
        onChangeNumberUnit={vi.fn()}
        onChangeTheme={vi.fn()}
        observability={config.observability}
        page={page}
        systemLanguage="zh"
        systemTheme="dark"
        themePreference={config.theme}
        updateConfig={vi.fn()}
      />
    </QueryClientProvider>
  );
}

describe("SettingsView 六类信息架构", () => {
  it("网关页只承载运行状态、监听地址与启动行为", async () => {
    mount("gateway");
    expect(await screen.findByText("服务控制")).toBeTruthy();
    expect(screen.getByText("监听地址")).toBeTruthy();
    expect(screen.queryByText("代理")).toBeNull();
    expect(screen.queryByText("缓存亲和")).toBeNull();
    expect(screen.queryByText("数据")).toBeNull();
  });

  it("网络页独立承载代理管理", () => {
    mount("network");
    expect(screen.getByText("代理")).toBeTruthy();
    expect(screen.queryByText("监听地址")).toBeNull();
    expect(screen.queryByText("缓存亲和")).toBeNull();
  });

  it("缓存与回退页只展示保留的缓存亲和和失败回退", () => {
    mount("cache-fallback");
    expect(screen.getByText("缓存亲和")).toBeTruthy();
    expect(screen.getByText("失败回退")).toBeTruthy();
    expect(screen.queryByText("Token 压缩")).toBeNull();
    expect(screen.queryByText("响应缓存")).toBeNull();
  });

  it("日志与数据页同时承载日志配置和数据导出", () => {
    mount("logs-data");
    expect(screen.getByText("调用日志")).toBeTruthy();
    expect(screen.getByText("捕获请求/响应正文")).toBeTruthy();
    expect(screen.getByText("数据")).toBeTruthy();
    expect(screen.getByText("导出数据")).toBeTruthy();
  });

  it("界面页承载主题、语言、Token 单位和费用显示", () => {
    mount("interface");
    expect(screen.getByText("主题")).toBeTruthy();
    expect(screen.getByText("语言")).toBeTruthy();
    expect(screen.getByText("Token 单位")).toBeTruthy();
    expect(screen.getByText("费用展示")).toBeTruthy();
  });

  it("关闭正文捕获时不展示保留天数", () => {
    mount("logs-data", {
      ...fallbackConfig,
      observability: { ...fallbackConfig.observability, callLogs: true, captureBodies: false }
    });
    expect(screen.queryByText("正文保留天数")).toBeNull();
  });

  it("展示美元时不展示美元兑人民币汇率", () => {
    mount("interface", {
      ...fallbackConfig,
      cost: { ...fallbackConfig.cost, displayCurrency: "USD" }
    });
    expect(screen.queryByText("美元兑人民币汇率")).toBeNull();
  });
});
