import { useCallback, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  Check,
  CircleHelp,
  RefreshCw,
} from "lucide-react";
import { Card, CardContent, } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Select } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";
import { cn } from "@/lib/utils";
import type {
  GatewayStatus,
  UsageSeriesPoint,
  UsageStatsRange,
  UsageTotals,
} from "@/contracts/app";
import {
  translateOptions,
  useAppText,
} from "../i18n";
import { AnimatedIconSwap } from "./motion";
import {
  formatDuration,
} from "../network";
import {
  formatCompactNumber,
  formatPercent,
} from "../usage";


import { metricToneBar, normalizeProviderModelSelector } from "../common";
import { routeTargetOptions } from "../providers";

export function Field({
  action,
  actionInline = false,
  children,
  className,
  label,
  labelClassName,
  labelHint
}: {
  action?: React.ReactNode;
  actionInline?: boolean;
  children: React.ReactNode;
  className?: string;
  label: React.ReactNode;
  /** 覆盖默认的表单小标签样式(缺省 = 大写 caption);供应商详情页的
   *  章节小标题用它升级为设置页「主题」同款 body-lg 加粗(2026-09-13)。 */
  labelClassName?: string;
  labelHint?: React.ReactNode;
}) {
  const labelRow = (
    <span
      className={cn(
        "flex min-w-0 items-center gap-1",
        labelClassName ?? "text-caption font-medium uppercase tracking-wide text-muted-foreground"
      )}
    >
      <span className="block truncate">{label}</span>
      {labelHint}
    </span>
  );
  // 带 action 时根节点改用 <div>：按钮不能嵌进 <label>（无效 HTML，且点击会
  // 穿透聚焦到被标注的输入框）。无 action 时保持原 <label> 结构与点击聚焦行为，
  // 现有调用零影响。header 行布局对齐详情面板「模型列表」那一行的范式。
  if (action) {
    return (
      <div className={cn("block min-w-0 space-y-1", className)}>
        <div className={cn("flex min-w-0 items-center gap-2", !actionInline && "justify-between")}>
          {labelRow}
          <div className="shrink-0">{action}</div>
        </div>
        {children}
      </div>
    );
  }
  return (
    <Label className={cn("block min-w-0 space-y-1", className)}>
      {labelRow}
      {children}
    </Label>
  );
}

// Small question-mark affordance next to a field label. Shows ``children`` as a
// hover/focus bubble (same pattern as routing.tsx's built-in rule hint).
// ``children`` may contain "\n" line breaks — each line renders on its own row.
export function FieldLabelHint({ children, className }: { children: React.ReactNode; className?: string }) {
  const lines = typeof children === "string" ? children.split("\n") : undefined;
  const triggerRef = useRef<HTMLSpanElement>(null);
  const [position, setPosition] = useState<{ left: number; top: number }>();
  const panelWidth = 300;
  const viewportMargin = 8;

  // 浮层走 fixed + portal 逃出表单/卡片的 overflow 容器;位置按触发图标
  // 实测算,并夹在视口内(AGENTS:绝对定位会被祖先裁掉)。
  const show = () => {
    const rect = triggerRef.current?.getBoundingClientRect();
    if (!rect) {
      return;
    }
    setPosition({
      left: Math.max(viewportMargin, Math.min(rect.left, window.innerWidth - panelWidth - viewportMargin)),
      top: rect.bottom + 6
    });
  };
  const hide = () => setPosition(undefined);

  useEffect(() => {
    if (!position) {
      return;
    }
    const close = () => setPosition(undefined);
    window.addEventListener("scroll", close, true);
    window.addEventListener("resize", close);
    return () => {
      window.removeEventListener("scroll", close, true);
      window.removeEventListener("resize", close);
    };
  }, [position]);

  return (
    <span
      aria-label={typeof children === "string" ? children : undefined}
      className={cn(
        "relative inline-flex h-4 w-4 shrink-0 items-center justify-center rounded-full text-muted-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring/30",
        className
      )}
      onBlur={hide}
      onFocus={show}
      onMouseEnter={show}
      onMouseLeave={hide}
      ref={triggerRef}
      tabIndex={0}
    >
      <CircleHelp className="h-3.5 w-3.5" aria-hidden="true" />
      {position
        ? createPortal(
            <span
              className="pointer-events-none fixed z-[120] w-[300px] pl-2"
              style={{
                left: position.left,
                maxHeight: Math.max(80, window.innerHeight - position.top - viewportMargin),
                overflowY: "auto",
                top: position.top
              }}
            >
              <span className="block rounded-md border border-border bg-popover px-2.5 py-2 text-left text-caption font-medium normal-case leading-4 text-popover-foreground shadow-card">
                {lines ? lines.map((line, index) => <span className="block" key={index}>{line || "\u00A0"}</span>) : children}
              </span>
            </span>,
            document.body
          )
        : null}
    </span>
  );
}

/** magpie 样式分段控件(与端点 Base/Full、模型弹窗「聊天 / 决策」同款):
 *  `bg-muted` 凹槽 + 选中项 `bg-background` 浮起。工具行筛选与表单档位共用,
 *  `itemClassName` 可整体放大(工具行 h-6 / 表单内 h-5)。 */
export function SegmentedControl<T extends string>({
  ariaLabel,
  className,
  itemClassName,
  onChange,
  options,
  value
}: {
  ariaLabel: string;
  className?: string;
  itemClassName?: string;
  onChange: (value: T) => void;
  options: Array<{ count?: number; label: string; value: T }>;
  value: T;
}) {
  return (
    <div
      aria-label={ariaLabel}
      className={cn("inline-flex items-center rounded-[7px] bg-muted p-0.5", className)}
      role="group"
    >
      {options.map((option) => {
        const active = option.value === value;
        return (
          <button
            aria-pressed={active}
            className={cn(
              "relative z-[1] inline-flex h-5 items-center whitespace-nowrap gap-1.5 rounded-[5px] px-2.5 text-caption leading-none outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring/30",
              active
                ? "bg-background text-foreground shadow-[0_1px_2px_rgba(0,0,0,0.12),0_0_0_0.5px_rgba(0,0,0,0.06)]"
                : "text-muted-foreground hover:text-foreground",
              itemClassName
            )}
            key={option.value}
            onClick={() => onChange(option.value)}
            type="button"
          >
            {option.label}
            {option.count !== undefined ? (
              <span
                className={cn(
                  "rounded-full px-1.5 py-px text-micro font-bold leading-none text-muted-foreground",
                  active ? "bg-muted" : "bg-background/60"
                )}
              >
                {option.count}
              </span>
            ) : null}
          </button>
        );
      })}
    </div>
  );
}

export function SelectControl({
  className,
  onChange,
  options,
  value,
  ...rest
}: Omit<React.ComponentProps<"select">, "onChange" | "value"> & {
  onChange: (value: string) => void;
  options?: Array<{ disabled?: boolean; label: string; value: string }>;
  value: string;
}) {
  return <Select {...rest} className={className} onValueChange={onChange} options={options} value={value} />;
}

export function RouteTargetControl({
  className,
  modelOptions,
  onChange,
  value
}: {
  className?: string;
  modelOptions: Array<{ label: string; value: string }>;
  onChange: (value: string) => void;
  value: string;
}) {
  const t = useAppText();
  const normalizedValue = normalizeProviderModelSelector(value);

  if (modelOptions.length === 0) {
    return <Input className={className} onChange={(event) => onChange(event.target.value)} value={normalizedValue} />;
  }

  const options = routeTargetOptions(modelOptions, normalizedValue);
  return <SelectControl className={className} onChange={onChange} options={translateOptions(options, t)} value={normalizedValue} />;
}

export function TextAreaControl({
  className,
  minHeight,
  onChange,
  value
}: {
  className?: string;
  minHeight: number;
  onChange: (value: string) => void;
  value: string;
}) {
  const responsiveMinHeight = `min(${minHeight}px, max(132px, calc(100dvh - 220px)))`;

  return (
    <Textarea
      className={cn(
        "min-h-0",
        className
      )}
      onChange={(event) => onChange(event.target.value)}
      spellCheck={false}
      style={{ minHeight: responsiveMinHeight }}
      value={value}
    />
  );
}

export function Toggle({ checked, disabled = false, onChange, size, title }: { checked: boolean; disabled?: boolean; onChange: (checked: boolean) => void; size?: "default" | "sm" | "xs"; title?: string }) {
  return <Switch checked={checked} disabled={disabled} onCheckedChange={onChange} size={size} title={title} />;
}

export type MetricTone = "amber" | "blue" | "indigo" | "rose" | "slate" | "teal";

export function MetricCard({ className, label, title, tone, value }: { className?: string; label: string; title?: string; tone: MetricTone; value: string }) {
  return (
    <Card className={cn("flex h-full min-h-0 min-w-0 flex-col overflow-hidden", className)}>
      <div className={cn("h-1", metricToneBar(tone))} />
      <CardContent className="flex min-h-[88px] flex-1 flex-col justify-center">
        <div className="min-w-0">
          <div className="truncate text-caption font-medium text-muted-foreground" title={title}>{label}</div>
          <div className="mt-1 truncate text-display font-semibold" title={title}>{value}</div>
        </div>
      </CardContent>
    </Card>
  );
}

export type SystemStatusTone = "error" | "idle" | "ok" | "warn";

export type SystemStatusPoint = {
  dateLabel: string;
  point: UsageSeriesPoint;
  tone: SystemStatusTone;
};

export function usageStatusTone(point: Pick<UsageTotals, "requestCount" | "successRate">): SystemStatusTone {
  if (point.requestCount <= 0) return "idle";
  if (point.successRate >= 0.995) return "ok";
  if (point.successRate >= 0.98) return "warn";
  return "error";
}

export function formatStatusBucketDate(bucket: string, range: UsageStatsRange): string {
  const parsed = parseStatusBucketDate(bucket);
  if (!parsed) {
    return bucket;
  }
  const dateOptions: Intl.DateTimeFormatOptions = range === "today" || range === "24h"
    ? { day: "2-digit", hour: "2-digit", hour12: false, month: "2-digit" }
    : { day: "2-digit", month: "2-digit" };
  return new Intl.DateTimeFormat(undefined, dateOptions).format(parsed);
}

export function parseStatusBucketDate(bucket: string): Date | undefined {
  if (/^\d{4}-\d{1,2}-\d{1,2}T\d{1,2}:\d{2}/.test(bucket)) {
    const isoDate = new Date(bucket);
    if (Number.isFinite(isoDate.getTime())) {
      return isoDate;
    }
  }
  const match = bucket.match(/^(\d{4})-(\d{1,2})-(\d{1,2})(?:\s+(\d{1,2})(?::00)?)?$/);
  if (!match) {
    return undefined;
  }
  const [, year, month, day, hour] = match;
  return new Date(Number(year), Number(month) - 1, Number(day), hour === undefined ? 0 : Number(hour), 0, 0, 0);
}

export function systemStatusPointTooltip(segment: SystemStatusPoint, t: (value: string) => string): string {
  return [
    segment.dateLabel,
    `${t("Requests")}: ${formatCompactNumber(segment.point.requestCount)}`,
    `${t("Success rate")}: ${formatPercent(segment.point.successRate)}`,
    `${t("Failed requests")}: ${formatCompactNumber(segment.point.errorCount)}`,
    `${t("Duration")}: ${formatDuration(segment.point.avgDurationMs)}`
  ].join("\n");
}

export function GatewayStatusPill({ className, state }: { className?: string; state: GatewayStatus["state"] }) {  const t = useAppText();
  const running = state === "running";
  const label = running ? t("running") : t("not running");
  return (
    <span
      aria-label={label}
      className={cn(
        "inline-flex h-5 shrink-0 items-center gap-1.5 rounded-full border px-2 text-caption font-medium",
        running
          ? "border-emerald-500/25 bg-emerald-500/10 text-emerald-600"
          : "border-border bg-muted/40 text-muted-foreground",
        className
      )}
      title={label}
    >
      <span
        aria-hidden="true"
        className={cn(
          "h-1.5 w-1.5 shrink-0 rounded-full",
          running ? "bg-emerald-500 shadow-[0_0_0_3px_rgba(16,185,129,0.16)]" : "bg-muted-foreground/45"
        )}
      />
      <span className="truncate">{label}</span>
    </span>
  );
}

// Refresh feedback for data views: the local backend answers in a few
// milliseconds, so a plain loading flag never renders a visible frame. The
// icon spins for a guaranteed minimum, then flashes a green check once the
// fetch settles.
const REFRESH_MIN_SPIN_MS = 450;
const REFRESH_CHECK_MS = 650;

export function RefreshButton({
  ariaLabel,
  loading = false,
  onRefresh,
  title
}: {
  ariaLabel: string;
  loading?: boolean;
  onRefresh: () => void | Promise<void>;
  title?: string;
}) {
  const [phase, setPhase] = useState<"idle" | "spinning" | "done">("idle");
  const timersRef = useRef<number[]>([]);

  useEffect(() => {
    const timers = timersRef.current;
    return () => {
      timers.forEach((timer) => window.clearTimeout(timer));
    };
  }, []);

  const handleClick = useCallback(() => {
    if (phase !== "idle") {
      return;
    }
    setPhase("spinning");
    const startedAt = performance.now();
    const settle = () => {
      const remaining = Math.max(0, REFRESH_MIN_SPIN_MS - (performance.now() - startedAt));
      timersRef.current.push(window.setTimeout(() => setPhase("done"), remaining));
      timersRef.current.push(window.setTimeout(() => setPhase("idle"), remaining + REFRESH_CHECK_MS));
    };
    const result = onRefresh();
    if (result && typeof result.then === "function") {
      void result.then(settle, settle);
    } else {
      settle();
    }
  }, [onRefresh, phase]);

  const spinning = phase === "spinning" || loading;

  return (
    <button
      aria-label={ariaLabel}
      className="network-control-button flex h-7 w-7 items-center justify-center rounded-md border outline-none transition-transform active:scale-90 focus-visible:ring-2 focus-visible:ring-ring/30"
      disabled={phase === "spinning"}
      onClick={handleClick}
      title={title}
      type="button"
    >
      <AnimatedIconSwap className="h-3.5 w-3.5" iconKey={phase === "done" ? "done" : spinning ? "spinning" : "idle"}>
        {phase === "done" ? (
          <Check className="h-3.5 w-3.5 text-emerald-500" />
        ) : (
          <RefreshCw className={cn("h-3.5 w-3.5", spinning && "animate-spin")} />
        )}
      </AnimatedIconSwap>
    </button>
  );
}

