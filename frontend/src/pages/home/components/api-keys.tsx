import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  Check, ChevronRight, CircleAlert, Copy, Eye, EyeOff, KeyRound, Pencil, Plus, Power, RefreshCw, Search, Trash2, X
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import { Checkbox } from "@/components/ui/checkbox";
import { Dialog, DialogBody, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { formatCompactNumber, formatCost } from "@/lib/format";
import { cn } from "@/lib/utils";
import { api, hasBridge } from "@/lib/api";
import {
  AddApiKeyDraft, AnimatedDisclosure, AnimatedIconSwap, AnimatedListItem, apiKeyCostCurrency, apiKeyEffectiveStatus,
  ApiKeyEffectiveStatus, apiKeyExpirationOptions, apiKeyExpirationStatus, apiKeyMatchesQuery,
  apiKeyQuotaMeter, ApiKeyQuotaMetric, ApiKeyListItem, copyTextToClipboard, disclosureSpringTransition, Field,
  FieldLabelHint, formatCompactTokenCount, formatQuotaWindowDuration, quotaWindowOptions,
  QuotaWindowChoice, SegmentedControl, SelectControl, translateOptions,
  useAppNumberLocale,
  useAppText,
  useTokenNumberLocale
} from "../shared/index";
import type { ApiKeyCostCurrency } from "../shared/types";
import { useCostFormatter } from "../shared/cost-display";
import type { ApiKeyQuotaUsageEntry, AppConfig } from "@/contracts/app";

// 内容列全部弹性(fr),窄窗口下一起收;只有操作列定宽,三个图标按钮不换行。
// 2026-12-06:首列拆成「密钥名称」+「路由密钥」两列,模型计数跟随名称,
// 复制 / 显示明文跟随密钥值。9 列最小宽 1070px,1366 宽窗口仍不出横向滚动。
// 状态列下限 112px:副行要放得下「过期 12月12日」,否则日期会被截断。
const KEY_LIST_GRID = "grid-cols-[minmax(140px,1.1fr)_minmax(210px,1.5fr)_minmax(112px,0.7fr)_minmax(64px,0.5fr)_minmax(96px,0.75fr)_minmax(112px,0.85fr)_minmax(80px,0.65fr)_minmax(80px,0.65fr)_96px]";

type ApiKeyStatusFilter = "all" | ApiKeyEffectiveStatus;

const apiKeyStatusFilterOptions: Array<{ label: string; value: ApiKeyStatusFilter }> = [
  { label: "All", value: "all" },
  { label: "Enabled", value: "enabled" },
  { label: "Disabled", value: "disabled" },
  { label: "Expired", value: "expired" },
  { label: "Quota exhausted", value: "exhausted" }
];

const STATUS_LABELS: Record<ApiKeyEffectiveStatus, string> = {
  enabled: "Enabled",
  disabled: "Disabled",
  expired: "Expired",
  exhausted: "Quota exhausted"
};

const STATUS_BADGE_VARIANT: Record<ApiKeyEffectiveStatus, "danger" | "secondary" | "success"> = {
  enabled: "success",
  disabled: "secondary",
  expired: "danger",
  exhausted: "danger"
};

type QuotaTone = "exceeded" | "normal" | "warn";

/** 额度进度色调:≥80% 琥珀,≥100% 红(与后端 `used >= limit` 即拒同口径)。 */
function quotaTone(ratio: number | undefined): QuotaTone {
  if (ratio === undefined) {
    return "normal";
  }
  if (ratio >= 1) {
    return "exceeded";
  }
  if (ratio >= 0.8) {
    return "warn";
  }
  return "normal";
}

const QUOTA_BAR_COLOR: Record<QuotaTone, string> = {
  normal: "var(--primary)",
  warn: "var(--status-warn)",
  exceeded: "var(--status-error)"
};

// 计数与名词分两段翻译:中文语序是「2 个模型」,英文是「2 models」。
function modelsCountLabel(count: number, t: (value: string) => string) {
  return `${count} ${t(count === 1 ? "model (count)" : "models (count)")}`;
}

export function ApiKeysView({
  addApiKey,
  apiKeys,
  config,
  editApiKey,
  error,
  notify,
  removeApiKey,
  toggleApiKey
}: {
  addApiKey: () => void;
  apiKeys: ApiKeyListItem[];
  config: AppConfig;
  editApiKey: (index: number) => void;
  error: string;
  notify: (message: string) => void;
  removeApiKey: (index: number) => void;
  toggleApiKey: (index: number) => void;
}) {
  const t = useAppText();
  const locale = useAppNumberLocale();
  const { currency: displayCurrency, rate } = useCostFormatter();
  const [query, setQuery] = useState("");
  const [statusFilter, setStatusFilter] = useState<ApiKeyStatusFilter>("all");
  const [deleteTarget, setDeleteTarget] = useState<ApiKeyListItem>();
  const [revealedIds, setRevealedIds] = useState<Set<string>>(() => new Set());
  const [copiedId, setCopiedId] = useState("");
  const copyResetTimer = useRef<number>();
  // 用量数据(2026-12-05 起一次拉齐):`quotaUsage` 兼有累计用量(调用 / Token /
  // 成本列)与窗口内已用(额度列);`lastUsed` 来自请求日志聚合。旧后端缺
  // `totals` 时累计列显示「—」,缺窗口字段时额度已用显示「—」。
  const [lastUsed, setLastUsed] = useState<Record<string, string>>({});
  const [quotaUsage, setQuotaUsage] = useState<Record<string, ApiKeyQuotaUsageEntry>>({});
  const [usageLoading, setUsageLoading] = useState(false);
  const usageRequestId = useRef(0);
  const usdCnyRate = config.cost.usdCnyRate;

  // 进入页面 / 密钥增删时自动拉取,之后由工具行刷新按钮手动更新
  // (不做实时轮询);两项各自失败都静默保留旧值。
  const loadUsage = useCallback(async (showLoading = false) => {
    if (!hasBridge()) {
      return;
    }
    const requestId = usageRequestId.current + 1;
    usageRequestId.current = requestId;
    if (showLoading) {
      setUsageLoading(true);
    }
    const [usageResult, lastUsedResult] = await Promise.allSettled([
      api.getApiKeyQuotaUsage?.() ?? Promise.resolve(undefined),
      api.getApiKeyLastUsed()
    ]);
    if (usageRequestId.current !== requestId) {
      return;
    }
    if (usageResult.status === "fulfilled" && usageResult.value) {
      setQuotaUsage(usageResult.value);
    }
    if (lastUsedResult.status === "fulfilled" && lastUsedResult.value) {
      setLastUsed(lastUsedResult.value);
    }
    setUsageLoading(false);
  }, []);

  useEffect(() => {
    void loadUsage();
  }, [apiKeys.length, loadUsage]);

  useEffect(() => () => {
    if (copyResetTimer.current) {
      window.clearTimeout(copyResetTimer.current);
    }
  }, []);

  const normalizedQuery = query.trim().toLowerCase();
  // 有效状态(启用 / 已禁用 / 已过期 / 额度用尽)是状态列与筛选的同一口径,互斥。
  const effectiveStatus = useMemo(() => {
    const map = new Map<string, ApiKeyEffectiveStatus>();
    for (const apiKey of apiKeys) {
      map.set(apiKey.key.id, apiKeyEffectiveStatus(apiKey, quotaUsage[apiKey.key.id], usdCnyRate));
    }
    return map;
  }, [apiKeys, quotaUsage, usdCnyRate]);
  // 各筛选片的计数跟随搜索词(同调用日志页的语义):计数始终描述搜到的密钥集合。
  const searchedApiKeys = useMemo(
    () => apiKeys.filter((apiKey) => apiKeyMatchesQuery(apiKey, normalizedQuery)),
    [apiKeys, normalizedQuery]
  );
  const statusCounts = useMemo(() => {
    const counts: Record<ApiKeyStatusFilter, number> = { all: searchedApiKeys.length, disabled: 0, enabled: 0, exhausted: 0, expired: 0 };
    for (const apiKey of searchedApiKeys) {
      counts[effectiveStatus.get(apiKey.key.id) ?? "enabled"] += 1;
    }
    return counts;
  }, [searchedApiKeys, effectiveStatus]);
  const visibleApiKeys = useMemo(
    () => statusFilter === "all"
      ? searchedApiKeys
      : searchedApiKeys.filter((apiKey) => (effectiveStatus.get(apiKey.key.id) ?? "enabled") === statusFilter),
    [searchedApiKeys, statusFilter, effectiveStatus]
  );

  function clearFilters() {
    setQuery("");
    setStatusFilter("all");
  }

  function toggleRevealed(id: string) {
    setRevealedIds((current) => {
      const next = new Set(current);
      if (next.has(id)) {
        next.delete(id);
      } else {
        next.add(id);
      }
      return next;
    });
  }

  async function copyApiKey(apiKey: ApiKeyListItem) {
    await copyTextToClipboard(apiKey.keyValue);
    notify(t("Copied routing key"));
    setCopiedId(apiKey.key.id);
    if (copyResetTimer.current) {
      window.clearTimeout(copyResetTimer.current);
    }
    copyResetTimer.current = window.setTimeout(() => setCopiedId(""), 1300);
  }

  const usageTitle = t("Cumulative usage within the log retention period. With a quota set, shows used / limit for the statistics window.");

  return (
    <motion.div
      animate={{ opacity: 1 }}
      className="flex h-full min-h-0 min-w-0 flex-col gap-3"
      initial={{ opacity: 0 }}
      transition={{ duration: 0.15 }}
    >
      {/* 工具行:搜索 / 状态筛选 / 刷新用量 / 添加 */}
      <div className="flex flex-wrap items-center gap-2">
        <div className="relative min-w-0 flex-1">
          <Search className="pointer-events-none absolute left-2.5 top-1/2 z-[1] h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
          <Input
            aria-label={t("Search routing keys")}
            className="pl-8"
            onChange={(event) => setQuery(event.target.value)}
            placeholder={t("Search routing keys")}
            value={query}
          />
        </div>
        <SegmentedControl
          ariaLabel={t("Status")}
          className="shrink-0"
          itemClassName="h-6"
          onChange={setStatusFilter}
          options={apiKeyStatusFilterOptions.map((option) => ({
            count: statusCounts[option.value],
            label: t(option.label),
            value: option.value
          }))}
          value={statusFilter}
        />
        <Button
          aria-label={t("Refresh usage")}
          className="w-8 shrink-0 px-0"
          disabled={usageLoading}
          onClick={() => void loadUsage(true)}
          title={t("Refresh usage")}
          type="button"
          variant="outline"
        >
          <RefreshCw className={cn("h-4 w-4", usageLoading && "animate-spin")} />
        </Button>
        <Button onClick={addApiKey} type="button">
          <Plus className="h-4 w-4" />
          {t("Add")}
        </Button>
      </div>
      <Card className="flex min-h-0 min-w-0 flex-1 flex-col" data-module="api-keys-card">
        <CardContent className="flex min-h-0 flex-1 flex-col overflow-auto p-0">
          {error ? <div className="m-4 rounded-lg border border-destructive/30 bg-destructive/5 px-3 py-2 text-body text-destructive flex items-start gap-2"><CircleAlert className="h-3.5 w-3.5 shrink-0 mt-0.5" /><span>{error}</span></div> : null}
          {apiKeys.length === 0 ? (
            <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-2 px-6 py-10 text-center">
              <KeyRound className="h-8 w-8 text-muted-foreground/40" />
              <div className="text-body text-muted-foreground">{t("No routing keys configured")}</div>
              {/* 危险状态的后果要写明:删光后所有请求 401,且默认密钥不会自动重建 */}
              <div className="text-caption text-muted-foreground/70">{t("Without a routing key, the gateway rejects every client request (401).")}</div>
              <Button className="mt-2" onClick={addApiKey} type="button">
                <Plus className="h-4 w-4" />
                {t("Create a routing key")}
              </Button>
            </div>
          ) : null}
          {apiKeys.length > 0 && visibleApiKeys.length === 0 ? (
            <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-2 px-6 py-10 text-center text-body text-muted-foreground">
              {t("No matching routing keys")}
              <Button onClick={clearFilters} size="sm" type="button" variant="outline">
                {t("Clear filters")}
              </Button>
            </div>
          ) : null}
          {visibleApiKeys.length > 0 ? (
            <div className="min-h-0 flex-1 overflow-auto">
              <div className="min-w-[1070px] pb-2">
                <div className={cn("sticky top-0 z-10 grid h-9 items-center gap-2 border-b border-border/60 bg-card/95 px-4 text-body text-muted-foreground backdrop-blur-md", KEY_LIST_GRID)}>
                  <div className="truncate">{t("Key name")}</div>
                  <div className="truncate">{t("Routing key")}</div>
                  <div className="truncate">{t("Status")}</div>
                  <div className="truncate" title={usageTitle}>{t("Calls")}</div>
                  <div className="truncate" title={usageTitle}>{t("Token")}</div>
                  <div className="truncate" title={usageTitle}>{t("Cost")}</div>
                  <div className="truncate">{t("Last used")}</div>
                  <div className="truncate">{t("Created")}</div>
                  <div aria-hidden="true" />
                </div>
                <div className="divide-y divide-border/60">
                  <AnimatePresence initial={false}>
                  {visibleApiKeys.map((apiKey) => {
                    const id = apiKey.key.id;
                    const usage = quotaUsage[id];
                    return (
                      <AnimatedListItem
                        className={cn("grid h-14 items-center gap-2 px-4 transition-colors hover:bg-muted/35", KEY_LIST_GRID)}
                        key={`${id}-${apiKey.index}`}
                      >
                        <KeyNameCell apiKey={apiKey} />
                        <RoutingKeyCell
                          apiKey={apiKey}
                          copied={copiedId === id}
                          onCopy={() => void copyApiKey(apiKey)}
                          onToggleReveal={() => toggleRevealed(id)}
                          revealed={revealedIds.has(id)}
                        />
                        <StatusCell apiKey={apiKey} locale={locale} status={effectiveStatus.get(id) ?? "enabled"} />
                        <CallsCell totals={usage?.totals} />
                        <QuotaCell
                          displayCurrency={displayCurrency}
                          limits={apiKey.limits}
                          locale={locale}
                          metric="tokens"
                          rate={rate}
                          usage={usage}
                        />
                        <QuotaCell
                          displayCurrency={displayCurrency}
                          limits={apiKey.limits}
                          locale={locale}
                          metric="cost"
                          rate={rate}
                          usage={usage}
                        />
                        <TimeCell locale={locale} value={lastUsed[id]} />
                        <TimeCell locale={locale} value={apiKey.createdAt} />
                        <div className="flex items-center justify-end gap-1">
                          <Button
                            aria-label={apiKey.enabled ? t("Disable routing key") : t("Enable routing key")}
                            className={cn(apiKey.enabled ? "text-muted-foreground" : "text-emerald-600 dark:text-emerald-400")}
                            onClick={() => toggleApiKey(apiKey.index)}
                            size="iconSm"
                            title={apiKey.enabled ? t("Disable routing key") : t("Enable routing key")}
                            type="button"
                            variant="ghost"
                          >
                            <Power className="h-3.5 w-3.5" />
                          </Button>
                          <Button aria-label={t("Edit routing key")} onClick={() => editApiKey(apiKey.index)} size="iconSm" title={t("Edit routing key")} type="button" variant="ghost">
                            <Pencil className="h-3.5 w-3.5" />
                          </Button>
                          <Button aria-label={t("Remove routing key")} onClick={() => setDeleteTarget(apiKey)} size="iconSm" title={t("Remove routing key")} type="button" variant="ghost">
                            <Trash2 className="h-3.5 w-3.5" />
                          </Button>
                        </div>
                      </AnimatedListItem>
                    );
                  })}
                  </AnimatePresence>
                </div>
              </div>
            </div>
          ) : null}
        </CardContent>
      </Card>
      {deleteTarget ? (
        <DeleteRoutingKeyDialog
          item={deleteTarget}
          onClose={() => setDeleteTarget(undefined)}
          onConfirm={() => {
            removeApiKey(deleteTarget.index);
            setDeleteTarget(undefined);
          }}
        />
      ) : null}
    </motion.div>
  );
}

/** 密钥名称列:名称 + 模型限制计数,不混入密钥值。 */
function KeyNameCell({ apiKey }: { apiKey: ApiKeyListItem }) {
  const t = useAppText();
  return (
    <div className="flex min-w-0 items-center gap-1.5">
      <span className="min-w-0 truncate text-data font-medium" title={apiKey.name}>{apiKey.name}</span>
      {/* 模型限制是非常态配置:只在设了时出现,不占「全部模型」占位 */}
      {apiKey.models.length ? (
        <Badge className="shrink-0" title={apiKey.models.join("\n")} variant="outline">
          {modelsCountLabel(apiKey.models.length, t)}
        </Badge>
      ) : null}
    </div>
  );
}

/** 路由密钥列:掩码 / 明文 + 复制 / 显示明文两个图标紧邻密钥值。 */
function RoutingKeyCell({
  apiKey,
  copied,
  onCopy,
  onToggleReveal,
  revealed
}: {
  apiKey: ApiKeyListItem;
  copied: boolean;
  onCopy: () => void;
  onToggleReveal: () => void;
  revealed: boolean;
}) {
  const t = useAppText();
  return (
    <div className="flex min-w-0 items-center gap-1">
      <div
        className="min-w-0 truncate font-mono text-data font-medium text-foreground"
        title={revealed ? apiKey.keyValue : undefined}
      >
        {revealed ? apiKey.keyValue : apiKey.masked}
      </div>
      <Button
        aria-label={t("Copy routing key")}
        className="shrink-0"
        onClick={onCopy}
        size="iconSm"
        title={t("Copy routing key")}
        type="button"
        variant="ghost"
      >
        <AnimatedIconSwap iconKey={copied ? "copied" : "copy"}>
          {copied ? <Check className="h-3.5 w-3.5 text-emerald-600" /> : <Copy className="h-3.5 w-3.5" />}
        </AnimatedIconSwap>
      </Button>
      <Button
        aria-label={revealed ? t("Hide routing key") : t("Show routing key")}
        className="shrink-0"
        onClick={onToggleReveal}
        size="iconSm"
        title={revealed ? t("Hide routing key") : t("Show routing key")}
        type="button"
        variant="ghost"
      >
        {revealed ? <EyeOff className="h-3.5 w-3.5" /> : <Eye className="h-3.5 w-3.5" />}
      </Button>
    </div>
  );
}

/** 状态列:有效状态徽标;设了过期时间才带副行(7 天内到期转琥珀色)。 */
function StatusCell({ apiKey, locale, status }: { apiKey: ApiKeyListItem; locale: Intl.LocalesArgument; status: ApiKeyEffectiveStatus }) {
  const t = useAppText();
  const expiration = apiKeyExpirationStatus(apiKey.expiresAt);
  const expiresTime = apiKey.expiresAt ? new Date(apiKey.expiresAt).getTime() : NaN;
  const hasExpiry = Number.isFinite(expiresTime) && expiration !== "none";
  // 当年到期的省去年份(「过期 12月12日」),窄列里放得下;完整时间在悬浮提示里。
  const sameYear = hasExpiry && new Date(expiresTime).getFullYear() === new Date().getFullYear();
  return (
    <div className="flex min-w-0 flex-col items-start gap-1">
      <Badge variant={STATUS_BADGE_VARIANT[status]}>{t(STATUS_LABELS[status])}</Badge>
      {hasExpiry ? (
        <span
          className={cn(
            "max-w-full truncate text-micro leading-none",
            expiration === "expiring" ? "text-amber-600 dark:text-amber-400" : "text-muted-foreground/80"
          )}
          title={`${t("Expires")} ${new Date(expiresTime).toLocaleString(locale)}`}
        >
          {t("Expires")}{" "}
          {new Date(expiresTime).toLocaleDateString(locale, sameYear ? { day: "numeric", month: "short" } : { day: "numeric", month: "short", year: "numeric" })}
        </span>
      ) : null}
    </div>
  );
}

function CallsCell({ totals }: { totals?: ApiKeyQuotaUsageEntry["totals"] }) {
  const locale = useAppNumberLocale();
  return (
    <div className={cn("truncate text-data tabular-nums", totals ? "text-foreground" : "text-muted-foreground/50")}>
      {totals ? formatCompactNumber(totals.requestCount, locale) : "—"}
    </div>
  );
}

/** Token / 成本列:没设该额度 → 累计用量;设了 → 已用 / 限额 + 进度条 + 窗口。 */
function QuotaCell({
  displayCurrency,
  limits,
  locale,
  metric,
  rate,
  usage
}: {
  displayCurrency: "CNY" | "USD";
  limits: ApiKeyListItem["limits"];
  locale: Intl.LocalesArgument;
  metric: ApiKeyQuotaMetric;
  rate: number;
  usage: ApiKeyQuotaUsageEntry | undefined;
}) {
  const t = useAppText();
  const tokenNumberLocale = useTokenNumberLocale();
  const meter = apiKeyQuotaMeter(limits, usage, metric, rate);
  const totals = usage?.totals;
  if (!meter) {
    const value = totals ? (metric === "tokens" ? totals.totalTokens : totals.costUsd) : undefined;
    return (
      <div className={cn("truncate text-data tabular-nums", value === undefined ? "text-muted-foreground/50" : "text-foreground")}>
        {value === undefined
          ? "—"
          : metric === "tokens" ? formatCompactTokenCount(value, tokenNumberLocale) : formatCost(value, displayCurrency, rate, locale)}
      </div>
    );
  }
  const tone = quotaTone(meter.ratio);
  const currency = apiKeyCostCurrency(limits);
  const safeRate = Number.isFinite(rate) && rate > 0 ? rate : 7.2;
  // 已用与限额走同一格式化(按录入币种对照),小数位对齐。已用侧入账恒为
  // USD / 实际 Token 数,只有金额限额需要先按录入币种折成 USD。
  const format = (usd: number) => metric === "tokens" ? formatCompactTokenCount(usd, tokenNumberLocale) : formatCost(usd, currency, safeRate, locale);
  const limitUsd = metric === "tokens" || currency === "USD" ? meter.limit : meter.limit / safeRate;
  return (
    <div
      className="flex min-w-0 flex-col gap-1"
      title={[
        meter.used === undefined ? "" : `${t("Used")} ${format(meter.used)}`,
        `${t("Limit")} ${format(limitUsd)}`,
        t(meter.windowLabel)
      ].filter(Boolean).join(" · ")}
    >
      <div className="min-w-0 truncate text-data tabular-nums">
        <span className={tone === "exceeded" ? "text-[var(--status-error)]" : undefined}>
          {meter.used === undefined ? "—" : format(meter.used)}
        </span>
        <span className="text-muted-foreground"> / {format(limitUsd)}</span>
      </div>
      <div aria-hidden="true" className="h-0.5 w-full max-w-[112px] overflow-hidden rounded-full bg-border">
        {meter.ratio !== undefined ? (
          <div
            className="h-full rounded-full transition-[width] duration-300"
            style={{ backgroundColor: QUOTA_BAR_COLOR[tone], width: `${Math.min(100, Math.max(0, meter.ratio * 100))}%` }}
          />
        ) : null}
      </div>
      <div className="min-w-0 truncate text-micro leading-none text-muted-foreground/80">{t(meter.windowLabel)}</div>
    </div>
  );
}

function TimeCell({ locale, value }: { locale: Intl.LocalesArgument; value?: string }) {
  const time = value ? new Date(value).getTime() : NaN;
  if (!Number.isFinite(time) || time <= 0) {
    return <div className="truncate text-caption text-muted-foreground/50">-</div>;
  }
  const date = new Date(time);
  return (
    <div className="flex min-w-0 flex-col text-caption leading-4 text-muted-foreground" title={date.toLocaleString(locale)}>
      <span className="truncate tabular-nums">
        {date.toLocaleDateString(locale, { day: "numeric", month: "numeric", year: "numeric" })}
      </span>
      <span className="truncate tabular-nums">
        {date.toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit" })}
      </span>
    </div>
  );
}

function DeleteRoutingKeyDialog({
  item,
  onClose,
  onConfirm
}: {
  item: ApiKeyListItem;
  onClose: () => void;
  onConfirm: () => void;
}) {
  const t = useAppText();

  return (
    <Dialog onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-w-[520px]">
        <DialogHeader>
          <div className="min-w-0">
            <DialogTitle>{t("Delete Routing Key")}</DialogTitle>
          </div>
          <Button aria-label={t("Close dialog")} onClick={onClose} size="iconSm" title={t("Close")} type="button" variant="ghost">
            <X className="h-4 w-4" />
          </Button>
        </DialogHeader>

        <DialogBody>
          <div className="rounded-md border border-destructive/30 bg-destructive/5 px-3 py-2.5">
            <div className="flex items-start gap-2 text-body font-medium text-destructive">
              <CircleAlert className="mt-0.5 h-3.5 w-3.5 shrink-0" />
              <span>{t("Delete this routing key? Clients using it will immediately lose access.")}</span>
            </div>
            <div className="mt-2 space-y-1 text-caption text-muted-foreground">
              <div className="truncate" title={item.name}>
                <span className="font-medium text-foreground">{t("Name")}:</span> {item.name}
              </div>
              <div className="truncate font-mono" title={item.masked}>
                <span className="font-medium text-foreground">{t("Secret")}:</span> {item.masked}
              </div>
            </div>
          </div>
        </DialogBody>

        <DialogFooter>
          <Button autoFocus onClick={onClose} type="button" variant="outline">
            {t("Cancel")}
          </Button>
          <Button onClick={onConfirm} type="button" variant="destructive">
            <Trash2 className="h-4 w-4" />
            {t("Delete")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function AddApiKeyDialog({
  canSubmit,
  draft,
  error,
  modelOptions,
  onChange,
  onClose,
  onSubmit,
  saving,
  usdCnyRate
}: {
  canSubmit: boolean;
  draft: AddApiKeyDraft;
  error: string;
  modelOptions: string[];
  onChange: (patch: Partial<AddApiKeyDraft>) => void;
  onClose: () => void;
  onSubmit: () => void;
  saving: boolean;
  usdCnyRate: number;
}) {
  const t = useAppText();

  return (
    <Dialog onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-w-[600px]">
        <DialogHeader>
          <div className="min-w-0">
            <DialogTitle>{t("Add Routing Key")}</DialogTitle>
          </div>
          <Button aria-label={t("Close dialog")} onClick={onClose} size="iconSm" title={t("Close")} type="button" variant="ghost">
            <X className="h-4 w-4" />
          </Button>
        </DialogHeader>

        <DialogBody>
          <motion.div layout transition={disclosureSpringTransition}>
            <ApiKeyFormFields draft={draft} modelOptions={modelOptions} onChange={onChange} usdCnyRate={usdCnyRate} />
          </motion.div>

          {error ? <div className="mt-3 rounded-lg border border-destructive/30 bg-destructive/5 px-3 py-2 text-body text-destructive flex items-start gap-2"><CircleAlert className="h-3.5 w-3.5 shrink-0 mt-0.5" /><span>{error}</span></div> : null}
        </DialogBody>

        <DialogFooter>
          <Button onClick={onClose} type="button" variant="outline">
            {t("Cancel")}
          </Button>
          <Button disabled={!canSubmit || saving} onClick={onSubmit} type="button">
            <Plus className="h-4 w-4" />
            {t("Add")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function ApiKeyCreatedDialog({
  apiKeyName,
  apiKeyValue,
  onClose
}: {
  apiKeyName: string;
  apiKeyValue: string;
  onClose: () => void;
}) {
  const t = useAppText();
  const [copied, setCopied] = useState(false);

  async function copyApiKey() {
    await copyTextToClipboard(apiKeyValue);
    setCopied(true);
  }

  return (
    <Dialog onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-w-[560px]">
        <DialogHeader>
          <div className="min-w-0">
            <DialogTitle>{t("Routing key created")}</DialogTitle>
          </div>
          <Button aria-label={t("Close dialog")} onClick={onClose} size="iconSm" title={t("Close")} type="button" variant="ghost">
            <X className="h-4 w-4" />
          </Button>
        </DialogHeader>

        <DialogBody>
          {/* 文案与实际一致:密钥明文随时能在列表里查看 / 复制,不是一次性展示 */}
          <div className="text-body text-muted-foreground">{t("You can view or copy this key anytime from the list.")}</div>

          <div className="mt-3 space-y-2">
            <div className="text-caption font-medium uppercase tracking-wide text-muted-foreground">{apiKeyName || t("Routing key")}</div>
            <div className="flex min-w-0 items-center gap-2 rounded-md border border-border bg-muted/30 p-2">
              <code className="min-w-0 flex-1 overflow-x-auto whitespace-nowrap rounded bg-background px-2 py-1.5 font-mono text-body text-foreground">
                {apiKeyValue}
              </code>
              <Button
                aria-label={copied ? t("Copied") : t("Copy routing key")}
                className="shrink-0"
                onClick={() => void copyApiKey()}
                title={copied ? t("Copied") : t("Copy routing key")}
                type="button"
                variant={copied ? "secondary" : "default"}
              >
                <AnimatedIconSwap iconKey={copied ? "copied" : "copy"}>
                  {copied ? <Check className="h-4 w-4" /> : <Copy className="h-4 w-4" />}
                </AnimatedIconSwap>
                {copied ? t("Copied") : t("Copy")}
              </Button>
            </div>
          </div>
        </DialogBody>

        <DialogFooter>
          <Button onClick={onClose} type="button">
            {t("Done")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function EditApiKeyDialog({
  canSubmit,
  draft,
  error,
  keyId,
  modelOptions,
  onChange,
  onClose,
  onSubmit,
  saving,
  usdCnyRate
}: {
  canSubmit: boolean;
  draft: AddApiKeyDraft;
  error: string;
  keyId: string;
  modelOptions: string[];
  onChange: (patch: Partial<AddApiKeyDraft>) => void;
  onClose: () => void;
  onSubmit: () => void;
  saving: boolean;
  usdCnyRate: number;
}) {
  const t = useAppText();

  return (
    <Dialog onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-w-[600px]">
        <DialogHeader>
          <div className="min-w-0">
            <DialogTitle>{t("Edit Routing Key")}</DialogTitle>
          </div>
          <Button aria-label={t("Close dialog")} onClick={onClose} size="iconSm" title={t("Close")} type="button" variant="ghost">
            <X className="h-4 w-4" />
          </Button>
        </DialogHeader>

        <DialogBody>
          {/* 已配置的事实不藏进折叠:设了模型限制时模型区默认展开 */}
          <ApiKeyFormFields defaultModelsOpen={draft.models.length > 0} draft={draft} modelOptions={modelOptions} onChange={onChange} usdCnyRate={usdCnyRate} />

          {error ? <div className="mt-3 rounded-lg border border-destructive/30 bg-destructive/5 px-3 py-2 text-body text-destructive flex items-start gap-2"><CircleAlert className="h-3.5 w-3.5 shrink-0 mt-0.5" /><span>{error}</span></div> : null}
        </DialogBody>

        <DialogFooter>
          <Button onClick={onClose} type="button" variant="outline">
            {t("Cancel")}
          </Button>
          <Button disabled={!canSubmit || saving} onClick={onSubmit} type="button">
            <Check className="h-4 w-4" />
            {t("Save")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** 弹窗章节:轻量标题 + 问号说明(说明文字不占正文高度)。 */
function FormSection({ children, hint, title }: { children: ReactNode; hint?: string; title: string }) {
  return (
    <section className="space-y-2.5">
      <div className="flex items-center gap-1 text-body font-medium text-foreground">
        <span>{title}</span>
        {hint ? <FieldLabelHint>{hint}</FieldLabelHint> : null}
      </div>
      {children}
    </section>
  );
}

function ApiKeyFormFields({
  defaultModelsOpen = false,
  draft,
  modelOptions,
  onChange,
  usdCnyRate
}: {
  defaultModelsOpen?: boolean;
  draft: AddApiKeyDraft;
  modelOptions: string[];
  onChange: (patch: Partial<AddApiKeyDraft>) => void;
  usdCnyRate: number;
}) {
  const t = useAppText();
  // 切换录入币种时按当前汇率换算已填金额(同模型定价 switchPriceCurrency:
  // CNY→USD ÷ rate,USD→CNY × rate;保留 6 位小数),空值/非法值只切符号。
  function switchQuotaCostCurrency(currency: ApiKeyCostCurrency) {
    if (currency === draft.quotaCostCurrency) {
      return;
    }
    const amount = Number(draft.quotaCost);
    if (Number.isFinite(amount) && amount > 0 && Number.isFinite(usdCnyRate) && usdCnyRate > 0) {
      const converted = currency === "USD" ? amount / usdCnyRate : amount * usdCnyRate;
      onChange({ quotaCost: String(Number(converted.toFixed(6))), quotaCostCurrency: currency });
      return;
    }
    onChange({ quotaCostCurrency: currency });
  }

  return (
    <div className="space-y-5">
      <FormSection title={t("Basic info")}>
        <Field label={t("Name")}>
          <Input
            autoFocus={!defaultModelsOpen}
            placeholder={t("Enter a name for this routing key")}
            value={draft.name}
            onChange={(event) => onChange({ name: event.target.value })}
          />
        </Field>
      </FormSection>

      <FormSection hint={t("Presets count from creation. The key stops working at the expiry time.")} title={t("Expiration")}>
        <SegmentedControl
          ariaLabel={t("Expiration")}
          onChange={(value) => onChange({ expirationPreset: value })}
          options={translateOptions(apiKeyExpirationOptions, t)}
          value={draft.expirationPreset}
        />
        <AnimatePresence initial={false}>
          {draft.expirationPreset === "custom" ? (
            <AnimatedDisclosure key="expiration-custom">
              <Field label={t("Expires at")}>
                <Input type="datetime-local" value={draft.expiresAt} onChange={(event) => onChange({ expiresAt: event.target.value })} />
              </Field>
            </AnimatedDisclosure>
          ) : null}
        </AnimatePresence>
      </FormSection>

      <FormSection
        hint={t("Leave both empty for unlimited quota. Cost and all-time token quotas are enforced on actual usage; windowed token quotas are estimated before forwarding and reset on restart.")}
        title={t("Quota settings")}
      >
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
          <Field
            label={t("Statistics window")}
            labelClassName="h-4 text-caption font-medium uppercase tracking-wide text-muted-foreground"
          >
            <SelectControl
              value={draft.quotaWindow}
              onChange={(value) => onChange({
                quotaWindow: value as QuotaWindowChoice,
                quotaWindowCustomMs: value === "custom" ? draft.quotaWindowCustomMs : undefined
              })}
              options={[
                ...translateOptions(quotaWindowOptions, t),
                // 原窗口值不在已知档位内 → 显示为可回选的 custom 项,保存时原样写回
                ...(draft.quotaWindow === "custom"
                  ? [{ label: `${t("Custom")} (${formatQuotaWindowDuration(draft.quotaWindowCustomMs)})`, value: "custom" }]
                  : [])
              ]}
            />
          </Field>
          {/* 金额限额(20261129_01):与 Token 共用统计窗口;按实际费用累计执行 */}
          <Field
            label={t("Cost quota")}
            labelClassName="h-4 text-caption font-medium uppercase tracking-wide text-muted-foreground"
          >
            <div className="relative">
              <Input
                aria-label={t("Cost quota")}
                className="pr-20"
                min={0}
                placeholder={t("Unlimited")}
                step="any"
                type="number"
                value={draft.quotaCost}
                onChange={(event) => onChange({ quotaCost: event.target.value })}
              />
              <SegmentedControl<ApiKeyCostCurrency>
                ariaLabel={t("Currency")}
                className="absolute right-1 top-1/2 -translate-y-1/2 bg-muted/60 p-0"
                itemClassName="h-6 px-1.5 text-micro leading-none aria-pressed:bg-primary/10 aria-pressed:text-primary aria-pressed:shadow-none aria-pressed:ring-1 aria-pressed:ring-primary/20"
                onChange={switchQuotaCostCurrency}
                options={[
                  { label: "CNY", value: "CNY" },
                  { label: "USD", value: "USD" }
                ]}
                value={draft.quotaCostCurrency}
              />
            </div>
          </Field>
          <Field
            label={t("Token quota")}
            labelClassName="h-4 text-caption font-medium uppercase tracking-wide text-muted-foreground"
          >
            <Input
              min={1}
              placeholder={t("Unlimited")}
              type="number"
              value={draft.quotaTokens}
              onChange={(event) => onChange({ quotaTokens: event.target.value })}
            />
          </Field>
        </div>
      </FormSection>

      <ApiKeyModelRestrictions defaultOpen={defaultModelsOpen} draft={draft} modelOptions={modelOptions} onChange={onChange} />
    </div>
  );
}

/** 模型限制:轻量折叠(标题行不包卡片,展开后的内容包卡片)。收起态标题行
 *  带已选数量摘要;全部模型(默认)不显示占位。 */
function ApiKeyModelRestrictions({
  defaultOpen = false,
  draft,
  modelOptions,
  onChange
}: {
  defaultOpen?: boolean;
  draft: AddApiKeyDraft;
  modelOptions: string[];
  onChange: (patch: Partial<AddApiKeyDraft>) => void;
}) {
  const t = useAppText();
  const [open, setOpen] = useState(defaultOpen);
  const [query, setQuery] = useState("");
  const toggleModel = (id: string, checked: boolean) => {
    onChange({
      models: checked ? [...draft.models, id] : draft.models.filter((model) => model !== id)
    });
  };
  // Keep selections that no longer exist in the configured model list visible
  // (e.g. a provider model was renamed) so saving never silently drops them.
  const orphaned = draft.models.filter((model) => !modelOptions.includes(model));
  const normalizedQuery = query.trim().toLowerCase();
  const filteredOptions = normalizedQuery
    ? modelOptions.filter((id) => id.toLowerCase().includes(normalizedQuery))
    : modelOptions;
  const selectedCount = draft.models.length;

  return (
    <div className="min-w-0">
      <div className="flex min-w-0 items-center gap-1">
        <button
          aria-expanded={open}
          className="flex shrink-0 items-center gap-1.5 py-1 text-left text-body font-medium text-foreground transition-colors hover:text-primary"
          onClick={() => setOpen((value) => !value)}
          type="button"
        >
          <ChevronRight className={cn("h-3.5 w-3.5 shrink-0 text-muted-foreground transition-transform", open && "rotate-90")} />
          <span>{t("Model restrictions")}</span>
        </button>
        <FieldLabelHint>{t("Leave empty to allow all models")}</FieldLabelHint>
        {selectedCount ? (
          <span className="ml-auto min-w-0 truncate text-caption text-muted-foreground">{modelsCountLabel(selectedCount, t)}</span>
        ) : null}
      </div>
      {open ? (
        <div className="mt-2 space-y-2 overflow-hidden rounded-lg border border-border/60 bg-background/60 p-3">
          {modelOptions.length > 8 ? (
            <div className="relative">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 z-[1] h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input
                aria-label={t("Search models")}
                className="h-7 pl-7 text-caption"
                onChange={(event) => setQuery(event.target.value)}
                placeholder={t("Search models")}
                value={query}
              />
            </div>
          ) : null}
          {/* 没有已选项时整行不渲染,卡片顶部不留空行 */}
          {selectedCount ? (
            <div className="flex min-h-6 items-center justify-end">
              <Button className="h-6 px-2 text-caption" onClick={() => onChange({ models: [] })} size="sm" type="button" variant="ghost">
                {t("Clear selection")}
              </Button>
            </div>
          ) : null}
          <div className="max-h-48 space-y-1 overflow-auto rounded-md border border-border p-2">
            {orphaned.map((id) => (
              <label className="flex cursor-pointer items-center gap-2 rounded px-1 py-0.5 hover:bg-muted/40" key={id}>
                <Checkbox checked onCheckedChange={(checked) => toggleModel(id, checked)} />
                <span className="min-w-0 truncate font-mono text-caption text-amber-600" title={`${id} · ${t("No longer exists")}`}>{id}</span>
              </label>
            ))}
            {filteredOptions.map((id) => (
              <label className="flex cursor-pointer items-center gap-2 rounded px-1 py-0.5 hover:bg-muted/40" key={id}>
                <Checkbox checked={draft.models.includes(id)} onCheckedChange={(checked) => toggleModel(id, checked)} />
                <span className="min-w-0 truncate font-mono text-caption" title={id}>{id}</span>
              </label>
            ))}
            {filteredOptions.length === 0 && orphaned.length === 0 ? (
              <div className="px-1 py-3 text-center text-caption text-muted-foreground">
                {modelOptions.length === 0 ? t("No models available") : t("No matching models")}
              </div>
            ) : null}
          </div>
        </div>
      ) : null}
    </div>
  );
}
