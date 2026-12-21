#!/usr/bin/env node
// WRouter 能力元数据一致性校验（方案 20261219_02 §3.5 / P10 契约收敛）。
//
// 契约收敛为三点校验：
//   1. contracts/wrouter-capabilities.json 的 managementRpc ↔ 后端 RPC 注册表（dispatch）
//   2. 桌面客户端方法表（desktop/src/client/management.rs 的 ApiMethod）⊆ JSON.managementRpc
//
// 用法: node scripts/validate-capabilities.mjs
// 返回: 0 = 一致;1 = 存在差异(输出差异明细)

import { readFileSync } from "node:fs";
import { resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const CAPABILITIES = resolve(ROOT, "contracts", "wrouter-capabilities.json");
const RUST_DISPATCH = resolve(ROOT, "backend", "crates", "wr-server", "src", "admin", "config.rs");
const DESKTOP_CLIENT = resolve(ROOT, "desktop", "src", "client", "management.rs");

const failures = [];

function check(name, detail, actual, expected) {
  const diffActual = [...actual].filter((x) => !expected.has(x));
  const diffExpected = [...expected].filter((x) => !actual.has(x));
  if (diffActual.length || diffExpected.length) {
    failures.push(`[${name}] ${detail}`);
    if (diffExpected.length) failures.push(`  JSON 有、代码无：${diffExpected.sort().join(", ")}`);
    if (diffActual.length) failures.push(`  代码有、JSON 无：${diffActual.sort().join(", ")}`);
  } else {
    console.log(`✓ ${name}：${actual.size} 项一致`);
  }
}

function extractSet(text, pattern) {
  const set = new Set();
  for (const match of text.matchAll(pattern)) set.add(match[1]);
  return set;
}

// ---- 来源 1：JSON 契约 ----
const caps = JSON.parse(readFileSync(CAPABILITIES, "utf8"));
const jsonRpc = new Set(caps.managementRpc);

// ---- 来源 2：后端 RPC 注册表（Rust dispatch） ----
// 以 wr-server 的 admin dispatch match 为权威;逐行取 `=>` 之前的带引号
// 标识,天然覆盖 `"a" | "b" => ...` 多臂与 `{` 换行臂。
const dispatchSrc = readFileSync(RUST_DISPATCH, "utf8");
const dispatchStart = dispatchSrc.indexOf("async fn dispatch");
if (dispatchStart < 0) {
  console.error(`未找到 "async fn dispatch"(Rust 注册表结构漂移?请检查 ${RUST_DISPATCH})`);
  process.exit(1);
}
const dispatchBody = dispatchSrc.slice(dispatchStart, dispatchSrc.indexOf("\n}\n", dispatchStart));
const backendRpc = new Set();
for (const line of dispatchBody.split("\n")) {
  if (!line.includes("=>")) continue;
  for (const match of line.split("=>")[0].matchAll(/"([a-zA-Z][a-zA-Z0-9]*)"/g)) {
    backendRpc.add(match[1]);
  }
}
if (backendRpc.size === 0) {
  console.error("Rust dispatch 注册表提取为空(解析逻辑与源码结构漂移?)");
  process.exit(1);
}

// ---- 来源 3：CPUI 桌面壳客户端方法表（desktop/src/client/management.rs）----
// `ApiMethod::name` 的每个 match 臂给出线格式方法名；界面调用面 = 这 23 个方法。
const desktopClientSrc = readFileSync(DESKTOP_CLIENT, "utf8");
const desktopClientMethods = extractSet(
  desktopClientSrc,
  /ApiMethod::[A-Za-z0-9_]+\s*=>\s*"([a-zA-Z][a-zA-Z0-9]*)"/g,
);
if (desktopClientMethods.size === 0) {
  console.error(`未找到桌面客户端方法表（结构漂移?请检查 ${DESKTOP_CLIENT}）`);
  process.exit(1);
}

// ---- 校验 ----
check("JSON.managementRpc ↔ 后端注册表", "RPC 方法集合漂移", backendRpc, jsonRpc);

const desktopMissing = [...desktopClientMethods].filter((x) => !jsonRpc.has(x));
if (desktopMissing.length) {
  failures.push(`[桌面客户端方法表 ⊆ JSON.managementRpc] ${desktopMissing.length} 项不在 JSON`);
  failures.push(`  ${desktopMissing.sort().join(", ")}`);
} else {
  console.log(`✓ 桌面客户端方法表 ⊆ JSON.managementRpc：${desktopClientMethods.size} 项均在 JSON`);
}

if (failures.length) {
  console.error("\n❌ 能力元数据校验失败：");
  console.error(failures.join("\n"));
  process.exit(1);
}
console.log("\n✓ 三点一致：契约 JSON ↔ 后端 RPC ↔ 桌面客户端方法表");
