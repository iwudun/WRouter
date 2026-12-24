// WRouter Linux 桌面壳发行包构建（与 Windows 复用同一个 desktop/ 桌面壳）。
//
// 链路：读取根 package.json 版本 → `cargo zigbuild --release`（desktop/ 的
// wrouter-desktop crate，WR_VERSION 注入编译期常量）→ 组装发行目录 → tar.gz。
//
// 仅在 Linux 上运行（GitHub Release 的 linux-desktop job 或本机 Linux / WSL）。
// 使用 `cargo zigbuild` 交叉到 glibc 2.28（与无界面 RPM 一致），需要预装
// cargo-zigbuild 与 zig（`cargo install cargo-zigbuild` + zig 0.14+）。
// `desktop/.cargo/config.toml` 默认固定 Windows msvc 目标，这里显式传
// `--target` 覆盖（Cargo 的 CLI --target 优先于配置）。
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
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";

const projectRoot = resolve(import.meta.dirname ?? ".", "..");
const TARGET = "x86_64-unknown-linux-gnu";
// 与无界面 Linux RPM 的 glibc 2.28 基线对齐；zig cc 作为链接器交叉到旧 glibc。
const GLIBC_TARGET = `${TARGET}.2.28`;
const PACKAGE_NAME = "wrouter-desktop";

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

function copyRequired(from, to) {
  if (!existsSync(from)) fail(`required file missing: ${from}`);
  mkdirSync(dirname(to), { recursive: true });
  copyFileSync(from, to);
}

function main() {
  if (process.platform !== "linux") {
    fail("Linux 桌面发行包只能在 Linux 上构建（Linux 本机或 WSL）");
  }
  const argv = process.argv.slice(2);
  const outIdx = argv.indexOf("--out");
  const outDirArg = outIdx >= 0 ? argv[outIdx + 1] : null;
  if (outIdx >= 0 && !outDirArg) fail("--out 需要一个输出目录参数");

  const version = JSON.parse(
    readFileSync(join(projectRoot, "package.json"), "utf-8"),
  ).version;
  if (!version) fail("package.json 缺少 version");

  log(`version: ${version}`);
  log(`target: ${GLIBC_TARGET} (glibc 2.28 baseline)`);
  run(process.execPath, [join(projectRoot, "scripts", "sync-version.mjs"), "--check"], {
    cwd: projectRoot,
  });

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

  const folder = `${PACKAGE_NAME}-${version}-linux-x86_64`;
  const stageRoot = mkdtempSync(join(tmpdir(), "wrouter-linux-desktop-"));
  const bundleDir = join(stageRoot, folder);
  try {
    mkdirSync(bundleDir, { recursive: true });

    copyRequired(binary, join(bundleDir, "wrouter-desktop"));
    chmodSync(join(bundleDir, "wrouter-desktop"), 0o755);
    // 能力契约必须与可执行文件同级（backend/mod.rs::resolve_capabilities_file）。
    copyRequired(
      join(projectRoot, "contracts", "wrouter-capabilities.json"),
      join(bundleDir, "wrouter-capabilities.json"),
    );
    copyRequired(
      join(projectRoot, "packaging", "wrouter.desktop"),
      join(bundleDir, "wrouter.desktop"),
    );
    copyRequired(
      join(projectRoot, "desktop", "assets", "icons", "128x128.png"),
      join(bundleDir, "wrouter.png"),
    );
    copyRequired(join(projectRoot, "LICENSE"), join(bundleDir, "LICENSE"));
    copyRequired(
      join(projectRoot, "THIRD_PARTY_NOTICES.md"),
      join(bundleDir, "THIRD_PARTY_NOTICES.md"),
    );
    const fontDir = join(projectRoot, "desktop", "assets", "fonts");
    for (const name of ["LICENSE-MiSans.txt", "LICENSE.Inter-OFL-1.1.txt", "NOTICE.md"]) {
      copyRequired(join(fontDir, name), join(bundleDir, "licenses", name));
    }

    // tar 包不写系统目录；给出直接运行与可选的手工集成命令。
    writeFileSync(
      join(bundleDir, "README-LINUX.txt"),
      `WRouter ${version} - Linux 桌面版

直接运行：
  ./wrouter-desktop

可选：安装到当前用户（应用菜单 + 图标 + 命令）：
  install -Dm755 wrouter-desktop ~/.local/bin/wrouter-desktop
  install -Dm644 wrouter-capabilities.json ~/.local/bin/wrouter-capabilities.json
  install -Dm644 wrouter.desktop ~/.local/share/applications/wrouter.desktop
  install -Dm644 wrouter.png ~/.local/share/icons/hicolor/128x128/apps/wrouter.png

说明：
- 数据目录与无界面后端共用 ~/.wrouter；桌面壳内置后端，会占用 127.0.0.1:3460 / 3462。
- 若已启用 systemd 用户服务 wrouter.service，请先停止它，避免端口冲突：
  systemctl --user disable --now wrouter.service
- 复制 / 文件对话框 / 系统主题依赖图形会话（X11，或 Wayland + XWayland）。
`,
    );

    const archive = join(outDir, `${folder}.tar.gz`);
    run("tar", ["-czf", archive, "-C", stageRoot, folder]);

    const size = statSync(archive).size;
    console.log("\n========================================");
    console.log("[build-linux-desktop] artifacts:");
    console.log(`  ${archive}`);
    console.log(`    size:  ${(size / 1024 / 1024).toFixed(2)} MB (${size} bytes)`);
    console.log(`    sha256: ${sha256(archive)}`);
    console.log("========================================");
  } finally {
    rmSync(stageRoot, { recursive: true, force: true });
  }
}

main();
