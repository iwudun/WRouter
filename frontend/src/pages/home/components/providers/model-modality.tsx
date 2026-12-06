import { ArrowRight, AudioLines, Image as ImageIcon, Type, Video, Waypoints, type LucideIcon } from "lucide-react";
import type { ProviderModelInputType, ProviderModelOutputType } from "@/contracts/app";
import { useAppText } from "../../shared/index";

export type ModelModality = ProviderModelInputType | ProviderModelOutputType;

export const MODEL_MODALITY_META: Record<ModelModality, { icon: LucideIcon; labelKey: "Text" | "Image" | "Audio" | "Video" | "Vector" }> = {
  text: { icon: Type, labelKey: "Text" },
  image: { icon: ImageIcon, labelKey: "Image" },
  audio: { icon: AudioLines, labelKey: "Audio" },
  video: { icon: Video, labelKey: "Video" },
  vector: { icon: Waypoints, labelKey: "Vector" }
};

export function ModelModalityIcon({ className, type }: { className?: string; type: ModelModality }) {
  const { icon: Icon } = MODEL_MODALITY_META[type];
  return <Icon aria-hidden="true" className={className} />;
}

export function ModelModalityFlow({
  inputTypes,
  outputTypes
}: {
  inputTypes: ProviderModelInputType[];
  outputTypes: ProviderModelOutputType[];
}) {
  const t = useAppText();
  const labelFor = (types: ModelModality[]) => types.map((type) => t(MODEL_MODALITY_META[type].labelKey)).join(", ");
  const inputLabel = labelFor(inputTypes);
  const outputLabel = labelFor(outputTypes);
  const title = `${t("Input")}: ${inputLabel}; ${t("Output")}: ${outputLabel}`;

  return (
    <span aria-label={title} className="inline-flex shrink-0 items-center gap-1 text-caption" role="img" title={title}>
      <span className="flex items-center gap-0.5 text-muted-foreground">
        {inputTypes.map((type) => <ModelModalityIcon className="h-3.5 w-3.5" key={type} type={type} />)}
      </span>
      <ArrowRight aria-hidden="true" className="h-3 w-3 text-muted-foreground/60" />
      <span className="flex items-center gap-0.5 text-primary">
        {outputTypes.map((type) => <ModelModalityIcon className="h-3.5 w-3.5" key={type} type={type} />)}
      </span>
    </span>
  );
}
