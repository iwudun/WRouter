// 20261126_01 §7.5:全局费用展示分区(通用页,成本节省之后、数据分区之前)。
// 与 settings-savings.tsx 同范式:纯受控 + updateConfig 单写。
import { Input } from "@/components/ui/input";
import { SelectControl } from "../../shared/index";
import type { AppConfig } from "@/contracts/app";

const settingsCostContentWidthClassName = "mx-auto w-full max-w-[900px]";

const displayCurrencyOptions = [
  { value: "CNY" },
  { value: "USD" }
];

export function CostSettingsSection({
  config,
  t,
  updateConfig
}: {
  config: AppConfig;
  t: (value: string) => string;
  updateConfig: (mutator: (config: AppConfig) => AppConfig) => void;
}) {
  const cost = config.cost;
  const updateCost = (patch: Partial<AppConfig["cost"]>) => {
    updateConfig((next) => ({
      ...next,
      cost: { ...next.cost, ...patch }
    }));
  };

  return (
    <section className={settingsCostContentWidthClassName + " grid grid-cols-1 gap-3"}>
      <h4 className="text-body-lg font-semibold text-foreground">{t("Cost display")}</h4>
      <div className="grid grid-cols-1 gap-3 rounded-md border border-border bg-card p-3 md:grid-cols-2">
        <div>
          <label className="text-caption font-medium text-muted-foreground">{t("Display currency")}</label>
          <div className="mt-1.5">
            <SelectControl
              onChange={(currency) => updateCost({ displayCurrency: currency as AppConfig["cost"]["displayCurrency"] })}
              options={displayCurrencyOptions.map((option) => ({
                label: option.value === "CNY" ? t("CNY") : t("USD"),
                value: option.value
              }))}
              value={cost.displayCurrency}
            />
          </div>
        </div>
        <div>
          <label className="text-caption font-medium text-muted-foreground">{t("USD to CNY rate")}</label>
          <div className="mt-1.5 max-w-[220px]">
            <Input
              max={100}
              min={0.01}
              onChange={(event) => {
                const rate = Number(event.target.value);
                if (Number.isFinite(rate) && rate > 0) {
                  updateCost({ usdCnyRate: rate });
                }
              }}
              step="any"
              type="number"
              value={String(cost.usdCnyRate)}
            />
          </div>
        </div>
      </div>
    </section>
  );
}
