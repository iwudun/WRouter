// 20261129_02:新增条目默认命名 —— 供应商/聚合模型共用。
import { describe, expect, it } from "vitest";
import { nextNumberedName } from "@/pages/home/shared/common";

describe("nextNumberedName(点击添加的默认名)", () => {
  it("中文基名编号直接拼接(新增供应商1/2/3)", () => {
    expect(nextNumberedName([], "新增供应商")).toBe("新增供应商1");
    expect(nextNumberedName(["新增供应商1", "新增供应商2"], "新增供应商")).toBe("新增供应商3");
    // 最大编号 +1,不回收中间空号(删掉 1 后仍从 3 起)。
    expect(nextNumberedName(["新增供应商2"], "新增供应商")).toBe("新增供应商3");
  });

  it("英文基名空格分隔(New provider 1)", () => {
    expect(nextNumberedName([], "New provider")).toBe("New provider 1");
    expect(nextNumberedName(["New provider 1", "New provider 2"], "New provider")).toBe("New provider 3");
  });

  it("同名候选大小写不敏感,无关名字不占号", () => {
    expect(nextNumberedName(["new provider 2"], "New provider")).toBe("New provider 3");
    expect(nextNumberedName(["新增供应商价格", "新增供应商"], "新增供应商")).toBe("新增供应商1");
  });

  it("空基名回空串(调用方总是传 i18n 文案)", () => {
    expect(nextNumberedName(["x"], "  ")).toBe("");
  });
});