import { describe, expect, it } from "vitest";
import { normalizeProviderBaseUrl, normalizeProviderEndpointBaseUrl } from "@/lib/url";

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
