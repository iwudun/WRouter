import { useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Activity, Check, Copy, Database, FileText, LoaderCircle, Power
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/utils";
import { api, hasBridge } from "@/lib/api";
import { queryKeys } from "@/lib/queryKeys";
import type { ApplyGatewayAddressRequest, RuntimeControl } from "@/contracts/app";
import {
  AppConfig, AppCopy, AppInfo, AppLanguagePreference, copyTextToClipboard, Field, FieldLabelHint,
  formatAppError, formatSystemOption, isLoopbackHost, isWindowsPlatform,
  languageDisplayName, NumberUnitPreference,
  ResolvedLanguage, ResolvedTheme, SelectControl,
  SettingsPageId, themeDisplayName,
} from "../../shared/index";
import { AboutSettingsPage } from "./settings-about";
// 20260906_01 F2:代理分区(默认策略 + 命名预设 CRUD)独立成文件。
import { ProxySettingsSection } from "./settings-proxy";
// 缓存效果分区(会话粘性/前缀钉扎 + 全局回退)独立成文件。
import { CacheSettingsSection } from "./settings-savings";
import { CostSettingsSection } from "./settings-cost";
// 20261102_01 P6:服务控制分区(暂停 / 恢复 / 退出服务)独立成文件。
import { ServiceControlSection } from "./settings-service";

const settingsPageContentWidthClassName = "w-full";

export function SettingsView({
  appInfo,
  config,
  copy,
  languagePreference,
  numberUnitPreference,
  launchAtLogin,
  notify,
  onChangeLaunchAtLogin,
  onChangeObservability,
  onChangeProxy,
  onChangeLanguage,
  onChangeNumberUnit,
  onChangeTheme,
  onServiceStopping,
  observability,
  page,
  systemLanguage,
  systemTheme,
  themePreference,
  updateConfig
}: {
  appInfo: AppInfo;
  config: AppConfig;
  copy: AppCopy;
  languagePreference: AppLanguagePreference;
  numberUnitPreference: NumberUnitPreference;
  onChangeNumberUnit: (value: string) => void;
  launchAtLogin: boolean;
  /** 20261102_01 P6:toast 提示(服务控制等分区共用)。 */
  notify?: (message: string) => void;
  onChangeLaunchAtLogin: (checked: boolean) => void;
  onChangeObservability: (patch: Partial<AppConfig["observability"]>) => void;
  onChangeProxy: (patch: Partial<AppConfig["proxy"]>) => void;
  onChangeLanguage: (value: string) => void;
  onChangeTheme: (value: string) => void;
  /** 20261102_01 P6:「停止服务」**已被受理** → 切「正在停止」落地页(2026-11-03)。 */
  onServiceStopping?: (restartHint: string) => void;
  observability: AppConfig["observability"];
  /** 20261101_03:设置分区菜单上移到主侧栏(设置模式覆盖首页菜单),
   *  本视图受控只渲染激活分区,不再持有内部页签列。 */
  page: SettingsPageId;
  systemLanguage: ResolvedLanguage;
  systemTheme: ResolvedTheme;
  themePreference: AppConfig["theme"];
  updateConfig: (mutator: (config: AppConfig) => AppConfig) => void;
}) {
  return (
    // 与其它视图一样占满 main 区域(滚动由本视图自管,见 viewUsesInternalScroll)。
    <section className="h-full min-h-0 overflow-y-auto py-5 max-[720px]:py-3">
      <div className={settingsPageContentWidthClassName}>
        {page === "gateway" ? (
          <GatewaySettingsPage
            config={config}
            copy={copy}
            launchAtLogin={launchAtLogin}
            launchAtLoginSupported={appInfo.launchAtLoginSupported}
            notify={notify}
            onChangeLaunchAtLogin={onChangeLaunchAtLogin}
            onServiceStopping={onServiceStopping}
          />
        ) : null}
        {page === "network" ? (
          <NetworkSettingsPage
            config={config}
            copy={copy}
            onChangeProxy={onChangeProxy}
          />
        ) : null}
        {page === "cache-fallback" ? (
          <CacheFallbackSettingsPage
            config={config}
            copy={copy}
            updateConfig={updateConfig}
          />
        ) : null}
        {page === "logs-data" ? (
          <LogsDataSettingsPage
            appInfo={appInfo}
            copy={copy}
            observability={observability}
            onChange={onChangeObservability}
          />
        ) : null}
        {page === "interface" ? (
          <InterfaceSettingsPage
            config={config}
            copy={copy}
            languagePreference={languagePreference}
            numberUnitPreference={numberUnitPreference}
            onChangeLanguage={onChangeLanguage}
            onChangeNumberUnit={onChangeNumberUnit}
            onChangeTheme={onChangeTheme}
            systemLanguage={systemLanguage}
            systemTheme={systemTheme}
            themePreference={themePreference}
            updateConfig={updateConfig}
          />
        ) : null}
        {page === "about" ? (
          <AboutSettingsPage
            appInfo={appInfo}
            copy={copy}
          />
        ) : null}
      </div>
    </section>
  );
}

function InterfaceSettingsPage({
  config,
  copy,
  languagePreference,
  numberUnitPreference,
  onChangeLanguage,
  onChangeNumberUnit,
  onChangeTheme,
  systemLanguage,
  systemTheme,
  themePreference,
  updateConfig
}: {
  config: AppConfig;
  copy: AppCopy;
  languagePreference: AppLanguagePreference;
  numberUnitPreference: NumberUnitPreference;
  onChangeNumberUnit: (value: string) => void;
  onChangeLanguage: (value: string) => void;
  onChangeTheme: (value: string) => void;
  systemLanguage: ResolvedLanguage;
  systemTheme: ResolvedTheme;
  themePreference: AppConfig["theme"];
  updateConfig: (mutator: (config: AppConfig) => AppConfig) => void;
}) {
  const themeOptions = [
    { label: formatSystemOption(copy.settings.themeSystem, themeDisplayName(systemTheme, copy)), value: "system" },
    { label: copy.settings.themeLight, value: "light" },
    { label: copy.settings.themeDark, value: "dark" }
  ];
  const languageOptions = [
    { label: formatSystemOption(copy.settings.languageSystem, languageDisplayName(systemLanguage, copy)), value: "system" },
    { label: copy.settings.languageChinese, value: "zh" },
    { label: copy.settings.languageEnglish, value: "en" }
  ];
  const numberUnitOptions = [
    { label: copy.settings.numberUnitsSystem, value: "system" },
    { label: copy.settings.numberUnitsZh, value: "zh" },
    { label: copy.settings.numberUnitsEn, value: "en" }
  ];

  return (
    <div className={cn(settingsPageContentWidthClassName, "grid grid-cols-1 gap-5")}>
      <section className="grid grid-cols-1 gap-3">
        <h4 className="text-body-lg font-semibold text-foreground">{copy.settings.theme}</h4>
        <SelectControl onChange={onChangeTheme} options={themeOptions} value={themePreference} />
      </section>
      <section className="grid grid-cols-1 gap-3">
        <h4 className="text-body-lg font-semibold text-foreground">{copy.settings.language}</h4>
        <SelectControl onChange={onChangeLanguage} options={languageOptions} value={languagePreference} />
      </section>
      <section className="grid grid-cols-1 gap-3">
        <h4 className="text-body-lg font-semibold text-foreground">{copy.settings.numberUnits}</h4>
        <SelectControl onChange={onChangeNumberUnit} options={numberUnitOptions} value={numberUnitPreference} />
      </section>
      <CostSettingsSection config={config} t={(value) => copy.text[value] ?? value} updateConfig={updateConfig} />
    </div>
  );
}

function GatewaySettingsPage({
  config,
  copy,
  launchAtLogin,
  launchAtLoginSupported,
  notify,
  onChangeLaunchAtLogin,
  onServiceStopping
}: {
  config: AppConfig;
  copy: AppCopy;
  launchAtLogin: boolean;
  launchAtLoginSupported: boolean;
  notify?: (message: string) => void;
  onChangeLaunchAtLogin: (checked: boolean) => void;
  onServiceStopping?: (restartHint: string) => void;
}) {
  return (
    <div className={cn(settingsPageContentWidthClassName, "grid grid-cols-1 gap-5")}>
      <ServiceControlSection
        notify={notify}
        onServiceStopping={onServiceStopping}
        t={(value) => copy.text[value] ?? value}
      />
      <ServerSettingsSection config={config} copy={copy} notify={notify} />
      {launchAtLoginSupported ? (
        <SettingsSwitchRow
          checked={launchAtLogin}
          description={copy.settings.launchAtLoginDescription}
          icon={Power}
          label={copy.settings.launchAtLogin}
          onChange={onChangeLaunchAtLogin}
        />
      ) : null}
    </div>
  );
}

function NetworkSettingsPage({
  config,
  copy,
  onChangeProxy
}: {
  config: AppConfig;
  copy: AppCopy;
  onChangeProxy: (patch: Partial<AppConfig["proxy"]>) => void;
}) {
  return (
    <div className={settingsPageContentWidthClassName}>
      <ProxySettingsSection config={config} copy={copy} onChange={onChangeProxy} />
    </div>
  );
}

function CacheFallbackSettingsPage({
  config,
  copy,
  updateConfig
}: {
  config: AppConfig;
  copy: AppCopy;
  updateConfig: (mutator: (config: AppConfig) => AppConfig) => void;
}) {
  return (
    <div className={settingsPageContentWidthClassName}>
      <CacheSettingsSection config={config} t={(value) => copy.text[value] ?? value} updateConfig={updateConfig} />
    </div>
  );
}

function LogsDataSettingsPage({
  appInfo,
  copy,
  observability,
  onChange
}: {
  appInfo: AppInfo;
  copy: AppCopy;
  observability: AppConfig["observability"];
  onChange: (patch: Partial<AppConfig["observability"]>) => void;
}) {
  return (
    <div className={cn(settingsPageContentWidthClassName, "grid grid-cols-1 gap-5")}>
      <ObservabilitySettingsPage
        copy={copy}
        observability={observability}
        onChange={onChange}
      />
      <DataSettingsSection appInfo={appInfo} copy={copy} />
    </div>
  );
}

export function ServerSettingsSection({
  config,
  copy,
  notify
}: {
  config: AppConfig;
  copy: AppCopy;
  notify?: (message: string) => void;
}) {
  const t = (value: string) => copy.text[value] ?? value;
  const queryClient = useQueryClient();
  const [hostDraft, setHostDraft] = useState(config.HOST);
  const [portDraft, setPortDraft] = useState(String(config.PORT));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [copiedId, setCopiedId] = useState("");
  const copyResetTimer = useRef<number>();
  const dirty = hostDraft !== config.HOST || portDraft !== String(config.PORT);

  useEffect(() => {
    if (!dirty) {
      setHostDraft(config.HOST);
      setPortDraft(String(config.PORT));
    }
  }, [config.HOST, config.PORT, dirty]);

  const runtimeControlQuery = useQuery({
    queryKey: queryKeys.runtimeControl,
    queryFn: () => api.getRuntimeControl(),
    enabled: hasBridge(),
    retry: false
  });
  const control: RuntimeControl | undefined = runtimeControlQuery.data;
  const normalizedHost = hostDraft.trim();
  const parsedPort = Number(portDraft);
  const validHost = Boolean(normalizedHost)
    && !normalizedHost.includes("://")
    && !normalizedHost.includes("/")
    && !normalizedHost.includes(" ");
  const validPort = Number.isInteger(parsedPort) && parsedPort >= 1 && parsedPort <= 65535;
  const unchanged = normalizedHost === config.HOST && parsedPort === config.PORT;
  const envLocked = control?.gatewayAddressSource === "env";
  const paused = control ? !control.gatewayEnabled : false;
  const applying = control?.gatewayState === "applying";
  const applyDisabled = busy || !control || envLocked || paused || applying || !validHost || !validPort || unchanged;
  const nonLoopback = Boolean(normalizedHost) && !isLoopbackHost(normalizedHost);
  // 局域网开关反映「已生效」的绑定地址(通配 0.0.0.0 或指定局域网 IP 都算开启)。
  const boundHost = control?.gatewayBindHost ?? config.HOST;
  const lanEnabled = !isLoopbackHost(boundHost);
  const toggleDisabled = busy || !control || envLocked || paused || applying || !validPort;
  const networkEndpoints = control?.networkEndpoints ?? [];
  const isWindows = isWindowsPlatform(typeof navigator === "undefined" ? "" : navigator.platform);
  const firewallPort = validPort ? parsedPort : config.PORT;
  const firewallCommand = isWindows
    ? `netsh advfirewall firewall add rule name="WRouter Gateway" dir=in action=allow protocol=TCP localport=${firewallPort} profile=private`
    : `sudo firewall-cmd --add-port=${firewallPort}/tcp --permanent && sudo firewall-cmd --reload`;

  async function copyValue(id: string, value: string) {
    if (!value) {
      return;
    }
    await copyTextToClipboard(value);
    setCopiedId(id);
    if (copyResetTimer.current !== undefined) {
      window.clearTimeout(copyResetTimer.current);
    }
    copyResetTimer.current = window.setTimeout(() => setCopiedId(""), 1300);
  }

  async function applyAddressTo(nextHost: string, nextPort: number) {
    const request: ApplyGatewayAddressRequest = { host: nextHost, port: nextPort };
    setBusy(true);
    setError("");
    try {
      await api.applyGatewayAddress(request);
      setHostDraft(request.host);
      setPortDraft(String(request.port));
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: queryKeys.config }),
        queryClient.invalidateQueries({ queryKey: queryKeys.runtimeControl }),
        queryClient.invalidateQueries({ queryKey: queryKeys.gatewayStatus })
      ]);
      notify?.(t("Listen address applied"));
    } catch (applyError) {
      setError(formatAppError(copy, applyError));
    } finally {
      setBusy(false);
    }
  }

  async function applyAddress() {
    if (applyDisabled) {
      return;
    }
    await applyAddressTo(normalizedHost, parsedPort);
  }

  async function toggleLanAccess(enabled: boolean) {
    if (toggleDisabled) {
      return;
    }
    await applyAddressTo(enabled ? "0.0.0.0" : "127.0.0.1", parsedPort);
  }

  return (
    <section className="grid grid-cols-1 gap-3">
      <h4 className="text-body-lg font-semibold text-foreground">{t("Listen address")}</h4>
      <div className="grid grid-cols-1 gap-3 rounded-md border border-border/70 bg-card/70 p-3">
        <div className="flex min-w-0 items-center justify-between gap-3 rounded-md border border-border bg-muted/20 px-3 py-2.5">
          <div className="min-w-0">
            <div className="flex items-center gap-1">
              <span className="text-body font-medium text-foreground">{t("Allow LAN access")}</span>
              <FieldLabelHint>{t("LAN access hint")}</FieldLabelHint>
            </div>
            {lanEnabled ? (
              <div className="mt-0.5 text-caption leading-4 text-muted-foreground">
                {t("LAN access uses plain HTTP. Enable it only on trusted networks.")}
              </div>
            ) : null}
          </div>
          <Switch
            aria-label={t("Allow LAN access")}
            checked={lanEnabled}
            disabled={toggleDisabled}
            onCheckedChange={(checked) => void toggleLanAccess(checked)}
          />
        </div>
        <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
          <Field label={t("Host")}>
            <Input
              disabled={busy || envLocked}
              onChange={(event) => setHostDraft(event.target.value)}
              value={hostDraft}
            />
          </Field>
          <Field label={t("Port")}>
            <Input
              disabled={busy || envLocked}
              max={65535}
              min={1}
              onChange={(event) => setPortDraft(event.target.value)}
              type="number"
              value={portDraft}
            />
          </Field>
        </div>
        {lanEnabled ? (
          <div className="grid gap-2 rounded-md border border-border bg-muted/20 p-3">
            <div className="text-caption font-medium text-muted-foreground">{t("LAN addresses")}</div>
            {networkEndpoints.length === 0 ? (
              <div className="text-caption leading-4 text-muted-foreground">
                {t("No LAN address detected. Check the host network connection.")}
              </div>
            ) : (
              <div className="grid gap-1.5">
                {networkEndpoints.map((endpoint) => (
                  <div
                    className="flex min-w-0 items-center gap-2 rounded-md border border-border bg-card px-2.5 py-1.5"
                    key={endpoint.endpoint}
                  >
                    <span
                      className="min-w-0 flex-1 truncate font-mono text-caption text-foreground"
                      title={endpoint.endpoint}
                    >
                      {endpoint.endpoint}
                    </span>
                    {endpoint.interfaceName ? (
                      <span className="shrink-0 text-caption text-muted-foreground">{endpoint.interfaceName}</span>
                    ) : null}
                    <CopyIconAction
                      copied={copiedId === `lan:${endpoint.endpoint}`}
                      copiedLabel={t("Copied")}
                      label={t("Copy endpoint")}
                      onClick={() => void copyValue(`lan:${endpoint.endpoint}`, endpoint.endpoint)}
                    />
                  </div>
                ))}
              </div>
            )}
            <ol className="grid list-decimal gap-1 pl-4 text-caption leading-4 text-muted-foreground">
              <li>{t("Allow inbound TCP in the host firewall (private network).")}</li>
              <li>{t("On other computers, set the base URL to the LAN address above and send a routing key.")}</li>
              <li>
                {t("Verify connectivity:")}{" "}
                <span className="break-all font-mono text-foreground">
                  curl {(networkEndpoints[0]?.endpoint ?? "http://<LAN IP>:<port>") + "/health"}
                </span>
              </li>
            </ol>
            <div className="flex min-w-0 items-center gap-2">
              <code
                className="min-w-0 flex-1 truncate rounded bg-muted/60 px-2 py-1 font-mono text-caption text-foreground"
                title={firewallCommand}
              >
                {firewallCommand}
              </code>
              <CopyIconAction
                copied={copiedId === "firewall"}
                copiedLabel={t("Copied")}
                label={t("Copy firewall command")}
                onClick={() => void copyValue("firewall", firewallCommand)}
              />
            </div>
          </div>
        ) : null}
        {nonLoopback && !lanEnabled ? (
          <div className="rounded-md border border-amber-500/30 bg-amber-500/5 px-3 py-2 text-caption text-amber-700 dark:text-amber-300">
            {t("Gateway will listen on a non-loopback address")}
          </div>
        ) : null}
        {envLocked ? (
          <div className="rounded-md border border-border bg-muted/20 px-3 py-2 text-caption text-muted-foreground">
            {t("Gateway address is fixed by environment variables")}
          </div>
        ) : null}
        {paused ? (
          <div className="rounded-md border border-border bg-muted/20 px-3 py-2 text-caption text-muted-foreground">
            {t("Resume the gateway before changing its address")}
          </div>
        ) : null}
        {runtimeControlQuery.error ? (
          <div className="rounded-md border border-destructive/30 bg-destructive/5 px-3 py-2 text-caption text-destructive">
            {t("Service control is unavailable")}
          </div>
        ) : null}
        {error ? (
          <div className="rounded-md border border-destructive/30 bg-destructive/5 px-3 py-2 text-caption text-destructive" role="alert">
            {error}
          </div>
        ) : null}
        <div className="flex flex-wrap items-center justify-end gap-2">
          <Button
            disabled={busy || !dirty}
            onClick={() => {
              setHostDraft(config.HOST);
              setPortDraft(String(config.PORT));
              setError("");
            }}
            size="sm"
            type="button"
            variant="outline"
          >
            {t("Discard changes")}
          </Button>
          <Button disabled={applyDisabled} onClick={() => void applyAddress()} size="sm" type="button">
            {busy ? <LoaderCircle className="h-4 w-4 animate-spin" /> : null}
            {busy ? t("Applying gateway address") : t("Apply address")}
          </Button>
        </div>
      </div>
    </section>
  );
}

/** 行内复制按钮(复制成功后 1.3s 显示对勾)。 */
function CopyIconAction({
  copied,
  copiedLabel,
  label,
  onClick
}: {
  copied: boolean;
  copiedLabel: string;
  label: string;
  onClick: () => void;
}) {
  return (
    <Button
      aria-label={copied ? copiedLabel : label}
      className="h-6 w-6 shrink-0 p-0 text-muted-foreground hover:text-foreground"
      onClick={onClick}
      size="iconSm"
      title={copied ? copiedLabel : label}
      type="button"
      variant="ghost"
    >
      {copied ? <Check className="h-3.5 w-3.5 text-emerald-500" /> : <Copy className="h-3.5 w-3.5" />}
    </Button>
  );
}

function ObservabilitySettingsPage({
  copy,
  observability,
  onChange
}: {
  copy: AppCopy;
  observability: AppConfig["observability"];
  onChange: (patch: Partial<AppConfig["observability"]>) => void;
}) {
  return (
    <div className={cn(settingsPageContentWidthClassName, "grid grid-cols-1 gap-5")}>
      <div className="grid grid-cols-1 gap-3">
        <SettingsSwitchRow
          checked={observability.callLogs}
          description={copy.settings.callLogsDescription}
          icon={Activity}
          label={copy.settings.callLogs}
          onChange={(callLogs) => onChange({ callLogs })}
        />
        <SettingsSwitchRow
          checked={observability.captureBodies}
          description={copy.settings.captureBodiesDescription}
          disabled={!observability.callLogs}
          icon={FileText}
          label={copy.settings.captureBodies}
          onChange={(captureBodies) => onChange({ captureBodies })}
        />
        {observability.callLogs && observability.captureBodies ? (
          <div className="rounded-md border border-border bg-muted/20 px-3 py-3">
            <Field label={copy.settings.bodyRetention}>
              <Input
                min={0}
                onChange={(event) => {
                  const days = Number(event.target.value);
                  if (Number.isFinite(days) && days >= 0) {
                    onChange({ bodyRetentionDays: Math.floor(days) });
                  }
                }}
                type="number"
                value={String(observability.bodyRetentionDays)}
              />
            </Field>
            <p className="mt-1.5 text-caption leading-4 text-muted-foreground">{copy.settings.bodyRetentionDescription}</p>
          </div>
        ) : null}
      </div>
    </div>
  );
}


export function SettingsSwitchRow({
  checked,
  description,
  disabled = false,
  icon: Icon,
  label,
  onChange
}: {
  checked: boolean;
  description: string;
  disabled?: boolean;
  icon: typeof Activity;
  label: string;
  onChange: (checked: boolean) => void;
}) {
  return (
    <div className={cn(
      "flex min-w-0 items-center gap-3 rounded-md border border-border bg-muted/20 px-3 py-3",
      disabled && "opacity-60"
    )}>
      <span className={cn(
        "flex h-8 w-8 shrink-0 items-center justify-center rounded-md",
        checked ? "bg-primary/10 text-primary" : "bg-muted text-muted-foreground"
      )}>
        <Icon className="h-4 w-4" />
      </span>
      <div className="min-w-0 flex-1">
        <div className="text-body-lg font-semibold text-foreground">{label}</div>
        <div className="mt-0.5 text-caption leading-4 text-muted-foreground">{description}</div>
      </div>
      <Switch checked={checked} disabled={disabled} onCheckedChange={onChange} />
    </div>
  );
}

function DataSettingsSection({
  appInfo,
  copy
}: {
  appInfo: AppInfo;
  copy: AppCopy;
}) {
  const t = (value: string) => copy.text[value] ?? value;
  const [exporting, setExporting] = useState(false);
  const [error, setError] = useState("");
  const [exportedFile, setExportedFile] = useState("");

  async function exportData() {
    if (exporting) {
      return;
    }
    if (!hasBridge()) {
      setError(t("Data export is only available in the desktop app."));
      return;
    }
    setExporting(true);
    setError("");
    setExportedFile("");
    try {
      const result = await api.exportData();
      if (!result.canceled) {
        setExportedFile(result.file || "");
      }
    } catch (exportError) {
      setError(formatAppError(copy, exportError));
    } finally {
      setExporting(false);
    }
  }

  return (
    <section className="grid grid-cols-1 gap-3">
      <div className="min-w-0">
        <h4 className="text-body-lg font-semibold text-foreground">{copy.settings.data}</h4>
      </div>

      <div className="grid gap-2 rounded-md border border-border bg-background p-3">
        <DataPathRow label={t("Config database")} value={appInfo.appConfigDbFile} />
        <DataPathRow label={t("API key database")} value={appInfo.apiKeysDbFile} />
        <DataPathRow label={t("Request log database")} value={appInfo.requestLogsDbFile} />
        <DataPathRow label={t("Usage database")} value={appInfo.usageDbFile} />
      </div>

      <div className="rounded-md border border-border bg-muted/20 px-3 py-3">
        <div className="flex min-w-0 items-start gap-3">
          <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-md bg-primary/10 text-primary">
            <Database className="h-4 w-4" />
          </span>
          <div className="min-w-0 flex-1">
            <div className="text-body-lg font-semibold text-foreground">{t("Export data")}</div>
            <div className="mt-0.5 text-caption leading-4 text-muted-foreground">
              {t("Export current configuration and SQLite data into a single JSON backup file. The export contains API keys and should be stored securely.")}
            </div>
          </div>
          <Button disabled={exporting} onClick={exportData} size="sm" type="button">
            {exporting ? <LoaderCircle className="h-4 w-4 animate-spin" /> : <Database className="h-4 w-4" />}
            {exporting ? t("Exporting") : t("Export")}
          </Button>
        </div>
        {exportedFile ? (
          <div className="mt-3 rounded-md border border-emerald-200 bg-emerald-50 px-3 py-2 text-caption text-emerald-800 dark:border-emerald-900/60 dark:bg-emerald-950/30 dark:text-emerald-200">
            <span className="font-medium">{t("Exported")}:</span> <span className="break-all">{exportedFile}</span>
          </div>
        ) : null}
        {error ? (
          <div className="mt-3 rounded-md border border-destructive/30 bg-destructive/5 px-3 py-2 text-caption text-destructive">
            {error}
          </div>
        ) : null}
      </div>
    </section>
  );
}

function DataPathRow({
  label,
  value
}: {
  label: string;
  value: string;
}) {
  return (
    <div className="grid min-w-0 gap-1 rounded-md bg-muted/20 px-2 py-2 sm:grid-cols-[160px_minmax(0,1fr)] sm:items-center">
      <div className="text-caption font-medium text-muted-foreground">{label}</div>
      <div className="min-w-0 break-all font-mono text-caption text-foreground">{value}</div>
    </div>
  );
}


