import { describe, expect, it } from "vitest";
import {
  normalizeProviderBaseUrl,
  normalizeProviderEndpointBaseUrl,
  providerBaseUrlEndsWithProtocolEndpoint,
  providerEndpointUrlError,
  providerEndpointUrlForMode
} from "@/lib/url";

describe("Gemini Base URL 归一化", () => {
  it.each([
    ["https://host", "https://host"],
    ["https://host/v1", "https://host/v1"],
    ["https://host/v1beta", "https://host/v1beta"],
    ["https://host/gateway/v1beta", "https://host/gateway/v1beta"],
    ["https://host/v1beta/models/gemini-2.5-pro:generateContent", "https://host/v1beta"],
    ["https://host/v1/models/gemini-2.5-pro:streamGenerateContent", "https://host/v1"]
  ])("保留根路径版本段：%s", (input, expected) => {
    expect(normalizeProviderBaseUrl(input, "gemini_generate_content")).toBe(expected);
  });

  it("附加端点即使传入 full 也强制 Base 并保留 v1beta", () => {
    expect(normalizeProviderEndpointBaseUrl(
      "https://host/gateway/v1beta/models/gemini-2.5-pro:generateContent",
      "gemini_generate_content",
      "full"
    )).toBe("https://host/gateway/v1beta");
  });
});

describe("Gemini Interactions URL", () => {
  it.each([
    ["https://host", "https://host"],
    ["https://host/v1", "https://host/v1"],
    ["https://host/v1beta", "https://host/v1beta"],
    ["https://host/gateway/v1beta", "https://host/gateway/v1beta"],
    ["https://host/gateway/v1/interactions", "https://host/gateway/v1"],
    ["https://host/v1beta/interactions?x=1", "https://host/v1beta"],
    ["https://host/custom/interactions", "https://host/custom"]
  ])("Base 归一化保留版本段和自定义前缀：%s", (input, expected) => {
    expect(normalizeProviderBaseUrl(input, "gemini_interactions")).toBe(expected);
    expect(normalizeProviderEndpointBaseUrl(input, "gemini_interactions", "base")).toBe(expected);
  });

  it("识别三种 Interactions 端点后缀", () => {
    expect(providerBaseUrlEndsWithProtocolEndpoint("https://host/v1/interactions", "gemini_interactions")).toBe(true);
    expect(providerBaseUrlEndsWithProtocolEndpoint("https://host/v1beta/interactions", "gemini_interactions")).toBe(true);
    expect(providerBaseUrlEndsWithProtocolEndpoint("https://host/custom/interactions", "gemini_interactions")).toBe(true);
  });

  it("Full 原样保留 query，并接受以 /interactions 结尾的路径", () => {
    const value = " https://host/gateway/v1/interactions?alt=sse&x=1 ";
    expect(normalizeProviderEndpointBaseUrl(value, "gemini_interactions", "full")).toBe(value.trim());
    expect(providerEndpointUrlError(value, "gemini_interactions", "full")).toBeUndefined();
  });

  it("Base/Full 切换会迁移为可保存的地址", () => {
    expect(providerEndpointUrlForMode("https://host/v1beta", "gemini_interactions", "full"))
      .toBe("https://host/v1beta/interactions");
    expect(providerEndpointUrlForMode(
      "https://host/v1beta/interactions?tenant=a",
      "gemini_interactions",
      "base"
    )).toBe("https://host/v1beta");
  });

  it("Full 拒绝错误路径和 fragment", () => {
    expect(providerEndpointUrlError("https://host/v1/other", "gemini_interactions", "full"))
      .toBe("Gemini Interactions Full URL must end with /interactions.");
    expect(providerEndpointUrlError("https://host/v1/interactions#part", "gemini_interactions", "full"))
      .toBe("Gemini Interactions Full URL cannot include a fragment.");
  });
});

describe("决策端点 URL 归一化", () => {
  it("Base 仅 trim/去尾斜杠，不套 Gemini 版本逻辑", () => {
    expect(normalizeProviderEndpointBaseUrl(" https://host/gateway/v1beta/ ", "openai_decisions", "base"))
      .toBe("https://host/gateway/v1beta");
    expect(normalizeProviderEndpointBaseUrl("https://host/systemone/", "systemone", "base"))
      .toBe("https://host/systemone");
  });

  it("Full 仅 trim，路径与 query 原样保留", () => {
    expect(normalizeProviderEndpointBaseUrl(
      " https://host/custom/decisions/?x=1 ",
      "openai_decisions",
      "full"
    )).toBe("https://host/custom/decisions/?x=1");
  });
});
