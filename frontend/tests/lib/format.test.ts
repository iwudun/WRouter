import { beforeEach, describe, expect, it } from "vitest";
import { formatCompactNumber } from "@/lib/format";
import {
  normalizeNumberUnitPreference,
  persistNumberUnitPreference,
  readNumberUnitPreference,
  resolveNumberUnitLocale
} from "@/lib/numberUnits";

describe("formatCompactNumber(Token 单位)", () => {
  it("中文从 1 万开始使用万/亿/万亿", () => {
    expect(formatCompactNumber(999, "zh-CN")).toBe("999");
    expect(formatCompactNumber(1_500, "zh-CN")).toBe("1,500");
    expect(formatCompactNumber(10_000, "zh-CN")).toBe("1万");
    expect(formatCompactNumber(100_000_000, "zh-CN")).toBe("1亿");
    expect(formatCompactNumber(1_000_000_000_000, "zh-CN")).toBe("1万亿");
  });

  it("英文从 1 千开始使用 K/M/B/T", () => {
    expect(formatCompactNumber(999, "en-US")).toBe("999");
    expect(formatCompactNumber(1_000, "en-US")).toBe("1K");
    expect(formatCompactNumber(1_500, "en-US")).toBe("1.5K");
    expect(formatCompactNumber(1_000_000, "en-US")).toBe("1M");
    expect(formatCompactNumber(1_000_000_000, "en-US")).toBe("1B");
    expect(formatCompactNumber(1_000_000_000_000, "en-US")).toBe("1T");
  });
});

describe("Token 单位偏好", () => {
  beforeEach(() => window.localStorage.clear());

  it("归一化并解析最终 locale", () => {
    expect(normalizeNumberUnitPreference("zh")).toBe("zh");
    expect(normalizeNumberUnitPreference("en")).toBe("en");
    expect(normalizeNumberUnitPreference("system")).toBe("system");
    expect(normalizeNumberUnitPreference("unknown")).toBe("system");
    expect(resolveNumberUnitLocale("system", "zh")).toBe("zh-CN");
    expect(resolveNumberUnitLocale("system", "en")).toBe("en-US");
    expect(resolveNumberUnitLocale("zh", "en")).toBe("zh-CN");
    expect(resolveNumberUnitLocale("en", "zh")).toBe("en-US");
  });

  it("持久化显式偏好，system 时移除覆盖", () => {
    expect(readNumberUnitPreference()).toBe("system");
    persistNumberUnitPreference("en");
    expect(readNumberUnitPreference()).toBe("en");
    persistNumberUnitPreference("system");
    expect(readNumberUnitPreference()).toBe("system");
  });
});
