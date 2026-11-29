import { createContext, useContext, useMemo, type ReactNode } from "react";
import type { CallLogCostBreakdown, CostRuntimeConfig } from "@/contracts/app";
import { formatCost, formatExactNumber } from "@/lib/format";
import { useAppNumberLocale } from "./i18n";

// 20261126_01 §7.5:全局费用展示上下文 —— 设置页 `cost.displayCurrency` /
// `cost.usdCnyRate` 的 React 侧投影。Provider 挂在 AppI18nContext 内层,
// 值来自 draftConfig.cost:设置页改动即全站预览(自动保存后持久化)。
// 后端返回的 costUsd / costSavedUsd / x-wr-cost-saved 始终是 USD,换算
// 只在本上下文的渲染层做。

export type CostDisplayValue = {
  currency: CostRuntimeConfig["displayCurrency"];
  rate: number;
};

export const CostDisplayContext = createContext<CostDisplayValue>({
  currency: "CNY",
  rate: 7.2
});

export function CostDisplayProvider({
  children,
  cost
}: {
  children: ReactNode;
  cost: CostRuntimeConfig;
}) {
  const value = useMemo<CostDisplayValue>(
    () => ({ currency: cost.displayCurrency, rate: cost.usdCnyRate }),
    [cost.displayCurrency, cost.usdCnyRate]
  );
  return <CostDisplayContext.Provider value={value}>{children}</CostDisplayContext.Provider>;
}

export function useCostDisplay(): CostDisplayValue {
  return useContext(CostDisplayContext);
}

/** 全站金额格式化入口:USD 入账值 → 展示币种文本。三个历史 formatUsdCost
 *  调用点统一替换为它(避免两套格式化入口并存)。 */
export function useCostFormatter() {
  const { currency, rate } = useCostDisplay();
  const locale = useAppNumberLocale();
  return useMemo(
    () => ({
      currency,
      rate,
      format: (valueUsd: number | undefined) => formatCost(valueUsd, currency, rate, locale)
    }),
    [currency, rate, locale]
  );
}

/** 单价展示:costBreakdown.unitPrices 已是折算后的 USD/1M;CNY 展示乘回
 *  汇率便于与录入值对账(金额 = token × 单价,两侧同一汇率自洽)。 */
function unitPriceText(unit: number, currency: CostRuntimeConfig["displayCurrency"], rate: number): string {
  const value = currency === "CNY" && Number.isFinite(rate) && rate > 0 ? unit * rate : unit;
  const symbol = currency === "CNY" && Number.isFinite(rate) && rate > 0 ? "¥" : "$";
  return `${symbol}${Number(value.toFixed(6))}`;
}

/** 20261126_01 §7.3:详情「费用与结果」的分项行(有 costBreakdown 才渲染)。
 *  四项「计费 token × 单价 = 小计」;命中分档标阈值;钳位标记。 */
export function CostBreakdownRows({
  breakdown,
  t
}: {
  breakdown: CallLogCostBreakdown;
  t: (value: string) => string;
}) {
  const { currency, rate } = useCostDisplay();
  const locale = useAppNumberLocale();
  const row = (label: string, value: string, key: string) => (
    <div className="flex min-w-0 items-baseline justify-between gap-3 py-1.5" key={key}>
      <dt className="network-muted shrink-0 text-caption">{label}</dt>
      <dd className="min-w-0 break-all text-right text-body font-medium tabular-nums">{value}</dd>
    </div>
  );
  return (
    <>
      {row(
        `${t("Billable input")} ${formatExactNumber(breakdown.billableInputTokens, locale)} × ${unitPriceText(breakdown.unitPrices.input, currency, rate)}`,
        formatCost(breakdown.inputUsd, currency, rate, locale),
        "cost-input"
      )}
      {row(
        `${t("Output")} ${formatExactNumber(breakdown.billableOutputTokens, locale)} × ${unitPriceText(breakdown.unitPrices.output, currency, rate)}`,
        formatCost(breakdown.outputUsd, currency, rate, locale),
        "cost-output"
      )}
      {row(
        `${t("Cache read")} × ${unitPriceText(breakdown.unitPrices.cacheRead, currency, rate)}`,
        formatCost(breakdown.cacheReadUsd, currency, rate, locale),
        "cost-cache-read"
      )}
      {row(
        `${t("Cache write")} × ${unitPriceText(breakdown.unitPrices.cacheWrite, currency, rate)}`,
        formatCost(breakdown.cacheWriteUsd, currency, rate, locale),
        "cost-cache-write"
      )}
      {breakdown.tierAboveTokens !== undefined
        ? row(
            t("Long-context tiers"),
            `> ${formatExactNumber(breakdown.tierAboveTokens, locale)}`,
            "cost-tier"
          )
        : null}
      {breakdown.clamped
        ? row(
            t("Clamped"),
            t("Upstream usage inconsistent"),
            "cost-clamped"
          )
        : null}
    </>
  );
}
