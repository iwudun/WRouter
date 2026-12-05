import { cn } from "@/lib/utils";
import {
  BUILTIN_CLIENT_FINGERPRINT_PRESETS, FieldLabelHint, SelectControl, useAppText
} from "../../shared";

// 方案 20261016_03:供应商「客户端指纹」字段 —— 新建供应商表单(草稿态)与
// 已存供应商详情面板共用同一份交互:
//   [模式:关闭 | 透传真实客户端身份 | 内置预设] [预设下拉]
// 双框恒显示(镜像 ProviderProxyField 二轮范式):未选「内置预设」时预设框
// 冻结。选项直接标明预设支持的端点;运行时按端点线格式决定是否注入,
// 不兼容端点保持原样。组件不持久化,档位变化经 onChange 上抛。

export function ProviderClientFingerprintField({
  className,
  labelClassName,
  mode,
  onChange,
  presetId
}: {
  className?: string;
  /** 透传给 Field 的标签样式(详情页章节小标题样式时用)。 */
  labelClassName?: string;
  mode: "off" | "passthrough" | "preset";
  onChange: (mode: "off" | "passthrough" | "preset", presetId: string) => void;
  presetId: string;
}) {
  const t = useAppText();
  const modeOptions = [
    { label: t("Off"), value: "off" },
    { label: t("Pass through client identity"), value: "passthrough" },
    { label: t("Built-in preset"), value: "preset" }
  ];
  // 纯受控:悬空预设引用由父级收敛,这里只做显示回退,不回写。
  const presets = BUILTIN_CLIENT_FINGERPRINT_PRESETS;
  const hasSelection = presets.some((preset) => preset.id === presetId);
  const presetValue = hasSelection ? presetId : "";
  const presetDisabled = mode !== "preset" || presets.length === 0;
  const supportLabel = (protocols: readonly string[]) => protocols.map((protocol) => {
    if (protocol === "openai") return t("OpenAI Chat");
    if (protocol === "openai_responses") return t("Responses");
    if (protocol === "anthropic") return t("Anthropic");
    return t("Gemini");
  }).join(" / ");
  const presetOptions = [
    ...(presetValue ? [] : [{ label: t("No fingerprint preset selected"), value: "" }]),
    ...presets.map((preset) => ({
      label: `${preset.label} (${t("Supports")} ${supportLabel(preset.compatibleProtocols)})`,
      value: preset.id
    }))
  ];

  return (
    <div className={cn("min-w-0", className)}>
      <div className="grid grid-cols-1 gap-3 lg:grid-cols-[120px_minmax(0,1fr)] lg:items-center">
        <div className="min-w-0">
          <div className={cn("flex items-center gap-1 text-body font-medium text-foreground", labelClassName)}>
            <span>{t("Client fingerprint")}</span>
            <FieldLabelHint>
              {`${t("Control which client identity is sent to the upstream provider.")}\n${t("Client fingerprint hint")}`}
            </FieldLabelHint>
          </div>
        </div>
        <div className="flex min-w-0 items-center gap-2">
          <div className="w-[180px] shrink-0">
            <SelectControl
              aria-label={t("Client fingerprint")}
              onChange={(value) => {
                const next = value as "off" | "passthrough" | "preset";
                onChange(next, next === "preset" ? presetId || presets[0]?.id || "" : "");
              }}
              options={modeOptions}
              value={mode}
            />
          </div>
          <div className="min-w-0 flex-1">
            <SelectControl
              aria-label={t("Fingerprint presets")}
              disabled={presetDisabled}
              onChange={(value) => value && onChange("preset", value)}
              options={presetOptions}
              value={presetValue}
            />
          </div>
        </div>
      </div>
    </div>
  );
}
