import type { NavigationId } from "../types";

export type AppCopy = {
  navigation: Record<NavigationId, string>;
  settings: {
    about: string;
    aboutDescription: string;
    "cache-fallback": string;
    bodyRetention: string;
    bodyRetentionDescription: string;
    callLogs: string;
    callLogsDescription: string;
    captureBodies: string;
    captureBodiesDescription: string;
    close: string;
    data: string;
    done: string;
    gateway: string;
    interface: string;
    language: string;
    languageChinese: string;
    languageEnglish: string;
    languageSystem: string;
    numberUnits: string;
    numberUnitsEn: string;
    numberUnitsSystem: string;
    numberUnitsZh: string;
    launchAtLogin: string;
    launchAtLoginDescription: string;
    "logs-data": string;
    network: string;
    proxy: string;
    theme: string;
    themeDark: string;
    themeLight: string;
    themeSystem: string;
    title: string;
  };
  sidebar: {
    collapse: string;
    expand: string;
    primaryNavigation: string;
  };
  text: Record<string, string>;
};
