import { describe, expect, it } from "vitest";
import { formatCost, formatUsdCost } from "@/lib/format";
import {
  convertPriceValue,
  isValidModelPriceEntry,
  modelPricesForModels,
  providerModelPrice
} from "@/pages/home/shared/providers";
import { buildTokenActivity } from "@/lib/usage-activity";
import type { UsageSeriesPoint } from "@/contracts/app";

// 20261126_01 §7.5 / §7.1 / §6.4:展示换算、价格目录过滤、币种换算与
// 按天聚合的未定价计数。

describe("formatCost(展示币种换算)", () => {
  it("USD 直显(与旧 formatUsdCost 同形)", () => {
    expect(formatCost(0.045, "USD", 7.2)).toBe("$0.05");
    expect(formatCost(0, "USD", 7.2)).toBe("$0.00");
    expect(formatCost(undefined, "USD", 7.2)).toBe("$0.00");
    // 小额分支保留 6 位。
    expect(formatCost(0.005, "USD", 1)).toBe("$0.005000");
  });

  it("CNY 按汇率换 ¥(小数位阈值按换算后金额)", () => {
    expect(formatCost(1, "CNY", 7.2)).toBe("¥7.20");
    expect(formatCost(0.001, "CNY", 7.2)).toBe("¥0.007200");
  });

  it("汇率非法回退 USD(同 magpie:显示金额而不隐藏)", () => {
    expect(formatCost(1, "CNY", 0)).toBe("$1.00");
    expect(formatCost(1, "CNY", NaN)).toBe("$1.00");
    expect(formatCost(1, "CNY", -3)).toBe("$1.00");
  });

  it("formatUsdCost 保持 USD 快捷分支行为", () => {
    expect(formatUsdCost(0.045)).toBe("$0.05");
    expect(formatUsdCost(0)).toBe("$0.00");
  });
});

describe("modelPricesForModels(价格目录过滤)", () => {
  const price = {
    currency: "CNY" as const,
    inputPerMillion: 9,
    outputPerMillion: 72
  };

  it("丢掉不在 models 里的键与非法条目;空则 undefined", () => {
    const prices = {
      "m-a": price,
      "m-gone": price,
      bad: { inputPerMillion: -1, outputPerMillion: 2 }
    };
    expect(modelPricesForModels(prices, ["m-a", "m-b"])).toEqual({ "m-a": price });
    expect(modelPricesForModels(undefined, ["m-a"])).toBeUndefined();
    expect(modelPricesForModels({ "m-gone": price }, ["m-a"])).toBeUndefined();
  });

  it("isValidModelPriceEntry:四价范围与分档阈值校验", () => {
    expect(isValidModelPriceEntry(price)).toBe(true);
    expect(isValidModelPriceEntry({ ...price, inputPerMillion: -1 })).toBe(false);
    expect(isValidModelPriceEntry({ inputPerMillion: 1 })).toBe(false);
    expect(isValidModelPriceEntry({ ...price, currency: "EUR" })).toBe(false);
    expect(
      isValidModelPriceEntry({
        ...price,
        tiers: [{ aboveTokens: 272000, inputPerMillion: 18, outputPerMillion: 108 }]
      })
    ).toBe(true);
    // 阈值重复 / 非递增。
    expect(
      isValidModelPriceEntry({
        ...price,
        tiers: [
          { aboveTokens: 1000, inputPerMillion: 2, outputPerMillion: 3 },
          { aboveTokens: 1000, inputPerMillion: 4, outputPerMillion: 5 }
        ]
      })
    ).toBe(false);
    expect(
      isValidModelPriceEntry({
        ...price,
        tiers: [
          { aboveTokens: 2000, inputPerMillion: 2, outputPerMillion: 3 },
          { aboveTokens: 1000, inputPerMillion: 4, outputPerMillion: 5 }
        ]
      })
    ).toBe(false);
    // 档位没有任何单价覆盖。
    expect(
      isValidModelPriceEntry({ ...price, tiers: [{ aboveTokens: 1000 }] })
    ).toBe(false);
  });

  it("providerModelPrice:非法条目读为未定价", () => {
    const provider = {
      modelPrices: { "m-a": price, bad: { inputPerMillion: "x" } }
    } as never;
    expect(providerModelPrice(provider, "m-a")).toEqual(price);
    expect(providerModelPrice(provider, "bad")).toBeUndefined();
    expect(providerModelPrice(provider, "missing")).toBeUndefined();
  });

  it("convertPriceValue:CNY↔USD 按汇率,保留 6 位", () => {
    expect(convertPriceValue(9, "CNY", "USD", 7.2)).toBe(1.25);
    expect(convertPriceValue(1.25, "USD", "CNY", 7.2)).toBe(9);
    // 非法汇率回退 7.2。
    expect(convertPriceValue(7.2, "CNY", "USD", NaN)).toBe(1);
    expect(convertPriceValue(5, "CNY", "CNY", 7.2)).toBe(5);
  });
});

describe("buildTokenActivity(未定价计数按天聚合)", () => {
  const base = {
    errorCount: 0,
    inputTokens: 0,
    outputTokens: 0,
    totalTokens: 0,
    costUsd: 0,
    avgDurationMs: 0,
    cacheRatio: 0,
    cacheTokens: 0,
    avgFirstByteMs: 0,
    avgDecodeTps: 0,
    successRate: 1
  };
  const point = (bucket: string, unpricedRequests?: number): UsageSeriesPoint =>
    ({ ...base, bucket, label: bucket, requestCount: 1, ...(unpricedRequests !== undefined ? { unpricedRequests } : {}) }) as UsageSeriesPoint;

  it("同日两个小时的未定价条数相加(P3 验收 4)", () => {
    const summary = buildTokenActivity([
      point("2026-11-29T01:00:00+00:00", 2),
      point("2026-11-29T02:00:00+00:00", 1)
    ]);
    const day = summary.cells.find((cell) => cell.dateKey === "2026-11-29");
    expect(day?.point?.unpricedRequests).toBe(3);
  });

  it("缺失字段的旧点按 0 计", () => {
    const summary = buildTokenActivity([
      point("2026-11-29T01:00:00+00:00"),
      point("2026-11-29T02:00:00+00:00", 4)
    ]);
    const day = summary.cells.find((cell) => cell.dateKey === "2026-11-29");
    expect(day?.point?.unpricedRequests).toBe(4);
  });
});
