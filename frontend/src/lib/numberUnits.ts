import type { ResolvedLanguage } from "./language";

export type NumberUnitPreference = "system" | "zh" | "en";

export const numberUnitPreferenceStorageKey = "wr.ui.numberUnits";

export function normalizeNumberUnitPreference(value: unknown): NumberUnitPreference {
  return value === "zh" || value === "en" || value === "system" ? value : "system";
}

export function readNumberUnitPreference(): NumberUnitPreference {
  try {
    return normalizeNumberUnitPreference(window.localStorage.getItem(numberUnitPreferenceStorageKey));
  } catch {
    return "system";
  }
}

export function persistNumberUnitPreference(preference: NumberUnitPreference) {
  try {
    if (preference === "system") {
      window.localStorage.removeItem(numberUnitPreferenceStorageKey);
      return;
    }
    window.localStorage.setItem(numberUnitPreferenceStorageKey, preference);
  } catch {
    // Number-unit preference is a UI enhancement; ignore unavailable storage.
  }
}

export function resolveNumberUnitLocale(
  preference: NumberUnitPreference,
  language: ResolvedLanguage
): "zh-CN" | "en-US" {
  if (preference !== "system") {
    return preference === "zh" ? "zh-CN" : "en-US";
  }
  return language === "zh" ? "zh-CN" : "en-US";
}
