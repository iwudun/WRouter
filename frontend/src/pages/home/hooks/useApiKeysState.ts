// R7 split: API keys dialog domain — drafts, edit targets, validation + persistence.
import { useMemo, useRef, useState } from "react";
import {
  AddApiKeyDraft, ApiKeyConfig, AppConfig, createApiKeyDraft, createApiKeyEditDraft, createApiKeyList,
  createGeneratedApiKey, normalizeApiKeys, updateApiKeyEditableConfig
} from "../shared/index";

export type ApiKeysStateOptions = {
  draftConfig: AppConfig;
  buildConfigUpdate: (mutator: (config: AppConfig) => AppConfig) => AppConfig;
  setConfigDraft: (config: AppConfig) => AppConfig;
  persistApiKeys: (apiKeys: ApiKeyConfig[], setError: (message: string) => void) => Promise<boolean>;
  t: (value: string) => string;
};

export function useApiKeysState({ draftConfig, buildConfigUpdate, setConfigDraft, persistApiKeys, t }: ApiKeysStateOptions) {
  const [apiKeyAddOpen, setApiKeyAddOpen] = useState(false);
  const [apiKeyDraft, setApiKeyDraft] = useState<AddApiKeyDraft>(() => createApiKeyDraft());
  const [apiKeyEditDraft, setApiKeyEditDraft] = useState<AddApiKeyDraft>(() => createApiKeyDraft());
  const [apiKeyEditIndex, setApiKeyEditIndex] = useState<number>();
  const [apiKeyError, setApiKeyError] = useState("");
  const [createdApiKey, setCreatedApiKey] = useState<ApiKeyConfig>();
  // 提交进行中:落库期间按钮禁用,防止连点重复建钥。ref 才是真正的防重入
  // 标记 —— state 在同一次事件循环里连调两次时读到的还是旧值,拦不住。
  const [apiKeySaving, setApiKeySaving] = useState(false);
  const apiKeySavingRef = useRef(false);

  const apiKeys = useMemo(() => createApiKeyList(draftConfig), [draftConfig.APIKEY, draftConfig.APIKEYS]);
  const apiKeyEditItem = apiKeyEditIndex === undefined ? undefined : apiKeys.find((apiKey) => apiKey.index === apiKeyEditIndex);
  // 额度的 Token 与金额都留空 = 不限额(没有「无限额度」开关),所以唯一的
  // 校验死角只剩「自定义过期时间没填」。
  const expirationValid = (draft: AddApiKeyDraft) =>
    draft.expirationPreset !== "custom" || Boolean(draft.expiresAt.trim());
  const canSubmitApiKey = Boolean(apiKeyDraft.name.trim()) && expirationValid(apiKeyDraft);
  const canSubmitApiKeyEdit = expirationValid(apiKeyEditDraft);

  function openAddApiKeyDialog() {
    setCreatedApiKey(undefined);
    setApiKeyDraft(createApiKeyDraft());
    setApiKeyError("");
    setApiKeyAddOpen(true);
  }

  function updateApiKeyDraft(patch: Partial<AddApiKeyDraft>) {
    setApiKeyDraft((current) => ({ ...current, ...patch }));
    setApiKeyError("");
  }

  function openEditApiKeyDialog(index: number) {
    const apiKey = apiKeys.find((item) => item.index === index);
    if (!apiKey) {
      return;
    }
    setApiKeyEditIndex(index);
    setApiKeyEditDraft(createApiKeyEditDraft(apiKey.key));
    setApiKeyError("");
  }

  function updateApiKeyEditDraft(patch: Partial<AddApiKeyDraft>) {
    setApiKeyEditDraft((current) => ({ ...current, ...patch }));
    setApiKeyError("");
  }

  async function submitApiKeyDraft() {
    if (apiKeySavingRef.current) {
      return;
    }
    if (!apiKeyDraft.name.trim()) {
      setApiKeyError(t("Name is required."));
      return;
    }
    if (!canSubmitApiKey) {
      setApiKeyError(t("Expiration is required."));
      return;
    }
    const apiKey = createGeneratedApiKey(apiKeyDraft);

    apiKeySavingRef.current = true;
    setApiKeySaving(true);
    try {
      const next = buildConfigUpdate((config) => {
        const keys = normalizeApiKeys([...config.APIKEYS, apiKey], config.APIKEY);
        config.APIKEYS = keys;
        config.APIKEY = keys[0]?.key ?? "";
        return config;
      });
      setConfigDraft(next);
      if (await persistApiKeys(next.APIKEYS, setApiKeyError)) {
        setApiKeyAddOpen(false);
        setCreatedApiKey(apiKey);
      }
    } finally {
      apiKeySavingRef.current = false;
      setApiKeySaving(false);
    }
  }

  async function submitApiKeyEditDraft() {
    if (apiKeyEditIndex === undefined || apiKeySavingRef.current) {
      return;
    }
    if (!canSubmitApiKeyEdit) {
      setApiKeyError(t("Expiration is required."));
      return;
    }

    apiKeySavingRef.current = true;
    setApiKeySaving(true);
    try {
      const next = buildConfigUpdate((config) => {
        const keys = normalizeApiKeys(config.APIKEYS, config.APIKEY).map((apiKey, index) =>
          index === apiKeyEditIndex ? updateApiKeyEditableConfig(apiKey, apiKeyEditDraft) : apiKey
        );
        config.APIKEYS = keys;
        config.APIKEY = keys[0]?.key ?? "";
        return config;
      });
      setConfigDraft(next);
      if (await persistApiKeys(next.APIKEYS, setApiKeyError)) {
        setApiKeyEditIndex(undefined);
      }
    } finally {
      apiKeySavingRef.current = false;
      setApiKeySaving(false);
    }
  }

  async function removeApiKey(index: number) {
    const next = buildConfigUpdate((config) => {
      const keys = normalizeApiKeys(config.APIKEYS, config.APIKEY).filter((_, itemIndex) => itemIndex !== index);
      config.APIKEYS = keys;
      config.APIKEY = keys[0]?.key ?? "";
      return config;
    });
    setConfigDraft(next);
    await persistApiKeys(next.APIKEYS, setApiKeyError);
  }

  async function toggleApiKey(index: number) {
    const next = buildConfigUpdate((config) => {
      const keys = normalizeApiKeys(config.APIKEYS, config.APIKEY).map((apiKey, itemIndex) =>
        itemIndex === index ? { ...apiKey, enabled: apiKey.enabled === false } : apiKey
      );
      config.APIKEYS = keys;
      config.APIKEY = keys[0]?.key ?? "";
      return config;
    });
    setConfigDraft(next);
    await persistApiKeys(next.APIKEYS, setApiKeyError);
  }

  return {
    apiKeys,
    apiKeyAddOpen,
    setApiKeyAddOpen,
    apiKeyDraft,
    apiKeyEditDraft,
    apiKeyEditIndex,
    setApiKeyEditIndex,
    apiKeyError,
    createdApiKey,
    setCreatedApiKey,
    apiKeyEditItem,
    apiKeySaving,
    canSubmitApiKey,
    canSubmitApiKeyEdit,
    openAddApiKeyDialog,
    updateApiKeyDraft,
    openEditApiKeyDialog,
    updateApiKeyEditDraft,
    submitApiKeyDraft,
    submitApiKeyEditDraft,
    removeApiKey,
    toggleApiKey
  };
}
