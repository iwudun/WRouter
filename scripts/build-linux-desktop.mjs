// WRouter Linux 桌面壳 AppImage 构建（与 Windows 复用同一个 desktop/ 桌面壳）。
//
// 链路：读取根 package.json 版本 → `cargo zigbuild --release`（desktop/ 的
// wrouter-desktop crate，WR_VERSION 注入编译期常量）→ 组装 AppDir → appimagetool
// 产出 AppImage。
//
// 仅在 Linux 上运行（GitHub Release 的 linux-desktop job 或本机 Linux / WSL）。
// 使用 `cargo zigbuild` 交叉到 glibc 2.28（与桌面 RPM 一致），需要预装
// cargo-zigbuild 与 zig（`cargo install cargo-zigbuild` + zig 0.14+）。
// `desktop/.cargo/config.toml` 默认固定 Windows msvc 目标，这里显式传
// `--target` 覆盖（Cargo 的 CLI --target 优先于配置）。
//
// appimagetool 默认从 GitHub 下载固定版本并校验 SHA-256，缓存到
// `$XDG_CACHE_HOME/wrouter-tools/` 或 `~/.cache/wrouter-tools/`；可用
// `APPIMAGETOOL=/path/to/appimagetool` 覆盖。
//
// 用法:
//   node scripts/build-linux-desktop.mjs            # 输出到 build/dist/release-v<版本>
//   node scripts/build-linux-desktop.mjs --out <dir>

import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  chmodSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  renameSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { homedir, tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";

const projectRoot = resolve(import.meta.dirname ?? ".", "..");
const TARGET = "x86_64-unknown-linux-gnu";
// 与 Linux 桌面 RPM 的 glibc 2.28 基线对齐；zig cc 作为链接器交叉到旧 glibc。
const GLIBC_TARGET = `${TARGET}.2.28`;
const PACKAGE_NAME = "wrouter-desktop";
const APPIMAGE_ARCH = "x86_64";
const APPIMAGETOOL_VERSION = "1.9.1";
const APPIMAGETOOL_URL = `https://github.com/AppImage/appimagetool/releases/download/${APPIMAGETOOL_VERSION}/appimagetool-${APPIMAGE_ARCH}.AppImage`;
const APPIMAGETOOL_SHA256 =
  "ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0";
const APPIMAGE_RUNTIME_VERSION = "20251108";
const APPIMAGE_RUNTIME_URL = `https://github.com/AppImage/type2-runtime/releases/download/${APPIMAGE_RUNTIME_VERSION}/runtime-${APPIMAGE_ARCH}`;
const APPIMAGE_RUNTIME_SHA256 =
  "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d";

const log = (m) => console.log(`[build-linux-desktop] ${m}`);
const fail = (m) => {
  console.error(`[build-linux-desktop] ERROR: ${m}`);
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

function sha256(filePath) {
  return createHash("sha256").update(readFileSync(filePath)).digest("hex").toUpperCase();
}

function sha256Lower(filePath) {
  return createHash("sha256").update(readFileSync(filePath)).digest("hex");
}

function copyRequired(from, to) {
  if (!existsSync(from)) fail(`required file missing: ${from}`);
  mkdirSync(dirname(to), { recursive: true });
  copyFileSync(from, to);
}

function ensureCachedTool({ label, cacheName, url, sha256, overrideEnv, executable = false }) {
  const override = process.env[overrideEnv];
  if (override) {
    const tool = resolve(override);
    if (!existsSync(tool)) fail(`${overrideEnv} not found: ${tool}`);
    log(`using ${label} override: ${tool}`);
    return tool;
  }
  const cacheDir = join(
    process.env.XDG_CACHE_HOME || join(homedir(), ".cache"),
    "wrouter-tools",
  );
  const cacheFile = join(cacheDir, cacheName);
  if (existsSync(cacheFile)) {
    if (sha256Lower(cacheFile) === sha256) {
      log(`using cached ${label}: ${cacheFile}`);
      return cacheFile;
    }
    log(`cached ${label} checksum mismatch, re-downloading: ${cacheFile}`);
    rmSync(cacheFile, { force: true });
  }
  mkdirSync(cacheDir, { recursive: true });
  const partial = `${cacheFile}.download`;
  rmSync(partial, { force: true });
  log(`downloading ${label} -> ${cacheFile}`);
  run("curl", ["-fsSL", "--retry", "3", "--connect-timeout", "20", "-o", partial, url]);
  const actual = sha256Lower(partial);
  if (actual !== sha256) {
    rmSync(partial, { force: true });
    fail(`${label} sha256 mismatch: expected ${sha256}, got ${actual}`);
  }
  renameSync(partial, cacheFile);
  if (executable) chmodSync(cacheFile, 0o755);
  return cacheFile;
}

function ensureAppimagetool() {
  return ensureCachedTool({
    label: `appimagetool ${APPIMAGETOOL_VERSION}`,
    cacheName: `appimagetool-${APPIMAGETOOL_VERSION}-${APPIMAGE_ARCH}.AppImage`,
    url: APPIMAGETOOL_URL,
    sha256: APPIMAGETOOL_SHA256,
    overrideEnv: "APPIMAGETOOL",
    executable: true,
  });
}

function ensureAppimageRuntime() {
  return ensureCachedTool({
    label: `type2-runtime ${APPIMAGE_RUNTIME_VERSION}`,
    cacheName: `runtime-${APPIMAGE_RUNTIME_VERSION}-${APPIMAGE_ARCH}`,
    url: APPIMAGE_RUNTIME_URL,
    sha256: APPIMAGE_RUNTIME_SHA256,
    overrideEnv: "APPIMAGE_RUNTIME",
  });
}

function writeAppRun(appDir) {
  const content = `#!/bin/sh
set -eu
if [ -n "\${APPDIR:-}" ]; then
  ROOT="$APPDIR"
else
  ROOT="$(dirname "$(readlink -f "$0")")"
fi
exec "$ROOT/usr/bin/wrouter-desktop" "$@"
`;
  const appRun = join(appDir, "AppRun");
  writeFileSync(appRun, content);
  chmodSync(appRun, 0o755);
}

function main() {
  if (process.platform !== "linux") {
    fail("Linux 桌面 AppImage 只能在 Linux 上构建（Linux 本机或 WSL）");
  }
  const argv = process.argv.slice(2);
  const outIdx = argv.indexOf("--out");
  const outDirArg = outIdx >= 0 ? argv[outIdx + 1] : null;
  if (outIdx >= 0 && !outDirArg) fail("--out 需要一个输出目录参数");

  const version = JSON.parse(readFileSync(join(projectRoot, "package.json"), "utf-8")).version;
  if (!version) fail("package.json 缺少 version");

  log(`version: ${version}`);
  log(`target: ${GLIBC_TARGET} (glibc 2.28 baseline)`);
  run(process.execPath, [join(projectRoot, "scripts", "sync-version.mjs"), "--check"], {
    cwd: projectRoot,
  });

  const appimagetool = ensureAppimagetool();
  const runtime = ensureAppimageRuntime();

  const desktopDir = join(projectRoot, "desktop");
  const targetDir = process.env.CARGO_TARGET_DIR
    ? resolve(desktopDir, process.env.CARGO_TARGET_DIR)
    : join(desktopDir, "target");
  log("running: cargo zigbuild --release --package wrouter-desktop --bin wrouter-desktop");
  run(
    "cargo",
    [
      "zigbuild",
      "--release",
      "--package",
      PACKAGE_NAME,
      "--bin",
      "wrouter-desktop",
      "--target",
      GLIBC_TARGET,
    ],
    {
      cwd: desktopDir,
      env: { ...process.env, WR_VERSION: version },
    },
  );

  // cargo-zigbuild 目录仍使用归一化后的目标三元组（不带 .2.28）。
  const binary = join(targetDir, TARGET, "release", "wrouter-desktop");
  if (!existsSync(binary)) fail(`release binary not found: ${binary}`);
  log(`binary: ${binary} (${(statSync(binary).size / 1024 / 1024).toFixed(2)} MB)`);

  const outDir = resolve(projectRoot, outDirArg || join("build", "dist", `release-v${version}`));
  mkdirSync(outDir, { recursive: true });

  const stageRoot = mkdtempSync(join(tmpdir(), "wrouter-linux-desktop-"));
  const appDir = join(stageRoot, `${PACKAGE_NAME}.AppDir`);
  try {
    const rootDesktop = join(appDir, "wrouter.desktop");
    const rootIcon = join(appDir, "wrouter.png");
    const binDir = join(appDir, "usr", "bin");
    const shareApplications = join(appDir, "usr", "share", "applications");
    const shareIcons = join(appDir, "usr", "share", "icons", "hicolor", "128x128", "apps");
    const docDir = join(appDir, "usr", "share", "doc", "wrouter-desktop");
    const licensesDir = join(docDir, "licenses");

    copyRequired(binary, join(binDir, "wrouter-desktop"));
    chmodSync(join(binDir, "wrouter-desktop"), 0o755);
    // 能力契约必须与可执行文件同级（backend/mod.rs::resolve_capabilities_file）。
    copyRequired(
      join(projectRoot, "contracts", "wrouter-capabilities.json"),
      join(binDir, "wrouter-capabilities.json"),
    );
    copyRequired(join(projectRoot, "packaging", "wrouter.desktop"), rootDesktop);
    copyRequired(join(projectRoot, "packaging", "wrouter.desktop"), join(shareApplications, "wrouter.desktop"));
    copyRequired(
      join(projectRoot, "desktop", "assets", "icons", "128x128.png"),
      rootIcon,
    );
    copyRequired(
      join(projectRoot, "desktop", "assets", "icons", "128x128.png"),
      join(shareIcons, "wrouter.png"),
    );
    copyFileSync(rootIcon, join(appDir, ".DirIcon"));
    copyRequired(join(projectRoot, "LICENSE"), join(docDir, "LICENSE"));
    copyRequired(
      join(projectRoot, "THIRD_PARTY_NOTICES.md"),
      join(docDir, "THIRD_PARTY_NOTICES.md"),
    );
    const fontDir = join(projectRoot, "desktop", "assets", "fonts");
    for (const name of ["LICENSE-MiSans.txt", "LICENSE.Inter-OFL-1.1.txt", "NOTICE.md"]) {
      copyRequired(join(fontDir, name), join(licensesDir, name));
    }
    writeAppRun(appDir);

    const output = join(outDir, `${PACKAGE_NAME}-${version}-${APPIMAGE_ARCH}.AppImage`);
    rmSync(output, { force: true });
    log(`running: appimagetool ${APPIMAGETOOL_VERSION} --no-appstream`);
    run(
      appimagetool,
      [
        "--appimage-extract-and-run",
        "--no-appstream",
        "--runtime-file",
        runtime,
        appDir,
        output,
      ],
      {
        cwd: stageRoot,
        env: { ...process.env, ARCH: APPIMAGE_ARCH },
      },
    );
    if (!existsSync(output)) fail(`AppImage not produced: ${output}`);
    chmodSync(output, 0o755);

    const size = statSync(output).size;
    console.log("\n========================================");
    console.log("[build-linux-desktop] artifacts:");
    console.log(`  ${output}`);
    console.log(`    size:  ${(size / 1024 / 1024).toFixed(2)} MB (${size} bytes)`);
    console.log(`    sha256: ${sha256(output)}`);
    console.log("========================================");
  } finally {
    rmSync(stageRoot, { recursive: true, force: true });
  }
}

main();
