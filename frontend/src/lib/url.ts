import type { GatewayProviderProtocol, ProviderEndpointProtocol, ProviderUrlMode } from "@/contracts/app";

// Maps each API format to the full endpoint path suffixes its upstream uses.
// When a user fills a base URL ending in one of these, we keep it verbatim
// (only if the suffix matches the selected protocol) instead of normalizing it
// away — this is what lets providers whose endpoint has no ``/v1`` (e.g.
// DeepSeek's ``https://api.deepseek.com/chat/completions``) be configured.
export const PROVIDER_PROTOCOL_ENDPOINT_SUFFIXES: Record<GatewayProviderProtocol, string[]> = {
  anthropic_messages: ["/v1/messages", "/messages"],
  // Gemini GenerateContent 的模型/action 路径是动态的，不作为 Full URL 保留。
  gemini_generate_content: [],
  gemini_interactions: ["/v1/interactions", "/v1beta/interactions", "/interactions"],
  openai_chat_completions: ["/v1/chat/completions", "/chat/completions"],
  openai_responses: ["/v1/responses", "/responses"]
};

// True when ``baseUrl`` already carries the full endpoint path for ``protocol``
// (case-insensitive, tolerant of a trailing slash). Used to decide whether to
// preserve the path instead of stripping it.
export function providerBaseUrlEndsWithProtocolEndpoint(baseUrl: string, protocol: GatewayProviderProtocol): boolean {
  const value = baseUrl.trim().replace(/[?#].*$/, "").replace(/\/+$/, "").toLowerCase();
  return PROVIDER_PROTOCOL_ENDPOINT_SUFFIXES[protocol].some((suffix) => value.endsWith(suffix.toLowerCase()));
}

type ParsedProviderBaseUrl = {
  anthropicBaseUrl: string;
  anthropicBaseUrlCandidates: string[];
  geminiBaseUrl: string;
  normalizedInputBaseUrl: string;
  openaiBaseUrl: string;
  openaiBaseUrlCandidates: string[];
  raw: string;
  rootBaseUrl: string;
};

function parseProviderBaseUrl(value: string): ParsedProviderBaseUrl {
  const raw = value.trim();
  if (!raw) {
    throw new Error("Base URL is required.");
  }

  const url = new URL(providerUrlWithDefaultScheme(raw));
  url.username = "";
  url.password = "";
  url.hash = "";
  url.search = "";
  url.pathname = stripProviderEndpointPath(url.pathname);
  url.pathname = stripNestedProviderApiVersion(url.pathname);

  const normalizedInputBaseUrl = compactProviderUrl(url);
  const rootBaseUrl = stripProviderApiVersion(normalizedInputBaseUrl);
  const anthropicBaseUrl = rootBaseUrl;
  const anthropicBaseUrlCandidates = shouldProbeAnthropicPrefixFallback(anthropicBaseUrl)
    ? uniqueProviderUrls([anthropicBaseUrl, appendProviderPathSegment(anthropicBaseUrl, "anthropic")])
    : [anthropicBaseUrl];
  const openaiBaseUrl = normalizedInputBaseUrl;
  const openaiBaseUrlCandidates = shouldProbeOpenAiV1Fallback(openaiBaseUrl)
    ? uniqueProviderUrls([openaiBaseUrl, ensureProviderApiVersion(rootBaseUrl, "v1")])
    : [openaiBaseUrl];

  return {
    anthropicBaseUrl,
    anthropicBaseUrlCandidates,
    geminiBaseUrl: normalizedInputBaseUrl,
    normalizedInputBaseUrl,
    openaiBaseUrl,
    openaiBaseUrlCandidates,
    raw,
    rootBaseUrl
  };
}

export function normalizeProviderBaseUrl(value: string, protocol?: GatewayProviderProtocol): string {
  const raw = value.trim();
  if (!raw) {
    return "";
  }

  // When the base URL already carries the full endpoint path matching the
  // selected protocol (e.g. ``https://api.deepseek.com/chat/completions`` for
  // openai_chat_completions), keep it verbatim. Some upstreams have no ``/v1``
  // segment, and stripping the path here would force ``/v1`` back on at request
  // time. We only preserve when the suffix matches ``protocol`` so a mismatched
  // path still gets normalized (the backend would otherwise append again).
  if (protocol && protocol !== "gemini_interactions" && providerBaseUrlEndsWithProtocolEndpoint(raw, protocol)) {
    return raw.replace(/[?#].*$/, "").replace(/\/+$/, "");
  }

  try {
    const parsed = parseProviderBaseUrl(raw);
    return protocol ? providerBaseUrlForProtocol(parsed, protocol) : parsed.normalizedInputBaseUrl;
  } catch {
    return normalizeProviderBaseUrlText(raw, protocol);
  }
}

function providerBaseUrlForProtocol(parsed: ParsedProviderBaseUrl, protocol: GatewayProviderProtocol): string {
  if (protocol === "openai_responses" || protocol === "openai_chat_completions") {
    return parsed.openaiBaseUrl;
  }

  if (protocol === "anthropic_messages") {
    return parsed.anthropicBaseUrl;
  }

  return parsed.geminiBaseUrl;
}

export function normalizeProviderEndpointBaseUrl(
  value: string,
  wire: ProviderEndpointProtocol,
  urlMode: ProviderUrlMode
): string {
  const trimmed = value.trim();
  // 决策 Base 只清理空白/尾斜杠，路径由运行时追加；Full 原样保留。
  if (wire === "openai_decisions" || wire === "systemone") {
    return urlMode === "full" ? trimmed : trimmed.replace(/\/+$/, "");
  }
  // Gemini GenerateContent 的 URL 含动态 {model}:action，Full 无法表达；
  // 即使导入 full 也按 Base 归一。Interactions 的 Full 则保留 query 原样。
  if (wire === "gemini_generate_content" || urlMode !== "full") {
    return normalizeProviderBaseUrl(trimmed, wire);
  }
  return trimmed;
}

/** 在 Base/Full 之间切换时迁移地址，避免把暂时无效的中间态持久化。 */
export function providerEndpointUrlForMode(
  value: string,
  wire: ProviderEndpointProtocol,
  urlMode: ProviderUrlMode
): string {
  const trimmed = value.trim();
  if (wire !== "gemini_interactions" || !trimmed) {
    return trimmed;
  }
  if (urlMode === "base") {
    return normalizeProviderEndpointBaseUrl(trimmed, wire, "base");
  }
  try {
    const url = new URL(providerUrlWithDefaultScheme(trimmed));
    if (!url.pathname.replace(/\/+$/, "").endsWith("/interactions")) {
      url.pathname = `${url.pathname.replace(/\/+$/, "")}/interactions`;
    }
    return url.toString();
  } catch {
    return trimmed;
  }
}

/** 返回可直接交给 i18n 的校验错误；空地址允许清空，不在此处拦截。 */
export function providerEndpointUrlError(
  value: string,
  wire: ProviderEndpointProtocol,
  urlMode: ProviderUrlMode
): string | undefined {
  const trimmed = value.trim();
  if (wire !== "gemini_interactions" || urlMode !== "full" || !trimmed) {
    return undefined;
  }
  if (trimmed.includes("#")) {
    return "Gemini Interactions Full URL cannot include a fragment.";
  }
  try {
    const url = new URL(providerUrlWithDefaultScheme(trimmed));
    if (!url.pathname.endsWith("/interactions")) {
      return "Gemini Interactions Full URL must end with /interactions.";
    }
  } catch {
    return "Enter a valid URL.";
  }
  return undefined;
}

export function providerUrlWithDefaultScheme(value: string): string {
  if (/^[a-z][a-z0-9+.-]*:\/\//i.test(value)) {
    return value;
  }

  if (/^(localhost|127\.|0\.0\.0\.0|\[::1\])/i.test(value)) {
    return `http://${value}`;
  }

  return `https://${value}`;
}

export function compactProviderUrl(url: URL): string {
  const value = url.toString();
  return value.endsWith("/") ? value.slice(0, -1) : value;
}

function stripProviderEndpointPath(pathname: string): string {
  const pathnameWithoutSlash = pathname.replace(/\/+$/, "") || "/";
  const rules: Array<[RegExp, string]> = [
    [/\/v1\/chat\/completions$/i, "/v1"],
    [/\/chat\/completions$/i, ""],
    [/\/v1\/responses$/i, "/v1"],
    [/\/responses$/i, ""],
    [/\/v1\/messages$/i, "/v1"],
    [/\/messages$/i, ""],
    [/\/v1beta\/models\/[^/]+:(generateContent|streamGenerateContent)$/i, "/v1beta"],
    [/\/v1\/models\/[^/]+:(generateContent|streamGenerateContent)$/i, "/v1"],
    [/\/v1beta\/interactions(?:\/[^/]+(?:\/cancel)?)?$/i, "/v1beta"],
    [/\/v1\/interactions(?:\/[^/]+(?:\/cancel)?)?$/i, "/v1"],
    [/\/interactions(?:\/[^/]+(?:\/cancel)?)?$/i, ""],
    [/\/v1beta\/models$/i, "/v1beta"],
    [/\/v1\/models$/i, "/v1"],
    [/\/models$/i, ""]
  ];

  for (const [pattern, replacement] of rules) {
    if (pattern.test(pathnameWithoutSlash)) {
      const next = pathnameWithoutSlash.replace(pattern, replacement);
      return next || "/";
    }
  }

  return pathnameWithoutSlash;
}

function stripProviderApiVersion(value: string): string {
  const url = new URL(value);
  url.pathname = url.pathname.replace(/\/(v1|v1beta)$/i, "") || "/";
  return compactProviderUrl(url);
}

function stripNestedProviderApiVersion(pathname: string): string {
  return pathname.replace(/(\/v[0-9][a-z0-9-]*)\/v1$/i, "$1") || "/";
}

function shouldProbeOpenAiV1Fallback(value: string): boolean {
  const url = new URL(value);
  const pathname = url.pathname.replace(/\/+$/, "");
  return !/\/v[0-9][a-z0-9-]*$/i.test(pathname);
}

function shouldProbeAnthropicPrefixFallback(value: string): boolean {
  const url = new URL(value);
  const segments = url.pathname
    .split("/")
    .map((segment) => segment.trim().toLowerCase())
    .filter(Boolean);
  return !segments.includes("anthropic");
}

function ensureProviderApiVersion(value: string, version: "v1"): string {
  const url = new URL(value);
  const pathname = url.pathname.replace(/\/+$/, "");
  if (new RegExp(`/${version}$`, "i").test(pathname)) {
    return compactProviderUrl(url);
  }
  url.pathname = `${pathname}/${version}`.replace(/\/{2,}/g, "/");
  return compactProviderUrl(url);
}

function appendProviderPathSegment(value: string, segment: string): string {
  const url = new URL(value);
  const pathname = url.pathname.replace(/\/+$/, "");
  url.pathname = `${pathname}/${segment}`.replace(/\/{2,}/g, "/");
  return compactProviderUrl(url);
}

function uniqueProviderUrls(values: string[]): string[] {
  return values.filter((value, index) => values.indexOf(value) === index);
}

function normalizeProviderBaseUrlText(value: string, protocol?: GatewayProviderProtocol): string {
  const normalized = value
    .trim()
    .replace(/[?#].*$/, "")
    .replace(/\/+$/, "");

  // Same preservation as normalizeProviderBaseUrl: keep a full endpoint path
  // that matches the selected protocol (fallback path for unparseable input).
  if (protocol && protocol !== "gemini_interactions" && providerBaseUrlEndsWithProtocolEndpoint(normalized, protocol)) {
    return normalized;
  }

  if (protocol === "openai_chat_completions") {
    return normalized.replace(/\/chat\/completions$/i, "").replace(/\/responses$/i, "");
  }
  if (protocol === "openai_responses") {
    return normalized.replace(/\/responses$/i, "").replace(/\/chat\/completions$/i, "");
  }
  if (protocol === "anthropic_messages") {
    return normalized.replace(/\/v1\/messages$/i, "").replace(/\/messages$/i, "").replace(/\/v1$/i, "");
  }
  if (protocol === "gemini_generate_content") {
    return normalized
      .replace(/\/v1beta\/models\/[^/]+:(generateContent|streamGenerateContent)$/i, "/v1beta")
      .replace(/\/v1\/models\/[^/]+:(generateContent|streamGenerateContent)$/i, "/v1")
      .replace(/\/v1beta\/models$/i, "/v1beta")
      .replace(/\/v1\/models$/i, "/v1");
  }
  if (protocol === "gemini_interactions") {
    return normalized
      .replace(/\/v1beta\/interactions$/i, "/v1beta")
      .replace(/\/v1\/interactions$/i, "/v1")
      .replace(/\/interactions$/i, "");
  }

  return normalized;
}
