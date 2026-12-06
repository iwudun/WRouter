// R8 (2026-08-01): cross-page number/cost/percent formatters.
//
// Previously formatCompactNumber / formatUsdCost / formatPercent were duplicated
// verbatim in pages/home/shared/usage.ts. They now have a single source here;
// the home barrel re-exports them so downstream consumers are unchanged.
//
// 20261126_01 §7.5:formatCost(valueUsd, currency, rate, locale) 支持双币
// 展示 —— 金额一律是 USD 入账值,展示按设置币种与汇率换算;汇率非法时
// 回退 USD 显示(同 magpie:显示金额而不隐藏)。

export type CostDisplayCurrency = "CNY" | "USD";

export function formatCompactNumber(value: number, locale?: Intl.LocalesArgument): string {
  const english = locale === "en-US" || (Array.isArray(locale) && locale[0] === "en-US");
  return new Intl.NumberFormat(locale, {
    maximumFractionDigits: value >= 1000 ? 1 : 0,
    notation: value >= (english ? 1000 : 10000) ? "compact" : "standard"
  }).format(value);
}

/** 精确整数(千分位分组,不进位):Token 用量详情等不允许约数展示的场景。 */
export function formatExactNumber(value: number, locale?: Intl.LocalesArgument): string {
  return new Intl.NumberFormat(locale, { maximumFractionDigits: 0 }).format(value);
}

/** 金额分组格式(小数位阈值按**换算后**的金额判断)。 */
function formatAmount(symbol: string, value: number, locale?: Intl.LocalesArgument): string {
  return symbol + new Intl.NumberFormat(locale, {
    maximumFractionDigits: value >= 100 ? 0 : 2,
    minimumFractionDigits: value >= 100 ? 0 : 2
  }).format(value);
}

export function formatCost(
  valueUsd: number | undefined,
  currency: CostDisplayCurrency,
  rate: number,
  locale?: Intl.LocalesArgument
): string {
  const normalized = Number.isFinite(valueUsd) && valueUsd && valueUsd > 0 ? valueUsd : 0;
  const rateValid = Number.isFinite(rate) && rate > 0;
  if (currency === "CNY" && rateValid) {
    const cny = normalized * rate;
    if (cny === 0) {
      return "¥0.00";
    }
    if (cny < 0.01) {
      return `¥${cny.toFixed(6)}`;
    }
    return formatAmount("¥", cny, locale);
  }
  // USD 直显;CNY + 汇率非法也走这里(回退 USD,不隐藏金额)。
  if (normalized === 0) {
    return "$0.00";
  }
  if (normalized < 0.01) {
    return `$${normalized.toFixed(6)}`;
  }
  return formatAmount("$", normalized, locale);
}

export function formatUsdCost(value: number | undefined): string {
  return formatCost(value, "USD", 1);
}

export function formatPercent(value: number): string {
  return `${Math.round(Math.max(0, Math.min(1, value)) * 100)}%`;
}
