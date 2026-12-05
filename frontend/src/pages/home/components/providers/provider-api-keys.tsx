import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type FocusEvent as ReactFocusEvent,
  type KeyboardEvent as ReactKeyboardEvent
} from "react";
import { createPortal } from "react-dom";
import { Reorder, useDragControls } from "motion/react";
import {
  Check,
  CircleAlert,
  Eye,
  EyeOff,
  GripVertical,
  RotateCcw,
  Trash2,
  X
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Dialog, DialogBody, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { PopoverContent } from "@/components/ui/popover";
import { api } from "@/lib/api";
import { cn } from "@/lib/utils";
import {
  Field,
  GatewayProviderConfig,
  ProviderCredentialAccountStat,
  ProviderCredentialConfig,
  Toggle,
  fillDefaultAccountLabels,
  formatCooldownRemaining,
  nextProviderAccountLabel,
  numberValue,
  providerCredentialAccounts,
  providerKeyMode,
  useAppText
} from "../../shared";

type Translate = (value: string) => string;

export type ProviderApiKeyFormValues = {
  api_key?: string;
  label?: string;
  weight?: number;
};

type ProviderApiKeysEditorProps = {
  accounts: ProviderCredentialConfig[];
  fixedMode: boolean;
  notify: (message: string) => void;
  onAccountsChange: (accounts: ProviderCredentialConfig[]) => void;
  onFixedKeyPick: (accountId: string) => void;
  statsByAccountId?: Map<string, ProviderCredentialAccountStat>;
  statsFetchedAt?: number;
  onClearCooldown?: (accountId: string) => Promise<void>;
};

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

  return { open, panelRef, position, setOpen, triggerRef };
}

const menuItemClassName =
  "flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-caption text-foreground outline-none transition-colors hover:bg-muted focus-visible:bg-muted";

function maskedApiKey(value: string | undefined, t: Translate) {
  const key = (value ?? "").trim();
  if (!key) {
    return t("Not set");
  }
  const suffix = key.length > 4 ? key.slice(-4) : "";
  return `${"•".repeat(key.length - suffix.length)}${suffix}`;
}

export function ProviderApiKeysEditor({
  accounts,
  fixedMode,
  notify,
  onAccountsChange,
  onFixedKeyPick,
  statsByAccountId = new Map(),
  statsFetchedAt = 0,
  onClearCooldown
}: ProviderApiKeysEditorProps) {
  const t = useAppText();
  const [clearingAccountId, setClearingAccountId] = useState<string>();
  const [deletingAccountId, setDeletingAccountId] = useState<string>();
  const [visualOrder, setVisualOrder] = useState<ProviderCredentialConfig[]>();
  const [draggingId, setDraggingId] = useState<string>();
  const list = visualOrder ?? accounts;

  useEffect(() => {
    const filled = fillDefaultAccountLabels(accounts, t("Key label"));
    if (filled.changed) {
      onAccountsChange(filled.accounts);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [accounts]);

  const [now, setNow] = useState(() => Date.now());
  const coolingCount = useMemo(
    () => accounts.filter((account) => {
      const stat = statsByAccountId.get(account.id ?? "");
      return Boolean(stat && stat.state === "cooling" && cooldownRemainingMs(stat, statsFetchedAt, now) > 0);
    }).length,
    [accounts, statsByAccountId, statsFetchedAt, now]
  );
  useEffect(() => {
    if (coolingCount === 0) {
      return;
    }
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [coolingCount]);

  useEffect(() => {
    setVisualOrder(undefined);
    setDraggingId(undefined);
    setDeletingAccountId(undefined);
  }, [accounts]);

  useEffect(() => {
    if (draggingId === undefined) {
      return;
    }
    const commit = () => {
      if (visualOrder) {
        const changed = visualOrder.map((account) => account.id ?? "").join("\u0000")
          !== accounts.map((account) => account.id ?? "").join("\u0000");
        if (changed) {
          onAccountsChange(visualOrder);
        }
      }
      setVisualOrder(undefined);
      setDraggingId(undefined);
    };
    window.addEventListener("pointerup", commit);
    window.addEventListener("pointercancel", commit);
    return () => {
      window.removeEventListener("pointerup", commit);
      window.removeEventListener("pointercancel", commit);
    };
  }, [draggingId, visualOrder, accounts, onAccountsChange]);

  function updateAccountRow(accountId: string, patch: Partial<ProviderCredentialConfig>) {
    onAccountsChange(accounts.map((account) => (account.id === accountId ? { ...account, ...patch } : account)));
  }

  function saveAccount(account: ProviderCredentialConfig, values: ProviderApiKeyFormValues) {
    const patch: Partial<ProviderCredentialConfig> = {};
    if ("label" in values && values.label !== account.label) {
      patch.label = values.label;
    }
    if (values.api_key && values.api_key !== account.api_key) {
      patch.api_key = values.api_key;
    }
    if ("weight" in values && !fixedMode && values.weight !== undefined && values.weight !== (account.weight ?? 1)) {
      patch.weight = values.weight;
    }
    if (Object.keys(patch).length > 0) {
      updateAccountRow(account.id ?? "", patch);
    }
  }

  function removeAccountRow(accountId: string) {
    onAccountsChange(accounts.filter((account) => account.id !== accountId));
  }

  function confirmRemoveAccount() {
    const account = accounts.find((item) => item.id === deletingAccountId);
    if (account) {
      removeAccountRow(account.id ?? "");
      notify(`${t("Removed")} ${account.label || account.id}`);
    }
    setDeletingAccountId(undefined);
  }

  function toggleAccountRow(accountId: string) {
    const account = accounts.find((item) => item.id === accountId);
    if (!account) {
      return;
    }
    const enabling = account.enabled === false;
    if (fixedMode && enabling) {
      onFixedKeyPick(accountId);
      return;
    }
    updateAccountRow(accountId, { enabled: enabling });
  }

  async function clearCooldown(accountId: string) {
    if (!onClearCooldown || clearingAccountId) {
      return;
    }
    setClearingAccountId(accountId);
    try {
      await onClearCooldown(accountId);
    } finally {
      setClearingAccountId(undefined);
    }
  }

  const deletingAccount = accounts.find((account) => account.id === deletingAccountId);

  return (
    <>
      {accounts.length === 0 ? (
        <div className="rounded-md border border-dashed border-border bg-muted/20 px-3 py-4 text-center text-body text-muted-foreground">
          {t("No API keys yet. Click Add API key to add one.")}
        </div>
      ) : (
        <Reorder.Group
          axis="y"
          as="div"
          className="divide-y divide-border/50 overflow-hidden rounded-md border border-border/60 bg-background/60"
          onReorder={setVisualOrder}
          values={list}
        >
          {list.map((account) => (
            <ProviderApiKeyRow
              account={account}
              accounts={accounts}
              clearing={clearingAccountId === account.id}
              dragging={draggingId === account.id}
              fixedMode={fixedMode}
              key={account.id ?? `index-${list.indexOf(account)}`}
              now={now}
              onClearCooldown={() => void clearCooldown(account.id ?? "")}
              onDragPointerDown={() => setDraggingId(account.id ?? "")}
              onRemove={() => setDeletingAccountId(account.id ?? "")}
              onSave={(values) => saveAccount(account, values)}
              onToggleEnabled={() => toggleAccountRow(account.id ?? "")}
              showClearCooldown={Boolean(onClearCooldown)}
              stat={statsByAccountId.get(account.id ?? "")}
              statsFetchedAt={statsFetchedAt}
            />
          ))}
        </Reorder.Group>
      )}

      {deletingAccount ? (
        <DeleteApiKeyDialog
          account={deletingAccount}
          onClose={() => setDeletingAccountId(undefined)}
          onConfirm={confirmRemoveAccount}
        />
      ) : null}
    </>
  );
}

type ProviderApiKeysProps = {
  index: number;
  notify: (message: string) => void;
  provider: GatewayProviderConfig;
  setProviderAccounts: (providerIndex: number, accounts: ProviderCredentialConfig[]) => void;
  setProviderFixedKey: (providerIndex: number, accountId: string) => void;
  statsByAccountId: Map<string, ProviderCredentialAccountStat>;
  statsFetchedAt: number;
  onStatsRefetch: () => void;
};

export function ProviderApiKeysSection({
  index,
  notify,
  provider,
  setProviderAccounts,
  setProviderFixedKey,
  statsByAccountId,
  statsFetchedAt,
  onStatsRefetch
}: ProviderApiKeysProps) {
  const t = useAppText();
  const accounts = useMemo(() => providerCredentialAccounts(provider), [provider]);
  const fixedMode = providerKeyMode(provider.credentialStrategy) === "fixed";
  return (
    <ProviderApiKeysEditor
      accounts={accounts}
      fixedMode={fixedMode}
      notify={notify}
      onAccountsChange={(next) => setProviderAccounts(index, next)}
      onFixedKeyPick={(accountId) => setProviderFixedKey(index, accountId)}
      statsByAccountId={statsByAccountId}
      statsFetchedAt={statsFetchedAt}
      onClearCooldown={async (accountId) => {
        const providerId = provider.id || provider.name;
        if (!providerId) {
          return;
        }
        await api.clearCredentialCooldown({ accountId, providerId });
        await onStatsRefetch();
        notify(t("Cooldown cleared"));
      }}
    />
  );
}

export function ApiKeyFormDialog({
  account,
  accounts,
  fixedMode,
  onClose,
  onSave
}: {
  account?: ProviderCredentialConfig;
  accounts: ProviderCredentialConfig[];
  fixedMode: boolean;
  onClose: () => void;
  onSave: (values: ProviderApiKeyFormValues) => void;
}) {
  const t = useAppText();
  const [label, setLabel] = useState(() => account?.label ?? nextProviderAccountLabel(accounts, t("Key label")));
  const [apiKey, setApiKey] = useState(account?.api_key ?? "");
  const [weight, setWeight] = useState(String(account?.weight ?? 1));
  const [revealed, setRevealed] = useState(false);
  const trimmedLabel = label.trim();
  const trimmedKey = apiKey.trim();
  const duplicate = Boolean(
    trimmedLabel && accounts.some((item) => item.id !== account?.id && (item.label ?? "").trim() === trimmedLabel)
  );
  const parsedWeight = numberValue(weight.trim() === "" ? "1" : weight);
  const weightValid = Number.isFinite(parsedWeight) && parsedWeight >= 0;
  const canSave = !duplicate && (Boolean(account) || Boolean(trimmedKey)) && (fixedMode || weightValid);

  function submit() {
    if (!canSave) {
      return;
    }
    onSave({
      api_key: trimmedKey || undefined,
      label: trimmedLabel || undefined,
      weight: fixedMode ? undefined : parsedWeight
    });
  }

  return (
    <Dialog onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-w-[520px]">
        <DialogHeader>
          <DialogTitle>{account ? t("Edit API key") : t("Add API key")}</DialogTitle>
          <Button aria-label={t("Close dialog")} onClick={onClose} size="iconSm" title={t("Close")} type="button" variant="ghost">
            <X className="h-4 w-4" />
          </Button>
        </DialogHeader>
        <DialogBody className="space-y-4">
          <Field label={t("Key name")} labelClassName="text-body font-medium text-foreground">
            <Input
              aria-label={t("Key name")}
              autoFocus
              onChange={(event) => setLabel(event.target.value)}
              placeholder={t("Key name")}
              spellCheck={false}
              value={label}
            />
            {duplicate ? <p className="text-caption text-destructive">{t("Key name already exists.")}</p> : null}
          </Field>
          <Field label={t("API key")} labelClassName="text-body font-medium text-foreground">
            <div className="relative">
              <Input
                aria-label={t("API key")}
                className="pr-9 font-mono"
                onChange={(event) => setApiKey(event.target.value)}
                placeholder={t("Set key")}
                spellCheck={false}
                type={revealed ? "text" : "password"}
                value={apiKey}
              />
              <button
                aria-label={revealed ? t("Hide") : t("Show")}
                className="absolute right-2 top-1/2 flex h-6 w-6 -translate-y-1/2 items-center justify-center rounded text-muted-foreground outline-none transition-colors hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/30"
                onClick={() => setRevealed((value) => !value)}
                title={revealed ? t("Hide") : t("Show")}
                type="button"
              >
                {revealed ? <EyeOff className="h-3.5 w-3.5" /> : <Eye className="h-3.5 w-3.5" />}
              </button>
            </div>
          </Field>
          {!fixedMode ? (
            <Field label={t("Weight")} labelClassName="text-body font-medium text-foreground">
              <Input
                aria-label={t("Weight")}
                className="w-28"
                inputMode="numeric"
                min={0}
                onChange={(event) => setWeight(event.target.value)}
                type="number"
                value={weight}
              />
              {!weightValid ? <p className="text-caption text-destructive">{t("Weight must be zero or greater.")}</p> : null}
            </Field>
          ) : null}
        </DialogBody>
        <DialogFooter>
          <Button onClick={onClose} type="button" variant="outline">{t("Cancel")}</Button>
          <Button disabled={!canSave} onClick={submit} type="button">{t("Save")}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function DeleteApiKeyDialog({
  account,
  onClose,
  onConfirm
}: {
  account: ProviderCredentialConfig;
  onClose: () => void;
  onConfirm: () => void;
}) {
  const t = useAppText();
  return (
    <Dialog onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-w-[520px]">
        <DialogHeader>
          <DialogTitle>{t("Delete API key")}</DialogTitle>
          <Button aria-label={t("Close dialog")} onClick={onClose} size="iconSm" title={t("Close")} type="button" variant="ghost">
            <X className="h-4 w-4" />
          </Button>
        </DialogHeader>
        <DialogBody>
          <div className="rounded-md border border-destructive/30 bg-destructive/5 px-3 py-2.5">
            <div className="flex items-start gap-2 text-body font-medium text-destructive">
              <CircleAlert className="mt-0.5 h-3.5 w-3.5 shrink-0" />
              <span>{t("Delete this API key from the provider?")}</span>
            </div>
            <div className="mt-2 space-y-1 text-caption text-muted-foreground">
              <div className="truncate">
                <span className="font-medium text-foreground">{t("Key name")}:</span> {account.label || account.id || t("Not set")}
              </div>
              <div>{t("This action is applied immediately to the draft config and will auto-save with other changes.")}</div>
            </div>
          </div>
        </DialogBody>
        <DialogFooter>
          <Button autoFocus onClick={onClose} type="button" variant="outline">{t("Cancel")}</Button>
          <Button onClick={onConfirm} type="button" variant="destructive">
            <Trash2 className="h-4 w-4" />
            {t("Delete")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function cooldownRemainingMs(stat: ProviderCredentialAccountStat, fetchedAt: number, now: number): number {
  return Math.max(0, stat.cooldownRemainingMs - Math.max(0, now - fetchedAt));
}

type InlineApiKeyField = "label" | "apiKey" | "weight";

type ProviderApiKeyRowProps = {
  account: ProviderCredentialConfig;
  accounts: ProviderCredentialConfig[];
  clearing: boolean;
  dragging: boolean;
  fixedMode: boolean;
  now: number;
  onClearCooldown: () => void;
  onDragPointerDown: () => void;
  onRemove: () => void;
  onSave: (values: ProviderApiKeyFormValues) => void;
  onToggleEnabled: () => void;
  showClearCooldown: boolean;
  stat?: ProviderCredentialAccountStat;
  statsFetchedAt: number;
};

function ProviderApiKeyRow({
  account,
  accounts,
  clearing,
  dragging,
  fixedMode,
  now,
  onClearCooldown,
  onDragPointerDown,
  onRemove,
  onSave,
  onToggleEnabled,
  showClearCooldown,
  stat,
  statsFetchedAt
}: ProviderApiKeyRowProps) {
  const t = useAppText();
  const dragControls = useDragControls();
  const [editing, setEditing] = useState<InlineApiKeyField>();
  const [labelDraft, setLabelDraft] = useState("");
  const [apiKeyDraft, setApiKeyDraft] = useState("");
  const [weightDraft, setWeightDraft] = useState("1");
  const [revealed, setRevealed] = useState(false);
  const accountId = account.id ?? "";
  const enabled = account.enabled !== false;
  const cooling = Boolean(stat && stat.state === "cooling");
  const remainingMs = stat && cooling ? cooldownRemainingMs(stat, statsFetchedAt, now) : 0;
  const state = !enabled ? "disabled" : cooling && remainingMs > 0 ? "cooling" : stat ? "ok" : "unknown";
  const badgeLabel = state === "disabled"
    ? t("Disabled")
    : state === "cooling"
      ? t("Cooling down")
      : state === "ok"
        ? t("Healthy")
        : t("Not checked");
  const badgeTitle = [
    stat?.cooldownReason,
    stat?.lastStatusCode ? `HTTP ${stat.lastStatusCode}` : undefined
  ].filter(Boolean).join(" · ");
  const trimmedLabel = labelDraft.trim();
  const duplicateLabel = Boolean(
    trimmedLabel && accounts.some((item) => item.id !== account.id && (item.label ?? "").trim() === trimmedLabel)
  );
  const parsedWeight = numberValue(weightDraft.trim() === "" ? "1" : weightDraft);
  const weightValid = Number.isFinite(parsedWeight) && parsedWeight >= 0;

  function startEdit(field: InlineApiKeyField) {
    setLabelDraft(account.label ?? "");
    setApiKeyDraft(account.api_key ?? "");
    setWeightDraft(String(account.weight ?? 1));
    setRevealed(false);
    setEditing(field);
  }

  function cancelEdit() {
    setEditing(undefined);
    setRevealed(false);
  }

  function commitEdit() {
    if (!editing) {
      return;
    }
    if (editing === "label") {
      if (duplicateLabel) {
        return;
      }
      onSave({ label: trimmedLabel || undefined });
    } else if (editing === "apiKey") {
      onSave({ api_key: apiKeyDraft.trim() || undefined });
    } else if (weightValid) {
      onSave({ weight: parsedWeight });
    } else {
      return;
    }
    cancelEdit();
  }

  function editKeyDown(event: ReactKeyboardEvent<HTMLElement>) {
    if (event.key === "Enter") {
      event.preventDefault();
      commitEdit();
    } else if (event.key === "Escape") {
      event.preventDefault();
      cancelEdit();
    }
  }

  function editBlur(event: ReactFocusEvent<HTMLDivElement>) {
    if (!event.currentTarget.contains(event.relatedTarget as Node | null)) {
      commitEdit();
    }
  }

  function editorActions(disabled = false) {
    return (
      <>
        <Button
          aria-label={t("Save")}
          className="h-5 w-5 shrink-0 p-0"
          disabled={disabled}
          onMouseDown={(event) => event.preventDefault()}
          onClick={commitEdit}
          size="iconSm"
          title={t("Save")}
          type="button"
          variant="ghost"
        >
          <Check className="h-3.5 w-3.5 text-emerald-500" />
        </Button>
        <Button
          aria-label={t("Cancel")}
          className="h-5 w-5 shrink-0 p-0"
          onMouseDown={(event) => event.preventDefault()}
          onClick={cancelEdit}
          size="iconSm"
          title={t("Cancel")}
          type="button"
          variant="ghost"
        >
          <X className="h-3.5 w-3.5" />
        </Button>
      </>
    );
  }

  return (
    <Reorder.Item
      as="div"
      value={account}
      className={cn(
        "group flex min-h-8 items-center gap-2 px-3 py-1",
        dragging && "relative z-10 rounded-md bg-background/95 shadow-lg shadow-black/10"
      )}
      dragControls={dragControls}
      dragListener={false}
    >
      <span
        aria-label={t("Drag to reorder")}
        className="flex h-6 w-4 shrink-0 cursor-grab touch-none items-center justify-center text-muted-foreground/50 outline-none transition-colors hover:text-foreground active:cursor-grabbing"
        onPointerDown={(event) => {
          event.preventDefault();
          onDragPointerDown();
          dragControls.start(event);
        }}
        role="button"
        tabIndex={0}
        title={t("Drag to reorder")}
      >
        <GripVertical className="h-3.5 w-3.5" />
      </span>
      <div className="w-[136px] shrink-0 min-w-0">
        {editing === "label" ? (
          <div className="flex min-w-0 items-center gap-1" onBlur={editBlur}>
            <Input
              aria-label={t("Key name")}
              autoFocus
              className={cn("h-6 min-w-0 flex-1 text-caption", duplicateLabel && "border-destructive focus-visible:ring-destructive/30")}
              onChange={(event) => setLabelDraft(event.target.value)}
              onFocus={(event) => event.currentTarget.select()}
              onKeyDown={editKeyDown}
              spellCheck={false}
              value={labelDraft}
            />
            {editorActions(duplicateLabel)}
          </div>
        ) : (
          <button
            aria-label={t("Key name")}
            className="block w-full truncate rounded-sm text-left text-body font-medium text-foreground outline-none transition-colors hover:bg-muted/60 focus-visible:bg-muted/60"
            onClick={() => startEdit("label")}
            title={account.label || accountId}
            type="button"
          >
            {account.label || accountId}
          </button>
        )}
      </div>
      <div className="flex min-w-0 flex-1 items-center gap-2">
        {editing === "apiKey" ? (
          <div className="flex min-w-0 flex-1 items-center gap-1" onBlur={editBlur}>
            <div className="relative min-w-0 flex-1">
              <Input
                aria-label={t("API key")}
                autoFocus
                className="h-6 min-w-0 pr-8 font-mono text-caption"
                onChange={(event) => setApiKeyDraft(event.target.value)}
                onFocus={(event) => event.currentTarget.select()}
                onKeyDown={editKeyDown}
                spellCheck={false}
                type={revealed ? "text" : "password"}
                value={apiKeyDraft}
              />
              <button
                aria-label={revealed ? t("Hide") : t("Show")}
                className="absolute right-1.5 top-1/2 flex h-5 w-5 -translate-y-1/2 items-center justify-center rounded text-muted-foreground outline-none transition-colors hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/30"
                onMouseDown={(event) => event.preventDefault()}
                onClick={() => setRevealed((value) => !value)}
                title={revealed ? t("Hide") : t("Show")}
                type="button"
              >
                {revealed ? <EyeOff className="h-3.5 w-3.5" /> : <Eye className="h-3.5 w-3.5" />}
              </button>
            </div>
            {editorActions()}
          </div>
        ) : (
          <button
            aria-label={t("Edit API key")}
            className="min-w-0 flex-1 truncate rounded-sm text-center font-mono text-body text-muted-foreground outline-none transition-colors hover:bg-muted/60 hover:text-foreground focus-visible:bg-muted/60"
            onClick={() => startEdit("apiKey")}
            title={t("Edit API key")}
            type="button"
          >
            {maskedApiKey(account.api_key, t)}
          </button>
        )}
        <Badge
          className="shrink-0 px-1.5 py-0"
          title={badgeTitle}
          variant={state === "ok" ? "success" : state === "cooling" ? "warning" : "outline"}
        >
          {state === "cooling" ? `${badgeLabel} ${formatCooldownRemaining(remainingMs)}` : badgeLabel}
        </Badge>
      </div>
      {fixedMode ? (
        enabled ? <Badge className="shrink-0 px-1.5 py-0" variant="secondary">{t("Current fixed")}</Badge> : null
      ) : (
        <div className="w-[104px] shrink-0">
          {editing === "weight" ? (
            <div className="flex items-center gap-1" onBlur={editBlur}>
              <Input
                aria-label={t("Weight")}
                autoFocus
                className={cn("h-6 min-w-0 flex-1 text-caption", !weightValid && "border-destructive focus-visible:ring-destructive/30")}
                inputMode="numeric"
                min={0}
                onChange={(event) => setWeightDraft(event.target.value)}
                onFocus={(event) => event.currentTarget.select()}
                onKeyDown={editKeyDown}
                type="number"
                value={weightDraft}
              />
              {editorActions(!weightValid)}
            </div>
          ) : (
            <button
              aria-label={t("Weight")}
              className="w-full rounded-sm px-1 text-left text-caption text-muted-foreground outline-none transition-colors hover:bg-muted/60 hover:text-foreground focus-visible:bg-muted/60"
              onClick={() => startEdit("weight")}
              title={t("Weight")}
              type="button"
            >
              {t("Weight")} {account.weight ?? 1}
            </button>
          )}
        </div>
      )}
      <Toggle checked={enabled} onChange={onToggleEnabled} size="xs" title={t("Key status")} />
      <ProviderApiKeyRowMenu
        clearing={clearing}
        onClearCooldown={onClearCooldown}
        onRemove={onRemove}
        showClearCooldown={showClearCooldown && state === "cooling"}
        t={t}
      />
    </Reorder.Item>
  );
}

function ProviderApiKeyRowMenu({
  clearing,
  onClearCooldown,
  onRemove,
  showClearCooldown,
  t
}: {
  clearing: boolean;
  onClearCooldown: () => void;
  onRemove: () => void;
  showClearCooldown: boolean;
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
        aria-label={t("API key actions")}
        className="h-6 w-6 shrink-0 p-0 text-muted-foreground opacity-60 transition-opacity hover:bg-destructive/10 hover:text-destructive group-hover:opacity-100 focus-visible:opacity-100"
        onClick={() => setOpen((value) => !value)}
        ref={triggerRef}
        size="iconSm"
        title={t("API key actions")}
        type="button"
        variant="ghost"
      >
        <Trash2 className="h-3.5 w-3.5" />
      </Button>
      {open ? createPortal(
        <PopoverContent
          aria-label={t("API key actions")}
          className="fixed z-50 w-48 p-1"
          ref={panelRef}
          role="menu"
          style={{ left: position.left, top: position.top }}
        >
          {showClearCooldown ? (
            <button
              aria-label={t("Clear cooldown")}
              className={menuItemClassName}
              disabled={clearing}
              onClick={() => run(onClearCooldown)}
              role="menuitem"
              type="button"
            >
              <RotateCcw className="h-3.5 w-3.5" />
              {t("Clear cooldown")}
            </button>
          ) : null}
          <button
            aria-label={t("Remove key")}
            className={cn(menuItemClassName, "text-destructive hover:bg-destructive/10 hover:text-destructive")}
            onClick={() => run(onRemove)}
            role="menuitem"
            type="button"
          >
            <Trash2 className="h-3.5 w-3.5" />
            {t("Remove key")}
          </button>
        </PopoverContent>,
        document.body
      ) : null}
    </>
  );
}
