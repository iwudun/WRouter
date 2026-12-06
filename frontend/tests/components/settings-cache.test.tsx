import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { AppConfig } from "@/contracts/app";
import { CacheSettingsSection } from "@/pages/home/components/settings/settings-savings";
import { fallbackConfig } from "@/pages/home/shared/fallbacks";
import { appCopy } from "@/pages/home/shared/i18n";

function mount() {
  const updateConfig = vi.fn();
  render(
    <CacheSettingsSection
      config={fallbackConfig}
      t={(value) => appCopy.zh.text[value] ?? value}
      updateConfig={updateConfig}
    />
  );
  return { updateConfig };
}

describe("CacheSettingsSection", () => {
  it("只展示缓存亲和与全局回退，不展示已退役的压缩和响应缓存", () => {
    mount();
    expect(screen.getByText("缓存亲和")).toBeTruthy();
    expect(screen.getByText("会话粘性")).toBeTruthy();
    expect(screen.getByText("前缀钉扎")).toBeTruthy();
    expect(screen.getByText("失败回退")).toBeTruthy();
    expect(screen.getByText("全局失败回退")).toBeTruthy();
    expect(screen.queryByText("Token 压缩")).toBeNull();
    expect(screen.queryByText("响应缓存")).toBeNull();
  });

  it("粘性开关通过单 setter 写回配置", () => {
    const { updateConfig } = mount();
    fireEvent.click(screen.getAllByRole("switch")[0]);
    expect(updateConfig).toHaveBeenCalledTimes(1);
    const mutator = updateConfig.mock.calls[0][0] as (config: AppConfig) => AppConfig;
    const next = mutator(fallbackConfig);
    expect(next.savings.sticky.enabled).toBe(true);
    expect(next.savings.prefixPin.enabled).toBe(false);
  });
});
