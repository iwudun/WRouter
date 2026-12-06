// R?: usage-stats view — overview metrics, multi-metric leaderboard,
// activity calendar and trend chart. Filters (range / API key / model /
// client) are plain selects in the toolbar.
//
// F1.5: the recharts tabs live in ../usage-stats-charts and are referenced
// ONLY via React.lazy, so recharts stays out of the initial module graph and
// the dashboard first paint does not load the chart chunk.
import { Suspense, lazy, useMemo, useState } from "react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Select } from "@/components/ui/select";
import { CalendarDays, ChartArea, ChartColumn, ChartNoAxesCombined, LoaderCircle } from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { cn } from "@/lib/utils";
import type { GatewayStatus, SavingsStatsSnapshot } from "@/contracts/app";

import {
  ApiKeyConfig, GatewayStatusPill, RefreshButton,
  UsageStatsRange, UsageStatsSnapshot, useAppText
} from "../../../shared/index";
import { ChartEmptyState, MODEL_PALETTE } from "../list-charts";
import { UsageStatsRangeSelector } from "../usage-stats-range";
import { UsageStatsActivityCalendar } from "./activity";
import { UsageStatsRankingSection } from "./ranking-card";
import { DataOverviewSection, UsageStatsCardHeader } from "./overview";
import type {
  ClientUsageRow, RankingDimension, TrendChartKind, TrendData, TrendMetric, TrendModel, TrendRow
} from "./types";

const UsageStatsTrendTab = lazy(() => import("../usage-stats-charts").then((m) => ({ default: m.UsageStatsTrendTab })));

// Suspense skeleton while the charts chunk loads: same centering as the chart
// area so the layout does not shift when the real chart resolves.
function ChartTabFallback() {
  return (
    <div className="flex h-full min-h-0 items-center justify-center">
      <LoaderCircle className="h-5 w-5 animate-spin text-muted-foreground" />
    </div>
  );
}

// Type-only exports (erased at runtime): the lazy charts chunk imports them
// without creating a static edge back to this module.
export function aggregateClientUsage(rows: UsageStatsSnapshot["clientModels"]): ClientUsageRow[] {
  const byClient = new Map<string, ClientUsageRow>();
  for (const row of rows) {
    const client = row.client ?? "";
    if (!client) {
      continue;
    }
    let acc = byClient.get(client);
    if (!acc) {
      acc = {
        cacheRatio: 0,
        cacheTokens: 0,
        client,
        costUsd: 0,
        errorCount: 0,
        inputTokens: 0,
        models: [],
        requestCount: 0,
        totalTokens: 0,
        unpricedRequests: 0
      };
      byClient.set(client, acc);
    }
    acc.requestCount += row.requestCount;
    acc.errorCount += row.errorCount;
    acc.totalTokens += row.totalTokens;
    acc.inputTokens += row.inputTokens;
    acc.cacheTokens += row.cacheTokens;
    acc.costUsd += row.costUsd;
    acc.unpricedRequests += row.unpricedRequests ?? 0;
    // 模型展示名:后端 label = "{client} / {model_label}" → 截掉前缀段。
    const prefix = `${client} / `;
    const modelLabel = row.label.startsWith(prefix)
      ? row.label.slice(prefix.length)
      : (row.model ?? "");
    if (modelLabel && !acc.models.includes(modelLabel)) {
      acc.models.push(modelLabel);
    }
  }
  for (const acc of byClient.values()) {
    acc.cacheRatio = acc.inputTokens > 0 ? acc.cacheTokens / acc.inputTokens : 0;
    acc.models.sort((a, b) => a.localeCompare(b));
  }
  return Array.from(byClient.values());
}

export function UsageStatsView({
  activityModelSeries,
  activitySeries,
  apiKeys,
  client,
  clientOptions,
  credential,
  gatewayStatus,
  loading,
  model,
  modelOptions,
  range,
  refreshUsageStats,
  savings,
  setClient,
  setCredential,
  setModel,
  setRange,
  stats
}: {
  // 固定按最近 30 天拉取的活跃度序列，驱动日历热力图（独立于 range 选择器）。
  activityModelSeries: UsageStatsSnapshot["modelSeries"];
  activitySeries: UsageStatsSnapshot["series"];
  apiKeys: ApiKeyConfig[];
  // 20261104_01 阶段三 · B-1a:调用方筛选 —— 值为纯 client 串(20261106 起
  // 是**归一 id**,如 `ZCode`)。
  client: string;
  clientOptions: string[];
  credential: string;
  gatewayStatus: GatewayStatus;
  loading: boolean;
  // 模型筛选:值为展示 label("供应商/模型名"),空串 = 全部模型。
  model: string;
  modelOptions: string[];
  range: UsageStatsRange;
  refreshUsageStats: (showLoading?: boolean) => Promise<void>;
  savings?: SavingsStatsSnapshot;
  setClient: (value: string) => void;
  setCredential: (value: string) => void;
  setModel: (value: string) => void;
  setRange: (range: UsageStatsRange) => void;
  stats: UsageStatsSnapshot;
}) {
  const t = useAppText();
// 20261102_01(合并图表):指标 tab(Token/请求)切换图表内容,
  // 面积/柱状图标 tab 切换图型;右侧常驻模型调用排行榜。
  const [activeMetric, setActiveMetric] = useState<TrendMetric>("tokens");
  const [chartKind, setChartKind] = useState<TrendChartKind>("area");
  // 排行维度(模型 / 客户端);指标 Tab 由排行榜卡片内部管理。
  const [rankingDimension, setRankingDimension] = useState<RankingDimension>("models");

  const totals = stats.totals;

  // Trends use bucket-aligned rows with one column per model.
  const requestTrend = useMemo(() => buildTrendData(stats.modelSeries, "requests"), [stats.modelSeries]);
  const tokenTrend = useMemo(() => buildTrendData(stats.modelSeries, "tokens"), [stats.modelSeries]);
  const activeTrend = activeMetric === "tokens" ? tokenTrend : requestTrend;

  // 20261104_01 阶段三 · B-1a:按调用方归并的用量行(后端 clientModels 是
  // (client, model, provider) 三元组维度行 → 前端按 client 合并)。
  // 20261106(B-1b):`client` 已是归一 id(产品名)→ 同一客户端的多个版本号
  // 在后端就合成了一条,这里不会再看到同客户端的多行。
  const clientUsageRows = useMemo(() => aggregateClientUsage(stats.clientModels), [stats.clientModels]);

  const apiKeyOptions = [
    { label: t("All routing keys"), value: "" },
    ...apiKeys.map((apiKey) => ({ label: apiKey.name?.trim() || apiKey.id, value: apiKey.id }))
  ];

  const modelFilterOptions = [
    { label: t("All models"), value: "" },
    ...modelOptions.map((name) => ({ label: name, value: name }))
  ];

  // 20261104_01 阶段三 · B-1a:调用方下拉(选项是**纯 client 串**(归一 id),
  // 不是 "{client} / {模型}" 的拼接 label)。
  const clientFilterOptions = [
    { label: t("All clients"), value: "" },
    ...clientOptions.map((name) => ({ label: name, value: name }))
  ];

  const metricTabs: Array<{ id: TrendMetric; label: string }> = [
    { id: "tokens", label: t("Tokens") },
    { id: "requests", label: t("Requests") }
  ];
  const chartKindOptions: Array<{ icon: LucideIcon; id: TrendChartKind; label: string }> = [
    { icon: ChartArea, id: "area", label: t("Area chart") },
    { icon: ChartColumn, id: "bar", label: t("Bar chart") }
  ];

  return (
    <div className="usage-stats-view relative space-y-6 pb-5">
      <div
        aria-hidden="true"
        className="pointer-events-none absolute inset-x-0 top-0 -z-10 h-72"
        style={{ background: "radial-gradient(60% 46% at 50% 0%, color-mix(in oklab, var(--primary) 11%, transparent), transparent 72%)" }}
      />
      <div className="overview-toolbar sticky top-0 z-30 -mx-1 flex flex-wrap items-center justify-between gap-3 bg-background px-1 py-2">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <UsageStatsRangeSelector range={range} setRange={setRange} />
          <Select
            aria-label={t("Routing key")}
            className="h-9 w-[168px] rounded-[10px] bg-[length:14px] px-3 pr-8 text-body shadow-none"
            onValueChange={setCredential}
            options={apiKeyOptions}
            value={credential}
          />
          <Select
            aria-label={t("Model")}
            className="h-9 w-[210px] rounded-[10px] bg-[length:14px] px-3 pr-8 text-body shadow-none"
            onValueChange={setModel}
            options={modelFilterOptions}
            value={model}
          />
          {/* 20261104_01 阶段三 · B-1a:调用方筛选(原始 UA 串)。 */}
          <Select
            aria-label={t("Client")}
            className="h-9 w-[210px] rounded-[10px] bg-[length:14px] px-3 pr-8 text-body shadow-none"
            onValueChange={setClient}
            options={clientFilterOptions}
            value={client}
          />
        </div>
        <div className="flex shrink-0 items-center gap-2">
          <RefreshButton
            ariaLabel={t("Refresh usage stats")}
            loading={loading}
            onRefresh={() => refreshUsageStats(true)}
            title={t("Refresh")}
          />
          <GatewayStatusPill className="shrink-0" state={gatewayStatus.state} />
        </div>
      </div>

      {/* 数据总览 + 排行榜:排行榜承接原健康度卡,并按指标/维度切换。 */}
      <div className="grid min-w-0 gap-4 lg:grid-cols-2">
        <DataOverviewSection range={range} savings={savings} stats={stats} />
        <UsageStatsRankingSection
          clientRows={clientUsageRows}
          dimension={rankingDimension}
          onDimensionChange={setRankingDimension}
          stats={stats}
        />
      </div>

{/* 活跃度热力图:独立卡片——边框 + 卡片底色。 */}
      <section
        aria-label={t("Activity")}
        className="rounded-xl border border-border bg-card shadow-card flex min-h-0 min-w-0 flex-col gap-3 px-4 py-3"
        data-module="activity"
      >
        <UsageStatsCardHeader
          badge={<Badge variant="outline">{t("Last 30 days")}</Badge>}
          controls={null}
          icon={CalendarDays}
          title={t("Activity")}
          tone="green"
        />
        <UsageStatsActivityCalendar modelSeries={activityModelSeries} series={activitySeries} />
      </section>

      {/* 用量趋势:指标 tab(Token/请求)切换图表内容,面积/柱状图标 tab 切换
          图型;原右侧排行已并入顶部「排行榜」卡,图表占满整行。 */}
      <section
        aria-label={t("Usage trend")}
        className="rounded-xl border border-border bg-card shadow-card flex min-h-0 min-w-0 flex-col gap-3 px-4 py-3"
        data-module="usage-trend"
      >
        <UsageStatsCardHeader
          badge={(
// 20261102:两组切换 tab 移到卡头左侧(标题之后)。
            <div className="flex flex-wrap items-center gap-2">
              <div className="overview-segmented flex" role="group">
                {metricTabs.map((tab) => (
                  <Button
                    aria-pressed={activeMetric === tab.id}
                    className={cn(
                      "overview-segmented-item h-7 px-2.5 text-caption font-medium text-muted-foreground hover:text-foreground",
                      activeMetric === tab.id && "text-foreground"
                    )}
                    data-active={activeMetric === tab.id}
                    key={tab.id}
                    onClick={() => setActiveMetric(tab.id)}
                    type="button"
                    unstyled
                  >
                    {tab.label}
                  </Button>
                ))}
              </div>
              <div className="overview-segmented flex" role="group">
                {chartKindOptions.map((option) => (
                  <Button
                    aria-label={option.label}
                    aria-pressed={chartKind === option.id}
                    className={cn(
                      "overview-segmented-item flex h-7 w-7 items-center justify-center text-muted-foreground hover:text-foreground",
                      chartKind === option.id && "text-foreground"
                    )}
                    data-active={chartKind === option.id}
                    key={option.id}
                    onClick={() => setChartKind(option.id)}
                    title={option.label}
                    type="button"
                    unstyled
                  >
                    <option.icon className="h-3.5 w-3.5" />
                  </Button>
                ))}
              </div>
            </div>
          )}
          icon={ChartNoAxesCombined}
          title={t("Usage trend")}
          tone="purple"
        />
        {totals.totalTokens <= 0 && totals.requestCount <= 0 ? (
          <ChartEmptyState className="py-16" label={t("No usage data available.")} />
        ) : (
          <div className="relative h-[340px] min-h-0 w-full">
            <Suspense fallback={<ChartTabFallback />}>
              <UsageStatsTrendTab
                kind={chartKind}
                metric={activeMetric}
                models={activeTrend.models}
                rows={activeTrend.rows}
              />
            </Suspense>
          </div>
        )}
      </section>
    </div>
  );
}
function buildTrendData(modelSeries: UsageStatsSnapshot["modelSeries"], metric: TrendMetric): TrendData {
  const models: TrendModel[] = [];
  const buckets = new Map<string, TrendRow>();
  modelSeries.forEach((entry, index) => {
    const key = `m${index}`;
    models.push({ color: MODEL_PALETTE[index % MODEL_PALETTE.length], key, name: entry.model });
    for (const point of entry.points) {
      let row = buckets.get(point.bucket);
      if (!row) {
        row = { bucket: point.bucket, label: point.label };
        buckets.set(point.bucket, row);
      }
      const value = metric === "tokens" ? point.totalTokens : point.requestCount;
      row[key] = (Number(row[key]) || 0) + value;
    }
  });
  const rows = Array.from(buckets.values()).sort((a, b) => a.bucket.localeCompare(b.bucket));
  // Zero-fill every model column so each series is continuous; without this
  // the area chart would connect across gaps instead of dropping to zero.
  for (const row of rows) {
    for (const model of models) {
      if (row[model.key] === undefined) {
        row[model.key] = 0;
      }
    }
  }
  return { models, rows };
}

// Header for the two analysis cards: the badge sits flush against the title
// (left group) while the chart/tab controls take the top-right corner —
// matches the requested layout where the "总计 / 总 Token 数" tag follows the

export * from "./types";
