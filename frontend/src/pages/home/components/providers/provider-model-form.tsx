import { useEffect, useMemo, useRef, useState } from "react";
import { ChevronDown, ChevronRight, ListPlus, LoaderCircle, Lock, Plus, Search, Trash2 } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Dialog, DialogBody, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import type { ProviderModelInputType, ProviderModelPrice } from "@/contracts/app";
import { cn } from "@/lib/utils";
import { Field, useAppText } from "../../shared/index";

// F4.3: 从 providers-list.tsx 拆出 —— 模型新增/编辑共用表单对话框。
// 2026-09-10: 按参考稿重排 —— 名称/上下文窗口/最大输出 Token 三个直填字段
// + 输入类型(文本恒选锁定,勾「图片」即视觉模型)/输出类型(暂只有文本)。
// 默认值对齐参考稿:上下文窗口 1000000、最大输出 128000。
// 20261017_01: 新增模式内置「获取模型」——按当前表单上下文拉上游模型
// 列表,面板内搜索/多选/批量添加;多选时表单元数据值作为批量默认值。

export type ModelFormFields = {
  contextWindow?: number;
  inputTypes: ProviderModelInputType[];
  maxOutputTokens?: number;
  /** 定价(20261126_01 §7.1):输入/输出留空 = 未定价(不落键);缓存留空
   *  = 回退输入价;分档阈值必须递增。非法条目由 canConfirm 拦截。 */
  price?: ProviderModelPrice;
};

// 分档行的表单草稿(全字符串,空串 = 未填)。
type PriceTierDraft = {
  aboveTokens: string;
  cacheRead: string;
  input: string;
  output: string;
  cacheWrite: string;
};

function emptyTierDraft(): PriceTierDraft {
  return { aboveTokens: "", input: "", output: "", cacheRead: "", cacheWrite: "" };
}

// 价格输入框解析:空串 = 未填(undefined);非负有限且 ≤1e6 = 合法;
// 其余 = 非法(标红禁保存)。与后端保存期校验同规则。
function parsePriceField(raw: string): number | undefined | "invalid" {
  const trimmed = raw.trim();
  if (trimmed === "") {
    return undefined;
  }
  const value = Number(trimmed);
  return Number.isFinite(value) && value >= 0 && value <= 1_000_000 ? value : "invalid";
}

// 币种切换换算(§7.1:按汇率换数值,保留 6 位小数去尾零;非法输入原样保留)。
function convertPriceText(raw: string, from: "CNY" | "USD", to: "CNY" | "USD", rate: number): string {
  const trimmed = raw.trim();
  if (trimmed === "" || from === to) {
    return raw;
  }
  const value = Number(trimmed);
  if (!Number.isFinite(value) || value < 0) {
    return raw;
  }
  const safeRate = Number.isFinite(rate) && rate > 0 ? rate : 7.2;
  const converted = from === "CNY" ? value / safeRate : value * safeRate;
  return String(Number(converted.toFixed(6)));
}

// Shared model form dialog: used for both adding a new model and editing the
// fields of an existing one (including renaming it — the name is the record
// key, so renaming migrates every per-model field). Duplicate names are
// rejected inline: existingModels must contain every currently registered
// model name (edit mode includes the model's own name).
export function ModelFormDialog({
  existingModels,
  fetchModels,
  initial,
  mode,
  onClose,
  onSave,
  onSaveMany,
  open,
  usdCnyRate
}: {
  existingModels: string[];
  /** 20261017_01:「获取模型」回调(宿主按草稿/已存供应商拼装并把失败
   *  翻译成 throw);缺省或编辑模式不显示入口。 */
  fetchModels?: () => Promise<string[]>;
  initial?: {
    contextWindow?: number;
    inputTypes?: ProviderModelInputType[];
    maxOutputTokens?: number;
    name: string;
    price?: ProviderModelPrice;
  };
  mode: "add" | "edit";
  onClose: () => void;
  onSave: (name: string, fields: ModelFormFields) => void;
  /** 批量添加(≥2 个选中):表单当前元数据值作为批量默认值。 */
  onSaveMany?: (names: string[], fields: ModelFormFields) => void;
  open: boolean;
  /** 全局汇率(币种切换换算用;非法回退 7.2,与后端同防线)。 */
  usdCnyRate?: number;
}) {
  const t = useAppText();
  const [name, setName] = useState("");
  const [contextWindow, setContextWindow] = useState("1000000");
  const [maxOutputTokens, setMaxOutputTokens] = useState("128000");
  const [inputTypes, setInputTypes] = useState<ProviderModelInputType[]>(["text"]);
  // 20261126_01 §7.1:定价区(币种默认人民币;缓存两项留空 = 回退输入价)。
  const [priceCurrency, setPriceCurrency] = useState<"CNY" | "USD">("CNY");
  const [priceInput, setPriceInput] = useState("");
  const [priceOutput, setPriceOutput] = useState("");
  const [priceCacheRead, setPriceCacheRead] = useState("");
  const [priceCacheWrite, setPriceCacheWrite] = useState("");
  const [priceTiers, setPriceTiers] = useState<PriceTierDraft[]>([]);
  const [priceTiersOpen, setPriceTiersOpen] = useState(false);
  const [fetchedModels, setFetchedModels] = useState<string[] | undefined>(undefined);
  const [fetchingModels, setFetchingModels] = useState(false);
  const [fetchError, setFetchError] = useState("");
  const [modelSearch, setModelSearch] = useState("");
  const [selectedFetched, setSelectedFetched] = useState<string[]>([]);

  // Initialize the form only on the open rising edge. `initial` is a fresh
  // object literal on every parent render, so depending on it here would reset
  // in-progress edits whenever the parent re-renders (e.g. gateway polling).
  const prevOpenRef = useRef(false);
  useEffect(() => {
    if (open && !prevOpenRef.current) {
      setName(mode === "edit" ? initial?.name ?? "" : "");
      setContextWindow(mode === "edit" ? String(initial?.contextWindow ?? "") : "1000000");
      setMaxOutputTokens(mode === "edit" ? String(initial?.maxOutputTokens ?? "") : "128000");
      setInputTypes(mode === "edit" ? initial?.inputTypes ?? ["text"] : ["text"]);
      const seededPrice = mode === "edit" ? initial?.price : undefined;
      setPriceCurrency(seededPrice?.currency === "USD" ? "USD" : "CNY");
      setPriceInput(seededPrice ? String(seededPrice.inputPerMillion) : "");
      setPriceOutput(seededPrice ? String(seededPrice.outputPerMillion) : "");
      setPriceCacheRead(seededPrice?.cacheReadPerMillion !== undefined ? String(seededPrice.cacheReadPerMillion) : "");
      setPriceCacheWrite(seededPrice?.cacheWritePerMillion !== undefined ? String(seededPrice.cacheWritePerMillion) : "");
      setPriceTiers((seededPrice?.tiers ?? []).map((tier) => ({
        aboveTokens: String(tier.aboveTokens),
        input: tier.inputPerMillion !== undefined ? String(tier.inputPerMillion) : "",
        output: tier.outputPerMillion !== undefined ? String(tier.outputPerMillion) : "",
        cacheRead: tier.cacheReadPerMillion !== undefined ? String(tier.cacheReadPerMillion) : "",
        cacheWrite: tier.cacheWritePerMillion !== undefined ? String(tier.cacheWritePerMillion) : ""
      })));
      setPriceTiersOpen((seededPrice?.tiers ?? []).length > 0);
      setFetchedModels(undefined);
      setFetchingModels(false);
      setFetchError("");
      setModelSearch("");
      setSelectedFetched([]);
    }
    prevOpenRef.current = open;
  }, [open]);

  const trimmedName = name.trim();
  const parsedContextWindow = Number.parseInt(contextWindow, 10);
  const parsedMaxOutputTokens = Number.parseInt(maxOutputTokens, 10);
  const isEdit = mode === "edit";
  // A name collides when it belongs to another model (in edit mode the model's
  // own current name is exempt).
  const duplicateName = Boolean(
    trimmedName &&
    existingModels.includes(trimmedName) &&
    (mode === "add" || trimmedName !== initial?.name)
  );
  // 20261126_01 §7.1:价格解析与校验(输入/输出必填非负;分档阈值递增
  // 不重复、至少覆盖一个单价;与后端保存期校验同规则,前端先行拦截)。
  const parsedPriceInput = parsePriceField(priceInput);
  const parsedPriceOutput = parsePriceField(priceOutput);
  const parsedPriceCacheRead = parsePriceField(priceCacheRead);
  const parsedPriceCacheWrite = parsePriceField(priceCacheWrite);
  const priceTiersParsed = priceTiers.map((tier) => ({
    aboveTokens: parsePriceField(tier.aboveTokens),
    input: parsePriceField(tier.input),
    output: parsePriceField(tier.output),
    cacheRead: parsePriceField(tier.cacheRead),
    cacheWrite: parsePriceField(tier.cacheWrite)
  }));
  let previousTierThreshold = 0;
  const priceTiersValid = priceTiersParsed.every((tier, index) => {
    const above = typeof tier.aboveTokens === "number" ? tier.aboveTokens : NaN;
    const thresholdOk = Number.isFinite(above) && above > 0 && above > previousTierThreshold;
    previousTierThreshold = Number.isFinite(above) ? above : previousTierThreshold;
    const coversAnyPrice = [tier.input, tier.output, tier.cacheRead, tier.cacheWrite]
      .some((value) => value !== undefined);
    const fieldsValid = [tier.input, tier.output, tier.cacheRead, tier.cacheWrite]
      .every((value) => value !== "invalid");
    const _unused = index;
    void _unused;
    return thresholdOk && coversAnyPrice && fieldsValid;
  });
  const priceComplete = parsedPriceInput !== undefined && parsedPriceOutput !== undefined;
  const priceFieldsValid =
    parsedPriceInput !== "invalid" &&
    parsedPriceOutput !== "invalid" &&
    parsedPriceCacheRead !== "invalid" &&
    parsedPriceCacheWrite !== "invalid";
  const priceValid = priceFieldsValid && priceTiersValid && (!priceComplete || (priceComplete && priceFieldsValid));
  const priceDirty = priceInput.trim() !== "" || priceOutput.trim() !== "" || priceTiers.some((tier) =>
    [tier.aboveTokens, tier.input, tier.output, tier.cacheRead, tier.cacheWrite].some((value) => value.trim() !== "")
  );
  const price: ProviderModelPrice | undefined =
    priceValid && priceComplete
      ? {
          currency: priceCurrency,
          inputPerMillion: parsedPriceInput as number,
          outputPerMillion: parsedPriceOutput as number,
          ...(parsedPriceCacheRead !== undefined ? { cacheReadPerMillion: parsedPriceCacheRead as number } : {}),
          ...(parsedPriceCacheWrite !== undefined ? { cacheWritePerMillion: parsedPriceCacheWrite as number } : {}),
          ...(priceTiersParsed.length > 0
            ? {
                tiers: priceTiersParsed
                  .filter((tier) => typeof tier.aboveTokens === "number")
                  .map((tier) => ({
                    aboveTokens: tier.aboveTokens as number,
                    ...(tier.input !== undefined ? { inputPerMillion: tier.input as number } : {}),
                    ...(tier.output !== undefined ? { outputPerMillion: tier.output as number } : {}),
                    ...(tier.cacheRead !== undefined ? { cacheReadPerMillion: tier.cacheRead as number } : {}),
                    ...(tier.cacheWrite !== undefined ? { cacheWritePerMillion: tier.cacheWrite as number } : {})
                  }))
              }
            : {})
        }
      : undefined;
  const fields: ModelFormFields = {
    contextWindow: Number.isFinite(parsedContextWindow) && parsedContextWindow > 0 ? parsedContextWindow : undefined,
    inputTypes,
    maxOutputTokens: Number.isFinite(parsedMaxOutputTokens) && parsedMaxOutputTokens > 0 ? parsedMaxOutputTokens : undefined,
    price
  };
  const priceInvalid = priceDirty && (!priceValid || !priceComplete);
  // 已存在的模型在面板里禁选(「已添加」),批量确认天然不重复、不覆盖。
  const selectableFetched = useMemo(
    () => (fetchedModels ?? []).filter((model) => !existingModels.includes(model)),
    [fetchedModels, existingModels]
  );
  const filteredFetched = useMemo(() => {
    const query = modelSearch.trim().toLowerCase();
    if (!query) {
      return fetchedModels ?? [];
    }
    return (fetchedModels ?? []).filter((model) => model.toLowerCase().includes(query));
  }, [fetchedModels, modelSearch]);
  // 面板模式按勾选集确认;手填模式维持既有单模型校验(名称 + 重名)。
  const panelMode = fetchedModels !== undefined;
  const canConfirm = !priceInvalid && (panelMode
    ? selectedFetched.length > 0 && (selectedFetched.length === 1 || Boolean(onSaveMany))
    : Boolean(trimmedName) && !duplicateName);

  function toggleInputType(type: ProviderModelInputType, checked: boolean) {
    setInputTypes((current) =>
      checked ? Array.from(new Set(["text", ...current, type])) as ProviderModelInputType[] : current.filter((item) => item !== type)
    );
  }

  // §7.1 切币种即换数值(避免「9 元」误存成「9 美元」的 7 倍错误);
  // 想换数量直接覆盖输入即可。
  function switchPriceCurrency(next: "CNY" | "USD") {
    if (next === priceCurrency) {
      return;
    }
    const rate = Number(usdCnyRate);
    const safeRate = Number.isFinite(rate) && rate > 0 ? rate : 7.2;
    setPriceCurrency(next);
    setPriceInput((current) => convertPriceText(current, priceCurrency, next, safeRate));
    setPriceOutput((current) => convertPriceText(current, priceCurrency, next, safeRate));
    setPriceCacheRead((current) => convertPriceText(current, priceCurrency, next, safeRate));
    setPriceCacheWrite((current) => convertPriceText(current, priceCurrency, next, safeRate));
    setPriceTiers((current) => current.map((tier) => ({
      aboveTokens: tier.aboveTokens,
      input: convertPriceText(tier.input, priceCurrency, next, safeRate),
      output: convertPriceText(tier.output, priceCurrency, next, safeRate),
      cacheRead: convertPriceText(tier.cacheRead, priceCurrency, next, safeRate),
      cacheWrite: convertPriceText(tier.cacheWrite, priceCurrency, next, safeRate)
    })));
  }

  function updateTier(index: number, field: keyof PriceTierDraft, value: string) {
    setPriceTiers((current) => current.map((tier, i) => (i === index ? { ...tier, [field]: value } : tier)));
  }

  function removeTier(index: number) {
    setPriceTiers((current) => current.filter((_, i) => i !== index));
  }

  async function handleFetchModels() {
    if (!fetchModels || fetchingModels) {
      return;
    }
    setFetchingModels(true);
    setFetchError("");
    try {
      const models = await fetchModels();
      setFetchedModels(models);
      setSelectedFetched([]);
      setModelSearch("");
    } catch (error) {
      setFetchError(error instanceof Error ? error.message : String(error));
    } finally {
      setFetchingModels(false);
    }
  }

  function confirmSelection() {
    if (panelMode) {
      if (selectedFetched.length === 1) {
        onSave(selectedFetched[0], fields);
      } else if (selectedFetched.length > 1 && onSaveMany) {
        onSaveMany(selectedFetched, fields);
      }
      return;
    }
    onSave(trimmedName, fields);
  }

  return (
    <Dialog onOpenChange={(nextOpen) => { if (!nextOpen) onClose(); }} open={open}>
      <DialogContent className="max-w-[480px]">
        <DialogHeader>
          <DialogTitle>{isEdit ? t("Edit model") : t("Add model")}</DialogTitle>
        </DialogHeader>
        <DialogBody className="space-y-3">
          <Field
            action={
              !isEdit && fetchModels ? (
                <Button
                  disabled={fetchingModels}
                  onClick={() => void handleFetchModels()}
                  size="sm"
                  type="button"
                  variant="ghost"
                >
                  {fetchingModels ? (
                    <LoaderCircle aria-hidden="true" className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <ListPlus aria-hidden="true" className="h-3.5 w-3.5" />
                  )}
                  {fetchingModels ? t("Fetching models…") : t("Fetch models")}
                </Button>
              ) : undefined
            }
            label={t("Model name")}
          >
            {panelMode ? (
              <div className="space-y-1">
                <div className="flex items-center gap-1.5">
                  <div className="relative min-w-0 flex-1">
                    <Search
                      aria-hidden="true"
                      className="pointer-events-none absolute top-1/2 left-2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground"
                    />
                    <Input
                      className="h-8 pl-7.5"
                      onChange={(event) => setModelSearch(event.target.value)}
                      placeholder={t("Search models")}
                      spellCheck={false}
                      value={modelSearch}
                    />
                  </div>
                  <Button
                    disabled={selectableFetched.length === 0}
                    onClick={() => setSelectedFetched(selectableFetched)}
                    size="sm"
                    type="button"
                    variant="outline"
                  >
                    {t("Select all")}
                  </Button>
                  <Button
                    disabled={selectedFetched.length === 0}
                    onClick={() => setSelectedFetched([])}
                    size="sm"
                    type="button"
                    variant="outline"
                  >
                    {t("Clear")}
                  </Button>
                  <Button
                    onClick={() => { setFetchedModels(undefined); setFetchError(""); }}
                    size="sm"
                    type="button"
                    variant="ghost"
                  >
                    {t("Back")}
                  </Button>
                </div>
                <div className="max-h-64 overflow-y-auto rounded-md border border-border bg-background">
                  {filteredFetched.map((model) => {
                    const added = existingModels.includes(model);
                    const selected = selectedFetched.includes(model);
                    return (
                      <label
                        className={cn(
                          "flex cursor-pointer items-center gap-2 px-2.5 py-1.5 text-body transition-colors",
                          added ? "opacity-60" : "hover:bg-accent",
                          selected && !added && "bg-primary/5"
                        )}
                        key={model}
                      >
                        <Checkbox
                          checked={selected}
                          disabled={added}
                          onCheckedChange={() => {
                            setSelectedFetched((current) =>
                              current.includes(model) ? current.filter((item) => item !== model) : [...current, model]
                            );
                          }}
                        />
                        <span className="min-w-0 flex-1 truncate font-mono text-body-lg" title={model}>{model}</span>
                        {added ? <Badge className="shrink-0" variant="secondary">{t("Added")}</Badge> : null}
                      </label>
                    );
                  })}
                  {filteredFetched.length === 0 ? (
                    <div className="px-2.5 py-3 text-caption text-muted-foreground">{t("No matching models")}</div>
                  ) : null}
                </div>
              </div>
            ) : (
              <div className="space-y-1">
                <Input
                  autoFocus
                  onChange={(event) => setName(event.target.value)}
                  placeholder={t("Model name")}
                  spellCheck={false}
                  value={name}
                />
                {duplicateName ? (
                  <span className="block text-caption leading-4 text-destructive">{t("Model name already exists.")}</span>
                ) : null}
              </div>
            )}
            {fetchError ? (
              <span className="block text-caption leading-4 text-destructive">{fetchError}</span>
            ) : null}
          </Field>
          <Field label={t("Context window")}>
            <Input
              inputMode="numeric"
              min={1}
              onChange={(event) => setContextWindow(event.target.value)}
              placeholder="1000000"
              spellCheck={false}
              type="number"
              value={contextWindow}
            />
          </Field>
          <Field label={t("Max output tokens")}>
            <Input
              inputMode="numeric"
              min={1}
              onChange={(event) => setMaxOutputTokens(event.target.value)}
              placeholder="128000"
              spellCheck={false}
              type="number"
              value={maxOutputTokens}
            />
          </Field>
          <Field label={t("Input types")}>
            <div className="flex flex-wrap gap-2">
              <InputTypeChip checked disabled label={t("Text")} locked />
              <InputTypeChip
                checked={inputTypes.includes("image")}
                label={t("Image")}
                onCheckedChange={(checked) => toggleInputType("image", checked)}
              />
              <InputTypeChip
                checked={inputTypes.includes("video")}
                label={t("Video")}
                onCheckedChange={(checked) => toggleInputType("video", checked)}
              />
              <InputTypeChip
                checked={inputTypes.includes("pdf")}
                label={t("PDF")}
                onCheckedChange={(checked) => toggleInputType("pdf", checked)}
              />
            </div>
          </Field>
          <Field
            action={
              <div className="flex gap-1">
                <PriceCurrencyChip
                  active={priceCurrency === "CNY"}
                  label={t("CNY")}
                  onClick={() => switchPriceCurrency("CNY")}
                />
                <PriceCurrencyChip
                  active={priceCurrency === "USD"}
                  label={t("USD")}
                  onClick={() => switchPriceCurrency("USD")}
                />
              </div>
            }
            label={t("Pricing")}
          >
            <div className="grid grid-cols-2 gap-2">
              <PriceInput
                invalid={priceInput.trim() !== "" && parsedPriceInput === "invalid"}
                label={t("Input price")}
                onChange={setPriceInput}
                unit={priceCurrency === "CNY" ? t("CNY per 1M") : t("USD per 1M")}
                value={priceInput}
              />
              <PriceInput
                invalid={priceOutput.trim() !== "" && parsedPriceOutput === "invalid"}
                label={t("Output price")}
                onChange={setPriceOutput}
                unit={priceCurrency === "CNY" ? t("CNY per 1M") : t("USD per 1M")}
                value={priceOutput}
              />
              <PriceInput
                label={t("Cache read price")}
                onChange={setPriceCacheRead}
                placeholder={t("= input price")}
                unit={priceCurrency === "CNY" ? t("CNY per 1M") : t("USD per 1M")}
                value={priceCacheRead}
              />
              <PriceInput
                label={t("Cache write price")}
                onChange={setPriceCacheWrite}
                placeholder={t("= input price")}
                unit={priceCurrency === "CNY" ? t("CNY per 1M") : t("USD per 1M")}
                value={priceCacheWrite}
              />
            </div>
            {priceInvalid ? (
              <span className="block text-caption leading-4 text-destructive">{t("Check pricing fields")}</span>
            ) : null}
          </Field>
          <div className="rounded-md border border-border">
            <button
              className="flex w-full items-center gap-1.5 px-2.5 py-2 text-body text-foreground"
              onClick={() => setPriceTiersOpen((current) => !current)}
              type="button"
            >
              {priceTiersOpen ? (
                <ChevronDown aria-hidden="true" className="h-3.5 w-3.5" />
              ) : (
                <ChevronRight aria-hidden="true" className="h-3.5 w-3.5" />
              )}
              <span className="min-w-0 flex-1 text-left">{t("Long-context tiers")}</span>
              {priceTiers.length > 0 ? <Badge className="shrink-0" variant="secondary">{priceTiers.length}</Badge> : null}
            </button>
            {priceTiersOpen ? (
              <div className="space-y-2 border-t border-border px-2.5 py-2">
                {priceTiers.map((tier, index) => {
                  const tierParsed = priceTiersParsed[index];
                  const tierInvalid =
                    tierParsed === undefined ||
                    tierParsed.aboveTokens === "invalid" ||
                    [tierParsed.input, tierParsed.output, tierParsed.cacheRead, tierParsed.cacheWrite].includes("invalid");
                  return (
                    <div className="space-y-1.5 rounded-md border border-border p-2" key={index}>
                      <div className="flex items-center gap-1.5">
                        <span className="shrink-0 text-caption text-muted-foreground">{t("Above tokens")}</span>
                        <Input
                          className={cn("h-8 flex-1", tierInvalid && "border-destructive")}
                          inputMode="numeric"
                          min={1}
                          onChange={(event) => updateTier(index, "aboveTokens", event.target.value)}
                          placeholder="200000"
                          spellCheck={false}
                          type="number"
                          value={tier.aboveTokens}
                        />
                        <Button
                          aria-label={t("Remove tier")}
                          onClick={() => removeTier(index)}
                          size="icon"
                          type="button"
                          variant="ghost"
                        >
                          <Trash2 aria-hidden="true" className="h-3.5 w-3.5" />
                        </Button>
                      </div>
                      <div className="grid grid-cols-2 gap-1.5">
                        <PriceInput
                          label={t("Input price")}
                          onChange={(value) => updateTier(index, "input", value)}
                          unit={priceCurrency === "CNY" ? t("CNY per 1M") : t("USD per 1M")}
                          value={tier.input}
                        />
                        <PriceInput
                          label={t("Output price")}
                          onChange={(value) => updateTier(index, "output", value)}
                          unit={priceCurrency === "CNY" ? t("CNY per 1M") : t("USD per 1M")}
                          value={tier.output}
                        />
                        <PriceInput
                          label={t("Cache read price")}
                          onChange={(value) => updateTier(index, "cacheRead", value)}
                          placeholder={t("= input price")}
                          unit={priceCurrency === "CNY" ? t("CNY per 1M") : t("USD per 1M")}
                          value={tier.cacheRead}
                        />
                        <PriceInput
                          label={t("Cache write price")}
                          onChange={(value) => updateTier(index, "cacheWrite", value)}
                          placeholder={t("= input price")}
                          unit={priceCurrency === "CNY" ? t("CNY per 1M") : t("USD per 1M")}
                          value={tier.cacheWrite}
                        />
                      </div>
                    </div>
                  );
                })}
                {priceTiers.length < 4 ? (
                  <Button
                    onClick={() => setPriceTiers((current) => [...current, emptyTierDraft()])}
                    size="sm"
                    type="button"
                    variant="outline"
                  >
                    <Plus aria-hidden="true" className="h-3.5 w-3.5" />
                    {t("Add tier")}
                  </Button>
                ) : null}
              </div>
            ) : null}
          </div>
        </DialogBody>
        <DialogFooter>
          <Button onClick={onClose} type="button" variant="outline">
            {t("Cancel")}
          </Button>
          <Button
            disabled={!canConfirm}
            onClick={confirmSelection}
            type="button"
          >
            {panelMode && selectedFetched.length > 1
              ? `${t("Add model")} (${selectedFetched.length})`
              : isEdit && !panelMode
                ? t("Save")
                : t("Add")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

// 定价数字框(标签 + 行内单位后缀;缓存两项留空 = 回退输入价)。
function PriceInput({
  invalid,
  label,
  onChange,
  placeholder,
  unit,
  value
}: {
  invalid?: boolean;
  label: string;
  onChange: (value: string) => void;
  placeholder?: string;
  unit: string;
  value: string;
}) {
  return (
    <label className="block space-y-1">
      <span className="block text-caption text-muted-foreground">{label}</span>
      <span className="relative block">
        <Input
          className={cn("h-8 pr-16", invalid && "border-destructive")}
          inputMode="decimal"
          min={0}
          onChange={(event) => onChange(event.target.value)}
          placeholder={placeholder ?? "0"}
          spellCheck={false}
          step="any"
          type="number"
          value={value}
        />
        <span className="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2 text-caption text-muted-foreground">
          {unit}
        </span>
      </span>
    </label>
  );
}

// 录入币种切换胶囊(选中态 primary 实色)。
function PriceCurrencyChip({
  active,
  label,
  onClick
}: {
  active: boolean;
  label: string;
  onClick: () => void;
}) {
  return (
    <button
      className={cn(
        "rounded-md border border-border px-2.5 py-1 text-caption transition-colors",
        active ? "border-primary bg-primary text-primary-foreground" : "bg-background hover:border-muted-foreground/45"
      )}
      onClick={onClick}
      type="button"
    >
      {label}
    </button>
  );
}

// 参考稿样式的类型选项:圆角边框小胶囊 + 复选框 + 文案;锁定项(「文本」)
// 恒选并带小锁,提示不可取消。
function InputTypeChip({
  checked,
  disabled,
  label,
  locked,
  onCheckedChange
}: {
  checked: boolean;
  disabled?: boolean;
  label: string;
  locked?: boolean;
  onCheckedChange?: (checked: boolean) => void;
}) {
  return (
    <label
      className={cn(
        "flex items-center gap-1.5 rounded-md border border-border bg-background px-2.5 py-1.5 text-body text-foreground transition-colors",
        disabled ? "opacity-80" : "cursor-pointer hover:border-muted-foreground/45"
      )}
    >
      <Checkbox
        checked={checked}
        disabled={disabled}
        onCheckedChange={onCheckedChange}
      />
      <span>{label}</span>
      {locked ? <Lock aria-hidden="true" className="h-3 w-3 text-muted-foreground" /> : null}
    </label>
  );
}
