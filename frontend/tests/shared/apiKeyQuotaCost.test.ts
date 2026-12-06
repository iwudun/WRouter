// Unit tests for the routing-key quota pipeline (20261129_01 cost quota + "total"
// window; 20261205_01 rework: no unlimited switch, per-key rate limits retired,
// effective status + per-column quota meter + expiration preset echo).
import { describe, expect, it } from "vitest";
import type { ApiKeyConfig } from "@/contracts/app";
import {
  apiKeyEffectiveStatus,
  apiKeyLimitsFromDraft,
  apiKeyQuotaExhausted,
  apiKeyQuotaMeter,
  createApiKeyDraft,
  createApiKeyEditDraft,
  expiresAtFromApiKeyDraft,
  inferredApiKeyExpirationPreset,
  normalizeApiKeyLimits,
  updateApiKeyEditableConfig
} from "@/pages/home/shared/api-keys";

function keyWithLimits(limits: Record<string, unknown>, extra: Partial<ApiKeyConfig> = {}): ApiKeyConfig {
  return {
    createdAt: "2026-11-29T00:00:00Z",
    id: "key_1",
    key: "sk-test",
    name: "Key One",
    limits: limits as ApiKeyConfig["limits"],
    ...extra
  };
}

describe("「总共」窗口(quotaLifetime)", () => {
  it("编辑回填:quotaLifetime → quotaWindow=total", () => {
    const draft = createApiKeyEditDraft(keyWithLimits({ maxTokens: 1000, quotaLifetime: true }));
    expect(draft.quotaWindow).toBe("total");
    expect(draft.quotaTokens).toBe("1000");
  });

  it("提交:total → quotaLifetime=true 且不写 quotaWindowMs(两者互斥)", () => {
    const draft = { ...createApiKeyDraft(), quotaTokens: "1000", quotaWindow: "total" as const };
    const limits = apiKeyLimitsFromDraft(draft);
    expect(limits?.quotaLifetime).toBe(true);
    expect(limits?.quotaWindowMs).toBeUndefined();
    expect(limits?.maxTokens).toBe(1000);
  });

  it("只有金额限额时 total 也写 quotaLifetime", () => {
    const draft = { ...createApiKeyDraft(), quotaTokens: "", quotaCost: "10", quotaWindow: "total" as const };
    const limits = apiKeyLimitsFromDraft(draft);
    expect(limits?.quotaLifetime).toBe(true);
    expect(limits?.maxCost).toBe(10);
    expect(limits?.maxTokens).toBeUndefined();
  });
});

describe("金额限额(maxCost)草稿管线", () => {
  it("提交:CNY 缺省币种与 USD 直通", () => {
    const draft = { ...createApiKeyDraft(), quotaCost: "12.5", quotaCostCurrency: "USD" as const };
    const limits = apiKeyLimitsFromDraft(draft);
    expect(limits?.maxCost).toBe(12.5);
    expect(limits?.maxCostCurrency).toBe("USD");
    expect(limits?.quotaWindowMs).toBe(86_400_000); // 缺省窗口 day
  });

  it("编辑回填:maxCost + 币种", () => {
    const draft = createApiKeyEditDraft(keyWithLimits({ maxCost: 100, maxCostCurrency: "CNY", quotaWindowMs: 86_400_000 }));
    expect(draft.quotaCost).toBe("100");
    expect(draft.quotaCostCurrency).toBe("CNY");
    const limits = apiKeyLimitsFromDraft(draft);
    expect(limits?.maxCost).toBe(100);
    expect(limits?.maxCostCurrency).toBe("CNY");
  });

  it("Token 与金额都留空 = 不限额(没有「无限额度」开关)", () => {
    expect(apiKeyLimitsFromDraft(createApiKeyDraft())).toBeUndefined();
  });

  it("非法金额(0/负数/NaN)不写入", () => {
    expect(apiKeyLimitsFromDraft({ ...createApiKeyDraft(), quotaCost: "-5" })).toBeUndefined();
    expect(apiKeyLimitsFromDraft({ ...createApiKeyDraft(), quotaCost: "abc" })).toBeUndefined();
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

  it("速率限制字段已下线:读到即丢弃,只保留额度字段", () => {
    expect(
      normalizeApiKeyLimits({ rpm: 60, rph: 100, tpm: 5000, tph: 10_000, tpd: 50_000, rpd: 9, maxRequests: 5, windowMs: 60_000, ipm: 3 })
    ).toBeUndefined();
    expect(
      normalizeApiKeyLimits({ rpm: 60, maxTokens: 1000, quotaWindowMs: 3_600_000 })
    ).toEqual({ maxTokens: 1000, quotaWindowMs: 3_600_000 });
  });
});

describe("apiKeyQuotaMeter(列表 Token / 成本列的额度计量)", () => {
  it("没配对应限额 → undefined(该列显示累计用量)", () => {
    expect(apiKeyQuotaMeter(undefined, { costUsd: 1, totalTokens: 1 }, "tokens")).toBeUndefined();
    expect(apiKeyQuotaMeter({ maxTokens: 100 }, undefined, "cost")).toBeUndefined();
  });

  it("已用取窗口内实际累计;窗口标签随 lifetime / 窗口值", () => {
    expect(apiKeyQuotaMeter({ maxTokens: 10_000, quotaWindowMs: 3_600_000 }, { totalTokens: 3000, costUsd: 0 }, "tokens")).toEqual({
      limit: 10_000,
      ratio: 0.3,
      used: 3000,
      windowLabel: "per hour"
    });
    expect(
      apiKeyQuotaMeter({ maxCost: 10, maxCostCurrency: "USD", quotaLifetime: true }, { costUsd: 4, totalTokens: 0 }, "cost")
    ).toEqual({ limit: 10, ratio: 0.4, used: 4, windowLabel: "All time" });
  });

  it("金额限额是人民币时,比例按汇率折算后再比(已用侧入账是 USD)", () => {
    // 限额 ¥72 = $10;已用 $3.6 → 36%
    const meter = apiKeyQuotaMeter({ maxCost: 72, maxCostCurrency: "CNY" }, { costUsd: 3.6 }, "cost", 7.2);
    expect(meter).toEqual({ limit: 72, ratio: 0.36, used: 3.6, windowLabel: "per day" });
    // 汇率非法回退 7.2
    expect(apiKeyQuotaMeter({ maxCost: 72 }, { costUsd: 3.6 }, "cost", 0)?.ratio).toBeCloseTo(0.36);
  });

  it("RPC 无窗口数据(旧后端 / 读失败,只有 totals)→ 已用与比例都是 undefined", () => {
    const meter = apiKeyQuotaMeter({ maxCost: 10 }, { totals: { costUsd: 99, requestCount: 1, totalTokens: 1 } }, "cost");
    expect(meter).toEqual({ limit: 10, ratio: undefined, used: undefined, windowLabel: "per day" });
  });
});

describe("apiKeyQuotaExhausted / apiKeyEffectiveStatus(有效状态)", () => {
  it("金额额度:按录入币种换算成 USD 比较,used >= limit 即用尽", () => {
    const limits = { maxCost: 72, maxCostCurrency: "CNY" as const, quotaLifetime: true };
    expect(apiKeyQuotaExhausted(limits, { costUsd: 9.99 }, 7.2)).toBe(false);
    expect(apiKeyQuotaExhausted(limits, { costUsd: 10 }, 7.2)).toBe(true);
    // 汇率非法回退 7.2
    expect(apiKeyQuotaExhausted(limits, { costUsd: 10 }, 0)).toBe(true);
    expect(apiKeyQuotaExhausted({ maxCost: 1, maxCostCurrency: "USD" }, { costUsd: 1 }, 7.2)).toBe(true);
  });

  it("「总共」Token 额度按实际累计判;窗口化 Token 额度不参与(执行侧是估算预扣)", () => {
    expect(apiKeyQuotaExhausted({ maxTokens: 100, quotaLifetime: true }, { totalTokens: 100 }, 7.2)).toBe(true);
    expect(apiKeyQuotaExhausted({ maxTokens: 100, quotaWindowMs: 86_400_000 }, { totalTokens: 500 }, 7.2)).toBe(false);
    expect(apiKeyQuotaExhausted({ maxTokens: 100, quotaLifetime: true }, undefined, 7.2)).toBe(false);
  });

  it("优先级互斥:禁用 → 过期 → 额度用尽 → 启用", () => {
    const past = new Date(Date.now() - 1000).toISOString();
    const exhaustedUsage = { costUsd: 10 };
    const exhaustedLimits = { maxCost: 72, maxCostCurrency: "CNY" as const };
    expect(apiKeyEffectiveStatus({ enabled: false, expiresAt: past, limits: exhaustedLimits }, exhaustedUsage, 7.2)).toBe("disabled");
    expect(apiKeyEffectiveStatus({ enabled: true, expiresAt: past, limits: exhaustedLimits }, exhaustedUsage, 7.2)).toBe("expired");
    expect(apiKeyEffectiveStatus({ enabled: true, expiresAt: undefined, limits: exhaustedLimits }, exhaustedUsage, 7.2)).toBe("exhausted");
    expect(apiKeyEffectiveStatus({ enabled: true, expiresAt: undefined, limits: exhaustedLimits }, undefined, 7.2)).toBe("enabled");
    expect(apiKeyEffectiveStatus({ enabled: true, expiresAt: undefined, limits: undefined }, undefined, 7.2)).toBe("enabled");
  });
});

describe("过期档位回显与保存", () => {
  it("按 expiresAt − createdAt 推断 7/30/90 天;推不出 → undefined", () => {
    const created = { createdAt: "2026-11-05T10:00:00.000Z" };
    expect(inferredApiKeyExpirationPreset({ ...created, expiresAt: "2026-11-12T10:00:00.000Z" })).toBe("7d");
    expect(inferredApiKeyExpirationPreset({ ...created, expiresAt: "2026-12-05T10:00:00.000Z" })).toBe("30d");
    expect(inferredApiKeyExpirationPreset({ ...created, expiresAt: "2027-02-03T10:00:00.000Z" })).toBe("90d");
    expect(inferredApiKeyExpirationPreset({ ...created, expiresAt: "2026-12-31T00:00:00.000Z" })).toBeUndefined();
    // 遗留密钥(epoch 创建时间)无从推断
    expect(inferredApiKeyExpirationPreset({ createdAt: "1970-01-01T00:00:00.000Z", expiresAt: "2026-12-05T10:00:00.000Z" })).toBeUndefined();
    expect(inferredApiKeyExpirationPreset({ ...created, expiresAt: undefined })).toBeUndefined();
  });

  it("编辑回填:推得出的档位回显为选中,推不出回退自定义", () => {
    const created = { createdAt: "2026-11-05T10:00:00.000Z" };
    expect(createApiKeyEditDraft(keyWithLimits({}, { ...created, expiresAt: "2026-12-05T10:00:00.000Z" })).expirationPreset).toBe("30d");
    expect(createApiKeyEditDraft(keyWithLimits({}, { ...created, expiresAt: "2026-12-31T00:00:00.000Z" })).expirationPreset).toBe("custom");
    expect(createApiKeyEditDraft(keyWithLimits({})).expirationPreset).toBe("never");
  });

  it("档位没改 → 沿用原过期时间(不顺延);改了 → 从现在重新起算", () => {
    const current = keyWithLimits({}, { createdAt: "2026-11-05T10:00:00.000Z", expiresAt: "2026-12-05T10:00:00.000Z" });
    expect(expiresAtFromApiKeyDraft({ ...createApiKeyDraft(), expirationPreset: "30d" }, current)).toBe("2026-12-05T10:00:00.000Z");
    expect(expiresAtFromApiKeyDraft({ ...createApiKeyDraft(), expirationPreset: "never" }, current)).toBeUndefined();

    const before = Date.now();
    const renewed = new Date(expiresAtFromApiKeyDraft({ ...createApiKeyDraft(), expirationPreset: "7d" }, current)!).getTime();
    expect(renewed).toBeGreaterThanOrEqual(before + 7 * 86_400_000 - 1000);
    // 新建(没有 current)照旧从现在起算
    const fresh = new Date(expiresAtFromApiKeyDraft({ ...createApiKeyDraft(), expirationPreset: "7d" })!).getTime();
    expect(fresh).toBeGreaterThanOrEqual(before + 7 * 86_400_000 - 1000);
  });

  it("编辑保存丢弃已下线的速率限制字段,保留额度与身份字段", () => {
    const current = keyWithLimits(
      { rpm: 60, tpm: 5000, maxRequests: 5, windowMs: 60_000, maxCost: 10, quotaLifetime: true },
      { createdAt: "2026-11-05T10:00:00.000Z", expiresAt: "2026-12-05T10:00:00.000Z" }
    );
    const saved = updateApiKeyEditableConfig(current, { ...createApiKeyEditDraft(current), name: "Renamed" });
    expect(saved.limits).toEqual({ maxCost: 10, maxCostCurrency: "CNY", quotaLifetime: true });
    expect(saved).toMatchObject({ createdAt: current.createdAt, id: "key_1", key: "sk-test", name: "Renamed", expiresAt: "2026-12-05T10:00:00.000Z" });
    expect(saved.models).toBeUndefined();
  });
});
