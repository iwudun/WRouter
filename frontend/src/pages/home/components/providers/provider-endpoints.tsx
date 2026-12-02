import { useLayoutEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  Check,
  MoreHorizontal,
  Plus,
  RefreshCw,
  X,
  Zap
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Dialog, DialogBody, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { PopoverContent } from "@/components/ui/popover";
import { api } from "@/lib/api";
import { cn } from "@/lib/utils";
import type {
  GatewayProviderConfig,
  GatewayProviderEndpointDetectionResult,
  GatewayProviderProtocol,
  ProviderEndpointConfig,
  ProviderEndpointProtocol,
  ProviderUrlMode
} from "@/contracts/app";
import {
  FieldLabelHint,
  probeProxyPayload,
  providerProbeApiKey,
  providerProtocolPathSuffix,
  providerProtocolShortLabel,
  toProviderProtocol,
  useAppText
} from "../../shared/index";

type EndpointMap = Partial<Record<ProviderEndpointProtocol, ProviderEndpointConfig>>;
type Translate = (value: string) => string;

const chatWireOrder: GatewayProviderProtocol[] = [
  "openai_chat_completions",
  "openai_responses",
  "anthropic_messages"
];

const wireLabel = (wire: ProviderEndpointProtocol, t: Translate) =>
  t(providerProtocolShortLabel(wire));

const wireTitle = (wire: ProviderEndpointProtocol, t: Translate) => {
  const suffix = providerProtocolPathSuffix(wire);
  return suffix ? `${wireLabel(wire, t)} (${suffix})` : wireLabel(wire, t);
};

function EndpointProtocolLabel({ wire, t }: { wire: ProviderEndpointProtocol; t: Translate }) {
  return (
    <span
      className="block min-w-0 truncate text-body font-medium text-foreground"
      title={wireTitle(wire, t)}
    >
      {wireLabel(wire, t)}
    </span>
  );
}

function endpointMap(provider: GatewayProviderConfig): EndpointMap {
  return provider.endpoints ?? {};
}

function useAnchoredPopover() {
  const [open, setOpen] = useState(false);
  const [position, setPosition] = useState({ top: 0, left: 0 });
  const triggerRef = useRef<HTMLButtonElement>(null);
  const panelRef = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    if (!open) {
      return;
    }
    const place = () => {
      const rect = triggerRef.current?.getBoundingClientRect();
      if (!rect) {
        return;
      }
      const panelWidth = 192;
      const left = Math.max(8, Math.min(rect.right - panelWidth, window.innerWidth - panelWidth - 8));
      setPosition({ top: rect.bottom + 4, left });
    };
    place();
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as Node | null;
      if (!triggerRef.current?.contains(target) && !panelRef.current?.contains(target)) {
        setOpen(false);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setOpen(false);
      }
    };
    window.addEventListener("pointerdown", onPointerDown);
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("resize", place);
    window.addEventListener("scroll", place, true);
    return () => {
      window.removeEventListener("pointerdown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
    };
  }, [open]);

  return {
    open,
    panelRef,
    position,
    setOpen,
    triggerRef
  };
}

const menuItemClassName =
  "flex w-full items-center justify-between gap-2 rounded-sm px-2 py-1.5 text-left text-caption text-foreground outline-none transition-colors hover:bg-muted focus-visible:bg-muted";

function AddEndpointMenu({
  availableWires,
  onSelect,
  t
}: {
  availableWires: GatewayProviderProtocol[];
  onSelect: (wire: GatewayProviderProtocol) => void;
  t: Translate;
}) {
  const { open, panelRef, position, setOpen, triggerRef } = useAnchoredPopover();
  return (
    <>
      <Button
        className="h-7 gap-1 px-2 text-body"
        disabled={availableWires.length === 0}
        onClick={() => setOpen((value) => !value)}
        ref={triggerRef}
        size="sm"
        type="button"
        variant="outline"
      >
        <Plus className="h-3.5 w-3.5" />
        {t("Add endpoint")}
      </Button>
      {open ? createPortal(
        <PopoverContent
          aria-label={t("Add endpoint")}
          className="fixed z-50 w-48 p-1"
          ref={panelRef}
          role="menu"
          style={{ left: position.left, top: position.top }}
        >
          {availableWires.map((wire) => (
            <button
              className={menuItemClassName}
              key={wire}
              onClick={() => {
                setOpen(false);
                onSelect(wire);
              }}
              role="menuitem"
              title={wireTitle(wire, t)}
              type="button"
            >
              <span className="min-w-0 truncate">{wireLabel(wire, t)}</span>
            </button>
          ))}
        </PopoverContent>,
        document.body
      ) : null}
    </>
  );
}

function EndpointRowMenu({
  defaultWire,
  isDefault,
  onChangeDefaultProtocol,
  onEdit,
  onMakeDefault,
  onRemove,
  t
}: {
  defaultWire: GatewayProviderProtocol;
  isDefault: boolean;
  onChangeDefaultProtocol: (wire: GatewayProviderProtocol) => void;
  onEdit: () => void;
  onMakeDefault: () => void;
  onRemove: () => void;
  t: Translate;
}) {
  const { open, panelRef, position, setOpen, triggerRef } = useAnchoredPopover();
  const run = (action: () => void) => {
    setOpen(false);
    action();
  };
  return (
    <>
      <Button
        aria-label={t("Endpoint actions")}
        className="h-6 w-6 shrink-0 p-0 text-muted-foreground opacity-60 transition-opacity hover:text-foreground group-hover:opacity-100 focus-visible:opacity-100"
        onClick={() => setOpen((value) => !value)}
        ref={triggerRef}
        size="iconSm"
        title={t("Endpoint actions")}
        type="button"
        variant="ghost"
      >
        <MoreHorizontal className="h-3.5 w-3.5" />
      </Button>
      {open ? createPortal(
        <PopoverContent
          aria-label={t("Endpoint actions")}
          className="fixed z-50 w-48 p-1"
          ref={panelRef}
          role="menu"
          style={{ left: position.left, top: position.top }}
        >
          <button className={menuItemClassName} onClick={() => run(onEdit)} role="menuitem" type="button">
            {t("Edit endpoint address")}
          </button>
          {isDefault ? (
            <>
              <div className="px-2 pb-1 pt-2 text-caption text-muted-foreground">{t("Default protocol")}</div>
              {chatWireOrder.map((wire) => (
                <button
                  className={menuItemClassName}
                  key={wire}
                  onClick={() => run(() => onChangeDefaultProtocol(wire))}
                  role="menuitem"
                  type="button"
                >
                  <span>{wireLabel(wire, t)}</span>
                  {wire === defaultWire ? <Check className="h-3.5 w-3.5 text-primary" /> : null}
                </button>
              ))}
            </>
          ) : (
            <>
              <button className={menuItemClassName} onClick={() => run(onMakeDefault)} role="menuitem" type="button">
                {t("Set as default")}
              </button>
              <button
                className={cn(menuItemClassName, "text-destructive hover:bg-destructive/10 hover:text-destructive")}
                onClick={() => run(onRemove)}
                role="menuitem"
                type="button"
              >
                {t("Remove endpoint")}
              </button>
            </>
          )}
        </PopoverContent>,
        document.body
      ) : null}
    </>
  );
}

function EndpointAddress({
  ariaLabel,
  draft,
  editing,
  onCancel,
  onCommit,
  onDraftChange,
  onStartEdit,
  value
}: {
  ariaLabel: string;
  draft: string;
  editing: boolean;
  onCancel: () => void;
  onCommit: () => void;
  onDraftChange: (value: string) => void;
  onStartEdit: () => void;
  value: string;
}) {
  const t = useAppText();
  if (!editing) {
    return (
      <button
        aria-label={ariaLabel}
        className="block w-full truncate rounded-sm text-left font-mono text-body text-foreground/90 outline-none transition-colors hover:text-foreground focus-visible:bg-muted/60"
        onClick={onStartEdit}
        title={value}
        type="button"
      >
        {value || "https://api.example.com/v1"}
      </button>
    );
  }
  return (
    <div className="flex min-w-0 items-center gap-1">
      <Input
        aria-label={ariaLabel}
        autoFocus
        className="h-7 min-w-0 flex-1 font-mono text-caption"
        onBlur={onCommit}
        onChange={(event) => onDraftChange(event.target.value)}
        onFocus={(event) => event.currentTarget.select()}
        onKeyDown={(event) => {
          if (event.key === "Enter") {
            event.preventDefault();
            onCommit();
          } else if (event.key === "Escape") {
            event.preventDefault();
            onCancel();
          }
        }}
        spellCheck={false}
        value={draft}
      />
      <Button
        aria-label={t("Save endpoint")}
        className="h-6 w-6 shrink-0 p-0"
        onMouseDown={(event) => event.preventDefault()}
        onClick={onCommit}
        size="iconSm"
        title={t("Save endpoint")}
        type="button"
        variant="ghost"
      >
        <Check className="h-3.5 w-3.5 text-emerald-500" />
      </Button>
      <Button
        aria-label={t("Cancel")}
        className="h-6 w-6 shrink-0 p-0"
        onMouseDown={(event) => event.preventDefault()}
        onClick={onCancel}
        size="iconSm"
        title={t("Cancel")}
        type="button"
        variant="ghost"
      >
        <X className="h-3.5 w-3.5" />
      </Button>
    </div>
  );
}

function UrlModeButton({
  mode,
  onToggle,
  t
}: {
  mode: ProviderUrlMode;
  onToggle: () => void;
  t: Translate;
}) {
  const label = mode === "full" ? t("Full mode") : t("Base mode");
  const hint = mode === "full" ? t("Full mode hint") : t("Base mode hint");
  return (
    <button
      aria-label={`${t("URL mode")}: ${label}. ${hint}`}
      className={cn(
        "shrink-0 rounded border px-1.5 py-0.5 text-caption leading-none outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring/25",
        mode === "full"
          ? "border-amber-500/30 bg-amber-500/10 text-amber-600 dark:text-amber-400"
          : "border-border/70 text-muted-foreground hover:text-foreground"
      )}
      onClick={onToggle}
      title={hint}
      type="button"
    >
      {label}
    </button>
  );
}

function detectionDuration(result: GatewayProviderEndpointDetectionResult) {
  return typeof result.durationMs === "number" ? `${(result.durationMs / 1000).toFixed(2)}s` : "—";
}

function detectionTimestamp(result: GatewayProviderEndpointDetectionResult) {
  return typeof result.detectedAt === "number" ? new Date(result.detectedAt).toLocaleString() : "—";
}

function detectionTitle(result: GatewayProviderEndpointDetectionResult, t: Translate) {
  return [
    `${t("Detected at")}: ${detectionTimestamp(result)}`,
    `${t("Detection result")}: ${result.message || (result.ok ? t("Available") : t("Unavailable"))}`,
    result.status ? `HTTP ${result.status}` : "",
    result.endpoint || "",
    result.model ? `${t("Model")}: ${result.model}` : "",
    result.warning || ""
  ].filter(Boolean).join("\n");
}

function DetectionBadge({ result, t }: { result?: GatewayProviderEndpointDetectionResult; t: Translate }) {
  if (!result) {
    return null;
  }
  return (
    <Badge
      className="shrink-0 px-1.5 py-0"
      title={detectionTitle(result, t)}
      variant={result.ok ? "success" : "danger"}
    >
      {result.ok ? t("Available") : t("Unavailable")}
    </Badge>
  );
}

function EndpointDetectionDialog({
  onApply,
  onClose,
  open,
  results,
  t
}: {
  onApply: (result: GatewayProviderEndpointDetectionResult) => void;
  onClose: () => void;
  open: boolean;
  results: GatewayProviderEndpointDetectionResult[];
  t: Translate;
}) {
  const successCount = results.filter((result) => result.ok).length;
  return (
    <Dialog onOpenChange={(nextOpen) => !nextOpen && onClose()} open={open}>
      <DialogContent className="max-w-[640px]">
        <DialogHeader>
          <DialogTitle>{t("Detection results")}</DialogTitle>
          <Button aria-label={t("Close dialog")} onClick={onClose} size="iconSm" title={t("Close")} type="button" variant="ghost">
            <X className="h-4 w-4" />
          </Button>
        </DialogHeader>
        <DialogBody className="space-y-2">
          <div className="text-caption text-muted-foreground">
            {successCount}/{results.length} {t("Available")}
          </div>
          {results.map((result) => (
            <div className="rounded-md border border-border/60 p-2.5" key={result.wire}>
              <div className="flex flex-wrap items-center justify-between gap-2">
                <EndpointProtocolLabel wire={result.wire} t={t} />
                <DetectionBadge result={result} t={t} />
              </div>
              <div className="mt-2 grid grid-cols-[72px_minmax(0,1fr)] gap-x-2 gap-y-1 text-caption text-muted-foreground">
                <span>{t("Detection time")}</span>
                <span className="font-mono text-foreground">{detectionDuration(result)}</span>
                <span>{t("Detection result")}</span>
                <span className="whitespace-pre-wrap break-words text-foreground">
                  {result.message || (result.ok ? t("Available") : t("Unavailable"))}
                </span>
                {result.endpoint ? (
                  <>
                    <span>{t("Detected endpoint")}</span>
                    <span className="break-all font-mono text-foreground">{result.endpoint}</span>
                  </>
                ) : null}
                {result.model ? (
                  <>
                    <span>{t("Model")}</span>
                    <span className="break-all font-mono text-foreground">{result.model}</span>
                  </>
                ) : null}
                {result.warning ? (
                  <>
                    <span>{t("Warning")}</span>
                    <span className="break-words text-amber-600 dark:text-amber-400">{result.warning}</span>
                  </>
                ) : null}
              </div>
              {result.ok ? (
                <div className="mt-2 flex justify-end">
                  <Button
                    className="h-7 px-2 text-caption"
                    onClick={() => onApply(result)}
                    size="sm"
                    type="button"
                    variant="outline"
                  >
                    {t("Apply and save")}
                  </Button>
                </div>
              ) : null}
            </div>
          ))}
        </DialogBody>
        <DialogFooter>
          <Button onClick={onClose} type="button" variant="outline">{t("Close")}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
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
  const defaultWire = toProviderProtocol(provider.type) ?? "openai_chat_completions";
  const attachedWires = chatWireOrder.filter((wire) => Boolean(endpoints[wire]));
  const availableWires = chatWireOrder.filter(
    (wire) => wire !== defaultWire && !attachedWires.includes(wire)
  );
  const [pendingWire, setPendingWire] = useState<GatewayProviderProtocol | "">("");
  const [pendingBase, setPendingBase] = useState("");
  const [editing, setEditing] = useState<{ isDefault: boolean; wire: GatewayProviderProtocol } | null>(null);
  const [editValue, setEditValue] = useState("");
  const [detecting, setDetecting] = useState(false);
  const [detections, setDetections] = useState<GatewayProviderEndpointDetectionResult[]>([]);
  const [detectionDialogOpen, setDetectionDialogOpen] = useState(false);

  const baseUrlLabel = useMemo(() => provider.api_base_url || "", [provider.api_base_url]);
  const detectionByWire = useMemo(
    () => new Map(detections.map((result) => [result.wire, result])),
    [detections]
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

  function startAdd(wire: GatewayProviderProtocol) {
    setPendingWire(wire);
    setPendingBase("");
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
    setProviderEndpoints(index, {
      ...endpoints,
      [pendingWire]: {
        api_base_url: base,
        urlMode: "base"
      }
    });
    setPendingWire("");
    setPendingBase("");
  }

  function startEdit(isDefault: boolean, wire: GatewayProviderProtocol, value: string) {
    setEditing({ isDefault, wire });
    setEditValue(value);
  }

  function cancelEdit() {
    setEditing(null);
    setEditValue("");
  }

  function commitEdit() {
    if (!editing) {
      return;
    }
    const value = editValue.trim();
    if (!value) {
      notify(t("Endpoint address is required."));
      return;
    }
    if (editing.isDefault) {
      if (value !== provider.api_base_url) {
        setProviderBaseUrl(index, value);
      }
    } else {
      const current = endpoints[editing.wire];
      if (current && value !== current.api_base_url) {
        updateEndpoint(editing.wire, { api_base_url: value });
      }
    }
    cancelEdit();
  }

  function changeDefaultProtocol(wire: GatewayProviderProtocol) {
    if (wire === defaultWire) {
      return;
    }
    if (endpoints[wire]) {
      setProviderDefaultEndpoint(index, wire);
    } else {
      setProviderProtocol(index, wire);
    }
  }

  async function detect() {
    if (provider.models.length === 0) {
      notify(t("Add at least one model before detecting protocols."));
      return;
    }
    const apiKey = providerProbeApiKey(provider);
    if (!apiKey) {
      notify(t("Add at least one API key before detecting protocols."));
      return;
    }
    setDetecting(true);
    setDetections([]);
    setDetectionDialogOpen(false);
    try {
      const report = await api.detectProviderEndpoints({
        apiKey,
        baseUrl: baseUrlLabel,
        clientFingerprint: provider.clientFingerprint,
        models: provider.models,
        proxy: probeProxyPayload(provider.proxy),
        urlMode: provider.urlMode
      });
      setDetections(report.results);
      setDetectionDialogOpen(true);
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
      setProviderEndpoints(index, {
        ...endpoints,
        [result.wire]: {
          api_base_url: result.baseUrl,
          urlMode: "base"
        }
      });
    }
    notify(t("Endpoint applied and saved."));
  }

  return (
    <section className="space-y-2">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex min-w-0 items-center gap-1">
          <div className="text-body font-medium text-foreground">{t("Model endpoints")}</div>
          <FieldLabelHint>{t("Endpoint help")}</FieldLabelHint>
        </div>
        <div className="flex shrink-0 flex-wrap items-center gap-2">
          <AddEndpointMenu availableWires={availableWires} onSelect={startAdd} t={t} />
          <Button
            className="h-7 gap-1 px-2 text-body"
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
            className="h-7 gap-1 px-2 text-body"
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

      <div className="divide-y divide-border/50 overflow-hidden rounded-lg border border-border/60">
        <div className="group flex min-h-8 items-center gap-3 px-3 py-1">
          <div className="w-[196px] shrink-0 min-w-0">
            <EndpointProtocolLabel wire={defaultWire} t={t} />
          </div>
          <div className="flex min-w-0 flex-1 items-center gap-2">
            <div className="min-w-0 flex-1">
              <EndpointAddress
                ariaLabel={t("Default endpoint address")}
                draft={editValue}
                editing={editing?.isDefault === true}
                onCancel={cancelEdit}
                onCommit={commitEdit}
                onDraftChange={setEditValue}
                onStartEdit={() => startEdit(true, defaultWire, baseUrlLabel)}
                value={baseUrlLabel}
              />
            </div>
            <DetectionBadge result={detectionByWire.get(defaultWire)} t={t} />
          </div>
          <div className="flex shrink-0 items-center gap-1.5">
            <Badge className="px-1.5 py-0" variant="secondary">{t("Default")}</Badge>
            <UrlModeButton
              mode={provider.urlMode ?? "base"}
              onToggle={() => setProviderUrlMode(index, provider.urlMode === "full" ? "base" : "full")}
              t={t}
            />
            <EndpointRowMenu
              defaultWire={defaultWire}
              isDefault
              onChangeDefaultProtocol={changeDefaultProtocol}
              onEdit={() => startEdit(true, defaultWire, baseUrlLabel)}
              onMakeDefault={() => undefined}
              onRemove={() => undefined}
              t={t}
            />
          </div>
        </div>

        {attachedWires.map((wire) => {
          const endpoint = endpoints[wire];
          if (!endpoint) {
            return null;
          }
          return (
            <div className="group flex min-h-8 items-center gap-3 px-3 py-1" key={wire}>
              <div className="w-[196px] shrink-0 min-w-0">
                <EndpointProtocolLabel wire={wire} t={t} />
              </div>
              <div className="flex min-w-0 flex-1 items-center gap-2">
                <div className="min-w-0 flex-1">
                  <EndpointAddress
                    ariaLabel={t("Endpoint address")}
                    draft={editValue}
                    editing={editing?.wire === wire && !editing.isDefault}
                    onCancel={cancelEdit}
                    onCommit={commitEdit}
                    onDraftChange={setEditValue}
                    onStartEdit={() => startEdit(false, wire, endpoint.api_base_url)}
                    value={endpoint.api_base_url}
                  />
                </div>
                <DetectionBadge result={detectionByWire.get(wire)} t={t} />
              </div>
              <div className="flex shrink-0 items-center gap-1.5">
                {endpoint.models?.length ? (
                  <span className="text-caption text-muted-foreground">{endpoint.models.length} {t("models")}</span>
                ) : null}
                <UrlModeButton
                  mode={endpoint.urlMode}
                  onToggle={() => updateEndpoint(wire, { urlMode: endpoint.urlMode === "full" ? "base" : "full" })}
                  t={t}
                />
                <EndpointRowMenu
                  defaultWire={defaultWire}
                  isDefault={false}
                  onChangeDefaultProtocol={changeDefaultProtocol}
                  onEdit={() => startEdit(false, wire, endpoint.api_base_url)}
                  onMakeDefault={() => setProviderDefaultEndpoint(index, wire)}
                  onRemove={() => removeEndpoint(wire)}
                  t={t}
                />
              </div>
            </div>
          );
        })}

        {pendingWire ? (
          <div className="flex min-h-8 items-center gap-3 px-3 py-1">
            <div className="w-[196px] shrink-0 min-w-0">
              <EndpointProtocolLabel wire={pendingWire} t={t} />
            </div>
            <div className="min-w-0 flex-1">
              <Input
                aria-label={t("New endpoint address")}
                autoFocus
                className="h-7 min-w-0 font-mono text-caption"
                onChange={(event) => setPendingBase(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.preventDefault();
                    commitPending();
                  } else if (event.key === "Escape") {
                    event.preventDefault();
                    setPendingWire("");
                    setPendingBase("");
                  }
                }}
                placeholder="https://api.example.com/v1"
                spellCheck={false}
                value={pendingBase}
              />
            </div>
            <div className="flex shrink-0 items-center gap-1">
              <Button
                aria-label={t("Save endpoint")}
                className="h-6 w-6 p-0"
                onClick={commitPending}
                size="iconSm"
                title={t("Save endpoint")}
                type="button"
                variant="ghost"
              >
                <Check className="h-3.5 w-3.5 text-emerald-500" />
              </Button>
              <Button
                aria-label={t("Cancel")}
                className="h-6 w-6 p-0"
                onClick={() => {
                  setPendingWire("");
                  setPendingBase("");
                }}
                size="iconSm"
                title={t("Cancel")}
                type="button"
                variant="ghost"
              >
                <X className="h-3.5 w-3.5" />
              </Button>
            </div>
          </div>
        ) : null}
      </div>

      <EndpointDetectionDialog
        onApply={applyDetection}
        onClose={() => setDetectionDialogOpen(false)}
        open={detectionDialogOpen}
        results={detections}
        t={t}
      />
    </section>
  );
}
