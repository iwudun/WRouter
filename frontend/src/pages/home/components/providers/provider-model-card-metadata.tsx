import type { GatewayProviderConfig } from "@/contracts/app";
import {
  providerDecisionScope,
  providerModelInputTypes,
  providerModelOutputTypes,
  providerProtocolShortLabel,
  useAppText,
} from "../../shared/index";
import { ModelModalityFlow } from "./model-modality";
import { ModelTokenLimits } from "./model-token-limits";

/** 模型卡片共用的元信息行：模态、Token 限制、协议与价格。 */
export function ProviderModelCardMetadata({
  model,
  provider,
  showRouting = true
}: {
  model: string;
  provider: GatewayProviderConfig;
  showRouting?: boolean;
}) {
  const t = useAppText();
  const inputTypes = providerModelInputTypes(provider, model);
  const outputTypes = providerModelOutputTypes(provider.modelMetadata?.[model]);
  const contextWindow = provider.modelContextWindow?.[model];
  const maxOutputTokens = provider.modelMaxOutputTokens?.[model];
  const boundWire = provider.modelWires?.[model];
  const boundDecisionWire = provider.decisionModelWires?.[model];
  const inDecisionScope = providerDecisionScope(provider, model).explicit;

  return (
    <div className="flex min-w-0 flex-wrap items-center gap-1.5 text-caption text-muted-foreground">
      <ModelModalityFlow inputTypes={inputTypes} outputTypes={outputTypes} />
      <ModelTokenLimits contextWindow={contextWindow} maxOutputTokens={maxOutputTokens} />
      {showRouting && boundWire ? (
        <span
          className="shrink-0 rounded bg-muted px-1.5 py-0.5 text-caption leading-none text-muted-foreground"
          title={t("Protocol binding")}
        >
          {t(providerProtocolShortLabel(boundWire))}
        </span>
      ) : null}
      {showRouting && (boundDecisionWire || inDecisionScope) ? (
        <span
          className="shrink-0 rounded bg-muted/60 px-1.5 py-0.5 text-caption leading-none text-muted-foreground"
          title={boundDecisionWire ? t("Decision protocol binding") : t("Included in a decision endpoint model scope")}
        >
          {boundDecisionWire ? t(providerProtocolShortLabel(boundDecisionWire)) : t("Decision")}
        </span>
      ) : null}
      <span className="ml-auto">
        <ProviderModelPriceBadge model={model} provider={provider} />
      </span>
    </div>
  );
}

/** 20261126_01 §7.2:模型卡片价格徽标。 */
export function ProviderModelPriceBadge({ model, provider }: { model: string; provider: GatewayProviderConfig }) {
  const t = useAppText();
  const price = provider.modelPrices?.[model];
  if (!price || typeof price.inputPerMillion !== "number" || typeof price.outputPerMillion !== "number") {
    return (
      <span className="shrink-0 rounded bg-muted px-1.5 py-0.5 text-caption leading-none text-muted-foreground/70">{t("Unpriced")}</span>
    );
  }
  const symbol = price.currency === "USD" ? "$" : "¥";
  const amount = (value: number) => `${symbol}${Number(value.toFixed(2))}`;
  const tierHint = (price.tiers ?? [])
    .map((tier) => `>${tier.aboveTokens}: ${amount(tier.inputPerMillion ?? price.inputPerMillion)}/${amount(tier.outputPerMillion ?? price.outputPerMillion)}`)
    .join(", ");
  const title = [
    `${t("Input price")} ${amount(price.inputPerMillion)}`,
    `${t("Output price")} ${amount(price.outputPerMillion)}`,
    price.cacheReadPerMillion !== undefined ? `${t("Cache read price")} ${amount(price.cacheReadPerMillion)}` : `${t("Cache read price")} ${t("= input price")}`,
    price.cacheWritePerMillion !== undefined ? `${t("Cache write price")} ${amount(price.cacheWritePerMillion)}` : `${t("Cache write price")} ${t("= input price")}`,
    tierHint || undefined
  ].filter(Boolean).join("\n");
  return (
    <span className="shrink-0 rounded bg-muted px-1.5 py-0.5 text-caption font-medium leading-none text-muted-foreground" title={title}>
      {amount(price.inputPerMillion)} / {amount(price.outputPerMillion)}
    </span>
  );
}
