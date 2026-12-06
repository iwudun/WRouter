import { ArrowRight, Gauge, SquareArrowOutUpRight } from "lucide-react";
import { formatContextWindow, useAppText, useTokenNumberLocale } from "../../shared/index";

export function ModelTokenLimits({
  contextWindow,
  maxOutputTokens
}: {
  contextWindow?: number;
  maxOutputTokens?: number;
}) {
  const t = useAppText();
  const tokenNumberLocale = useTokenNumberLocale();
  const context = Number.isFinite(contextWindow) && (contextWindow ?? 0) > 0
    ? formatContextWindow(contextWindow!, tokenNumberLocale)
    : "";
  const maxOutput = Number.isFinite(maxOutputTokens) && (maxOutputTokens ?? 0) > 0
    ? formatContextWindow(maxOutputTokens!, tokenNumberLocale)
    : "";

  if (!context && !maxOutput) {
    return null;
  }

  const title = [
    context ? `${t("Context window")}: ${context}` : "",
    maxOutput ? `${t("Max output tokens")}: ${maxOutput}` : ""
  ].filter(Boolean).join("; ");

  return (
    <span aria-label={title} className="ml-3 inline-flex shrink-0 items-center gap-1 text-caption text-muted-foreground" role="img" title={title}>
      {context ? (
        <span className="inline-flex items-center gap-1">
          <Gauge aria-hidden="true" className="h-3.5 w-3.5" />
          <span className="tabular-nums">{context}</span>
        </span>
      ) : null}
      {context && maxOutput ? <ArrowRight aria-hidden="true" className="h-3 w-3 text-muted-foreground/60" /> : null}
      {maxOutput ? (
        <span className="inline-flex items-center gap-1">
          <SquareArrowOutUpRight aria-hidden="true" className="h-3.5 w-3.5" />
          <span className="tabular-nums">{maxOutput}</span>
        </span>
      ) : null}
    </span>
  );
}
