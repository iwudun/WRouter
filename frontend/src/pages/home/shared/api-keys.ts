import type {
  AppConfig,
  ApiKeyConfig,
  ApiKeyLimitConfig,
  ApiKeyQuotaUsageEntry,
} from "@/contracts/app";

import { isPlainRecord, stringValue, uniqueStrings } from "./common";
import type { AddApiKeyDraft, ApiKeyListItem, QuotaWindowPreset } from "./types";

/** 后端 `pricing::DEFAULT_USD_CNY_RATE`:汇率非法时的回退值(额度换算同口径)。 */
const DEFAULT_USD_CNY_RATE = 7.2;

/** 遗留密钥(纯字符串迁移而来)没有创建时间(epoch 0);早于 2001 年的一律按
 *  「未知」处理,而不是显示「56 年前」。 */
export const MEANINGFUL_CREATED_AT_MS = 978307200_000;

export function normalizeApiKeys(values: unknown, legacyKey?: string): ApiKeyConfig[] {
  const items = Array.isArray(values) ? values : [];
  const seen = new Set<string>();
  const result: ApiKeyConfig[] = [];
  for (const [index, value] of [...items, legacyKey ?? ""].entries()) {
    const apiKey = normalizeApiKeyConfig(value, index);
    const trimmed = apiKey?.key.trim();
    if (!apiKey || !trimmed || seen.has(trimmed)) {
      continue;
    }
    seen.add(trimmed);
    result.push({
      createdAt: apiKey.createdAt,
      ...(apiKey.enabled === false ? { enabled: false } : {}),
      ...(apiKey.expiresAt ? { expiresAt: apiKey.expiresAt } : {}),
      id: apiKey.id,
      key: trimmed,
      ...(apiKey.limits ? { limits: apiKey.limits } : {}),
      ...((apiKey.models ?? []).length ? { models: apiKey.models } : {}),
      ...(apiKey.name ? { name: apiKey.name } : {})
    });
  }
  return result;
}

export function normalizeApiKeyConfig(value: unknown, index: number): ApiKeyConfig | undefined {
  if (typeof value === "string") {
    return value.trim()
      ? {
          createdAt: new Date(0).toISOString(),
          id: `key-${index + 1}`,
          key: value.trim(),
          name: `Routing Key ${index + 1}`
        }
      : undefined;
  }
  if (!isPlainRecord(value)) {
    return undefined;
  }
  const key = stringValue(value.key) || stringValue(value.value) || stringValue(value.APIKEY);
  if (!key) {
    return undefined;
  }
  const limits = normalizeApiKeyLimits(value.limits);
  const name = stringValue(value.name);
  const models = Array.isArray(value.models)
    ? uniqueStrings(value.models.map((item) => String(item).trim()).filter(Boolean))
    : [];
  return {
    createdAt: stringValue(value.createdAt) || new Date(0).toISOString(),
    ...(value.enabled === false ? { enabled: false } : {}),
    ...(stringValue(value.expiresAt) ? { expiresAt: stringValue(value.expiresAt) } : {}),
    id: stringValue(value.id) || `key-${index + 1}`,
    key,
    ...(limits ? { limits } : {}),
    ...(models.length ? { models } : {}),
    ...(name ? { name } : {})
  };
}

/** 额度白名单:只保留 Token 额度 / 金额额度 / 统计窗口。按密钥的速率限制
 *  (rpm/rph/rpd/tpm/tph/tpd)与更早的 maxRequests/windowMs/图像限制已于
 *  2026-12-05 下线 —— 后端不再执行,这里读到即丢弃,下一次保存自然清掉。 */
export function normalizeApiKeyLimits(value: unknown): ApiKeyLimitConfig | undefined {
  if (!isPlainRecord(value)) {
    return undefined;
  }
  const limits: ApiKeyLimitConfig = {};
  const maxTokens = positiveInteger(value.maxTokens);
  if (maxTokens) {
    limits.maxTokens = maxTokens;
  }
  // 20261129_01:金额限额(正数,可带小数)+ 币种
  const maxCost = positiveNumber(value.maxCost);
  if (maxCost) {
    limits.maxCost = maxCost;
    const currency = typeof value.maxCostCurrency === "string" ? value.maxCostCurrency.toUpperCase() : "";
    limits.maxCostCurrency = currency === "USD" ? "USD" : "CNY";
  }
  if (value.quotaLifetime === true) {
    limits.quotaLifetime = true;
  } else {
    const quotaWindowMs = positiveInteger(value.quotaWindowMs);
    if (quotaWindowMs) {
      limits.quotaWindowMs = quotaWindowMs;
    }
  }
  return Object.keys(limits).length ? limits : undefined;
}

export function createApiKeyList(config: AppConfig): ApiKeyListItem[] {
  return normalizeApiKeys(config.APIKEYS, config.APIKEY).map((key, index) => ({
    createdAt: key.createdAt,
    enabled: key.enabled !== false,
    expiresAt: key.expiresAt,
    index,
    key,
    keyValue: key.key,
    limits: key.limits,
    masked: maskApiKey(key.key),
    models: key.models ?? [],
    name: key.name?.trim() || `Routing Key ${index + 1}`
  }));
}

export function createApiKeyDraft(): AddApiKeyDraft {
  return {
    enabled: true,
    expirationPreset: "never",
    expiresAt: toDatetimeLocalValue(addDays(new Date(), 30)),
    models: [],
    name: "",
    quotaCost: "",
    quotaCostCurrency: "CNY",
    quotaTokens: "",
    quotaWindow: "day"
  };
}

export function createApiKeyEditDraft(apiKey: ApiKeyConfig): AddApiKeyDraft {
  const quotaWindowMs = apiKey.limits?.quotaWindowMs;
  const quotaWindowPreset = quotaWindowPresetFromMs(quotaWindowMs);
  return {
    enabled: apiKey.enabled !== false,
    // 推得出的档位(7/30/90 天)原样回显;推不出 → 自定义 + 原时间直填
    expirationPreset: inferredApiKeyExpirationPreset(apiKey) ?? (apiKey.expiresAt ? "custom" : "never"),
    expiresAt: datetimeLocalValueFromIso(apiKey.expiresAt),
    models: apiKey.models ?? [],
    name: apiKey.name ?? "",
    quotaCost: apiKey.limits?.maxCost ? String(apiKey.limits.maxCost) : "",
    quotaCostCurrency: apiKey.limits?.maxCostCurrency === "USD" ? "USD" : "CNY",
    quotaTokens: apiKey.limits?.maxTokens ? String(apiKey.limits.maxTokens) : "",
    // 「总共」优先;其余不在已知档位内的窗口 → "custom" + 原值,保存时原样回写(20261105 C-9)
    quotaWindow: apiKey.limits?.quotaLifetime
      ? "total"
      : quotaWindowPreset ?? (quotaWindowMs ? "custom" : "day"),
    quotaWindowCustomMs: !apiKey.limits?.quotaLifetime && quotaWindowPreset ? undefined : quotaWindowMs
  };
}

export function apiKeyMatchesQuery(apiKey: ApiKeyListItem, query: string): boolean {
  if (!query) {
    return true;
  }

  return [apiKey.name, apiKey.keyValue, apiKey.masked, apiKey.key.id].some((value) =>
    value.toLowerCase().includes(query)
  );
}

const EXPIRATION_PRESET_DAYS: Array<{ days: number; preset: "7d" | "30d" | "90d" }> = [
  { days: 7, preset: "7d" },
  { days: 30, preset: "30d" },
  { days: 90, preset: "90d" }
];

/** 编辑回显用:按 `expiresAt − createdAt` 推断创建时选的档位(7/30/90 天)。
 *  档位本身不落库,创建时 `expiresAt = 创建时刻 + N 天`,所以差值落在 N 天
 *  (±14 分钟)即认定。推不出 → undefined(调用方回退「自定义」)。 */
export function inferredApiKeyExpirationPreset(
  apiKey: Pick<ApiKeyConfig, "createdAt" | "expiresAt">
): "7d" | "30d" | "90d" | undefined {
  if (!apiKey.expiresAt || !apiKey.createdAt) {
    return undefined;
  }
  const created = new Date(apiKey.createdAt).getTime();
  const expires = new Date(apiKey.expiresAt).getTime();
  if (!Number.isFinite(created) || !Number.isFinite(expires) || created < MEANINGFUL_CREATED_AT_MS) {
    return undefined;
  }
  const days = (expires - created) / 86_400_000;
  return EXPIRATION_PRESET_DAYS.find(({ days: presetDays }) => Math.abs(days - presetDays) < 0.01)?.preset;
}

export function createGeneratedApiKey(draft: AddApiKeyDraft): ApiKeyConfig {
  const key = generateApiKeyValue();
  const limits = apiKeyLimitsFromDraft(draft);
  const expiresAt = expiresAtFromApiKeyDraft(draft);
  return {
    createdAt: new Date().toISOString(),
    ...(draft.enabled === false ? { enabled: false } : {}),
    ...(expiresAt ? { expiresAt } : {}),
    id: generateApiKeyId(),
    key,
    ...(limits ? { limits } : {}),
    ...(draft.models.length ? { models: [...draft.models] } : {}),
    name: draft.name.trim()
  };
}

export function updateApiKeyEditableConfig(apiKey: ApiKeyConfig, draft: AddApiKeyDraft): ApiKeyConfig {
  const limits = apiKeyLimitsFromDraft(draft);
  const expiresAt = expiresAtFromApiKeyDraft(draft, apiKey);
  return {
    createdAt: apiKey.createdAt,
    ...(draft.enabled === false ? { enabled: false } : {}),
    id: apiKey.id,
    key: apiKey.key,
    ...(draft.models.length ? { models: [...draft.models] } : {}),
    ...(draft.name.trim() ? { name: draft.name.trim() } : {}),
    ...(expiresAt ? { expiresAt } : {}),
    ...(limits ? { limits } : {})
  };
}

export function apiKeyLimitsFromDraft(draft: AddApiKeyDraft): ApiKeyLimitConfig | undefined {
  const limits: ApiKeyLimitConfig = {};
  // Token 与金额都留空 = 不限额(没有「无限额度」开关)
  const quotaTokens = positiveInteger(draft.quotaTokens);
  const quotaCost = positiveNumber(draft.quotaCost);
  if (quotaTokens) {
    limits.maxTokens = quotaTokens;
  }
  if (quotaCost) {
    // 金额限额与 Token 共用统计窗口(20261129_01)
    limits.maxCost = quotaCost;
    limits.maxCostCurrency = draft.quotaCostCurrency;
  }
  if (quotaTokens || quotaCost) {
    if (draft.quotaWindow === "total") {
      // 「总共」窗口 → quotaLifetime,不写 quotaWindowMs(两者互斥)
      limits.quotaLifetime = true;
    } else {
      // 原窗口值不在已知档位 → 原样回写;绝不静默降级成 day(20261105 C-9)
      limits.quotaWindowMs = draft.quotaWindow === "custom"
        ? draft.quotaWindowCustomMs ?? QUOTA_WINDOW_MS.day
        : quotaWindowMsFromPreset(draft.quotaWindow);
    }
  }
  return Object.keys(limits).length ? limits : undefined;
}

export function expiresAtFromApiKeyDraft(draft: AddApiKeyDraft, current?: ApiKeyConfig): string | undefined {
  if (draft.expirationPreset === "never") {
    return undefined;
  }
  if (draft.expirationPreset === "custom") {
    const date = new Date(draft.expiresAt);
    return Number.isFinite(date.getTime()) ? date.toISOString() : undefined;
  }
  // 编辑态:档位是按创建时间推断回来的、用户没动 → 沿用原过期时间。
  // 否则「只改个名字」会把有效期顺延成「现在 + N 天」。
  if (current && current.expiresAt && inferredApiKeyExpirationPreset(current) === draft.expirationPreset) {
    return current.expiresAt;
  }
  const days = draft.expirationPreset === "7d" ? 7 : draft.expirationPreset === "90d" ? 90 : 30;
  return addDays(new Date(), days).toISOString();
}

export type ApiKeyExpirationStatus = "expired" | "expiring" | "none" | "valid";

export const API_KEY_EXPIRING_SOON_MS = 7 * 86_400_000;

export function apiKeyExpirationStatus(expiresAt: string | undefined, now = Date.now()): ApiKeyExpirationStatus {
  if (!expiresAt) {
    return "none";
  }
  const time = new Date(expiresAt).getTime();
  if (!Number.isFinite(time)) {
    return "none";
  }
  if (time <= now) {
    return "expired";
  }
  if (time <= now + API_KEY_EXPIRING_SOON_MS) {
    return "expiring";
  }
  return "valid";
}

/** 列表「有效状态」口径(状态列与筛选共用,互斥):禁用 → 过期 → 额度用尽 → 启用。 */
export type ApiKeyEffectiveStatus = "enabled" | "disabled" | "expired" | "exhausted";

/** 持久额度门(金额 / 「总共」Token)是否已用尽 —— 与后端 `quota_gate` 同口径
 *  (`used >= limit` 即拒)。窗口化 Token 额度走内存估算预扣,而列表展示的
 *  「已用」是实际用量,两者可能不一致,不参与该判定。 */
export function apiKeyQuotaExhausted(
  limits: ApiKeyLimitConfig | undefined,
  usage: ApiKeyQuotaUsageEntry | undefined,
  usdCnyRate: number
): boolean {
  if (!limits || !usage) {
    return false;
  }
  if (limits.maxCost && typeof usage.costUsd === "number") {
    const rate = Number.isFinite(usdCnyRate) && usdCnyRate > 0 ? usdCnyRate : DEFAULT_USD_CNY_RATE;
    const limitUsd = limits.maxCostCurrency === "USD" ? limits.maxCost : limits.maxCost / rate;
    if (usage.costUsd >= limitUsd) {
      return true;
    }
  }
  return Boolean(
    limits.quotaLifetime && limits.maxTokens && typeof usage.totalTokens === "number" && usage.totalTokens >= limits.maxTokens
  );
}

export function apiKeyEffectiveStatus(
  apiKey: Pick<ApiKeyListItem, "enabled" | "expiresAt" | "limits">,
  usage: ApiKeyQuotaUsageEntry | undefined,
  usdCnyRate: number
): ApiKeyEffectiveStatus {
  if (!apiKey.enabled) {
    return "disabled";
  }
  if (apiKeyExpirationStatus(apiKey.expiresAt) === "expired") {
    return "expired";
  }
  if (apiKeyQuotaExhausted(apiKey.limits, usage, usdCnyRate)) {
    return "exhausted";
  }
  return "enabled";
}

export type ApiKeyQuotaMetric = "tokens" | "cost";

/** 列表 Token / 成本列的额度计量:已用 = `getApiKeyQuotaUsage` 按该密钥统计
 *  窗口的实际累计;没配对应限额 → undefined(该列改显示累计用量)。 */
export type ApiKeyQuotaMeter = {
  limit: number;
  /** 已用 / 限额(同币种、同单位相比);RPC 无数据时 undefined(进度条不画) */
  ratio: number | undefined;
  /** 该密钥统计窗口内的实际累计;RPC 无数据时 undefined(显示「—」) */
  used: number | undefined;
  /** 统计窗口标签:总共 | per day | per 2h */
  windowLabel: string;
};

export function apiKeyQuotaMeter(
  limits: ApiKeyLimitConfig | undefined,
  usage: ApiKeyQuotaUsageEntry | undefined,
  metric: ApiKeyQuotaMetric,
  usdCnyRate = DEFAULT_USD_CNY_RATE
): ApiKeyQuotaMeter | undefined {
  const limit = metric === "tokens" ? limits?.maxTokens : limits?.maxCost;
  if (!limit) {
    return undefined;
  }
  const raw = usage ? (metric === "tokens" ? usage.totalTokens : usage.costUsd) : undefined;
  const used = typeof raw === "number" ? raw : undefined;
  // 已用侧入账恒为 USD / 实际 Token 数;金额限额按录入币种折成 USD 再比。
  const rate = Number.isFinite(usdCnyRate) && usdCnyRate > 0 ? usdCnyRate : DEFAULT_USD_CNY_RATE;
  const limitBase = metric === "tokens" || limits?.maxCostCurrency === "USD" ? limit : limit / rate;
  return {
    limit,
    ratio: used === undefined ? undefined : used / limitBase,
    used,
    windowLabel: limits?.quotaLifetime ? "All time" : limitWindowLabel(limits?.quotaWindowMs)
  };
}

/** 金额限额录入币种(缺省 CNY)对应的 `formatCost` 币种。 */
export function apiKeyCostCurrency(limits: ApiKeyLimitConfig | undefined): "CNY" | "USD" {
  return limits?.maxCostCurrency === "USD" ? "USD" : "CNY";
}

export function limitWindowLabel(quotaWindowMs: number | undefined): string {
  const preset = quotaWindowPresetFromMs(quotaWindowMs);
  if (preset) return `per ${preset}`;
  const custom = formatQuotaWindowDuration(quotaWindowMs);
  return custom ? `per ${custom}` : "per day";
}

export function formatCompactTokenCount(value: number): string {
  // 十亿级是长跑密钥的常态(参考页写作 2.94B),不能再缩成 2940M。
  if (value >= 1_000_000_000) {
    const billions = value / 1_000_000_000;
    return `${billions >= 10 ? Math.round(billions) : Math.round(billions * 100) / 100}B`;
  }
  if (value >= 1_000_000) {
    const millions = value / 1_000_000;
    return `${millions >= 10 ? Math.round(millions) : Math.round(millions * 10) / 10}M`;
  }
  if (value >= 1_000) {
    return `${Math.round(value / 1_000)}K`;
  }
  return String(value);
}

export type RelativeTimeUnit = "day" | "hour" | "minute" | "month" | "year";
export type RelativeTimeValue = { unit: RelativeTimeUnit; value: number } | "now";

export function relativeTimeValue(value: string | undefined, now = Date.now()): RelativeTimeValue {
  if (!value) {
    return "now";
  }
  const time = new Date(value).getTime();
  if (!Number.isFinite(time)) {
    return "now";
  }
  const seconds = Math.max(0, Math.round((now - time) / 1000));
  if (seconds < 60) {
    return "now";
  }
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) {
    return { unit: "minute", value: minutes };
  }
  const hours = Math.round(minutes / 60);
  if (hours < 24) {
    return { unit: "hour", value: hours };
  }
  const days = Math.round(hours / 24);
  if (days < 30) {
    return { unit: "day", value: days };
  }
  const months = Math.round(days / 30);
  if (months < 12) {
    return { unit: "month", value: months };
  }
  return { unit: "year", value: Math.round(months / 12) };
}

export function relativeTimeUnitLabel(unit: RelativeTimeUnit, value: number): string {
  const plural = value === 1 ? unit : `${unit}s`;
  return `${plural} ago`;
}

/** 配额统计窗口的已知档位 ↔ 后端 `quotaWindowMs` 的毫秒值 */
export const QUOTA_WINDOW_MS: Record<QuotaWindowPreset, number> = {
  minute: 60_000,
  hour: 3_600_000,
  day: 86_400_000,
  week: 604_800_000,
  month: 2_592_000_000
};

/**
 * 已知档位 → preset。**窗口值不在已知档位内时返回 undefined(不回落到 day)**。
 *
 * 后端 `quotaWindowMs` 是任意毫秒数(`limits.rs` 直接采纳写入值),前端不是它的全集 ——
 * 若在此回落到 day,「手改配置写进去的周/月配额」会在 UI 里编辑保存时被静默改写成
 * 日配额(20261105 C-9)。不认识的档位必须原样保留,而不是猜一个。
 */
export function quotaWindowPresetFromMs(value: number | undefined): QuotaWindowPreset | undefined {
  if (value === QUOTA_WINDOW_MS.minute) return "minute";
  if (value === QUOTA_WINDOW_MS.hour) return "hour";
  if (value === QUOTA_WINDOW_MS.day) return "day";
  if (value === QUOTA_WINDOW_MS.week) return "week";
  if (value === QUOTA_WINDOW_MS.month) return "month";
  return undefined;
}

export function quotaWindowMsFromPreset(preset: QuotaWindowPreset): number {
  return QUOTA_WINDOW_MS[preset];
}

/** 自定义窗口的可读时长(7_200_000 → "2h");非整分/整小时则给毫秒 */
export function formatQuotaWindowDuration(ms: number | undefined): string {
  if (!ms || ms <= 0) return "";
  if (ms % 3_600_000 === 0) return `${ms / 3_600_000}h`;
  if (ms % 60_000 === 0) return `${ms / 60_000}m`;
  return `${ms}ms`;
}

export function positiveInteger(value: unknown): number | undefined {
  const number = Number(value);
  return Number.isFinite(number) && number > 0 ? Math.trunc(number) : undefined;
}

/** 正数(可带小数)—— 金额限额用;非法/非正 → undefined */
export function positiveNumber(value: unknown): number | undefined {
  const number = Number(value);
  return Number.isFinite(number) && number > 0 ? number : undefined;
}

export async function copyTextToClipboard(value: string): Promise<void> {
  if (navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(value);
      return;
    } catch {
      // Fall back to a temporary textarea for desktop-shell/file contexts where clipboard permissions vary.
    }
  }
  const textarea = document.createElement("textarea");
  textarea.value = value;
  textarea.setAttribute("readonly", "true");
  textarea.style.left = "-9999px";
  textarea.style.position = "fixed";
  document.body.appendChild(textarea);
  textarea.select();
  document.execCommand("copy");
  textarea.remove();
}

function addDays(date: Date, days: number): Date {
  const next = new Date(date);
  next.setDate(next.getDate() + days);
  return next;
}

function toDatetimeLocalValue(date: Date): string {
  const offsetMs = date.getTimezoneOffset() * 60_000;
  return new Date(date.getTime() - offsetMs).toISOString().slice(0, 16);
}

function datetimeLocalValueFromIso(value: string | undefined): string {
  if (!value) {
    return toDatetimeLocalValue(addDays(new Date(), 30));
  }
  const date = new Date(value);
  return Number.isFinite(date.getTime()) ? toDatetimeLocalValue(date) : toDatetimeLocalValue(addDays(new Date(), 30));
}

function generateApiKeyId(): string {
  return `key_${randomBase64Url(9)}`;
}

function maskApiKey(value: string): string {
  const trimmed = value.trim();
  // Keep only a short head/tail hint — the head groups by issue batch, the
  // tail lets users eyeball-match a key in a support conversation without
  // exposing enough characters to brute-force the middle.
  if (trimmed.length <= 12) {
    return "****";
  }
  return `${trimmed.slice(0, 6)}${"*".repeat(6)}${trimmed.slice(-4)}`;
}

function generateApiKeyValue(): string {
  return `sk-${randomBase64Url(24)}`;
}

function randomBase64Url(byteLength: number): string {
  const bytes = new Uint8Array(24);
  const sizedBytes = byteLength === bytes.length ? bytes : new Uint8Array(byteLength);
  const target = sizedBytes;
  if (window.crypto?.getRandomValues) {
    window.crypto.getRandomValues(target);
  } else {
    for (let index = 0; index < target.length; index += 1) {
      target[index] = Math.floor(Math.random() * 256);
    }
  }
  const binary = Array.from(target, (byte) => String.fromCharCode(byte)).join("");
  return window.btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "");
}
