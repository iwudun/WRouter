import { useEffect, useMemo, useState } from "react";
import { Plus, RefreshCw, Trash2, Zap } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { api } from "@/lib/api";
import type {
  GatewayProviderConfig,
  GatewayProviderEndpointDetectionResult,
  GatewayProviderProtocol,
  ProviderEndpointConfig,
  ProviderEndpointProtocol,
  ProviderUrlMode
} from "@/contracts/app";
import {
  probeProxyPayload,
  providerApiKey,
  providerProtocolOptions,
  SelectControl,
  toProviderProtocol,
  useAppText
} from "../../shared/index";

type EndpointMap = Partial<Record<ProviderEndpointProtocol, ProviderEndpointConfig>>;

const wireLabel = (wire: ProviderEndpointProtocol) =>
  providerProtocolOptions.find((option) => option.value === wire)?.label ?? wire;

function endpointMap(provider: GatewayProviderConfig): EndpointMap {
  return provider.endpoints ?? {};
}

export function ProviderEndpointsSection({
  index,
  notify,
  onSpeedTest,
  provider,
  setProviderBaseUrl,
  setProviderDefaultEndpoint,
  setProviderEndpoints,
  setProviderProtocol,
  setProviderUrlMode
}: {
  index: number;
  notify: (message: string) => void;
  onSpeedTest: () => void;
  provider: GatewayProviderConfig;
  setProviderBaseUrl: (providerIndex: number, baseUrl: string) => void;
  setProviderDefaultEndpoint: (
    providerIndex: number,
    wire: GatewayProviderProtocol
  ) => void;
  setProviderEndpoints: (
    providerIndex: number,
    endpoints: GatewayProviderConfig["endpoints"]
  ) => void;
  setProviderProtocol: (providerIndex: number, protocol: GatewayProviderProtocol) => void;
  setProviderUrlMode: (providerIndex: number, urlMode: ProviderUrlMode) => void;
}) {
  const t = useAppText();
  const endpoints = endpointMap(provider);
  const chatWires = providerProtocolOptions.map((option) => option.value);
  const defaultWire = toProviderProtocol(provider.type) ?? "openai_chat_completions";
  const attachedWires = (Object.keys(endpoints) as ProviderEndpointProtocol[]).filter((wire) =>
    chatWires.includes(wire as GatewayProviderProtocol)
  );
  const availableWires = providerProtocolOptions
    .map((option) => option.value)
    .filter((wire) => wire !== defaultWire && !attachedWires.includes(wire));
  const [newWire, setNewWire] = useState<ProviderEndpointProtocol | "">("");
  const [pendingWire, setPendingWire] = useState<ProviderEndpointProtocol | "">("");
  const [pendingBase, setPendingBase] = useState("");
  const [detecting, setDetecting] = useState(false);
  const [detections, setDetections] = useState<GatewayProviderEndpointDetectionResult[]>([]);

  useEffect(() => {
    if (availableWires.length === 0) {
      setNewWire("");
    } else if (newWire && !availableWires.includes(newWire as GatewayProviderProtocol)) {
      setNewWire(availableWires[0]);
    }
  }, [availableWires, newWire]);

  const baseUrlLabel = useMemo(
    () => provider.api_base_url || "",
    [provider.api_base_url]
  );

  function updateEndpoint(wire: ProviderEndpointProtocol, patch: Partial<ProviderEndpointConfig>) {
    const current = endpoints[wire];
    if (!current) {
      return;
    }
    setProviderEndpoints(index, {
      ...endpoints,
      [wire]: { ...current, ...patch }
    });
  }

  function removeEndpoint(wire: ProviderEndpointProtocol) {
    const next = { ...endpoints };
    delete next[wire];
    setProviderEndpoints(index, Object.keys(next).length > 0 ? next : undefined);
  }

  function moveEndpoint(from: ProviderEndpointProtocol, to: ProviderEndpointProtocol) {
    if (from === to) {
      return;
    }
    const current = endpoints[from];
    if (!current) {
      return;
    }
    const next = { ...endpoints };
    delete next[from];
    next[to] = current;
    setProviderEndpoints(index, next);
  }

  function startAdd() {
    if (!newWire) {
      return;
    }
    setPendingWire(newWire);
    setPendingBase("");
    setNewWire("");
  }

  function commitPending() {
    if (!pendingWire) {
      return;
    }
    const base = pendingBase.trim();
    if (!base) {
      notify(t("Endpoint address is required."));
      return;
    }
    const next = {
      ...endpoints,
      [pendingWire]: {
        api_base_url: base,
        urlMode: "base"
      }
    };
    setProviderEndpoints(index, next);
    setPendingWire("");
    setPendingBase("");
  }

  async function detect() {
    if (provider.models.length === 0) {
      notify(t("Add at least one model before detecting protocols."));
      return;
    }
    setDetecting(true);
    setDetections([]);
    try {
      const report = await api.detectProviderEndpoints({
        apiKey: providerApiKey(provider),
        baseUrl: baseUrlLabel,
        clientFingerprint: provider.clientFingerprint,
        models: provider.models,
        proxy: probeProxyPayload(provider.proxy),
        urlMode: provider.urlMode
      });
      setDetections(report.results);
    } catch (error) {
      notify(error instanceof Error ? error.message : String(error));
    } finally {
      setDetecting(false);
    }
  }

  function applyDetection(result: GatewayProviderEndpointDetectionResult) {
    if (!result.ok) {
      return;
    }
    if (result.wire === defaultWire) {
      setProviderBaseUrl(index, result.baseUrl);
    } else {
      const next = {
        ...endpoints,
        [result.wire]: {
          api_base_url: result.baseUrl,
          urlMode: "base"
        }
      };
      setProviderEndpoints(index, next);
    }
    notify(t("Endpoint applied and saved."));
  }

  return (
    <section className="space-y-3">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <div className="text-caption font-medium text-foreground">{t("Model endpoints")}</div>
          <div className="mt-1 text-caption text-muted-foreground">
            {t("Default endpoint handles unmatched protocols; other endpoints are used by matching clients.")}
          </div>
        </div>
        <div className="flex shrink-0 flex-wrap items-center gap-2">
          <Button
            className="h-7 gap-1 px-2 text-caption"
            disabled={detecting}
            onClick={() => void detect()}
            size="sm"
            type="button"
            variant="outline"
          >
            <RefreshCw className={detecting ? "h-3.5 w-3.5 animate-spin" : "h-3.5 w-3.5"} />
            {detecting ? t("Detecting") : t("Detect protocols")}
          </Button>
          <Button
            className="h-7 gap-1 px-2 text-caption"
            onClick={onSpeedTest}
            size="sm"
            title={t("Manage & speed test")}
            type="button"
            variant="outline"
          >
            <Zap className="h-3.5 w-3.5" />
            {t("Manage & speed test")}
          </Button>
        </div>
      </div>

      <div className="overflow-hidden rounded-lg border border-border/60">
        <div className="grid grid-cols-[3.5rem_minmax(8rem,1fr)_minmax(10rem,1.6fr)_5rem_4rem_2rem] items-center gap-2 border-b border-border/60 bg-muted/30 px-3 py-2 text-caption text-muted-foreground">
          <span>{t("Default")}</span>
          <span>{t("API format")}</span>
          <span>{t("Address")}</span>
          <span>{t("URL mode")}</span>
          <span>{t("Models")}</span>
          <span />
        </div>

        <div className="grid grid-cols-[3.5rem_minmax(8rem,1fr)_minmax(10rem,1.6fr)_5rem_4rem_2rem] items-center gap-2 px-3 py-2">
          <span className="flex items-center">
            <span className="h-2.5 w-2.5 rounded-full bg-primary" />
          </span>
          <div className="flex min-w-0 items-center gap-2">
            <SelectControl
              aria-label={t("Default endpoint")}
              className="min-w-0 flex-1"
              onChange={(value) => {
                const wire = value as GatewayProviderProtocol;
                if (wire === defaultWire) {
                  return;
                }
                if (endpoints[wire]) {
                  setProviderDefaultEndpoint(index, wire);
                } else {
                  setProviderProtocol(index, wire);
                }
              }}
              options={providerProtocolOptions}
              value={defaultWire}
            />
            <Badge className="shrink-0" variant="secondary">{t("Default")}</Badge>
          </div>
          <Input
            aria-label={t("Default endpoint address")}
            defaultValue={provider.api_base_url}
            key={`default-${provider.api_base_url}`}
            onBlur={(event) => {
              const value = event.target.value.trim();
              if (value && value !== provider.api_base_url) {
                setProviderBaseUrl(index, value);
              }
            }}
            placeholder="https://api.example.com/v1"
            spellCheck={false}
          />
          <SelectControl
            aria-label={t("Default endpoint URL mode")}
            onChange={(value) => setProviderUrlMode(index, value as ProviderUrlMode)}
            options={[
              { label: t("Base"), value: "base" },
              { label: t("Full"), value: "full" }
            ]}
            value={provider.urlMode ?? "base"}
          />
          <span className="truncate text-caption text-muted-foreground">{t("All models")}</span>
          <span />
        </div>

        {attachedWires.map((wire) => {
          const endpoint = endpoints[wire];
          if (!endpoint) {
            return null;
          }
          const wireOptions = providerProtocolOptions.filter(
            (option) => option.value !== defaultWire &&
              !attachedWires.some((item) => item !== wire && item === option.value)
          );
          return (
            <div
              className="grid grid-cols-[3.5rem_minmax(8rem,1fr)_minmax(10rem,1.6fr)_5rem_4rem_2rem] items-center gap-2 border-t border-border/60 px-3 py-2"
              key={wire}
            >
              <span />
              <SelectControl
                aria-label={t("Endpoint API format")}
                className="min-w-0"
                onChange={(value) => moveEndpoint(wire, value as ProviderEndpointProtocol)}
                options={wireOptions}
                value={wire}
              />
              <Input
                aria-label={t("Endpoint address")}
                defaultValue={endpoint.api_base_url}
                key={`${wire}-${endpoint.api_base_url}`}
                onBlur={(event) => {
                  const value = event.target.value.trim();
                  if (value && value !== endpoint.api_base_url) {
                    updateEndpoint(wire, { api_base_url: value });
                  }
                }}
                placeholder="https://api.example.com/v1"
                spellCheck={false}
              />
              <SelectControl
                aria-label={t("Endpoint URL mode")}
                onChange={(value) => updateEndpoint(wire, { urlMode: value as ProviderUrlMode })}
                options={[
                  { label: t("Base"), value: "base" },
                  { label: t("Full"), value: "full" }
                ]}
                value={endpoint.urlMode}
              />
              <span className="truncate text-caption text-muted-foreground">
                {endpoint.models?.length ? `${endpoint.models.length} ${t("models")}` : t("All models")}
              </span>
              <Button
                aria-label={`${t("Remove")} ${wireLabel(wire)}`}
                onClick={() => removeEndpoint(wire)}
                size="iconSm"
                title={t("Remove endpoint")}
                type="button"
                variant="ghost"
              >
                <Trash2 className="h-3.5 w-3.5" />
              </Button>
            </div>
          );
        })}

        {pendingWire ? (
          <div className="grid grid-cols-[3.5rem_minmax(8rem,1fr)_minmax(10rem,1.6fr)_5rem_4rem_2rem] items-center gap-2 border-t border-border/60 px-3 py-2">
            <span />
            <span className="truncate text-caption">{wireLabel(pendingWire)}</span>
            <Input
              aria-label={t("New endpoint address")}
              onChange={(event) => setPendingBase(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  event.preventDefault();
                  commitPending();
                }
              }}
              placeholder="https://api.example.com/v1"
              spellCheck={false}
              value={pendingBase}
            />
            <span className="text-caption text-muted-foreground">{t("Base")}</span>
            <span className="text-caption text-muted-foreground">{t("All models")}</span>
            <Button
              aria-label={t("Save endpoint")}
              onClick={commitPending}
              size="iconSm"
              title={t("Save endpoint")}
              type="button"
              variant="ghost"
            >
              <Plus className="h-3.5 w-3.5" />
            </Button>
          </div>
        ) : null}
      </div>

      {availableWires.length > 0 && !pendingWire ? (
        <div className="flex flex-wrap items-center gap-2">
          <SelectControl
            aria-label={t("Add endpoint")}
            className="w-56"
            onChange={(value) => setNewWire(value as ProviderEndpointProtocol)}
            options={availableWires.map((wire) => ({ label: wireLabel(wire), value: wire }))}
            value={newWire || availableWires[0]}
          />
          <Button
            className="h-7 gap-1 px-2 text-caption"
            onClick={startAdd}
            size="sm"
            type="button"
            variant="outline"
          >
            <Plus className="h-3.5 w-3.5" />
            {t("Add endpoint")}
          </Button>
        </div>
      ) : null}

      {detections.length > 0 ? (
        <div className="space-y-2 rounded-lg border border-border/60 p-3">
          <div className="text-caption font-medium">{t("Protocol detection")}</div>
          {detections.map((result) => (
            <div className="flex flex-wrap items-center justify-between gap-2" key={result.wire}>
              <div className="min-w-0">
                <span className="text-caption font-medium">{wireLabel(result.wire)}</span>
                <span className="ml-2 text-caption text-muted-foreground">
                  {result.ok ? t("Available") : result.message || t("Unavailable")}
                </span>
              </div>
              {result.ok ? (
                <Button
                  className="h-7 px-2 text-caption"
                  onClick={() => applyDetection(result)}
                  size="sm"
                  type="button"
                  variant="outline"
                >
                  {t("Use result")}
                </Button>
              ) : null}
            </div>
          ))}
        </div>
      ) : null}
    </section>
  );
}
