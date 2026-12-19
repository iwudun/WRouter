// 20261101_03:快速开始页 —— 应用默认第一页。
// 20261201:重构为「总览」—— 顶部三段 Tab(获取网关地址 / 获取路由密钥 /
// 获取模型),下方是对应信息面板,每项都可直接复制。
import { useMemo, useRef, useState } from "react";
import { ArrowRight, Check, Copy, Globe, KeyRound, Layers3, ScrollText } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import {
  apiKeyExpirationStatus,
  copyTextToClipboard,
  normalizeDisplayEndpoint,
  providerDisplayIcon,
  useAppText,
  type ApiKeyListItem,
  type GatewayProviderConfig,
} from "../shared/index";
import type { GatewayNetworkEndpoint } from "@/contracts/app";
import { ProviderPresetIcon } from "./providers/providers-deep-link";
import { ProviderModelCardMetadata } from "./providers/provider-model-card-metadata";

const quickstartContentClassName = "grid w-full grid-cols-1 gap-4";

type InfoTab = "endpoint" | "keys" | "models";

export function QuickstartView({
  apiKeys,
  endpoint,
  networkEndpoints = [],
  onOpenApiKeys,
  onOpenCallLogs,
  onOpenProviders,
  onOpenSettings,
  providers,
  running
}: {
  apiKeys: ApiKeyListItem[];
  /** 网关展示地址(含协议,如 http://127.0.0.1:3460);未配置时为空串。 */
  endpoint: string;
  /** 其他电脑可用的局域网端点(回环监听时为空)。 */
  networkEndpoints?: GatewayNetworkEndpoint[];
  onOpenApiKeys: () => void;
  onOpenCallLogs: () => void;
  onOpenProviders: () => void;
  onOpenSettings: () => void;
  providers: GatewayProviderConfig[];
  running: boolean;
}) {
  const t = useAppText();
  const [tab, setTab] = useState<InfoTab>("endpoint");
  const [selectedProviderName, setSelectedProviderName] = useState("");
  const [copiedId, setCopiedId] = useState("");
  const copyResetTimer = useRef<number>();
  const baseUrl = normalizeDisplayEndpoint(endpoint.trim()).replace(/\/+$/, "");

  const tabs: Array<{ action: string; description: string; icon: typeof Globe; id: InfoTab; onOpen: () => void; step: number; title: string }> = [
    {
      action: t("Manage address"),
      description: t("Copy the gateway address and protocol endpoints into your client."),
      icon: Globe,
      id: "endpoint",
      onOpen: onOpenSettings,
      step: 1,
      title: t("Get gateway address")
    },
    {
      action: t("Manage keys"),
      description: t("Copy a routing key below and use it as the client API key."),
      icon: KeyRound,
      id: "keys",
      onOpen: onOpenApiKeys,
      step: 2,
      title: t("Get routing key")
    },
    {
      action: t("Manage models"),
      description: t("Copy a provider/model name below into the client model field."),
      icon: Layers3,
      id: "models",
      onOpen: onOpenProviders,
      step: 3,
      title: t("Get models")
    }
  ];

  // 网关实际暴露的模型名:供应商/模型(按配置顺序,去重)。
  const modelNames = useMemo(() => {
    const names: string[] = [];
    for (const provider of providers) {
      for (const model of provider.models ?? []) {
        const fullName = `${provider.name}/${model}`;
        if (!names.includes(fullName)) {
          names.push(fullName);
        }
      }
    }
    return names;
  }, [providers]);
  const providersWithModels = useMemo(
    () => providers.filter((provider) => (provider.models?.length ?? 0) > 0),
    [providers]
  );
  const selectedProvider = providersWithModels.find((provider) => provider.name === selectedProviderName)
    ?? providersWithModels[0];

  async function copyValue(id: string, value: string) {
    if (!value) {
      return;
    }
    await copyTextToClipboard(value);
    setCopiedId(id);
    if (copyResetTimer.current !== undefined) {
      window.clearTimeout(copyResetTimer.current);
    }
    copyResetTimer.current = window.setTimeout(() => setCopiedId(""), 1300);
  }

  const endpointPanel = (
    <div className="grid gap-2">
      <div className="flex min-w-0 items-center gap-2 rounded-md border border-border bg-muted/20 px-2.5 py-2">
        <span
          aria-hidden="true"
          className={cn("h-2 w-2 shrink-0 rounded-full", running ? "bg-emerald-500" : "bg-muted-foreground/45")}
        />
        <span className="shrink-0 text-body font-medium text-foreground">{t("Gateway endpoint")}</span>
        <div className="flex min-w-0 items-center gap-1">
          <span className="min-w-0 truncate font-mono text-caption text-foreground" title={baseUrl}>
            {baseUrl || t("Not configured")}
          </span>
          <CopyIconButton
            copied={copiedId === "gateway"}
            disabled={!baseUrl}
            label={t("Copy endpoint")}
            onClick={() => void copyValue("gateway", baseUrl)}
          />
        </div>
      </div>
      {networkEndpoints.length > 0 ? (
        <div className="grid gap-1.5">
          <span className="text-caption font-medium text-muted-foreground">{t("LAN addresses")}</span>
          <div className="grid gap-1.5">
            {networkEndpoints.map((item) => (
              <div
                className="flex min-w-0 items-center gap-2 rounded-md border border-border bg-muted/20 px-2.5 py-1.5"
                key={item.endpoint}
              >
                <span
                  className="min-w-0 flex-1 truncate font-mono text-caption text-foreground"
                  title={item.endpoint}
                >
                  {item.endpoint}
                </span>
                {item.interfaceName ? (
                  <span className="shrink-0 text-caption text-muted-foreground">{item.interfaceName}</span>
                ) : null}
                <CopyIconButton
                  copied={copiedId === `lan:${item.endpoint}`}
                  label={t("Copy endpoint")}
                  onClick={() => void copyValue(`lan:${item.endpoint}`, item.endpoint)}
                />
              </div>
            ))}
          </div>
          <span className="text-caption leading-4 text-muted-foreground">
            {t("Other computers use a LAN address above with a routing key.")}
          </span>
        </div>
      ) : null}
      {baseUrl ? (
        <div className="grid gap-1.5">
          <ProtocolRow
            copied={copiedId === "openai"}
            label={t("OpenAI compatible")}
            onCopy={() => void copyValue("openai", `${baseUrl}/v1/chat/completions`)}
            path={`POST ${baseUrl}/v1/chat/completions`}
            title={t("Copy endpoint")}
          />
          <ProtocolRow
            copied={copiedId === "anthropic"}
            label={t("Anthropic compatible")}
            onCopy={() => void copyValue("anthropic", `${baseUrl}/v1/messages`)}
            path={`POST ${baseUrl}/v1/messages`}
            title={t("Copy endpoint")}
          />
          <ProtocolRow
            copied={copiedId === "responses"}
            label="Responses"
            onCopy={() => void copyValue("responses", `${baseUrl}/v1/responses`)}
            path={`POST ${baseUrl}/v1/responses`}
            title={t("Copy endpoint")}
          />
          <ProtocolRow
            copied={copiedId === "gemini"}
            label="Gemini"
            onCopy={() => void copyValue("gemini", `${baseUrl}/v1beta/models/...:generateContent`)}
            path={`POST ${baseUrl}/v1beta/models/...:generateContent`}
            title={t("Copy endpoint")}
          />
        </div>
      ) : null}
    </div>
  );

  const keysPanel = (
    <div className="grid gap-2">
      <span className="min-w-0 truncate text-caption font-medium text-foreground">
        {t("Routing keys")} · {apiKeys.length}
      </span>
      {apiKeys.length === 0 ? (
        <div className="rounded-md border border-dashed border-border bg-muted/20 px-3 py-6 text-center">
          <div className="text-body text-muted-foreground">{t("No routing keys configured")}</div>
          <Button className="mt-2" onClick={onOpenApiKeys} size="sm" type="button" variant="outline">
            {t("Create a routing key")}
          </Button>
        </div>
      ) : (
        <div className="overflow-hidden rounded-md border border-border/60">
          <div className="divide-y divide-border/50">
            {apiKeys.map((apiKey) => {
              const status = apiKeyExpirationStatus(apiKey.expiresAt);
              const state = !apiKey.enabled
                ? { label: t("Disabled"), variant: "secondary" as const }
                : status === "expired"
                  ? { label: t("Expired"), variant: "danger" as const }
                  : { label: t("Enabled"), variant: "success" as const };
              return (
                <div className="grid min-w-0 grid-cols-[minmax(0,1fr)_minmax(0,2fr)_minmax(0,1fr)] items-center gap-2 px-3 py-2" key={apiKey.key.id || apiKey.masked}>
                  <span className="min-w-0 truncate text-body font-medium text-foreground" title={apiKey.name}>{apiKey.name}</span>
                  <div className="flex min-w-0 items-center justify-center gap-1">
                    <span className="min-w-0 truncate font-mono text-body text-foreground" title={apiKey.masked}>{apiKey.masked}</span>
                    <CopyIconButton
                      copied={copiedId === `key:${apiKey.key.id || apiKey.index}`}
                      label={t("Copy")}
                      onClick={() => void copyValue(`key:${apiKey.key.id || apiKey.index}`, apiKey.keyValue)}
                    />
                  </div>
                  <Badge className="shrink-0 justify-self-end" variant={state.variant}>{state.label}</Badge>
                </div>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );

  const modelsPanel = (
    <div className="grid gap-2">
      <span className="min-w-0 truncate text-caption font-medium text-foreground">
        {t("Models")} · {modelNames.length}
      </span>
      {!selectedProvider ? (
        <div className="rounded-md border border-dashed border-border bg-muted/20 px-3 py-6 text-center">
          <div className="text-body text-muted-foreground">{t("No models configured")}</div>
          <Button className="mt-2" onClick={onOpenProviders} size="sm" type="button" variant="outline">
            {t("Add model providers")}
          </Button>
        </div>
      ) : (
        <div className="grid min-h-[220px] grid-cols-1 overflow-hidden rounded-md border border-border/60 sm:grid-cols-[240px_minmax(0,1fr)]">
          <div aria-label={t("Providers")} className="border-b border-border/60 bg-muted/20 p-2 sm:border-r sm:border-b-0">
            <div className="grid gap-1">
              {providersWithModels.map((provider) => {
                const active = provider.name === selectedProvider.name;
                return (
                  <button
                    aria-pressed={active}
                    className={cn(
                      "flex w-full min-w-0 items-center gap-2 rounded-md px-2 py-2 text-left text-body transition-colors",
                      active
                        ? "bg-primary/10 text-primary"
                        : "text-muted-foreground hover:bg-muted/60 hover:text-foreground"
                    )}
                    key={provider.id || provider.name}
                    onClick={() => setSelectedProviderName(provider.name)}
                    type="button"
                  >
                    <ProviderPresetIcon className="h-6 w-6 rounded-md" iconUrl={providerDisplayIcon(provider)} />
                    <span className="min-w-0 flex-1 truncate font-medium">{provider.name}</span>
                    <span className="shrink-0 rounded bg-muted px-1.5 py-0.5 text-caption leading-none text-muted-foreground">
                      {provider.models.length}
                    </span>
                  </button>
                );
              })}
            </div>
          </div>
          <div className="@container min-w-0 p-3">
            <div className="grid grid-cols-1 gap-2 @min-[520px]:grid-cols-2">
              {selectedProvider.models.map((model) => {
                const fullName = `${selectedProvider.name}/${model}`;
                return (
                  <div
                    className="flex min-h-[76px] flex-col justify-center gap-2 rounded-md border border-border/60 bg-background/70 px-3 py-2"
                    key={fullName}
                  >
                    <div className="flex min-w-0 flex-1 items-center gap-1">
                      <span className="min-w-0 truncate text-body font-medium text-foreground" title={fullName}>{fullName}</span>
                      <CopyIconButton
                        copied={copiedId === `model:${fullName}`}
                        label={t("Copy")}
                        onClick={() => void copyValue(`model:${fullName}`, fullName)}
                      />
                    </div>
                    <ProviderModelCardMetadata model={model} provider={selectedProvider} />
                  </div>
                );
              })}
            </div>
          </div>
        </div>
      )}
    </div>
  );

  return (
    <section className="h-full min-h-0 overflow-y-auto py-5 max-[720px]:py-3">
      <div className={quickstartContentClassName}>
        <div className="grid gap-1">
          <h3 className="text-body-lg font-semibold text-foreground">{t("Quickstart")}</h3>
        </div>

        {/* 顶部三段 Tab:整块可点,选中的一段高亮;下方面板跟着切换。 */}
        <div
          aria-label={t("Quickstart sections")}
          className="overflow-hidden rounded-lg border border-border bg-card"
          role="tablist"
        >
          <div className="grid grid-cols-1 divide-y divide-border/60 sm:grid-cols-3 sm:divide-x sm:divide-y-0">
            {tabs.map((item) => {
              const active = tab === item.id;
              const Icon = item.icon;
              return (
                <div
                  className={cn(
                    "flex min-w-0 flex-col transition-colors",
                    active ? "bg-primary/5" : "hover:bg-muted/40"
                  )}
                  key={item.id}
                >
                  <button
                    aria-selected={active}
                    className="flex min-w-0 flex-1 flex-col items-start gap-1.5 p-4 text-left"
                    onClick={() => setTab(item.id)}
                    role="tab"
                    type="button"
                  >
                    <Icon aria-hidden="true" className={cn("h-4 w-4", active ? "text-primary" : "text-muted-foreground")} />
                    <span className="text-body-lg font-semibold text-foreground">
                      {item.step}、{item.title}
                    </span>
                    <span className="min-h-[32px] text-caption leading-4 text-muted-foreground">{item.description}</span>
                  </button>
                  <div className="px-4 pb-4">
                    <Button
                      onClick={item.onOpen}
                      size="sm"
                      type="button"
                      variant={active ? "default" : "outline"}
                    >
                      {item.action}
                      <ArrowRight aria-hidden="true" className="h-3.5 w-3.5" />
                    </Button>
                  </div>
                </div>
              );
            })}
          </div>
        </div>

        <div className="rounded-md border border-border bg-card p-4" role="tabpanel">
          {tab === "endpoint" ? endpointPanel : tab === "keys" ? keysPanel : modelsPanel}
        </div>

        <div className="flex min-w-0 flex-wrap items-center gap-2 rounded-md border border-border bg-muted/20 px-3 py-2.5">
          <ScrollText aria-hidden="true" className="h-4 w-4 shrink-0 text-muted-foreground" />
          <span className="min-w-0 flex-1 text-caption leading-4 text-muted-foreground">
            {t("Once requests are flowing, watch them land in Call Logs and Usage stats.")}
          </span>
          <Button onClick={onOpenCallLogs} size="sm" type="button" variant="outline">
            {t("Open call logs")}
            <ArrowRight className="h-3.5 w-3.5" />
          </Button>
        </div>
      </div>
    </section>
  );
}

/** 行内复制按钮(复制成功后 1.3s 显示对勾)。 */
function CopyIconButton({
  copied,
  disabled,
  label,
  onClick
}: {
  copied: boolean;
  disabled?: boolean;
  label: string;
  onClick: () => void;
}) {
  const t = useAppText();
  return (
    <Button
      aria-label={copied ? t("Copied") : label}
      className="h-6 w-6 shrink-0 p-0 text-muted-foreground hover:text-foreground"
      disabled={disabled}
      onClick={onClick}
      size="iconSm"
      title={copied ? t("Copied") : label}
      type="button"
      variant="ghost"
    >
      {copied ? <Check className="h-3.5 w-3.5 text-emerald-500" /> : <Copy className="h-3.5 w-3.5" />}
    </Button>
  );
}

function ProtocolRow({
  copied,
  label,
  onCopy,
  path,
  title
}: {
  copied: boolean;
  label: string;
  onCopy: () => void;
  path: string;
  title: string;
}) {
  const t = useAppText();
  return (
    <div className="flex min-w-0 items-center gap-2 rounded-md bg-muted/20 px-2.5 py-1.5">
      <span className="shrink-0 text-caption font-medium text-foreground">{label}</span>
      <div className="flex min-w-0 items-center gap-1">
        <span className="min-w-0 truncate font-mono text-caption text-muted-foreground" title={path}>
          {path}
        </span>
        <Button
          aria-label={copied ? t("Copied") : title}
          className="h-6 w-6 shrink-0 p-0 text-muted-foreground hover:text-foreground"
          onClick={onCopy}
          size="iconSm"
          title={copied ? t("Copied") : title}
          type="button"
          variant="ghost"
        >
          {copied ? <Check className="h-3.5 w-3.5 text-emerald-500" /> : <Copy className="h-3.5 w-3.5" />}
        </Button>
      </div>
    </div>
  );
}
