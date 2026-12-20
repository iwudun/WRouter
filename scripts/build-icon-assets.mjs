#!/usr/bin/env node
// 构建期图标资产管线（方案 20261219_02 P3）：把 cpui-icons 没有可接受近似的
// lucide 图标栅格化成位图（`IconSource::Bitmap` 使用）。
//
// 数据源是 `frontend/node_modules/lucide-react` 的图标节点（24 网格、描边 2、
// 圆头圆角，与 cpui-icons 同规格）。输出是白色描边 + 透明底的 alpha 蒙版
// （96×96，24 网格 4 倍超采样），运行时由 `ui::icons` 按主题色着色后交给 CPUI。
//
// 栅格化用本机 Microsoft Edge 无头截图（透明背景），不引入新的 npm 依赖。
// 仅在增删需要栅格化的图标时手动运行：node scripts/build-icon-assets.mjs
// 生成物提交入库：desktop/assets/icons/lucide/*.png

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const projectRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const lucideDir = path.join(projectRoot, "frontend/node_modules/lucide-react/dist/esm/icons");
const outDir = path.join(projectRoot, "desktop/assets/icons/lucide");

// 资产名 → lucide 源文件名（chart-column 为 BarChart3 与 ChartColumn 共用字形）。
const ICONS = [
  ["activity", "activity"],
  ["anchor", "anchor"],
  ["audio-lines", "audio-lines"],
  ["blend", "blend"],
  ["brain", "brain"],
  ["chart-area", "chart-area"],
  ["chart-column", "chart-column"],
  ["chart-no-axes-combined", "chart-no-axes-combined"],
  ["chevrons-down-up", "chevrons-down-up"],
  ["copy-x", "copy-x"],
  ["gauge", "gauge"],
  ["list-plus", "list-plus"],
  ["network", "network"],
  ["server-crash", "server-crash"],
  ["waypoints", "waypoints"]
];

const SIZE = 96;

function findEdge() {
  const candidates = [
    process.env.WROUTER_EDGE,
    "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
    "C:/Program Files/Microsoft/Edge/Application/msedge.exe"
  ].filter(Boolean);
  for (const candidate of candidates) {
    if (fs.existsSync(candidate)) return candidate;
  }
  throw new Error("找不到 Microsoft Edge（可用 WROUTER_EDGE 指定路径）");
}

function readIconNode(file) {
  const source = fs.readFileSync(path.join(lucideDir, `${file}.mjs`), "utf8");
  const start = source.indexOf("const __iconNode = ");
  if (start < 0) throw new Error(`${file}.mjs 结构漂移：找不到 __iconNode`);
  const bodyStart = source.indexOf("[", start);
  const end = source.indexOf("];", bodyStart);
  const literal = source.slice(bodyStart, end + 1);
  return (0, eval)(`(${literal})`);
}

function escapeAttr(value) {
  return String(value).replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;");
}

function svgFor(asset) {
  const nodes = readIconNode(ICONS.find(([name]) => name === asset)[1]);
  const inner = nodes
    .map(([tag, attrs]) => {
      const attrsText = Object.entries(attrs)
        .filter(([key]) => key !== "key")
        .map(([key, value]) => `${key}="${escapeAttr(value)}"`)
        .join(" ");
      return `<${tag} ${attrsText}/>`;
    })
    .join("");
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${SIZE}" height="${SIZE}" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">${inner}</svg>`;
}

const edge = findEdge();
const temp = fs.mkdtempSync(path.join(os.tmpdir(), "wrouter-icons-"));
const profile = path.join(temp, "profile");
fs.mkdirSync(outDir, { recursive: true });

for (const [asset] of ICONS) {
  const html = `<!doctype html><html><head><meta charset="utf-8"><style>html,body{margin:0;padding:0;width:${SIZE}px;height:${SIZE}px;overflow:hidden;background:transparent}svg{display:block}</style></head><body>${svgFor(asset)}</body></html>`;
  const htmlPath = path.join(temp, `${asset}.html`);
  const pngPath = path.join(temp, `${asset}.png`);
  fs.writeFileSync(htmlPath, html, "utf8");
  execFileSync(
    edge,
    [
      "--headless=new",
      "--disable-gpu",
      "--hide-scrollbars",
      "--default-background-color=00000000",
      "--force-device-scale-factor=1",
      `--user-data-dir=${profile}`,
      `--window-size=${SIZE},${SIZE}`,
      `--screenshot=${pngPath}`,
      `file:///${htmlPath.replace(/\\/g, "/")}`
    ],
    { stdio: "ignore" }
  );
  if (!fs.existsSync(pngPath)) throw new Error(`Edge 未生成 ${asset}.png`);
  const bytes = fs.readFileSync(pngPath);
  fs.writeFileSync(path.join(outDir, `${asset}.png`), bytes);
  console.error(`[icons] ${asset}.png (${bytes.length} bytes)`);
}

fs.rmSync(temp, { recursive: true, force: true });
console.error(`[icons] 完成：${ICONS.length} 个位图图标 → ${path.relative(projectRoot, outDir)}`);
