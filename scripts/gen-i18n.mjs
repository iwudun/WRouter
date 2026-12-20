#!/usr/bin/env node
// 从现有前端 TS 源码生成 Rust 侧 i18n 表（方案 20261219_02 D7 / §5.1）。
//
// 职责：
//   1. 解析 frontend/src/pages/home/shared/i18n/copy.{zh,en}.ts 的双语词表；
//   2. 扫描 frontend/src 下 TS/TSX 里**被引用**的源键（字面量许可 + t("…") 实参），
//      只收在用的词条（未引用的 800 余条历史残留直接剔除）；
//      桌面壳新增文案放 desktop/src/ui/i18n/extra.json（显式 ID + 中英），一并生成；
//   3. 生成 desktop/src/ui/i18n/{keys,zh,en}.rs：
//        - keys.rs：稳定 ID 的 `TextKey` 枚举 + ALL；
//        - zh.rs / en.rs：`match` 穷尽匹配（缺任何一种语言即编译失败）；
//   4. 输出中文缺译清单；存在缺译时退出码 1 且不写文件（补齐源词表后再生成）。
//
// 生成物此后手工维护；脚本只在前端删除（P10）前保留。
//
// 用法：node scripts/gen-i18n.mjs [--check]
//   --check  只校验生成物是否与当前词表一致（不写文件）

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const projectRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const i18nDir = path.join(projectRoot, "frontend/src/pages/home/shared/i18n");
const srcDir = path.join(projectRoot, "frontend/src");
const outDir = path.join(projectRoot, "desktop/src/ui/i18n");
const extraFile = path.join(outDir, "extra.json");
const checkOnly = process.argv.includes("--check");

const log = (message) => console.error(`[gen-i18n] ${message}`);
const fail = (message) => {
  console.error(`[gen-i18n] ERROR: ${message}`);
  process.exit(1);
};

// ---------------------------------------------------------------------------
// 1. 读词表（copy.*.ts 是纯对象字面量：去掉 import/类型标注后可直接求值）
// ---------------------------------------------------------------------------
function loadCopy(file) {
  const source = fs.readFileSync(path.join(i18nDir, file), "utf8");
  const marker = source.indexOf("= {");
  if (marker < 0) fail(`${file} 结构漂移：找不到 "= {"`);
  const start = source.indexOf("{", marker);
  const end = source.lastIndexOf("}");
  try {
    return (0, eval)(`(${source.slice(start, end + 1)})`);
  } catch (error) {
    fail(`${file} 解析失败：${error.message}`);
  }
}

const zhCopy = loadCopy("copy.zh.ts");
const enCopy = loadCopy("copy.en.ts");

// ---------------------------------------------------------------------------
// 2. 扫描源码里被引用的字面量
// ---------------------------------------------------------------------------
function walk(dir, out = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) walk(full, out);
    else out.push(full);
  }
  return out;
}

const files = walk(srcDir)
  .filter((file) => /\.(ts|tsx)$/.test(file))
  .filter((file) => !/[\\/]pages[\\/]home[\\/]shared[\\/]i18n[\\/](copy\.|translate\.|index\.|types\.)/.test(file));

function stripComments(source) {
  return source
    .replace(/\/\*[\s\S]*?\*\//g, " ")
    .replace(/(^|[^:])\/\/.*$/gm, "$1");
}

function unescapeLiteral(text) {
  return text
    .replace(/\\n/g, "\n")
    .replace(/\\t/g, "\t")
    .replace(/\\"/g, '"')
    .replace(/\\'/g, "'")
    .replace(/\\\\/g, "\\");
}

function collectLiterals() {
  const literals = new Set();
  const tArguments = new Set();
  for (const file of files) {
    const source = stripComments(fs.readFileSync(file, "utf8"));
    const stringRe = /(["'`])((?:\\.|(?!\1)[^\\])*)\1/gs;
    let match;
    while ((match = stringRe.exec(source))) {
      if (!match[2]) continue;
      if (match[2].includes("${")) continue; // 模板插值不是词表键
      literals.add(unescapeLiteral(match[2]));
    }
    const callRe = /\bt\(\s*(["'])((?:\\.|(?!\1)[^\\])*)\1\s*\)/g;
    while ((match = callRe.exec(source))) {
      tArguments.add(unescapeLiteral(match[2]));
    }
  }
  return { literals, tArguments };
}

const { literals, tArguments } = collectLiterals();

const hasCjk = (text) => /[\u3400-\u9fff]/.test(text);

// ---------------------------------------------------------------------------
// 3. 组装「双语对」条目
// ---------------------------------------------------------------------------
const zhText = zhCopy.text ?? {};
const enText = enCopy.text ?? {};
const textKeys = new Set([...Object.keys(zhText), ...Object.keys(enText)]);

/** 英文键缺中文 / 中文键缺英文的真实缺译。 */
const missingZh = new Set();
const missingEn = new Set();

function resolvePair(key) {
  let zh = zhText[key];
  let en = enText[key];
  if (zh === undefined) {
    if (hasCjk(key)) zh = key;
    else missingZh.add(key);
  }
  if (en === undefined) {
    if (hasCjk(key)) missingEn.add(key);
    else en = key;
  }
  return { zh, en };
}

/** 双语对 → 条目；按 (zh, en) 去重，记录源键别名。 */
const entries = [];
const pairIndex = new Map();

function addTextEntry(key) {
  const pair = resolvePair(key);
  if (pair.zh === undefined || pair.en === undefined) return;
  const pairKey = `${pair.zh}\u0000${pair.en}`;
  const existing = pairIndex.get(pairKey);
  if (existing) {
    if (!existing.aliases.includes(key)) existing.aliases.push(key);
    return;
  }
  const entry = { kind: "text", aliases: [key], zh: pair.zh, en: pair.en };
  pairIndex.set(pairKey, entry);
  entries.push(entry);
}

// 被引用：字面量命中任一词表键，或直接作为 t("…") 实参。
for (const key of textKeys) {
  if (literals.has(key) || tArguments.has(key)) addTextEntry(key);
}
for (const key of tArguments) {
  if (!textKeys.has(key) && zhText[key] === undefined && enText[key] === undefined) {
    // 不在词表但在 t("…") 里出现：必须补译，否则两种语言都回落原文。
    const pair = resolvePair(key);
    if (pair.zh === undefined || pair.en === undefined) continue;
    addTextEntry(key);
  }
}

// 结构化小节（navigation / settings / sidebar）全量收入，ID 由字段名决定。
const structured = [
  ["navigation", "Nav"],
  ["settings", "Settings"],
  ["sidebar", "Sidebar"],
];
for (const [section, prefix] of structured) {
  const zhSection = zhCopy[section] ?? {};
  const enSection = enCopy[section] ?? {};
  for (const field of Object.keys(zhSection)) {
    entries.push({
      kind: "structured",
      id: `${prefix}${pascal(field)}`,
      zh: zhSection[field],
      en: enSection[field],
      section,
      field,
    });
  }
}

// ---------------------------------------------------------------------------
// 4. 稳定 ID
// ---------------------------------------------------------------------------
function pascal(text) {
  return String(text)
    .split(/[^A-Za-z0-9]+/)
    .filter(Boolean)
    .map((word) => word[0].toUpperCase() + word.slice(1))
    .join("");
}

function shortHash(text) {
  let hash = 0x811c9dc5;
  for (const ch of text) {
    hash ^= ch.codePointAt(0);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash.toString(16).padStart(8, "0").slice(0, 6);
}

const usedIds = new Map();
function assignId(entry) {
  if (entry.id) {
    ensureUnique(entry, entry.id);
    return;
  }
  // 文本条目：用英文文案派生 PascalCase；纯非 ASCII 时用哈希。
  let base = pascal(entry.en);
  if (!base) base = `Key${shortHash(entry.en)}`;
  if (/^[0-9]/.test(base)) base = `K${base}`;
  if (base.length > 64) base = base.slice(0, 64);
  ensureUnique(entry, base);
}

function ensureUnique(entry, base) {
  let id = base;
  const hash = shortHash(`${entry.zh}\u0000${entry.en}`);
  const suffixed = `${base}${hash[0].toUpperCase()}${hash.slice(1)}`;
  if (usedIds.has(id) && usedIds.get(id) !== entry) {
    id = suffixed;
  }
  let suffix = 2;
  while (usedIds.has(id) && usedIds.get(id) !== entry) {
    id = `${base}${suffix++}`;
  }
  usedIds.set(id, entry);
  entry.id = id;
}

for (const entry of entries) assignId(entry);
// 桌面壳新增、前端词表没有的文案（窗口控制键、壳级提示等）：显式 ID，
// 在自动 ID 分配完之后并入，既不改动既有 ID，冲突时直接报错（不静默改名）。
const extras = fs.existsSync(extraFile) ? JSON.parse(fs.readFileSync(extraFile, "utf8")) : [];
for (const extra of extras) {
  if (
    !extra ||
    typeof extra.id !== "string" ||
    !/^[A-Za-z][A-Za-z0-9]*$/.test(extra.id) ||
    typeof extra.zh !== "string" ||
    typeof extra.en !== "string"
  ) {
    fail(`extra.json 词条结构非法: ${JSON.stringify(extra)}`);
  }
  if (usedIds.has(extra.id)) {
    fail(`extra.json 的 ID 与既有词条冲突：${extra.id}`);
  }
  const entry = {
    kind: "extra",
    id: extra.id,
    zh: extra.zh,
    en: extra.en,
    aliases: [`extra.json#${extra.id}`]
  };
  usedIds.set(entry.id, entry);
  entries.push(entry);
}
if (entries.some((entry) => !entry.id)) fail("存在未分配 ID 的词条");

// ---------------------------------------------------------------------------
// 5. 缺译报告
// ---------------------------------------------------------------------------
if (missingZh.size > 0 || missingEn.size > 0) {
  if (missingZh.size > 0) {
    log(`中文缺译 ${missingZh.size} 条（英文源键在 zh 词表里没有译文）：`);
    for (const key of [...missingZh].sort()) console.log(`  zh?  ${JSON.stringify(key)}`);
  }
  if (missingEn.size > 0) {
    log(`英文缺译 ${missingEn.size} 条（中文源键在 en 词表里没有译文）：`);
    for (const key of [...missingEn].sort()) console.log(`  en?  ${JSON.stringify(key)}`);
  }
  fail("词表不完整：补齐 frontend/src/pages/home/shared/i18n/copy.*.ts 后重新生成");
}

// ---------------------------------------------------------------------------
// 6. 生成 Rust
// ---------------------------------------------------------------------------
function rustString(text) {
  return `"${String(text)
    .replace(/\\/g, "\\\\")
    .replace(/"/g, '\\"')
    .replace(/\n/g, "\\n")
    .replace(/\r/g, "\\r")
    .replace(/\t/g, "\\t")}"`;
}

function docComment(entry) {
  const label =
    entry.kind === "structured"
      ? `${entry.section}.${entry.field}`
      : entry.aliases.map((alias) => JSON.stringify(alias)).join(" / ");
  return label.replace(/\*\//g, "* /").replace(/\r?\n/g, " ");
}

const sorted = [...entries].sort((a, b) => a.id.localeCompare(b.id));

const keysLines = [
  "//! 由 `scripts/gen-i18n.mjs` 从 `frontend/src/pages/home/shared/i18n` 生成，请勿手改。",
  "//!",
  "//! 稳定 ID 的文案枚举：只收被前端源码引用的词条（未引用的历史残留已剔除）。",
  "",
  "#[rustfmt::skip]",
  "#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]",
  "pub enum TextKey {",
  ...sorted.map((entry) => `    /// ${docComment(entry)}\n    ${entry.id},`),
  "}",
  "",
  "#[rustfmt::skip]",
  "impl TextKey {",
  "    /// 全部稳定 ID（生成器按 ID 排序）。",
  `    pub const ALL: &'static [TextKey] = &[ ${sorted.map((entry) => `TextKey::${entry.id}`).join(", ")} ];`,
  "}",
  "",
];
const zhLines = [
  "//! 中文文案表（由 `scripts/gen-i18n.mjs` 生成，请勿手改）。",
  "//!",
  "//! 每个 `TextKey` 在此穷尽匹配：新增 ID 不补译文则编译失败（D7）。",
  "",
  "use super::keys::TextKey;",
  "",
  "#[rustfmt::skip]",
  "pub const fn text(key: TextKey) -> &'static str {",
  "    match key {",
  ...sorted.map((entry) => `        TextKey::${entry.id} => ${rustString(entry.zh)},`),
  "    }",
  "}",
  "",
];
const enLines = [
  "//! 英文文案表（由 `scripts/gen-i18n.mjs` 生成，请勿手改）。",
  "//!",
  "//! 每个 `TextKey` 在此穷尽匹配：新增 ID 不补译文则编译失败（D7）。",
  "",
  "use super::keys::TextKey;",
  "",
  "#[rustfmt::skip]",
  "pub const fn text(key: TextKey) -> &'static str {",
  "    match key {",
  ...sorted.map((entry) => `        TextKey::${entry.id} => ${rustString(entry.en)},`),
  "    }",
  "}",
  "",
];

const outputs = [
  ["keys.rs", keysLines.join("\n")],
  ["zh.rs", zhLines.join("\n")],
  ["en.rs", enLines.join("\n")],
];

let drifted = false;
for (const [name, content] of outputs) {
  const target = path.join(outDir, name);
  const existing = fs.existsSync(target) ? fs.readFileSync(target, "utf8") : null;
  if (existing === content) continue;
  if (checkOnly) {
    log(`drift ${path.relative(projectRoot, target)}`);
    drifted = true;
  } else {
    fs.mkdirSync(outDir, { recursive: true });
    fs.writeFileSync(target, content, "utf8");
    log(`wrote ${path.relative(projectRoot, target)}`);
  }
}

if (checkOnly) {
  if (drifted) fail("生成物与词表不一致：请运行 node scripts/gen-i18n.mjs");
  log(`ok：${sorted.length} 个 TextKey 与源码词表一致`);
} else {
  log(
    `生成 ${sorted.length} 个 TextKey（text ${sorted.filter((e) => e.kind === "text").length}，structured ${sorted.filter((e) => e.kind === "structured").length}）`
  );
}
