import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { createPortal } from "react-dom";
import { Check, CircleAlert, MoreHorizontal, Plus, RefreshCw, X, Zap } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Dialog, DialogBody, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { PopoverContent } from "@/components/ui/popover";
import { api } from "@/lib/api";
import { normalizeProviderEndpointBaseUrl } from "@/lib/url";
import { cn } from "@/lib/utils";
import type {
  GatewayChatProtocol,
  GatewayDecisionProtocol,
  GatewayProviderConfig,
  GatewayProviderEndpointDetectionResult,
  ProviderEndpointConfig,
  ProviderEndpointProtocol,
  ProviderUrlMode
} from "@/contracts/app";
import {
  FieldLabelHint,
  chatWireOrder,
  decisionWireOrder,
  probeProxyPayload,
  providerEndpointDescriptor,
  providerPresetCompatibleWithWire,
  providerProbeApiKey,
  providerProtocolPathSuffix,
  providerProtocolShortLabel,
  toProviderProtocol,
  useAppText
} from "../../shared/index";

type EndpointMap = Partial<Record<ProviderEndpointProtocol, ProviderEndpointConfig>>;
type EndpointTab = "chat" | "decision";
type Translate = (value: string) => string;

const wireLabel = (wire: ProviderEndpointProtocol | string, t: Translate) =>
  t(providerProtocolShortLabel(wire));

const wireTitle = (wire: ProviderEndpointProtocol | string, t: Translate) => {
  const suffix = providerProtocolPathSuffix(wire);
  return suffix ? `${wireLabel(wire, t)} (${suffix})` : wireLabel(wire, t);
};

function EndpointProtocolLabel({ wire, t }: { wire: ProviderEndpointProtocol | string; t: Translate }) {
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

function effectiveUrlMode(provider: GatewayProviderConfig, wire: ProviderEndpointProtocol, isDefault = false): ProviderUrlMode {
  if (wire === "gemini_generate_content") {
    return "base";
  }
  return (isDefault ? provider.urlMode : provider.endpoints?.[wire]?.urlMode) === "full" ? "full" : "base";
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
      const panelWidth = 224;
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

  return { open, panelRef, position, setOpen, triggerRef };
}

const menuItemClassName =
  "flex w-full items-center justify-between gap-2 rounded-sm px-2 py-1.5 text-left text-caption text-foreground outline-none transition-colors hover:bg-muted focus-visible:bg-muted";

function AddEndpointMenu({
  availableWires,
  label,
  onSelect,
  t
}: {
  availableWires: ProviderEndpointProtocol[];
  label: string;
  onSelect: (wire: ProviderEndpointProtocol) => void;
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
        {label}
      </Button>
      {open ? createPortal(
        <PopoverContent
          aria-label={label}
          className="fixed z-50 w-56 p-1"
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
  configuredDefaultWires,
  defaultWire,
  isDefault,
  kind,
  onEdit,
  onMakeDefault,
  onChangeDefaultProtocol,
  onOpenModels,
  onRemove,
  onDetect,
  t
}: {
  configuredDefaultWires: GatewayChatProtocol[];
  defaultWire: GatewayChatProtocol | null;
  isDefault: boolean;
  kind: "chat" | "decision";
  onEdit: () => void;
  onMakeDefault: () => void;
  onChangeDefaultProtocol: (wire: GatewayChatProtocol) => void;
  onOpenModels: () => void;
  onRemove: () => void;
  onDetect: () => void;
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
          className="fixed z-50 w-56 p-1"
          ref={panelRef}
          role="menu"
          style={{ left: position.left, top: position.top }}
        >
          <button className={menuItemClassName} onClick={() => run(onEdit)} role="menuitem" type="button">
            {t("Edit endpoint address")}
          </button>
          {!isDefault ? (
            <button className={menuItemClassName} onClick={() => run(onOpenModels)} role="menuitem" type="button">
              {t("Model scope")}
            </button>
          ) : null}
          {kind === "decision" ? (
            <button className={menuItemClassName} onClick={() => run(onDetect)} role="menuitem" type="button">
              {t("Detect decision endpoints")}
            </button>
          ) : null}
          {isDefault && defaultWire ? (
            <>
              <div className="px-2 pb-1 pt-2 text-caption text-muted-foreground">{t("Default protocol")}</div>
              {configuredDefaultWires.map((wire) => (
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
          ) : null}
          {!isDefault && kind === "chat" ? (
            <button className={menuItemClassName} onClick={() => run(onMakeDefault)} role="menuitem" type="button">
              {t("Set as default")}
            </button>
          ) : null}
          {!isDefault ? (
            <button
              className={cn(menuItemClassName, "text-destructive hover:bg-destructive/10 hover:text-destructive")}
              onClick={() => run(onRemove)}
              role="menuitem"
              type="button"
            >
              {t("Remove endpoint")}
            </button>
          ) : null}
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
  readOnly = false,
  value
}: {
  ariaLabel: string;
  draft: string;
  editing: boolean;
  onCancel: () => void;
  onCommit: () => void;
  onDraftChange: (value: string) => void;
  onStartEdit: () => void;
  readOnly?: boolean;
  value: string;
}) {
  const t = useAppText();
  if (!editing || readOnly) {
    return (
      <button
        aria-label={ariaLabel}
        className="block w-full truncate rounded-sm text-left font-mono text-body text-foreground/90 outline-none transition-colors hover:text-foreground focus-visible:bg-muted/60 disabled:cursor-default disabled:hover:text-foreground/90"
        disabled={readOnly}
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

function ModelScopeDialog({
  initialModels,
  modelWires,
  onClose,
  onSave,
  open,
  providerModels,
  requireSelection,
  title,
  t,
  wire
}: {
  initialModels?: string[];
  modelWires?: GatewayProviderConfig["modelWires"];
  onClose: () => void;
  onSave: (models: string[] | undefined) => void;
  open: boolean;
  providerModels: string[];
  requireSelection: boolean;
  title: string;
  t: Translate;
  wire: ProviderEndpointProtocol;
}) {
  const initiallyAll = initialModels === undefined;
  const [selected, setSelected] = useState<string[]>(initialModels ?? []);
  const [allModels, setAllModels] = useState(initiallyAll);
  const [confirmAll, setConfirmAll] = useState(false);

  useEffect(() => {
    if (open) {
      setSelected(initialModels ?? []);
      setAllModels(initiallyAll);
      setConfirmAll(false);
    }
  }, [open, initialModels, initiallyAll]);

  const canSave = allModels || selected.length > 0 || !requireSelection;
  const conflictCount = allModels ? 0 : Object.entries(modelWires ?? {}).filter(
    ([model, boundWire]) => boundWire === wire && !selected.includes(model)
  ).length;
  return (
    <Dialog onOpenChange={(nextOpen) => !nextOpen && onClose()} open={open}>
      <DialogContent className="max-w-[520px]">
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          <Button aria-label={t("Close dialog")} onClick={onClose} size="iconSm" title={t("Close")} type="button" variant="ghost">
            <X className="h-4 w-4" />
          </Button>
        </DialogHeader>
        <DialogBody className="space-y-3">
          <div className="text-caption text-muted-foreground">{t("Endpoint model scope hint")}</div>
          {confirmAll ? (
            <div className="rounded-md border border-amber-500/30 bg-amber-500/10 p-3 text-caption text-amber-700 dark:text-amber-300">
              <div className="flex items-start gap-2">
                <CircleAlert className="mt-0.5 h-3.5 w-3.5 shrink-0" />
                <span>{t("Confirm decision endpoint all models")}</span>
              </div>
            </div>
          ) : null}
          <label className="flex items-center gap-2 rounded-md border border-border px-3 py-2 text-body">
            <Checkbox
              checked={allModels}
              onCheckedChange={(checked) => {
                const next = checked === true;
                if (next && requireSelection) {
                  setConfirmAll(true);
                } else {
                  setAllModels(next);
                  setConfirmAll(false);
                }
              }}
            />
            <span>{t("All models")}</span>
          </label>
          <div className="max-h-64 space-y-1 overflow-auto rounded-md border border-border/60 p-2">
            {providerModels.map((model) => (
              <label className="flex items-center gap-2 rounded-sm px-2 py-1.5 text-body hover:bg-muted/60" key={model}>
                <Checkbox
                  checked={allModels || selected.includes(model)}
                  disabled={allModels}
                  onCheckedChange={(checked) => {
                    setConfirmAll(false);
                    setSelected((current) => checked === true
                      ? Array.from(new Set([...current, model]))
                      : current.filter((item) => item !== model));
                  }}
                />
                <span className="min-w-0 flex-1 truncate font-mono">{model}</span>
              </label>
            ))}
            {providerModels.length === 0 ? (
              <div className="px-2 py-4 text-center text-caption text-muted-foreground">{t("No models configured")}</div>
            ) : null}
          </div>
          {!allModels && conflictCount > 0 ? (
            <div className="rounded-md border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-caption text-amber-700 dark:text-amber-300">
              {t("Endpoint model scope conflicts with bindings").replace("{count}", String(conflictCount))}
            </div>
          ) : null}
        </DialogBody>
        <DialogFooter>
          <Button onClick={onClose} type="button" variant="outline">{t("Cancel")}</Button>
          {confirmAll ? (
            <>
              <Button onClick={() => setConfirmAll(false)} type="button" variant="outline">{t("Cancel")}</Button>
              <Button onClick={() => onSave(undefined)} type="button">{t("Confirm all models")}</Button>
            </>
          ) : (
            <Button disabled={!canSave} onClick={() => onSave(allModels ? undefined : selected)} type="button">
              {t("Save")}
            </Button>
          )}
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
  setProviderEndpointModels,
  setProviderUrlMode
}: {
  index: number;
  notify: (message: string) => void;
  onSpeedTest: () => void;
  provider: GatewayProviderConfig;
  setProviderBaseUrl: (providerIndex: number, baseUrl: string) => void;
  setProviderDefaultEndpoint: (providerIndex: number, wire: GatewayChatProtocol) => void;
  setProviderEndpoints: (providerIndex: number, endpoints: GatewayProviderConfig["endpoints"]) => void;
  setProviderEndpointModels: (
    providerIndex: number,
    wire: ProviderEndpointProtocol,
    models: string[] | undefined
  ) => void;
  setProviderUrlMode: (providerIndex: number, urlMode: ProviderUrlMode) => void;
}) {
  const t = useAppText();
  const endpoints = endpointMap(provider);
  const defaultWire = toProviderProtocol(provider.type);
  const legacyReadOnly = !defaultWire;
  const attachedChatWires = chatWireOrder.filter((wire) => wire !== defaultWire && Boolean(endpoints[wire]));
  const configuredDecisionWires = decisionWireOrder.filter((wire) => Boolean(endpoints[wire]));
  const configuredDefaultWires = defaultWire
    ? chatWireOrder.filter((wire) => wire === defaultWire || Boolean(endpoints[wire]))
    : [];
  const [endpointTab, setEndpointTab] = useState<EndpointTab>("chat");
  const endpointTabRef = useRef<EndpointTab>("chat");
  const [pendingWire, setPendingWire] = useState<ProviderEndpointProtocol | "">("");
  const [pendingBase, setPendingBase] = useState("");
  const [editing, setEditing] = useState<{ isDefault: boolean; wire: ProviderEndpointProtocol | string } | null>(null);
  const [editValue, setEditValue] = useState("");
  const [detecting, setDetecting] = useState(false);
  const [detections, setDetections] = useState<GatewayProviderEndpointDetectionResult[]>([]);
  const [detectionDialogOpen, setDetectionDialogOpen] = useState(false);
  const detectionRequestRef = useRef(0);
  const [defaultTarget, setDefaultTarget] = useState<{ wire: GatewayChatProtocol; models?: string[] }>();
  const [modelScopeTarget, setModelScopeTarget] = useState<{
    wire: ProviderEndpointProtocol;
    models?: string[];
    requireSelection: boolean;
    onSave: (models: string[] | undefined) => void;
  }>();

  const baseUrlLabel = useMemo(() => provider.api_base_url || "", [provider.api_base_url]);
  const detectionByWire = useMemo(
    () => new Map(detections.map((result) => [result.wire, result])),
    [detections]
  );
  const visibleDetections = detections.filter((result) =>
    providerEndpointDescriptor(result.wire).kind === endpointTab
  );
  const configSignature = JSON.stringify({
    type: provider.type,
    baseUrl: provider.api_base_url,
    urlMode: provider.urlMode,
    endpoints: provider.endpoints
  });
  const previousConfigSignatureRef = useRef(configSignature);

  useEffect(() => {
    if (previousConfigSignatureRef.current !== configSignature) {
      previousConfigSignatureRef.current = configSignature;
      detectionRequestRef.current += 1;
      setDetections([]);
      setDetecting(false);
      setDetectionDialogOpen(false);
    }
  }, [configSignature]);

  const availableWires = endpointTab === "chat"
    ? chatWireOrder.filter((wire) => wire !== defaultWire && !endpoints[wire])
    : decisionWireOrder.filter((wire) => !endpoints[wire]);

  function invalidateDetections() {
    detectionRequestRef.current += 1;
    setDetecting(false);
    setDetectionDialogOpen(false);
  }

  function clearWireDetection(wire: ProviderEndpointProtocol) {
    setDetections((current) => current.filter((result) => result.wire !== wire));
  }

  function updateEndpoint(wire: ProviderEndpointProtocol, patch: Partial<ProviderEndpointConfig>) {
    const current = endpoints[wire];
    if (!current) {
      return;
    }
    invalidateDetections();
    clearWireDetection(wire);
    const urlMode = patch.urlMode ?? current.urlMode;
    const apiBaseUrl = patch.api_base_url !== undefined
      ? normalizeProviderEndpointBaseUrl(patch.api_base_url, wire, urlMode)
      : current.api_base_url;
    setProviderEndpoints(index, {
      ...endpoints,
      [wire]: {
        ...current,
        ...patch,
        api_base_url: apiBaseUrl,
        urlMode: wire === "gemini_generate_content" ? "base" : urlMode
      }
    });
  }

  function removeEndpoint(wire: ProviderEndpointProtocol) {
    invalidateDetections();
    clearWireDetection(wire);
    const next = { ...endpoints };
    delete next[wire];
    setProviderEndpoints(index, Object.keys(next).length > 0 ? next : undefined);
  }

  function wirePresetCompatible(wire: ProviderEndpointProtocol): boolean {
    return providerPresetCompatibleWithWire(
      provider,
      providerEndpointDescriptor(wire).kind === "decision" ? "openai_chat_completions" : wire as GatewayChatProtocol
    );
  }

  function startAdd(wire: ProviderEndpointProtocol) {
    if (!wirePresetCompatible(wire)) {
      notify(t("The selected client fingerprint preset is not compatible with this API format."));
      return;
    }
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
    const descriptor = providerEndpointDescriptor(pendingWire);
    const endpoint: ProviderEndpointConfig = {
      api_base_url: normalizeProviderEndpointBaseUrl(base, pendingWire, "base"),
      urlMode: "base"
    };
    const commit = (models: string[] | undefined) => {
      invalidateDetections();
      setProviderEndpoints(index, {
        ...endpoints,
        [pendingWire]: {
          ...endpoint,
          ...(models ? { models } : {})
        }
      });
      setPendingWire("");
      setPendingBase("");
      setModelScopeTarget(undefined);
    };
    if (descriptor.kind === "decision") {
      setModelScopeTarget({
        wire: pendingWire,
        models: [],
        requireSelection: true,
        onSave: commit
      });
    } else {
      commit(undefined);
    }
  }

  function startEdit(isDefault: boolean, wire: ProviderEndpointProtocol | string, value: string) {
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
    if (editing.isDefault && defaultWire) {
      if (value !== provider.api_base_url) {
        invalidateDetections();
        clearWireDetection(defaultWire);
        setProviderBaseUrl(index, value);
      }
    } else {
      const wire = editing.wire as ProviderEndpointProtocol;
      const current = endpoints[wire];
      if (current && value !== current.api_base_url) {
        updateEndpoint(wire, { api_base_url: value });
      }
    }
    cancelEdit();
  }

  function requestDefault(wire: GatewayChatProtocol) {
    if (!defaultWire || wire === defaultWire || !endpoints[wire]) {
      return;
    }
    if (!wirePresetCompatible(wire)) {
      notify(t("The selected client fingerprint preset is not compatible with this API format."));
      return;
    }
    const models = endpoints[wire]?.models;
    if (models) {
      setDefaultTarget({ wire, models });
    } else {
      confirmDefault(wire);
    }
  }

  function confirmDefault(wire: GatewayChatProtocol) {
    invalidateDetections();
    setDetections([]);
    setDefaultTarget(undefined);
    setProviderDefaultEndpoint(index, wire);
  }

  function changeTab(next: EndpointTab) {
    if (next === endpointTab) {
      return;
    }
    endpointTabRef.current = next;
    setEndpointTab(next);
    detectionRequestRef.current += 1;
    setDetecting(false);
    setDetectionDialogOpen(false);
    setPendingWire("");
    setPendingBase("");
    cancelEdit();
  }

  function tabKeyDown(event: ReactKeyboardEvent<HTMLButtonElement>, tab: EndpointTab) {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") {
      return;
    }
    event.preventDefault();
    const next = tab === "chat" ? "decision" : "chat";
    changeTab(next);
    document.getElementById(`provider-endpoint-tab-${next}`)?.focus();
  }

  async function detect(singleDecisionWire?: GatewayDecisionProtocol) {
    const tabSnapshot = endpointTab;
    const apiKey = providerProbeApiKey(provider);
    if (!apiKey) {
      notify(t("Add at least one API key before detecting protocols."));
      return;
    }
    if (tabSnapshot === "chat" && provider.models.length === 0) {
      notify(t("Add at least one model before detecting protocols."));
      return;
    }
    if (tabSnapshot === "decision") {
      const wires = singleDecisionWire ? [singleDecisionWire] : configuredDecisionWires;
      if (wires.length === 0) {
        return;
      }
      if (wires.some((wire) => !(endpoints[wire]?.models?.[0] || provider.models[0]))) {
        notify(t("No probe model available for decision endpoint."));
        return;
      }
    }

    const requestId = ++detectionRequestRef.current;
    setDetecting(true);
    setDetectionDialogOpen(false);
    try {
      const report = tabSnapshot === "chat"
        ? await api.detectProviderEndpoints({
            apiKey,
            baseUrl: baseUrlLabel,
            clientFingerprint: provider.clientFingerprint,
            headers: provider.headers,
            kind: "chat",
            models: provider.models,
            proxy: probeProxyPayload(provider.proxy),
            urlMode: defaultWire ? effectiveUrlMode(provider, defaultWire, true) : "base"
          })
        : await api.detectProviderEndpoints({
            apiKey,
            clientFingerprint: provider.clientFingerprint,
            endpoints: (singleDecisionWire ? [singleDecisionWire] : configuredDecisionWires).map((wire) => {
              const endpoint = endpoints[wire]!;
              return {
                wire,
                baseUrl: endpoint.api_base_url,
                urlMode: effectiveUrlMode(provider, wire),
                models: endpoint.models ?? provider.models
              };
            }),
            headers: provider.headers,
            kind: "decision",
            models: provider.models,
            proxy: probeProxyPayload(provider.proxy)
          });
      if (requestId !== detectionRequestRef.current || endpointTabRef.current !== tabSnapshot) {
        return;
      }
      setDetections((current) => [
        ...current.filter((existing) => !report.results.some((result) => result.wire === existing.wire)),
        ...report.results
      ]);
      setDetectionDialogOpen(true);
    } catch (error) {
      if (requestId === detectionRequestRef.current && endpointTabRef.current === tabSnapshot) {
        notify(error instanceof Error ? error.message : String(error));
      }
    } finally {
      if (requestId === detectionRequestRef.current && endpointTabRef.current === tabSnapshot) {
        setDetecting(false);
      }
    }
  }

  function applyDetection(result: GatewayProviderEndpointDetectionResult) {
    if (!result.ok) {
      return;
    }
    const descriptor = providerEndpointDescriptor(result.wire);
    const resultMode = result.wire === "gemini_generate_content" ? "base" : result.urlMode === "full" ? "full" : "base";
    if (result.wire === defaultWire) {
      if (effectiveUrlMode(provider, result.wire, true) !== resultMode) {
        notify(t("Detection result URL mode does not match the endpoint."));
        return;
      }
      invalidateDetections();
      clearWireDetection(result.wire);
      setProviderBaseUrl(index, result.baseUrl);
    } else {
      const existing = endpoints[result.wire];
      if (descriptor.kind === "decision" && !existing) {
        notify(t("Decision detection only updates configured endpoints."));
        return;
      }
      if (existing && effectiveUrlMode(provider, result.wire) !== resultMode) {
        notify(t("Detection result URL mode does not match the endpoint."));
        return;
      }
      invalidateDetections();
      clearWireDetection(result.wire);
      setProviderEndpoints(index, {
        ...endpoints,
        [result.wire]: {
          ...(existing ?? { api_base_url: "", urlMode: "base" }),
          api_base_url: normalizeProviderEndpointBaseUrl(result.baseUrl, result.wire, resultMode),
          urlMode: resultMode
        }
      });
    }
    setDetectionDialogOpen(false);
    notify(t("Endpoint applied and saved."));
  }

  function openModelScope(wire: ProviderEndpointProtocol) {
    const endpoint = endpoints[wire];
    if (!endpoint) {
      return;
    }
    setModelScopeTarget({
      wire,
      models: endpoint.models,
      requireSelection: providerEndpointDescriptor(wire).kind === "decision",
      onSave: (models) => {
        invalidateDetections();
        clearWireDetection(wire);
        setProviderEndpointModels(index, wire, models);
        setModelScopeTarget(undefined);
      }
    });
  }

  const decisionCount = configuredDecisionWires.length;
  const tabButtonClass = (active: boolean) => cn(
    "relative z-[1] inline-flex h-5 items-center whitespace-nowrap rounded-[5px] px-2.5 text-caption leading-none outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring/30",
    active
      ? "bg-background text-foreground shadow-[0_1px_2px_rgba(0,0,0,0.12),0_0_0_0.5px_rgba(0,0,0,0.06)]"
      : "text-muted-foreground hover:text-foreground"
  );

  return (
    <section className="space-y-2">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex min-w-0 flex-wrap items-center gap-1">
          <div className="text-body font-medium text-foreground">{t("Model endpoints")}</div>
          <FieldLabelHint>{t("Endpoint help")}</FieldLabelHint>
          <div aria-label={t("Model endpoints")} className="ml-2 inline-flex items-center rounded-[7px] bg-muted p-0.5" role="tablist">
            {(["chat", "decision"] as const).map((tab) => {
              const active = endpointTab === tab;
              return (
                <button
                  aria-controls={`provider-endpoint-panel-${tab}`}
                  aria-selected={active}
                  className={tabButtonClass(active)}
                  id={`provider-endpoint-tab-${tab}`}
                  key={tab}
                  onClick={() => changeTab(tab)}
                  onKeyDown={(event) => tabKeyDown(event, tab)}
                  role="tab"
                  type="button"
                >
                  {tab === "chat" ? t("Chat") : t("Decision")}
                </button>
              );
            })}
          </div>
        </div>
        <div className="flex shrink-0 flex-wrap items-center gap-2">
          <AddEndpointMenu
            availableWires={availableWires}
            label={endpointTab === "chat" ? t("Add chat endpoint") : t("Add decision endpoint")}
            onSelect={startAdd}
            t={t}
          />
          <Button
            className="h-7 gap-1 px-2 text-body"
            disabled={detecting || (endpointTab === "decision" && decisionCount === 0)}
            onClick={() => void detect()}
            size="sm"
            type="button"
            variant="outline"
          >
            <RefreshCw className={detecting ? "h-3.5 w-3.5 animate-spin" : "h-3.5 w-3.5"} />
            {detecting ? t("Detecting") : endpointTab === "chat" ? t("Detect chat protocols") : t("Detect decision endpoints")}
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

      {legacyReadOnly ? (
        <div className="rounded-md border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-caption text-amber-700 dark:text-amber-300">
          {t("Legacy Gemini provider type is read-only")}
        </div>
      ) : null}
      {endpointTab === "decision" ? (
        <div className="text-caption text-muted-foreground">{t("Decision endpoints do not participate in default routing or model wire binding.")}</div>
      ) : null}

      <div
        aria-labelledby={`provider-endpoint-tab-${endpointTab}`}
        className="divide-y divide-border/50 overflow-hidden rounded-lg border border-border/60"
        id={`provider-endpoint-panel-${endpointTab}`}
        role="tabpanel"
      >
        {endpointTab === "chat" ? (
          <>
            <div className="group flex min-h-8 items-center gap-3 px-3 py-1">
              <div className="w-[196px] shrink-0 min-w-0">
                <EndpointProtocolLabel wire={defaultWire ?? provider.type ?? "Unknown"} t={t} />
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
                    onStartEdit={() => defaultWire && startEdit(true, defaultWire, baseUrlLabel)}
                    readOnly={legacyReadOnly}
                    value={baseUrlLabel}
                  />
                </div>
                {defaultWire ? <DetectionBadge result={detectionByWire.get(defaultWire)} t={t} /> : null}
              </div>
              <div className="flex shrink-0 items-center gap-1.5">
                <Badge className="px-1.5 py-0" variant="secondary">{t("Default")}</Badge>
                {legacyReadOnly ? <Badge className="px-1.5 py-0" variant="warning">{t("Read-only")}</Badge> : null}
                {defaultWire && providerEndpointDescriptor(defaultWire).supportsFullUrl ? (
                  <UrlModeButton
                    mode={effectiveUrlMode(provider, defaultWire, true)}
                    onToggle={() => setProviderUrlMode(index, effectiveUrlMode(provider, defaultWire, true) === "full" ? "base" : "full")}
                    t={t}
                  />
                ) : null}
                {defaultWire && defaultWire === "gemini_generate_content" && provider.urlMode === "full" ? (
                  <span className="text-caption text-muted-foreground" title={t("Gemini full mode falls back to Base")}>{t("Base compatibility")}</span>
                ) : null}
                {defaultWire ? (
                  <EndpointRowMenu
                    configuredDefaultWires={configuredDefaultWires}
                    defaultWire={defaultWire}
                    isDefault
                    kind="chat"
                    onChangeDefaultProtocol={requestDefault}
                    onDetect={() => undefined}
                    onEdit={() => startEdit(true, defaultWire, baseUrlLabel)}
                    onMakeDefault={() => undefined}
                    onOpenModels={() => undefined}
                    onRemove={() => undefined}
                    t={t}
                  />
                ) : null}
              </div>
            </div>

            {attachedChatWires.map((wire) => {
              const endpoint = endpoints[wire];
              if (!endpoint) {
                return null;
              }
              const mode = effectiveUrlMode(provider, wire);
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
                    <button
                      className="shrink-0 rounded px-1 text-caption text-muted-foreground hover:text-foreground"
                      onClick={() => openModelScope(wire)}
                      type="button"
                    >
                      {endpoint.models ? `${endpoint.models.length} ${t("models")}` : t("All models")}
                    </button>
                    {providerEndpointDescriptor(wire).supportsFullUrl ? (
                      <UrlModeButton
                        mode={mode}
                        onToggle={() => updateEndpoint(wire, { urlMode: mode === "full" ? "base" : "full" })}
                        t={t}
                      />
                    ) : null}
                    {wire === "gemini_generate_content" && endpoint.urlMode === "full" ? (
                      <span className="text-caption text-muted-foreground" title={t("Gemini full mode falls back to Base")}>{t("Base compatibility")}</span>
                    ) : null}
                    <EndpointRowMenu
                      configuredDefaultWires={configuredDefaultWires}
                      defaultWire={defaultWire ?? null}
                      isDefault={false}
                      kind="chat"
                      onChangeDefaultProtocol={requestDefault}
                      onDetect={() => undefined}
                      onEdit={() => startEdit(false, wire, endpoint.api_base_url)}
                      onMakeDefault={() => requestDefault(wire)}
                      onOpenModels={() => openModelScope(wire)}
                      onRemove={() => removeEndpoint(wire)}
                      t={t}
                    />
                  </div>
                </div>
              );
            })}
            {attachedChatWires.length === 0 ? (
              <div className="px-3 py-2 text-caption text-muted-foreground">{t("No additional chat endpoints")}</div>
            ) : null}
          </>
        ) : (
          <>
            {configuredDecisionWires.map((wire) => {
              const endpoint = endpoints[wire];
              if (!endpoint) {
                return null;
              }
              const mode = effectiveUrlMode(provider, wire);
              return (
                <div className="group flex min-h-8 items-center gap-3 px-3 py-1" key={wire}>
                  <div className="flex w-[196px] shrink-0 min-w-0 items-center gap-1.5">
                    <EndpointProtocolLabel wire={wire} t={t} />
                    <Badge className="px-1.5 py-0" variant="secondary">{t("Decision")}</Badge>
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
                    <button
                      className="shrink-0 rounded px-1 text-caption text-muted-foreground hover:text-foreground"
                      onClick={() => openModelScope(wire)}
                      type="button"
                    >
                      {endpoint.models ? `${endpoint.models.length} ${t("models")}` : t("All models")}
                    </button>
                    <UrlModeButton
                      mode={mode}
                      onToggle={() => updateEndpoint(wire, { urlMode: mode === "full" ? "base" : "full" })}
                      t={t}
                    />
                    <EndpointRowMenu
                      configuredDefaultWires={[]}
                      defaultWire={null}
                      isDefault={false}
                      kind="decision"
                      onChangeDefaultProtocol={() => undefined}
                      onDetect={() => void detect(wire)}
                      onEdit={() => startEdit(false, wire, endpoint.api_base_url)}
                      onMakeDefault={() => undefined}
                      onOpenModels={() => openModelScope(wire)}
                      onRemove={() => removeEndpoint(wire)}
                      t={t}
                    />
                  </div>
                </div>
              );
            })}
            {configuredDecisionWires.length === 0 ? (
              <div className="px-3 py-4 text-center text-caption text-muted-foreground">{t("No decision endpoints configured")}</div>
            ) : null}
          </>
        )}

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
        results={visibleDetections}
        t={t}
      />

      {defaultTarget ? (
        <Dialog onOpenChange={(open) => !open && setDefaultTarget(undefined)} open>
          <DialogContent className="max-w-[480px]">
            <DialogHeader>
              <DialogTitle>{t("Set as default")}</DialogTitle>
            </DialogHeader>
            <DialogBody>
              <div className="rounded-md border border-amber-500/30 bg-amber-500/10 px-3 py-2.5 text-body text-amber-700 dark:text-amber-300">
                {t("Promoting endpoint drops model scope").replace("{count}", String(defaultTarget.models?.length ?? 0))}
              </div>
            </DialogBody>
            <DialogFooter>
              <Button onClick={() => setDefaultTarget(undefined)} type="button" variant="outline">{t("Cancel")}</Button>
              <Button onClick={() => confirmDefault(defaultTarget.wire)} type="button">{t("Confirm")}</Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      ) : null}

      {modelScopeTarget ? (
        <ModelScopeDialog
          initialModels={modelScopeTarget.models}
          modelWires={provider.modelWires}
          onClose={() => setModelScopeTarget(undefined)}
          onSave={modelScopeTarget.onSave}
          open
          providerModels={provider.models}
          requireSelection={modelScopeTarget.requireSelection}
          title={`${t("Model scope")} - ${wireLabel(modelScopeTarget.wire, t)}`}
          t={t}
          wire={modelScopeTarget.wire}
        />
      ) : null}
    </section>
  );
}
