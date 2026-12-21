# WRouter 发布构建

- **Windows**：CPUI 原生桌面壳(`cargo build --release` + `makensis`)产出 NSIS 安装包 `WRouter_<ver>_x64-setup.exe`(0.3.0 为 17.2MB,裸 exe 45.8MB)。不依赖 WebView2,不携带运行库 DLL。
- **Linux**：纯后端交付,无桌面壳、无网页控制台,只发「单 musl 静态二进制 + systemd 用户单元 + 能力契约」。

> **发布前必读(破坏性变更口径)**:0.3.0 起 Linux 与 Docker 不再提供界面,管理走 HTTP API(见 `docs/reference/08-无界面管理.md`);Windows 安装器更换为 CPUI 实现,自 0.2.6 可原地升级并清理旧前端/VC DLL/WebView2 残留。数据仍只保证**最新数据格式**可用:升级前备份数据目录。

发布目标:

- **Windows:NSIS `.exe`**(`WRouter_<ver>_x64-setup.exe`),内部文件 `wrouter-desktop.exe`(CPUI 原生壳,后端同进程)+ `wrouter-capabilities.json` + `uninstall.exe`。
- **Linux:RPM(纯后端)** —— `/usr/bin/wr-backend`(musl 静态)+ systemd 用户单元 + 能力契约;**无前端 SPA**;无 GTK/WebKit/GPU/共享库依赖。
- Linux NewStartOS / 麒麟 V10(glibc 2.28 基线):RPM 安装后用 systemd 用户服务跑,管理面只提供 HTTP API(`http://127.0.0.1:3462`,令牌在 `~/.wrouter/auth_token`)。
- **Docker**:`packaging/Dockerfile.runtime` 多阶段构建(cargo-zigbuild 产 musl → alpine 基底 + CA 证书 + tzdata);端口 3460 Gateway / 3462 管理面 / 3463 占位;镜像内 `WROUTER_HOST=0.0.0.0` 与 `WROUTER_WEB_HOST=0.0.0.0`,管理 API 可从宿主机映射访问。

## 构建前提

- Node 22 + npm(打包编排、图标与 build-info 脚本;无前端构建)。
- **Windows 构建**:rustup(`backend/rust-toolchain.toml` 锁定 rustc 1.98.0);VS Build Tools 2022 + MSVC target;windows-gnu 宿主另需 WinLibs MinGW(dlltool/as);NSIS 3.x(`choco install nsis`、标准安装目录或 `MAKENSIS` 指定)。
- **Linux 构建**:宿主侧 rustup + cargo-zigbuild + zig(交叉编译 musl);容器只需 rpmbuild(镜像 `wrouter-linux-builder:v2` 已内置 rpmbuild 4.14.3)。**构建镜像是跨应用共享资产 —— 禁止删除 / 裁剪 / 重建**(见 AGENTS.md)。

## 命令

```powershell
# Windows(NSIS):图标 + build-info → cargo build --release → makensis
npm run build:win          # = node scripts/build.mjs --win
npm run build:desktop      # = node scripts/build-desktop.mjs(只出 Windows 安装包)
# 注:--sign 仅为兼容开关(当前无签名流程)

# Linux(rpm 纯后端):宿主 cargo-zigbuild 产 musl → 容器内 rpmbuild
npm run build:linux        # = node scripts/build.mjs --linux(Docker)
npm run build:rpm          # = node scripts/build.mjs --rpm(同 build:linux)
# 注:AppImage 已下线 —— 纯后端无对应形态

# 单独构建后端二进制(不打包安装器;Linux 打包链内部用)
bash packaging/build-backend.sh                  # Linux:musl 静态 → wr-backend
bash packaging/build-rust.sh --target gnu228     # glibc 2.28 备选轨归档
```

产物暂存约定:`backend/dist/electron/`(`wr-backend` + `build-info.json`)只服务 **Linux** 打包链(装配进 `packaging/wrouter.spec`)。Windows 侧不需要独立后端二进制 —— CPUI 壳把 `wr-server` 当 path 依赖**同进程**跑;随包带出的是能力契约(`wrouter-capabilities.json`,壳启动时定位到 exe 同级)。

## Linux RPM 打包链路

```
宿主  node scripts/generate-build-info.mjs        → build/build-info.json
宿主  packaging/build-backend.sh                  → musl 静态 wr-backend
容器  装配 /tmp/stage (ext4)                       → wr-backend + 契约 + 单元 + 钩子 + build-info
容器  rpmbuild -bb packaging/wrouter.spec          → wrouter-<ver>-1.el8.x86_64.rpm (0.3.0 为 5.0MB)
```

要点:

- **不经 fpm/nfpm**(镜像内无 nfpm)→ 历史 `rpmbuild: undefined symbol: EVP_md2` 坑不复存在。
- **musl 静态二进制 → RPM 无 glibc 依赖**(`AutoReq: no` + 显式声明 `systemd` / `/bin/sh`)→ 麒麟 V10 / UOS / CentOS 7 等老系统均可安装。
- 构建在容器内 ext4(`/tmp`)进行 —— 规避 NTFS 挂载卷 rename 坑。
- **systemd 单元由 rpm `%files` 直接拥有**(`/usr/lib/systemd/user/wrouter.service`),卸载时随包删除;安装钩子只打印提示(root 上下文无用户会话,无法代用户 `systemctl --user`)。

安装后目录结构:

```
/usr/bin/wr-backend                                  # 单 musl 静态二进制
/usr/share/wrouter/contracts/wrouter-capabilities.json  # 管理面能力契约
/usr/share/wrouter/build-info.json                    # 构建清单
/usr/lib/systemd/user/wrouter.service                 # systemd 用户单元
/usr/libexec/wrouter/{after-install,after-remove}.sh  # 安装/卸载钩子
```

## 冒烟与验证

```bash
# Windows 安装包实测:静默安装 → 程序/契约/无前端目录/无VC DLL → 快捷方式/注册表 →
# 启动 → health/getAppInfo/getConfig → / 与 /api/wr/session 为 404 → 能力契约含 reliability → 卸载清理 + 数据保留
powershell -File packaging/verify-installer.ps1 -InstallerPath <exe>

# 随包契约来源验证(独立临时数据目录;断言 /api/v1/capabilities 含 reliability,管理面无内置页面)
powershell -File packaging/verify-resource-origin.ps1 -InstallDir <安装目录>

# Windows 服务控制冒烟(暂停/恢复网关面、embedded 拒绝 stopService、退出后端口释放)
powershell -File packaging/smoke-test-service-control.ps1

# Linux RPM 冒烟(rockylinux:8 容器,零本机影响):
# 安装 → 载荷核查(禁止 GUI/web-console/共享库/frontend/)→ 静态二进制 → unit 无旧 Web 开关 →
# 启动:健康、/ 与 /api/wr/session 为 404、契约含 reliability、401 与带令牌 RPC → 卸载清理 → 数据保留
bash packaging/smoke-test-linux.sh build/dist/release-v<版本>

# wrouter.service systemd 冒烟(Rocky 8 systemd PID1 容器):
# 启停/开机自启/杀进程自动重启(Restart=on-failure)/journalctl --user + 管理面 HTTP API 可达 + ~/.wrouter
bash packaging/smoke-test-systemd.sh build/dist/release-v<版本>/wrouter-*.rpm

# Docker 运行时镜像
docker build -f packaging/Dockerfile.runtime -t wrouter-gateway:latest .
docker run --rm -p 3460:3460 -p 3462:3462 -v wrouter-data:/data wrouter-gateway:latest
```

## systemd 服务

`packaging/wrouter.service`(用户级单元)随 RPM 安装到 `/usr/lib/systemd/user/wrouter.service`,
`ExecStart` 指向 `/usr/bin/wr-backend serve --host 127.0.0.1 --data-dir %h/.wrouter`,并设置
`WROUTER_WEB_PORT=3462`、`WROUTER_CAPABILITIES_FILE=/usr/share/wrouter/contracts/wrouter-capabilities.json`、
`WROUTER_MANAGED_BY=systemd`。不再包含 `--serve-ui`、`WROUTER_SERVE_UI`、`WROUTER_FRONTEND_DIR`,
也不再固定 `WROUTER_GATEWAY_PORT`(使网关地址来源为 `default`/`config`,可经 `applyGatewayAddress` 热切换)。

启用(在登录会话中执行):

```bash
systemctl --user enable --now wrouter.service
```

无界面管理方式:见 `docs/reference/08-无界面管理.md`。数据目录:`~/.wrouter/`(与手跑后端、systemd 服务共用)。
没有 systemd 时,直接执行 `/usr/bin/wr-backend serve` 仍可使用 3460 Gateway 和 3462 管理 HTTP API。
