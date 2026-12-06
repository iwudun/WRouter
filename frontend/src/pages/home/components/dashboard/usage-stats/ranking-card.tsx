import { useMemo, useState } from "react";
import { Trophy } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import type { UsageStatsSnapshot } from "@/contracts/app";
import {
  formatCompactNumber,
  formatDuration,
  useAppNumberLocale,
  useAppText,
  useTokenNumberLocale,
} from "../../../shared/index";
import { useCostFormatter } from "../../../shared/cost-display";
import { UsageStatsCardHeader } from "./overview";
import type { ClientUsageRow, RankingDimension } from "./types";

export type RankingMetric = "cache" | "cost" | "decode" | "failures" | "firstByte" | "requests" | "tokens";

type RankingRow = {
  avgDecodeTps: number;
  cacheRatio: number;
  cacheTokens: number;
  costUsd: number;
  errorCount: number;
  inputTokens: number;
  key: string;
  name: string;
  p50DecodeTps?: number;
  p50FirstByteMs?: number;
  p95DecodeTps?: number;
  p95FirstByteMs?: number;
  requestCount: number;
  successRate: number;
  title: string;
  totalTokens: number;
  unpricedRequests: number;
};

export const USAGE_PANEL_HEIGHT_PX = 284;

function formatSuccessRate(value: number): string {
  return `${Math.round(Math.max(0, Math.min(1, value)) * 1000) / 10}%`;
}

function formatDecodeTps(value: number, locale: Intl.LocalesArgument): string {
  return `${formatCompactNumber(value, locale)} tok/s`;
}

export function UsageStatsRankingSection({
  clientRows,
  dimension,
  onDimensionChange,
  stats
}: {
  clientRows: ClientUsageRow[];
  dimension: RankingDimension;
  onDimensionChange: (dimension: RankingDimension) => void;
  stats: UsageStatsSnapshot;
}) {
  const t = useAppText();
  const numberLocale = useAppNumberLocale();
  const tokenNumberLocale = useTokenNumberLocale();
  const { format } = useCostFormatter();
  const [metric, setMetric] = useState<RankingMetric>("tokens");
  const clientMode = dimension === "clients";

  const sourceRows = useMemo<RankingRow[]>(() => {
    if (clientMode) {
      return clientRows.map((row) => ({
        avgDecodeTps: 0,
        cacheRatio: row.cacheRatio,
        cacheTokens: row.cacheTokens,
        costUsd: row.costUsd,
        errorCount: row.errorCount,
        inputTokens: row.inputTokens,
        key: row.client,
        name: row.client,
        requestCount: row.requestCount,
        successRate: row.requestCount > 0 ? (row.requestCount - row.errorCount) / row.requestCount : 0,
        title: row.models.length > 0 ? `${row.client} · ${row.models.join(" · ")}` : row.client,
        totalTokens: row.totalTokens,
        unpricedRequests: row.unpricedRequests
      }));
    }
    return stats.models.map((row) => ({
      avgDecodeTps: row.avgDecodeTps,
      cacheRatio: row.cacheRatio,
      cacheTokens: row.cacheTokens,
      costUsd: row.costUsd,
      errorCount: row.errorCount,
      inputTokens: row.inputTokens,
      key: row.key,
      name: row.label,
      p50DecodeTps: row.p50DecodeTps,
      p50FirstByteMs: row.p50FirstByteMs,
      p95DecodeTps: row.p95DecodeTps,
      p95FirstByteMs: row.p95FirstByteMs,
      requestCount: row.requestCount,
      successRate: row.successRate,
      title: row.label,
      totalTokens: row.totalTokens,
      unpricedRequests: row.unpricedRequests ?? 0
    }));
  }, [clientMode, clientRows, stats.models]);

  const activeCount = sourceRows.filter((row) => row.requestCount > 0).length;
  const rankedRows = useMemo(() => {
    const rows = sourceRows.filter((row) => {
      if (row.requestCount <= 0) {
        return false;
      }
      switch (metric) {
        case "tokens":
          return row.totalTokens > 0;
        case "requests":
          return true;
        case "cost":
          return row.unpricedRequests < row.requestCount;
        case "firstByte":
          return !clientMode && (row.p50FirstByteMs ?? 0) > 0;
        case "decode":
          return !clientMode && row.avgDecodeTps > 0;
        case "cache":
          return row.inputTokens > 0;
        case "failures":
          return row.errorCount > 0;
      }
    });

    const valueFor = (row: RankingRow) => {
      switch (metric) {
        case "tokens":
          return row.totalTokens;
        case "requests":
          return row.requestCount;
        case "cost":
          return row.costUsd;
        case "firstByte":
          return row.p50FirstByteMs ?? 0;
        case "decode":
          return row.avgDecodeTps;
        case "cache":
          return row.cacheRatio;
        case "failures":
          return row.errorCount;
      }
    };

    return rows.sort((a, b) => {
      const aValue = valueFor(a);
      const bValue = valueFor(b);
      const primary = metric === "firstByte" ? aValue - bValue : bValue - aValue;
      return primary || b.requestCount - a.requestCount || a.name.localeCompare(b.name);
    });
  }, [clientMode, metric, sourceRows]);

  const metricTabs: Array<{ id: RankingMetric; label: string; clientAvailable: boolean }> = [
    { id: "tokens", label: t("Tokens"), clientAvailable: true },
    { id: "requests", label: t("Requests"), clientAvailable: true },
    { id: "cost", label: t("Cost metric"), clientAvailable: true },
    { id: "firstByte", label: t("First byte"), clientAvailable: false },
    { id: "decode", label: t("Decode"), clientAvailable: false },
    { id: "cache", label: t("Cache"), clientAvailable: true },
    { id: "failures", label: t("Failed"), clientAvailable: true }
  ];

  const changeDimension = (next: RankingDimension) => {
    if (next === "clients" && (metric === "firstByte" || metric === "decode")) {
      setMetric("tokens");
    }
    onDimensionChange(next);
  };

  const emptyLabel = activeCount === 0
    ? t("No usage data available.")
    : metric === "failures"
      ? t("No failed requests in the selected range.")
      : metric === "cost"
        ? t("No priced usage data available.")
        : t("No data available for this metric.");

  const primaryValue = (row: RankingRow) => {
    switch (metric) {
      case "tokens":
        return formatCompactNumber(row.totalTokens, tokenNumberLocale);
      case "requests":
        return formatCompactNumber(row.requestCount, numberLocale);
      case "cost":
        return `${row.unpricedRequests > 0 ? "≥" : ""}${format(row.costUsd)}`;
      case "firstByte":
        return formatDuration(row.p50FirstByteMs);
      case "decode":
        return formatDecodeTps(row.avgDecodeTps, tokenNumberLocale);
      case "cache":
        return formatSuccessRate(row.cacheRatio);
      case "failures":
        return formatCompactNumber(row.errorCount, numberLocale);
    }
  };

  const secondaryValue = (row: RankingRow) => {
    switch (metric) {
      case "tokens":
        return `${formatCompactNumber(row.requestCount, numberLocale)} ${t("Requests")} · ${t("Cache hit rate")} ${formatSuccessRate(row.cacheRatio)}`;
      case "requests":
        return `${formatCompactNumber(row.errorCount, numberLocale)} ${t("Failed")} · ${t("Success rate")} ${formatSuccessRate(row.successRate)}`;
      case "cost":
        return row.unpricedRequests > 0
          ? `${t("Unpriced")} ${formatCompactNumber(row.unpricedRequests, numberLocale)} · ${formatCompactNumber(row.requestCount, numberLocale)} ${t("Requests")}`
          : `${formatCompactNumber(row.requestCount, numberLocale)} ${t("Requests")}`;
      case "firstByte":
        return row.p95FirstByteMs && row.p95FirstByteMs > 0
          ? `P95 ${formatDuration(row.p95FirstByteMs)} · ${formatCompactNumber(row.requestCount, numberLocale)} ${t("Requests")}`
          : `${formatCompactNumber(row.requestCount, numberLocale)} ${t("Requests")}`;
      case "decode":
        return [
          row.p50DecodeTps && row.p50DecodeTps > 0 ? `P50 ${formatDecodeTps(row.p50DecodeTps, tokenNumberLocale)}` : "",
          row.p95DecodeTps && row.p95DecodeTps > 0 ? `P95 ${formatDecodeTps(row.p95DecodeTps, tokenNumberLocale)}` : ""
        ].filter(Boolean).join(" · ") || `${formatCompactNumber(row.requestCount, numberLocale)} ${t("Requests")}`;
      case "cache":
        return `${t("Input")} ${formatCompactNumber(row.inputTokens, tokenNumberLocale)} · ${t("Cache")} ${formatCompactNumber(row.cacheTokens, tokenNumberLocale)}`;
      case "failures":
        return `${t("Success rate")} ${formatSuccessRate(row.successRate)} · ${formatCompactNumber(row.requestCount, numberLocale)} ${t("Requests")}`;
    }
  };

  return (
    <section
      aria-label={t("Rankings")}
      className="rounded-xl border border-border bg-card shadow-card flex min-h-0 min-w-0 flex-col gap-3 px-4 py-3"
      data-dimension={dimension}
      data-metric={metric}
      data-module="ranking"
      style={{ height: USAGE_PANEL_HEIGHT_PX }}
    >
      <UsageStatsCardHeader
        badge={<Badge variant="outline">{activeCount} {clientMode ? t("Clients") : t("Models")}</Badge>}
        controls={(
          <div className="overview-segmented flex" role="tablist" aria-label={t("Rankings")}>
            {([
              { id: "models" as const, label: t("Models") },
              {
                id: "clients" as const,
                label: t("Clients"),
                title: t("Clients are identified by the User-Agent product name, so different versions of the same client are merged into one entry.")
              }
            ]).map((tab) => (
              <Button
                aria-selected={dimension === tab.id}
                className={cn(
                  "overview-segmented-item h-7 px-2.5 text-caption font-medium text-muted-foreground hover:text-foreground",
                  dimension === tab.id && "text-foreground"
                )}
                data-active={dimension === tab.id}
                data-module={`ranking-card-dimension-${tab.id}`}
                key={tab.id}
                onClick={() => changeDimension(tab.id)}
                role="tab"
                title={tab.title}
                type="button"
                unstyled
              >
                {tab.label}
              </Button>
            ))}
          </div>
        )}
        icon={Trophy}
        title={t("Rankings")}
        tone="orange"
      />

      <div className="flex min-w-0 shrink-0 gap-1 overflow-x-auto pb-0.5" role="tablist" aria-label={t("Rankings")}>
        {metricTabs.map((tab) => {
          const disabled = clientMode && !tab.clientAvailable;
          return (
            <Button
              aria-selected={metric === tab.id}
              className={cn(
                "h-7 shrink-0 rounded-md border px-2 text-caption font-medium transition-colors",
                metric === tab.id
                  ? "border-border bg-muted text-foreground"
                  : "border-transparent text-muted-foreground hover:bg-muted/60 hover:text-foreground",
                disabled && "cursor-not-allowed opacity-40 hover:bg-transparent"
              )}
              data-module={`ranking-metric-${tab.id}`}
              disabled={disabled}
              key={tab.id}
              onClick={() => setMetric(tab.id)}
              role="tab"
              title={disabled ? t("Client performance rankings are not available yet.") : undefined}
              type="button"
              unstyled
            >
              {tab.label}
            </Button>
          );
        })}
      </div>

      {rankedRows.length === 0 ? (
        <div className="flex min-h-0 flex-1 items-center justify-center px-2 text-center text-caption text-muted-foreground">
          {emptyLabel}
        </div>
      ) : (
        <div className="min-h-0 flex-1 overflow-y-auto pr-1" data-module="ranking-list">
          {rankedRows.map((row, index) => (
            <div
              className="grid min-h-[56px] grid-cols-[20px_minmax(0,1fr)_auto] items-center gap-3 border-b border-border/40 py-2 last:border-b-0"
              data-ranking-name={row.name}
              data-ranking-row
              key={row.key}
            >
              <span
                aria-hidden="true"
                className="text-body-lg font-semibold tabular-nums text-primary"
              >
                {index + 1}
              </span>
              <div className="min-w-0">
                <div className="truncate text-body-lg font-medium leading-5 text-foreground" title={row.title}>{row.name}</div>
                <div className="mt-1 truncate text-caption leading-4 text-muted-foreground">{secondaryValue(row)}</div>
              </div>
              <span className="pl-3 text-data font-semibold leading-5 tabular-nums text-foreground" data-ranking-value>
                {primaryValue(row)}
              </span>
            </div>
          ))}
        </div>
      )}
    </section>
  );
}
