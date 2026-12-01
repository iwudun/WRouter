import { useEffect, useMemo, useRef, useState } from "react";
import { CheckCircle2, LoaderCircle, Search, X } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Dialog, DialogBody, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import { useAppText } from "../../shared/index";

// 20261201:模型列表标题行的「获取模型」弹窗 —— 从添加模型表单里拆出来。
// 打开即拉上游模型列表,搜索/多选后一次批量入库;元数据用默认值,用户
// 后续在「编辑模型」里补充。

export function ProviderModelsFetchDialog({
  existingModels,
  fetchModels,
  onAddModels,
  onClose,
  open
}: {
  /** 已存在的模型:面板里禁选并标「已添加」,不覆盖既有元数据。 */
  existingModels: string[];
  /** 拉取上游模型列表(失败 throw,message 直接展示)。 */
  fetchModels: () => Promise<string[]>;
  onAddModels: (names: string[]) => void;
  onClose: () => void;
  open: boolean;
}) {
  const t = useAppText();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [models, setModels] = useState<string[]>([]);
  const [search, setSearch] = useState("");
  const [selected, setSelected] = useState<string[]>([]);

  // 只在 open 上升沿初始化 + 拉取(页面轮询触发的重渲染不能重置勾选)。
  const prevOpenRef = useRef(false);
  useEffect(() => {
    if (open && !prevOpenRef.current) {
      setModels([]);
      setSearch("");
      setSelected([]);
      setError("");
      void load();
    }
    prevOpenRef.current = open;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  async function load() {
    setBusy(true);
    setError("");
    try {
      setModels(await fetchModels());
    } catch (loadError) {
      setError(loadError instanceof Error ? loadError.message : String(loadError));
    } finally {
      setBusy(false);
    }
  }

  const selectableModels = useMemo(
    () => models.filter((model) => !existingModels.includes(model)),
    [existingModels, models]
  );
  const filteredModels = useMemo(() => {
    const query = search.trim().toLowerCase();
    if (!query) {
      return models;
    }
    return models.filter((model) => model.toLowerCase().includes(query));
  }, [models, search]);

  function toggleModel(model: string) {
    setSelected((current) =>
      current.includes(model) ? current.filter((item) => item !== model) : [...current, model]
    );
  }

  function confirm() {
    if (selected.length === 0) {
      return;
    }
    onAddModels(selected);
  }

  return (
    <Dialog onOpenChange={(nextOpen) => { if (!nextOpen) onClose(); }} open={open}>
      <DialogContent className="max-w-[480px]">
        <DialogHeader>
          <DialogTitle>{t("Fetch models")}</DialogTitle>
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
        <DialogBody className="space-y-2">
          {busy && models.length === 0 ? (
            <div className="flex items-center gap-2 rounded-md border border-border bg-background px-3 py-2.5 text-body text-muted-foreground">
              <LoaderCircle aria-hidden="true" className="h-4 w-4 animate-spin" />
              {t("Fetching models…")}
            </div>
          ) : null}
          {error ? (
            <div className="space-y-2 rounded-md border border-destructive/30 bg-destructive/5 px-3 py-2.5">
              <div className="text-body text-destructive">{error}</div>
              <Button disabled={busy} onClick={() => void load()} size="sm" type="button" variant="outline">
                {t("Retry")}
              </Button>
            </div>
          ) : null}
          {!busy && !error && models.length === 0 ? (
            <div className="rounded-md border border-dashed border-border bg-muted/20 px-3 py-5 text-center text-body text-muted-foreground">
              {t("No models available")}
            </div>
          ) : null}
          {models.length > 0 ? (
            <div className="space-y-1.5">
              <div className="flex items-center gap-1.5">
                <div className="relative min-w-0 flex-1">
                  <Search
                    aria-hidden="true"
                    className="pointer-events-none absolute top-1/2 left-2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground"
                  />
                  <Input
                    className="h-8 pl-7.5"
                    onChange={(event) => setSearch(event.target.value)}
                    placeholder={t("Search models")}
                    spellCheck={false}
                    value={search}
                  />
                </div>
                <Button
                  disabled={selectableModels.length === 0}
                  onClick={() => setSelected(selectableModels)}
                  size="sm"
                  type="button"
                  variant="outline"
                >
                  {t("Select all")}
                </Button>
                <Button
                  disabled={selected.length === 0}
                  onClick={() => setSelected([])}
                  size="sm"
                  type="button"
                  variant="outline"
                >
                  {t("Clear")}
                </Button>
              </div>
              <div className="max-h-72 overflow-y-auto rounded-md border border-border bg-background">
                {filteredModels.map((model) => {
                  const added = existingModels.includes(model);
                  const checked = selected.includes(model);
                  return (
                    <label
                      className={cn(
                        "flex cursor-pointer items-center gap-2 px-2.5 py-1.5 text-body transition-colors",
                        added ? "cursor-default opacity-60" : "hover:bg-accent",
                        checked && !added && "bg-primary/5"
                      )}
                      key={model}
                    >
                      <Checkbox
                        checked={checked}
                        disabled={added}
                        onCheckedChange={() => toggleModel(model)}
                      />
                      <span className="min-w-0 flex-1 truncate font-mono text-body-lg" title={model}>{model}</span>
                      {added ? (
                        <Badge className="shrink-0 gap-0.5" variant="secondary">
                          <CheckCircle2 aria-hidden="true" className="h-3 w-3" />
                          {t("Added")}
                        </Badge>
                      ) : null}
                    </label>
                  );
                })}
                {filteredModels.length === 0 ? (
                  <div className="px-2.5 py-3 text-caption text-muted-foreground">{t("No matching models")}</div>
                ) : null}
              </div>
            </div>
          ) : null}
        </DialogBody>
        <DialogFooter>
          <Button onClick={onClose} type="button" variant="outline">
            {t("Cancel")}
          </Button>
          <Button disabled={selected.length === 0 || busy} onClick={confirm} type="button">
            {selected.length > 0 ? `${t("Add model")} (${selected.length})` : t("Add model")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
