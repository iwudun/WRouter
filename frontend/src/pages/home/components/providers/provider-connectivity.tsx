import { CircleAlert, X } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Dialog, DialogBody, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import {
  ProviderConnectivityCheckReport, translateProbeProtocolMessage, translateProbeWarning,
  translatedProviderProtocolLabel, useAppText,
} from "../../shared/index";

// F4.3: 从 providers-list.tsx 拆出 —— 连通性检查结果面板。
// 20261201:选择模型改到模型列表原地多选(标题行「全选/清空/开始检测/取消」),
// 本模块只剩「结果弹窗」与列表徽标所需的记录类型。

/** 单模型最近一次人工检测的结果(模型行「可用/不可用」徽标的数据源,
 *  仅会话内保存;`checkedAt` = 该次检测的完成时刻)。 */
export type ModelCheckRecord = {
  checkedAt: string;
  message?: string;
  supported: boolean;
  warning?: string;
};

/** 检测报告 → 每模型的最新记录(矩阵可能对同一模型发多次探测:任一协议
 *  通过即判可用,警告取首条非空)。 */
export function modelCheckRecordsFromReport(
  report: ProviderConnectivityCheckReport,
  checkedAt: string
): Record<string, ModelCheckRecord> {
  const records: Record<string, ModelCheckRecord> = {};
  for (const item of report.results) {
    const previous = records[item.model];
    const supported = item.supported || previous?.supported === true;
    const warning = item.protocols.find((protocol) => protocol.warning)?.warning;
    records[item.model] = {
      checkedAt,
      message: supported && !item.supported ? previous?.message : item.message,
      supported,
      warning: warning ?? previous?.warning
    };
  }
  return records;
}

export function ProviderConnectivityResultDialog({
  onClose,
  open,
  providerName,
  result
}: {
  onClose: () => void;
  open: boolean;
  providerName?: string;
  result: ProviderConnectivityCheckReport;
}) {
  const t = useAppText();

  return (
    <Dialog onOpenChange={(nextOpen) => { if (!nextOpen) onClose(); }} open={open}>
      <DialogContent className="max-w-[560px]">
        <DialogHeader>
          <DialogTitle>{t("Check results")}</DialogTitle>
          <Button
            aria-label={t("Close dialog")}
            onClick={onClose}
            size="iconSm"
            title={t("Close")}
            type="button"
            variant="ghost"
          >
            <X className="h-4 w-4" />
          </Button>
        </DialogHeader>
        <DialogBody>
          <div className="space-y-2">
            {providerName ? (
              <div className="truncate text-body font-semibold text-foreground">{providerName}</div>
            ) : null}
            <ProviderConnectivityResultPanel result={result} />
          </div>
        </DialogBody>
        <DialogFooter>
          <Button onClick={onClose} type="button" variant="outline">
            {t("Close")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function ProviderConnectivityResultPanel({ result }: { result: ProviderConnectivityCheckReport }) {
  const t = useAppText();

  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-center gap-1">
        <Badge variant={result.passed.length > 0 ? "success" : "outline"}>{result.passed.length} {t("Available")}</Badge>
        <Badge variant={result.failed.length > 0 ? "warning" : "outline"}>{result.failed.length} {t("Unavailable")}</Badge>
      </div>
      <div className="max-h-[320px] overflow-auto">
        <ProviderConnectivityResultGroup
          emptyLabel={t("No available models")}
          items={result.passed}
          label={t("Available models")}
          variant="success"
        />
        <ProviderConnectivityResultGroup
          className="mt-2"
          emptyLabel={t("No unavailable models")}
          items={result.failed}
          label={t("Unavailable models")}
          variant="warning"
        />
      </div>
    </div>
  );
}

function ProviderConnectivityResultGroup({
  className,
  emptyLabel,
  items,
  label,
  variant
}: {
  className?: string;
  emptyLabel: string;
  items: ProviderConnectivityCheckReport["results"];
  label: string;
  variant: "success" | "warning";
}) {
  const t = useAppText();

  return (
    <div className={className}>
      <div className="mb-1 min-w-0 text-caption font-medium uppercase tracking-wide text-muted-foreground">
        <span className="min-w-0 truncate">{label}</span>
      </div>
      {items.length === 0 ? (
        <div className="rounded-md border border-dashed border-border bg-background/70 px-2 py-2 text-center text-caption text-muted-foreground">{emptyLabel}</div>
      ) : (
        <div className="space-y-1.5">
          {items.map((item) => {
            const supportedProtocols = item.protocols.filter((protocol) => protocol.supported);
            const metricProtocol = item.protocols.find((protocol) => protocol.durationMs != null || protocol.usage != null);
            const latencyMs = metricProtocol?.durationMs;
            const usage = metricProtocol?.usage;
            // 20260906_01 §4.6:本次探测实际走的出口(direct/system/预设名)。
            const proxySource = item.protocols.find((protocol) => protocol.proxy)?.proxy;
            // 20261201:名称回显不一致等可疑迹象只作警告,不推翻「可用」。
            const warning = translateProbeWarning(
              item.protocols.find((protocol) => protocol.warning)?.warning,
              t
            );
            return (
              <div className="min-w-0 rounded-md border border-border bg-background px-2 py-1.5 text-caption" key={`${item.model}:${variant}`}>
                <div className="flex min-w-0 items-center justify-between gap-2">
                  <span className="min-w-0 truncate font-mono font-semibold" title={item.model}>{item.model}</span>
                  <Badge variant={variant}>{item.supported ? t("Available") : t("Unavailable")}</Badge>
                </div>
                <div className="mt-1 truncate text-muted-foreground" title={translateProbeProtocolMessage(item.message, t)}>
                  {translateProbeProtocolMessage(item.message, t)}
                </div>
                {warning ? (
                  <div className="mt-1 flex items-start gap-1.5 text-caption leading-4 text-amber-600 dark:text-amber-400">
                    <CircleAlert aria-hidden="true" className="mt-0.5 h-3 w-3 shrink-0" />
                    <span className="min-w-0">{warning}</span>
                  </div>
                ) : null}
                {latencyMs != null || usage || proxySource ? (
                  <div className="mt-1 flex flex-wrap items-center gap-2 font-mono text-caption text-muted-foreground">
                    {latencyMs != null ? <span title={t("Latency")}>{latencyMs}ms</span> : null}
                    {usage ? <span title={t("Tokens consumed")}>↑{usage.prompt_tokens ?? 0} ↓{usage.completion_tokens ?? 0} {t("tokens")}</span> : null}
                    {proxySource ? <span title={t("Proxy source")}>{t("Proxy source")}: {proxySource}</span> : null}
                  </div>
                ) : null}
                {supportedProtocols.length > 0 ? (
                  <div className="mt-1 flex flex-wrap gap-1">
                    {supportedProtocols.map((protocol) => (
                      <Badge key={`${item.model}:${protocol.protocol}:${protocol.endpoint}`} variant="outline">
                        {translatedProviderProtocolLabel(protocol.protocol, t)}
                      </Badge>
                    ))}
                  </div>
                ) : null}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
