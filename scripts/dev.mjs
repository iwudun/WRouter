// WRouter dev 启动器（方案 20261219_02 P1 / D13）。
//
// P1 起 `npm run dev` 直接启动 CPUI 原生桌面壳（`cargo run -p wrouter-desktop`，
// 后端同进程托管，不再有 vite / WebView2 链路）。
//
// 版本号：本脚本从根 package.json 读 version 并以 WR_VERSION 注入给 cargo
// （`wr_server::VERSION` 是编译期 option_env!，漏注入会退化成 0.0.0-dev）。
//
// Env overrides（均可选，透传给后端 Settings::from_env）：
//   WROUTER_DATA_DIR   数据目录（默认 %APPDATA%\WRouter\data）
//   WROUTER_*_PORT     端口（默认 3460 / 3462 / 3463）
//
// Usage: node scripts/dev.mjs

import { spawn, spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";

const projectRoot = resolve(import.meta.dirname ?? ".", "..");

function readProjectVersion() {
  const pkg = JSON.parse(readFileSync(join(projectRoot, "package.json"), "utf-8"));
  if (typeof pkg.version !== "string" || !/^\d+\.\d+\.\d+(-[\w.]+)?$/.test(pkg.version)) {
    console.error(`[dev] FATAL: 根 package.json 的 version 非法: ${JSON.stringify(pkg.version)}`);
    process.exit(1);
  }
  return pkg.version;
}

function main() {
  const version = readProjectVersion();
  console.log(`[dev] WR_VERSION -> ${version}`);
  console.log("[dev] starting CPUI desktop shell: cargo run -p wrouter-desktop");

  // desktop/.cargo/config.toml 默认固定 Windows msvc；Linux 开发态显式覆盖目标。
  const env = { ...process.env, WR_VERSION: version };
  if (process.platform === "linux" && !env.CARGO_BUILD_TARGET) {
    env.CARGO_BUILD_TARGET = "x86_64-unknown-linux-gnu";
  }

  const children = new Set();
  const child = spawn("cargo", ["run", "-p", "wrouter-desktop"], {
    cwd: join(projectRoot, "desktop"),
    stdio: "inherit",
    env,
    shell: process.platform === "win32",
  });
  children.add(child);

  const stopTree = () => {
    if (child.exitCode !== null || child.signalCode !== null) return;
    if (process.platform === "win32") {
      spawnSync("taskkill", ["/PID", String(child.pid), "/T", "/F"], {
        stdio: "ignore",
        windowsHide: true,
      });
    } else {
      child.kill("SIGTERM");
    }
  };
  for (const signal of ["SIGINT", "SIGTERM", "SIGHUP"]) {
    process.once(signal, () => {
      stopTree();
      process.exit(0);
    });
  }
  process.once("exit", stopTree);

  child.on("exit", (code, signal) => {
    console.log(`[dev] desktop exited code=${code} signal=${signal || "none"}`);
    process.exit(code ?? 0);
  });
  child.on("error", (error) => {
    console.error(`[dev] failed to start cargo: ${error.message}`);
    process.exit(1);
  });
}

main();
