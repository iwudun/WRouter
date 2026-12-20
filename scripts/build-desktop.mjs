// WRouter Windows 桌面安装包构建（方案 20261219_02 P1 / D12）。
//
// 链路：读取根 package.json 版本 → `cargo build --release`（desktop/ 的
// wrouter-desktop crate，WR_VERSION 注入编译期常量）→ `makensis` 编译
// packaging/wrouter.nsi → 归档安装包与裸 exe 到 build/dist/release-v<版本>/。
//
// NSIS 定位顺序：
//   1. 环境变量 MAKENSIS
//   2. 本机复用的 %LOCALAPPDATA%\tauri\NSIS\makensis.exe（标准 3.13 发行）
//   3. 标准安装目录（choco install nsis）与 PATH（where makensis）
//
// 用法:
//   node scripts/build-desktop.mjs                # 打包到 build/dist/release-v<版本>
//   node scripts/build-desktop.mjs --out <dir>    # 指定输出目录
//   node scripts/build-desktop.mjs --no-bundle    # 只出 exe，不打 NSIS 安装包

import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { createReadStream, existsSync, mkdirSync, statSync, copyFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { platform } from "node:os";

const projectRoot = resolve(import.meta.dirname ?? ".", "..");
const isWindows = platform() === "win32";
const TARGET = "x86_64-pc-windows-msvc";

const log = (m) => console.log(`[build-desktop] ${m}`);
const fail = (m) => {
  console.error(`[build-desktop] ERROR: ${m}`);
  process.exit(1);
};

function run(cmd, args, opts = {}) {
  const result = spawnSync(cmd, args, { stdio: "inherit", ...opts });
  if (result.error) fail(`command failed to start: ${cmd}: ${result.error.message}`);
  if (result.status !== 0) {
    fail(`command failed (exit ${result.status}): ${cmd} ${args.join(" ")}`);
  }
  return result;
}

async function sha256(filePath) {
  return new Promise((resolveHash) => {
    const hash = createHash("sha256");
    const stream = createReadStream(filePath);
    stream.on("data", (chunk) => hash.update(chunk));
    stream.on("end", () => resolveHash(hash.digest("hex").toUpperCase()));
    stream.on("error", () => resolveHash("(sha256 unavailable)"));
  });
}

// ---------------------------------------------------------------------------
// NSIS 工具链定位
// ---------------------------------------------------------------------------
function findMakensis() {
  if (!isWindows) return null;
  const candidates = [];
  if (process.env.MAKENSIS) candidates.push(process.env.MAKENSIS);
  candidates.push(join(process.env.LOCALAPPDATA || "", "tauri", "NSIS", "makensis.exe"));
  candidates.push(join(process.env["ProgramFiles(x86)"] || "C:\\Program Files (x86)", "NSIS", "makensis.exe"));
  candidates.push(join(process.env.ProgramFiles || "C:\\Program Files", "NSIS", "makensis.exe"));
  for (const candidate of candidates) {
    if (candidate && existsSync(candidate)) return candidate;
  }
  const where = spawnSync("where.exe", ["makensis"], { encoding: "utf-8" });
  for (const line of (where.stdout || "").split(/\r?\n/)) {
    const exe = line.trim();
    if (exe && existsSync(exe)) return exe;
  }
  return null;
}

// ---------------------------------------------------------------------------
// Run
// ---------------------------------------------------------------------------
const argv = process.argv.slice(2);
const noBundle = argv.includes("--no-bundle");
const outIdx = argv.indexOf("--out");
const outDirArg = outIdx >= 0 ? argv[outIdx + 1] : null;

async function main() {
  if (!isWindows) fail("Windows 安装包只能在 Windows 上构建");
  const version = JSON.parse(
    await import("node:fs").then((fs) => fs.readFileSync(join(projectRoot, "package.json"), "utf-8")),
  ).version;
  log(`version: ${version}`);
  log(`target: ${TARGET}`);

  const desktopDir = join(projectRoot, "desktop");
  const outDir = resolve(projectRoot, outDirArg || join("build", "dist", `release-v${version}`));
  mkdirSync(outDir, { recursive: true });

  // 1) cargo build --release（WR_VERSION 注入编译期常量 wr_server::VERSION）。
  log("running: cargo build --release --package wrouter-desktop --bin wrouter-desktop");
  run(
    "cargo",
    ["build", "--release", "--package", "wrouter-desktop", "--bin", "wrouter-desktop"],
    { cwd: desktopDir, env: { ...process.env, WR_VERSION: version } },
  );

  const exeCandidates = [
    join(desktopDir, "target", TARGET, "release", "wrouter-desktop.exe"),
    join(desktopDir, "target", "release", "wrouter-desktop.exe"),
  ];
  const exePath = exeCandidates.find((candidate) => existsSync(candidate));
  if (!exePath) fail(`release exe not found in:\n  ${exeCandidates.join("\n  ")}`);
  log(`exe: ${exePath} (${(statSync(exePath).size / 1024 / 1024).toFixed(2)} MB)`);

  // 裸 exe 也拷一份（便于免安装直接跑）。
  const rawCopy = join(outDir, "wrouter-desktop.exe");
  copyFileSync(exePath, rawCopy);

  if (noBundle) {
    log(`--no-bundle: skip NSIS; raw exe -> ${rawCopy}`);
    return;
  }

  // 2) makensis 编译 packaging/wrouter.nsi。
  const makensis = findMakensis();
  if (!makensis) {
    fail(
      "NSIS (makensis) not found. Install NSIS (`choco install nsis`), or set MAKENSIS to makensis.exe\n" +
        "（本机可复用 %LOCALAPPDATA%\\tauri\\NSIS\\makensis.exe，标准 3.13 发行）",
    );
  }
  log(`makensis: ${makensis}`);
  const script = join(projectRoot, "packaging", "wrouter.nsi");
  const capabilities = join(projectRoot, "contracts", "wrouter-capabilities.json");
  const icon = join(projectRoot, "desktop", "assets", "icons", "icon.ico");
  const installer = join(outDir, `WRouter_${version}_x64-setup.exe`);
  run(
    makensis,
    [
      "/INPUTCHARSET", "UTF8",
      `/DWR_VERSION=${version}`,
      `/DEXE_FILE=${exePath}`,
      `/DCAP_FILE=${capabilities}`,
      `/DICON_FILE=${icon}`,
      `/DOUT_FILE=${installer}`,
      script,
    ],
    { cwd: join(projectRoot, "packaging") },
  );
  if (!existsSync(installer)) fail(`installer not produced: ${installer}`);

  console.log("\n========================================");
  console.log("[build-desktop] artifacts:");
  for (const file of [installer, rawCopy]) {
    const size = statSync(file).size;
    console.log(`  ${file}`);
    console.log(`    size:  ${(size / 1024 / 1024).toFixed(2)} MB (${size} bytes)`);
    console.log(`    sha256: ${await sha256(file)}`);
  }
  console.log("========================================");
}

main().catch((err) => {
  console.error("[build-desktop] fatal:", err);
  process.exit(1);
});
