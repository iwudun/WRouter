// Unit tests for the routing-key cost quota + "total" window (20261129_01).
// 金额限额(maxCost/maxCostCurrency,按实际费用累计执行)与「总共」窗口
// (quotaLifetime,持久累计)的草稿管线往返与归一白名单。
import { describe, expect, it } from "vitest";
import type { ApiKeyConfig } from "@/contracts/app";
import {
  apiKeyLimitsFromDraft,
  createApiKeyDraft,
  createApiKeyEditDraft,
  formatApiKeyQuota,
  formatQuotaUsageDisplay,
  normalizeApiKeyLimits
} from "@/pages/home/shared/api-keys";

function keyWithLimits(limits: Record<string, unknown>): ApiKeyConfig {
  return {
    createdAt: "2026-11-29T00:00:00Z",
    id: "key_1",
    key: "sk-test",
    name: "Key One",
    limits: limits as ApiKeyConfig["limits"]
  };
}

describe("「总共」窗口(quotaLifetime)", () => {
  it("编辑回填:quotaLifetime → quotaWindow=total", () => {
    const draft = createApiKeyEditDraft(keyWithLimits({ maxTokens: 1000, quotaLifetime: true }));
    expect(draft.quotaWindow).toBe("total");
    expect(draft.quotaUnlimited).toBe(false);
  });

  it("提交:total → quotaLifetime=true 且不写 quotaWindowMs(两者互斥)", () => {
    const draft = createApiKeyDraft();
    draft.quotaUnlimited = false;
    draft.quotaTokens = "1000";
    draft.quotaWindow = "total";
    const limits = apiKeyLimitsFromDraft(draft);
    expect(limits?.quotaLifetime).toBe(true);
    expect(limits?.quotaWindowMs).toBeUndefined();
    expect(limits?.maxTokens).toBe(1000);
  });

  it("只有金额限额时 total 也写 quotaLifetime", () => {
    const draft = createApiKeyDraft();
    draft.quotaUnlimited = false;
    draft.quotaTokens = "";
    draft.quotaCost = "10";
    draft.quotaWindow = "total";
    const limits = apiKeyLimitsFromDraft(draft);
    expect(limits?.quotaLifetime).toBe(true);
    expect(limits?.maxCost).toBe(10);
    expect(limits?.maxTokens).toBeUndefined();
  });
});

describe("金额限额(maxCost)草稿管线", () => {
  it("提交:CNY 缺省币种与 USD 直通", () => {
    const draft = createApiKeyDraft();
    draft.quotaUnlimited = false;
    draft.quotaCost = "12.5";
    draft.quotaCostCurrency = "USD";
    const limits = apiKeyLimitsFromDraft(draft);
    expect(limits?.maxCost).toBe(12.5);
    expect(limits?.maxCostCurrency).toBe("USD");
    expect(limits?.quotaWindowMs).toBe(86_400_000); // 缺省窗口 day
  });

  it("编辑回填:maxCost + 币种", () => {
    const draft = createApiKeyEditDraft(keyWithLimits({ maxCost: 100, maxCostCurrency: "CNY", quotaWindowMs: 86_400_000 }));
    expect(draft.quotaCost).toBe("100");
    expect(draft.quotaCostCurrency).toBe("CNY");
    expect(draft.quotaUnlimited).toBe(false);
    const limits = apiKeyLimitsFromDraft(draft);
    expect(limits?.maxCost).toBe(100);
    expect(limits?.maxCostCurrency).toBe("CNY");
  });

  it("无限额度开关:两限额都不写", () => {
    const draft = createApiKeyDraft();
    expect(draft.quotaUnlimited).toBe(true);
    expect(apiKeyLimitsFromDraft(draft)).toBeUndefined();
    draft.quotaCost = "10";
    draft.quotaTokens = "100";
    draft.quotaUnlimited = true;
    expect(apiKeyLimitsFromDraft(draft)).toBeUndefined();
  });

  it("非法金额(0/负数/NaN)不写入", () => {
    const draft = createApiKeyDraft();
    draft.quotaUnlimited = false;
    draft.quotaCost = "-5";
    draft.quotaTokens = "";
    expect(apiKeyLimitsFromDraft(draft)).toBeUndefined();
    draft.quotaCost = "abc";
    expect(apiKeyLimitsFromDraft(draft)).toBeUndefined();
  });
});

describe("normalizeApiKeyLimits 白名单", () => {
  it("接受 maxCost/maxCostCurrency/quotaLifetime", () => {
    const limits = normalizeApiKeyLimits({ maxCost: 7.5, maxCostCurrency: "USD", quotaLifetime: true });
    expect(limits).toEqual({ maxCost: 7.5, maxCostCurrency: "USD", quotaLifetime: true });
  });

  it("maxCostCurrency 非法/缺省归一为 CNY;大小写宽容", () => {
    expect(normalizeApiKeyLimits({ maxCost: 1, maxCostCurrency: "usd" })?.maxCostCurrency).toBe("USD");
    expect(normalizeApiKeyLimits({ maxCost: 1, maxCostCurrency: "EUR" })?.maxCostCurrency).toBe("CNY");
    expect(normalizeApiKeyLimits({ maxCost: 1 })?.maxCostCurrency).toBe("CNY");
  });

  it("非法 maxCost(负数/字符串数字除外)不收", () => {
    expect(normalizeApiKeyLimits({ maxCost: -1 })).toBeUndefined();
    expect(normalizeApiKeyLimits({ maxCost: "3.5" })?.maxCost).toBe(3.5);
    expect(normalizeApiKeyLimits({ maxTokens: -9, quotaLifetime: "yes" })).toBeUndefined();
  });
});

describe("formatApiKeyQuota 文案", () => {
  it("Token + 金额 + 总共窗口", () => {
    expect(formatApiKeyQuota({ maxTokens: 100_000, maxCost: 10, quotaLifetime: true })).toBe("100K tokens + ¥10 All time");
    expect(formatApiKeyQuota({ maxCost: 10, maxCostCurrency: "USD", quotaWindowMs: 86_400_000 })).toBe("$10 per day");
    expect(formatApiKeyQuota({ maxTokens: 1000, quotaWindowMs: 86_400_000 })).toBe("1K tokens per day");
    expect(formatApiKeyQuota(undefined)).toBe("Unlimited");
  });
});

describe("formatQuotaUsageDisplay(已用 / 总额度)", () => {
  it("Token 与金额都按限额录入币种对照;CNY 已用按汇率换算", () => {
    const display = formatQuotaUsageDisplay(
      { maxCost: 10, maxCostCurrency: "CNY", maxTokens: 10_000 },
      { costUsd: 0.5, totalTokens: 3000 },
      7.2
    );
    expect(display.tokens).toBe("3K / 10K");
    // 0.5 USD × 7.2 = ¥3.60,与 ¥10 同币。
    expect(display.cost).toBe("¥3.60 / ¥10");
  });

  it("USD 限额直接显示美元,不按展示币种换算", () => {
    const display = formatQuotaUsageDisplay(
      { maxCost: 0.2, maxCostCurrency: "USD" },
      { costUsd: 0.135, totalTokens: 0 },
      7.2
    );
    expect(display.tokens).toBeUndefined();
    expect(display.cost).toBe("$0.14 / $0.2");
  });

  it("无 RPC 数据(旧后端/读失败)时已用侧显示 —", () => {
    const display = formatQuotaUsageDisplay({ maxCost: 10, maxTokens: 5000 }, undefined, 7.2);
    expect(display.tokens).toBe("— / 5K");
    expect(display.cost).toBe("— / ¥10");
  });

  it("无额度配置时不产生任何行", () => {
    expect(formatQuotaUsageDisplay(undefined, { costUsd: 1, totalTokens: 1 }, 7.2)).toEqual({});
  });
});
