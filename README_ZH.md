# WROUTER

**本地优先的 AI 网关，为 Claude Code、Codex、OpenCode 等 AI 客户端提供统一入口。** 一个本地端点接多家供应商——统一路由、故障切换、按密钥访问控制、费用统计与调用日志，在原生桌面应用里管理，数据全部留在你自己的机器上。

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux-lightgrey)](#系统要求)
[![Version](https://img.shields.io/badge/version-0.3.4-blue)](https://github.com/iwudun/WRouter/releases)

[English](README.md) | **简体中文**

[为什么需要它](#为什么需要它) · [下载安装](#下载安装) · [快速开始](#快速开始) · [功能](#功能) · [从源码构建](#从源码构建) · [常见问题](#常见问题) · [文档](#文档)

---

## 为什么需要它

每个 AI 客户端只说一种协议，供应商配置也各存各的格式。三个客户端接四家供应商，最后会得到十来份互相漂移的配置文件、到处粘贴的密钥，花了多少钱不知道，请求为什么失败也查不到。

WRouter 坐在客户端和上游之间：一个本地端点说 OpenAI、Anthropic、Gemini 三种协议，按请求路由、在供应商之间自动切换，并把真实发生的事记下来。

- **一个端点，三种协议家族** —— `/v1/chat/completions`、`/v1/messages`、`/v1/responses`、`/v1/embeddings`、`/v1beta/models/{action}`，以及 Google Interactions。
- **看得见的路由** —— 模型分组、优先级、粘性选择、自动故障切换，每次决策都写进调用日志。
- **密钥握在自己手里** —— 路由密钥带 Token / 费用额度，并可按密钥限制请求来源（仅本地、仅外部）与 IP/CIDR 白名单。
- **算得清的费用** —— 按模型定价、Token 与费用统计、缓存命中率、解码/输出速度、逐模型健康度。
- **原生桌面应用** —— CPUI（纯 Rust、CPU 渲染、无 WebView），Windows 与 Linux 同一套界面；亮/暗主题、中英双语。
- **本地优先** —— 无账号、无遥测、无云端；默认只监听回环，外部访问需显式开启。

<!-- 截图暂不展示：有 CPUI 原生桌面壳的截图后，在此加回「## 截图」一节。 -->

## 下载安装

### 系统要求

| 平台 | 形态 | 说明 |
| --- | --- | --- |
| Windows 10+ | 原生桌面应用（CPUI） | NSIS 安装包，不依赖 WebView2 / 不携带运行库 DLL |
| Linux x86_64 | 原生桌面应用（CPUI） | RPM 或 AppImage 发行包，glibc 2.28+ 基线，X11 或 Wayland（剪贴板经 XWayland）；界面与 Windows 一致 |
| Linux x86_64 | 纯后端 | 源码可手工构建 RPM（不随 Release 发布），glibc 2.28+ 基线，systemd 用户单元，无 GUI 依赖；经 HTTP API 管理 |
| macOS | **不支持** | 没有 macOS 构建与测试 |

### Windows

从 [Releases](https://github.com/iwudun/WRouter/releases) 下载 `wrouter-desktop-<版本>-x64-setup.exe` 安装。安装包未签名，SmartScreen 可能要求确认。

数据在 `%APPDATA%\WRouter\data`，卸载时保留。

### Linux

桌面端（与 Windows 同一套 CPUI 界面）：

```bash
sudo rpm -i wrouter-desktop-<版本>-1.el8.x86_64.rpm

# 或 AppImage（宿主需有 FUSE / libfuse2；无 FUSE 时可用 APPIMAGE_EXTRACT_AND_RUN=1 运行）
chmod +x wrouter-desktop-<版本>-x86_64.AppImage
./wrouter-desktop-<版本>-x86_64.AppImage
```

桌面壳内置后端，会占用 `127.0.0.1:3460` / `3462`。若同时装了无界面 RPM，请先停用它的 systemd 用户服务，避免端口冲突：

```bash
systemctl --user disable --now wrouter.service
```

无界面后端（服务器 / Docker / 仅 HTTP API）：0.3.2 起 Release 不再附带无界面 RPM；如需该形态可从源码执行 `npm run build:rpm` 手工构建，或使用 Docker 镜像。

```bash
sudo rpm -i wrouter-<版本>-1.el8.x86_64.rpm
systemctl --user enable --now wrouter
```

Linux 与 Docker 均不提供网页控制台；无界面后端通过 `http://127.0.0.1:3462` 的 HTTP API 管理，令牌在 `~/.wrouter/auth_token` —— 端点清单、25 个 RPC 参数形状与 curl 示例见 [08 无界面管理](docs/reference/08-无界面管理.md)。数据统一放在 `~/.wrouter/`（桌面端与无界面后端共用）。

## 快速开始

1. **安装并打开应用** —— Windows 安装包、Linux RPM 或 AppImage（见上）。首次启动会自动创建一条默认路由密钥，在「路由密钥」页可以看到。
2. **添加供应商** —— 模型管理 → 新建：填写 base URL、API Key、模型列表；保存前可先点「探测」确认连通性。
3. **把客户端指向网关。** 密钥就是第 1 步的路由密钥。

   ```bash
   # Claude Code
   export ANTHROPIC_BASE_URL=http://127.0.0.1:3460
   export ANTHROPIC_AUTH_TOKEN=<路由密钥>

   # Codex / 任意 OpenAI 兼容客户端
   export OPENAI_BASE_URL=http://127.0.0.1:3460/v1
   export OPENAI_API_KEY=<路由密钥>

   # Gemini 客户端：base URL 填 http://127.0.0.1:3460
   ```

4. **看效果** —— 使用统计看 Token、费用与缓存命中率，调用日志看每个请求的路由决策、Token 与失败原因。

端口：网关 `3460`，管理面 `3462`；可用 `WROUTER_GATEWAY_PORT` / `WROUTER_WEB_PORT` 覆盖（绑定地址用 `WROUTER_HOST` / `WROUTER_WEB_HOST`）。

## 功能

### 路由与供应商

- **模型分组** —— 一个名字后面挂多家供应商，支持优先级、权重、粘性选择，遇 5xx、超时或空流自动切换。
- **协议转换** —— OpenAI Chat/Responses、Anthropic Messages 与 Gemini GenerateContent 在已支持的组合间互转，覆盖流式、工具调用与思考块。
- **Google Interactions** —— 原生透传，并支持 OpenAI Chat/Responses → Interactions 转换（JSON + SSE）；Interactions → OpenAI 与 Anthropic/Gemini → Interactions 尚未实现。
- **三层重试与回退** —— 同供应商重试 → 候选链 → 执行计划，配合熔断与连通性探测。
- **供应商管理** —— 端点（Base / Full URL，5 个线格式槽位，含 `gemini_interactions`）、带线格式绑定的模型列表、客户端指纹预设、出站代理预设。

### 访问控制

- **路由密钥** —— 所有数据面请求都必须携带（`x-api-key` 或 `Authorization: Bearer`）。
- **额度** —— 按窗口或「总共」的 Token 限额、按密钥的费用限额，按实际用量执行。
- **访问限制** —— 每条密钥可限定为仅本地（`local`）或仅外部（`external`），并可配置 IP/CIDR 白名单（`allowedIps`），不符返回 `403`；来源只看 TCP 对端地址，不读 `Host` 或 `X-Forwarded-For`。管理令牌在数据面仅回环可用，全局 IP/CIDR 黑名单位于 `security.blockedIps`。

### 可观测性与费用

- **调用日志** —— 协议、供应商、模型、状态、延迟、Token、切换链路与请求来源，可按状态 / 来源 / 请求方式筛选；可选捕获请求/响应正文。
- **使用统计** —— 按供应商、模型、密钥维度：Token 总量、费用（已定价 / 未定价）、缓存命中率、成功率、首字延迟与解码/输出速度。
- **按模型定价** —— 输入 / 输出 / 缓存读 / 缓存写四类单价，支持长上下文分档；展示币种与汇率可配置。

### 缓存亲和

- **会话粘性与前缀钉扎** —— 让同一会话留在同一上游，吃满供应商的 Prompt 缓存；缓存读取、写入及其计价都有统计。

### 桌面应用

- **CPUI 原生壳** —— 纯 Rust 即时模式界面，无 WebView，Windows 与 Linux 同一套；亮/暗主题、中英双语、开机自启，在应用内即可暂停/恢复网关。

### 安全与数据

- **默认只监听回环** —— 网关绑定 `127.0.0.1`；外部暴露是显式开关。管理面独立绑定 `127.0.0.1`（`WROUTER_WEB_HOST` 可调），Docker 镜像设为 `0.0.0.0` 供端口映射。
- **密钥不出本机** —— 存 SQLite `secrets` 表，接口一律返回脱敏值；写入三态：缺失 / `***` 不动密钥，显式 `null` 才清空。
- **升级前先备份** —— 只支持最新数据格式：旧配置键不再读取，SQLite 行不做迁移。

## 从源码构建

需要 Node.js ≥ 20（推荐 22）与 Rust 1.98（`backend/rust-toolchain.toml` 锁定）。Windows 还需要 VS Build Tools 2022 + `x86_64-pc-windows-msvc`、NSIS 3.x（安装包）以及 WinLibs MinGW（GNU 宿主的后端 workspace 链接用）；Docker 只在打 Linux 包时需要。

```bash
npm run setup               # 安装依赖并构建后端二进制（幂等）
npm run dev                 # CPUI 原生桌面壳（cargo run -p wrouter-desktop）
npm run build:win           # Windows 安装包（cargo + makensis）
npm run build:linux-desktop # Linux 桌面 AppImage（cargo zigbuild，glibc 2.28 基线）
npm run build:rpm           # Linux 无界面 RPM（手工构建，不随 Release 发布）
```

Linux 上需安装 `libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libfontconfig1-dev libx11-dev libxcb1-dev`，以及 glibc 2.28 桌面构建所需的 `cargo-zigbuild` + `zig`；在 `desktop/` 直接跑 cargo 命令时用 `CARGO_BUILD_TARGET=x86_64-unknown-linux-gnu`（仓库配置默认固定 Windows MSVC）。

质量门：

```bash
bash scripts/check-rust.sh                          # 纯度 + fmt + clippy + 后端测试
cd desktop && cargo fmt -- --check && cargo clippy -- -D warnings && cargo test
node scripts/validate-capabilities.mjs              # 契约 ↔ 后端 ↔ 桌面客户端三点校验
npm run version:check                               # 版本号一致性
```

`cargo fmt --check`、`cargo clippy -D warnings` 在 `master` 上本来就有既有告警：按「本次是否新增」判定，不要全仓格式化。细见 [docs/reference/05](docs/reference/05-开发指南.md)。

## 文档

参考文档目前为中文。

- [01 项目概览](docs/reference/01-项目概览.md) · [02 架构设计](docs/reference/02-架构设计.md) · [03 网关协议与路由](docs/reference/03-网关协议与路由.md) · [04 功能与兼容性](docs/reference/04-功能与兼容性.md) · [05 开发指南](docs/reference/05-开发指南.md) · [06 构建与发布](docs/reference/06-构建与发布.md) · [07 FAQ 与已知限制](docs/reference/07-FAQ与已知限制.md) · [08 无界面管理](docs/reference/08-无界面管理.md)
- `docs/design/` —— 模块技术设计
- [Releases](https://github.com/iwudun/WRouter/releases) —— 各版本变更（新功能 / 优化 / 修复）

## 常见问题

**会上传数据吗？**
不会。网关默认只监听回环，写本地 SQLite，没有遥测，也没有账号系统。

**哪些客户端能用？**
凡是走 OpenAI、Anthropic 或 Gemini HTTP API、并且允许自定义 base URL 与密钥的客户端都可以：Claude Code、Codex、OpenCode 以及大多数 OpenAI 兼容工具。

**怎么升级？**
在设置 → 关于页点「检查更新」，发现新版本后前往 [Releases](https://github.com/iwudun/WRouter/releases) 下载新安装包重装即可；不自动下载、不自动安装。Windows 安装包自 0.2.6 可原地升级。数据在 `%APPDATA%\WRouter\data`（Windows）或 `~/.wrouter/`（Linux），升级后保留且不做迁移 —— 但仍建议先备份，因为只支持最新数据格式。

**有网页控制台吗？**
没有。桌面应用是无 WebView 的 CPUI 原生壳；无界面 Linux 与 Docker 通过 HTTP API 管理（见 [08 无界面管理](docs/reference/08-无界面管理.md)）。

**支持 macOS 吗？**
暂不支持。桌面应用覆盖 Windows 与 Linux，macOS 没有构建与测试。

## 贡献

欢迎提 issue。PR 需要先开 issue 对齐方向，且只接受小修复（文档、依赖、兼容性）。提交必须带 DCO 签名（`git commit -s`）。

见 [CONTRIBUTING.md](CONTRIBUTING.md) · [SECURITY.md](SECURITY.md) · [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)。

## 许可

MIT © 2026 iwudun。第三方声明见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。
