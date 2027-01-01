/**
 * WRouter 构建产物清理器（只清历史，不动当前产物与调试信息）.
 *
 * 背景：Cargo.lock / 依赖 / feature 变动会让所有下游单元换一个 metadata hash，
 * 旧 hash 的 exe/pdb/rlib 原地保留不删（实测 8 天攒了 54 GB）；incremental 每次
 * 重编每个 crate 新增一个会话目录（8 天 28 GB）。本脚本只删这几类「历史」：
 *   1. <target>/…/deps 下带 hash 后缀的文件，同一「目标名 + 版本 + 扩展名」只留
 *      mtime 最新一份（版本取自同名 .d 的 registry 源路径，避免把并存的多版本
 *      依赖如 windows-sys 0.52/0.59/0.61 误判为旧副本）；
 *   2. 版本已不在当前 Cargo.lock 里的 registry 产物（依赖升级/移除后的「死版本」，
 *      它们没有同组新版本可对照，靠规则 1 永远清不掉）；
 *   3. <target>/…/incremental 下同一 crate 只留 mtime 最新的会话目录
 *      （build_script_build 会话不动：所有 build script 都叫这个名，留最新会误删）。
 * 扫描根：desktop/target、backend/target，以及存在时的 desktop/target-verify、
 * backend/target-verify（调试实例占用 exe 时跑测试/clippy 的独立 target-dir）。
 * 保留的是完整 debuginfo 产物（不改任何 profile 配置），不影响故障定位；即使
 * 判错（留下的不是当前 hash），cargo 也只会重编那一个单元，不会出错。
 *
 * 用法：
 *   node scripts/clean-target.mjs             # dry-run：只列出要删什么、能回收多少
 *   node scripts/clean-target.mjs --apply     # 真删
 *   node scripts/clean-target.mjs --force     # 有 cargo/rustc 在跑时也执行（默认拒绝）
 */

import { existsSync, readdirSync, readFileSync, rmSync, statSync, unlinkSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { dirname, extname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = dirname(fileURLToPath(import.meta.url));
const projectRoot = resolve(__dirname, "..");

const KNOWN_ARGS = new Set(["--apply", "--force"]);
const args = process.argv.slice(2);
const unknownArgs = args.filter((a) => !KNOWN_ARGS.has(a));
if (unknownArgs.length > 0) {
  console.error(`[clean-target] 未知参数: ${unknownArgs.join(" ")}（可用: --apply --force）`);
  process.exit(1);
}
const apply = args.includes("--apply");
const force = args.includes("--force");

const TARGETS = [
  { rel: "desktop/target", lock: "desktop/Cargo.lock" },
  { rel: "desktop/target-verify", lock: "desktop/Cargo.lock", optional: true },
  { rel: "backend/target", lock: "backend/Cargo.lock" },
  { rel: "backend/target-verify", lock: "backend/Cargo.lock", optional: true },
];
// deps 产物文件名后缀："-<16 位十六进制 metadata hash>"（如 settings_prefs-74eefca9c519d82d.exe）
const HASH_SUFFIX = /-[0-9a-f]{16}$/;
// incremental 会话目录后缀："-<10~16 位小写字母数字会话 id>"（如 wrouter_desktop-2l4e3w2xgsvfr）
const SESSION_SUFFIX = /-[0-9a-z]{10,16}$/;
// 所有 build script 的 incremental 会话都叫 build_script_build-<id>，不能按名分组留最新
const BUILD_SCRIPT_SESSION = "build_script_build";

function log(msg) {
  console.log(`[clean-target] ${msg}`);
}

function fmtBytes(n) {
  if (n >= 1024 ** 3) return `${(n / 1024 ** 3).toFixed(2)} GB`;
  if (n >= 1024 ** 2) return `${(n / 1024 ** 2).toFixed(1)} MB`;
  if (n >= 1024) return `${(n / 1024).toFixed(0)} KB`;
  return `${n} B`;
}

// 与并发构建抢文件（删到正在写的产物）不值得，默认检测到 cargo/rustc 就拒绝；
// 其他项目的构建也会命中，所以给了 --force 逃生口。
function runningRustProcesses() {
  const names =
    process.platform === "win32"
      ? ["cargo.exe", "rustc.exe", "clippy-driver.exe"]
      : ["cargo", "rustc", "clippy-driver"];
  const running = [];
  for (const name of names) {
    try {
      if (process.platform === "win32") {
        const out = execFileSync("tasklist", ["/NH", "/FI", `IMAGENAME eq ${name}`], {
          encoding: "utf8",
          windowsHide: true,
        });
        if (out.toLowerCase().includes(name.toLowerCase())) running.push(name);
      } else {
        execFileSync("pgrep", ["-x", name], { stdio: "ignore" });
        running.push(name);
      }
    } catch {
      // 未运行：pgrep 退出码 1；tasklist 无匹配时仍返回 0 但输出不含进程名
    }
  }
  return running;
}

function findDirs(root, name, depth = 0) {
  const found = [];
  let entries;
  try {
    entries = readdirSync(root, { withFileTypes: true });
  } catch {
    return found;
  }
  for (const entry of entries) {
    if (!entry.isDirectory()) continue;
    const path = join(root, entry.name);
    if (entry.name === name) {
      found.push(path);
      continue;
    }
    if (depth < 4) found.push(...findDirs(path, name, depth + 1));
  }
  return found;
}

function dirSize(path) {
  let total = 0;
  let entries;
  try {
    entries = readdirSync(path, { withFileTypes: true });
  } catch {
    return 0;
  }
  for (const entry of entries) {
    const p = join(path, entry.name);
    try {
      if (entry.isDirectory()) total += dirSize(p);
      else if (entry.isFile()) total += statSync(p).size;
    } catch {
      // 文件在遍历中消失：忽略该项
    }
  }
  return total;
}

function pickNewestPerGroup(groups) {
  const remove = [];
  for (const list of groups.values()) {
    if (list.length < 2) continue;
    list.sort((a, b) => b.mtimeMs - a.mtimeMs || a.name.localeCompare(b.name));
    remove.push(...list.slice(1));
  }
  return remove;
}

// Cargo.lock 里当前解析到的全部 (name, version)；deps 文件名用下划线、lock 用连字符，
// 统一成下划线。lock 缺失/读不到时返回 null（跳过死版本清理，其余规则照常）。
const lockCache = new Map();
function loadLockSet(lockRel) {
  if (lockCache.has(lockRel)) return lockCache.get(lockRel);
  let set = null;
  try {
    const content = readFileSync(resolve(projectRoot, lockRel), "utf8");
    set = new Set();
    const re = /\[\[package\]\]\s*\r?\nname = "([^"]+)"\s*\r?\nversion = "([^"]+)"/g;
    for (const match of content.matchAll(re)) {
      set.add(`${match[1].replace(/-/g, "_")}@${match[2]}`);
    }
  } catch {
    set = null;
  }
  lockCache.set(lockRel, set);
  return set;
}

// deps 产物文件名只有 metadata hash、没有版本号；包名与版本从同名 .d 的源路径里取
// （registry 依赖形如 ...\registry\src\<index>\<package>-<version>\src\lib.rs）。
// 注意包名不等于产物名：如 rustls-webpki 的 lib target 叫 webpki（deps 里是
// webpki-<hash>.rlib），所以死版本比对必须用 .d 里的包名，不能用产物名。
// path 依赖 / 测试目标取不到，返回 { pkg: "", version: "" }（它们单版本，按产物名归组）。
function crateSourceOf(depsDir, stem, cache) {
  if (cache.has(stem)) return cache.get(stem);
  const source = { pkg: "", version: "" };
  // rlib/rmeta 的文件名带 "lib" 前缀，而 .d 不带（libfoo-<hash>.rlib ↔ foo-<hash>.d），两种都试
  const dStems = stem.startsWith("lib") ? [stem, stem.slice(3)] : [stem];
  for (const dStem of dStems) {
    try {
      const content = readFileSync(join(depsDir, `${dStem}.d`), "utf8");
      const match = content.match(/registry[\\/]src[\\/][^\\/]+[\\/](.+?)-(\d+\.\d+\.\d+[^\\/]*)[\\/]/);
      if (match) {
        source.pkg = match[1];
        source.version = match[2];
        break;
      }
    } catch {
      // 没有同名 .d（如 pdb/dll 无独立 .d）：按无版本归组
    }
  }
  cache.set(stem, source);
  return source;
}

function planDeps(dir, lockSet) {
  const groups = new Map();
  const versionCache = new Map();
  const remove = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (!entry.isFile()) continue;
    const ext = extname(entry.name);
    const stem = entry.name.slice(0, entry.name.length - ext.length);
    // 无 hash 后缀的文件（顶层硬链接/最终产物等）一律不动
    if (!HASH_SUFFIX.test(stem)) continue;
    const base = stem.replace(HASH_SUFFIX, "");
    const { pkg, version } = crateSourceOf(dir, stem, versionCache);
    const path = join(dir, entry.name);
    const st = statSync(path);
    const item = { path, name: entry.name, size: st.size, mtimeMs: st.mtimeMs };
    // 死版本：registry 产物且 (包名, 版本) 已不在当前 Cargo.lock 里 → 直接删
    if (pkg !== "" && lockSet !== null && !lockSet.has(`${pkg.replace(/-/g, "_")}@${version}`)) {
      remove.push(item);
      continue;
    }
    const key = `${base}\u0000${version}\u0000${ext}`;
    const list = groups.get(key) ?? [];
    list.push(item);
    groups.set(key, list);
  }
  remove.push(...pickNewestPerGroup(groups));
  return remove;
}

function planIncremental(dir) {
  const groups = new Map();
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const key = entry.name.replace(SESSION_SUFFIX, "");
    // 同名 build script 会话不能互相淘汰（留最新会误删别的 build script 的会话）
    if (key === BUILD_SCRIPT_SESSION) continue;
    const path = join(dir, entry.name);
    const st = statSync(path);
    const list = groups.get(key) ?? [];
    list.push({ path, name: entry.name, size: dirSize(path), mtimeMs: st.mtimeMs });
    groups.set(key, list);
  }
  return pickNewestPerGroup(groups);
}

function tryUnlink(path) {
  try {
    unlinkSync(path);
    return true;
  } catch (error) {
    log(`删除失败: ${relative(projectRoot, path)}（${error.code ?? error.message}）`);
    return false;
  }
}

function tryRemoveDir(path) {
  try {
    rmSync(path, { recursive: true, force: true });
    return true;
  } catch (error) {
    log(`删除失败: ${relative(projectRoot, path)}（${error.code ?? error.message}）`);
    return false;
  }
}

function main() {
  if (!force) {
    const running = runningRustProcesses();
    if (running.length > 0) {
      log(`拒绝执行：检测到正在运行的 ${running.join(", ")}（避免与构建抢文件）；确认与本仓库无关可加 --force`);
      process.exit(2);
    }
  }

  log(apply ? "模式：删除（--apply）" : "模式：dry-run（只统计不删除，加 --apply 执行）");

  let totalBytes = 0;
  let totalFiles = 0;
  let totalDirs = 0;
  let failures = 0;
  const removedItems = [];

  for (const target of TARGETS) {
    const root = resolve(projectRoot, target.rel);
    if (!existsSync(root)) {
      if (!target.optional) log(`${target.rel}: 不存在，跳过`);
      continue;
    }
    const lockSet = loadLockSet(target.lock);
    if (lockSet === null) log(`${target.rel}: 未找到 ${target.lock}，跳过死版本清理`);
    let bytes = 0;
    let files = 0;
    let dirs = 0;

    for (const depsDir of findDirs(root, "deps")) {
      let planned;
      try {
        planned = planDeps(depsDir, lockSet);
      } catch (error) {
        log(`扫描失败: ${relative(projectRoot, depsDir)}（${error.code ?? error.message}）`);
        failures += 1;
        continue;
      }
      for (const f of planned) {
        bytes += f.size;
        files += 1;
        removedItems.push({ size: f.size, label: relative(projectRoot, f.path) });
        if (apply && !tryUnlink(f.path)) failures += 1;
      }
    }

    for (const incDir of findDirs(root, "incremental")) {
      let planned;
      try {
        planned = planIncremental(incDir);
      } catch (error) {
        log(`扫描失败: ${relative(projectRoot, incDir)}（${error.code ?? error.message}）`);
        failures += 1;
        continue;
      }
      for (const d of planned) {
        bytes += d.size;
        dirs += 1;
        removedItems.push({ size: d.size, label: relative(projectRoot, d.path) });
        if (apply && !tryRemoveDir(d.path)) failures += 1;
      }
    }

    log(
      `${target.rel}: ${apply ? "已删除" : "可回收"} ${fmtBytes(bytes)}（deps 旧副本/死版本 ${files} 个文件 + incremental 旧会话 ${dirs} 个目录）`,
    );
    totalBytes += bytes;
    totalFiles += files;
    totalDirs += dirs;
  }

  if (!apply && removedItems.length > 0) {
    log("最大的 10 项：");
    removedItems
      .sort((a, b) => b.size - a.size)
      .slice(0, 10)
      .forEach((it) => log(`  ${fmtBytes(it.size).padStart(9)}  ${it.label}`));
  }

  if (failures > 0) {
    log(`有 ${failures} 项处理失败（可能被占用：先停掉从 target 运行的进程再试）`);
    process.exit(1);
  }

  if (apply) {
    log(`合计已回收 ${fmtBytes(totalBytes)}（${totalFiles} 个文件 + ${totalDirs} 个目录）`);
  } else {
    log(
      `合计可回收 ${fmtBytes(totalBytes)}（${totalFiles} 个文件 + ${totalDirs} 个目录）；dry-run 未删除任何文件，加 --apply 执行`,
    );
  }
}

main();
