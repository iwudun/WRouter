# WRouter 桌面壳（CPUI 原生，P1）

Windows 侧唯一的桌面壳：CPUI（Rust 即时模式、CPU 渲染）原生窗口 + 同进程后端。
方案见仓库目录外的 `docs/planning/20261219_02_*.md`（设计与决策，不随开源仓库发布）；
本目录是独立 Cargo workspace（`desktop/Cargo.toml`，自己的 `Cargo.lock`，固定 `x86_64-pc-windows-msvc`）。

## 结构（P1）

| 路径 | 作用 |
|---|---|
| `build.rs` | exe 图标（`assets/icons/icon.ico`）与 VERSIONINFO 版本资源（按 `WR_VERSION`） |
| `assets/fonts/` | 内嵌官方未修改 TTF：InterVariable + MiSans Regular/Semibold（16.2MB，不子集化）+ 许可文本 |
| `assets/icons/` | 应用图标集（`build:icons` 产出；exe/窗口图标） |
| `src/main.rs` | 入口：`SingleInstance::acquire("com.wrouter.desktop")` 为第一步（D9） |
| `src/lib.rs` | `run()`：装配设置 → 壳日志 → 起后端等就绪 → CPUI 窗口 |
| `src/app.rs` | `DesktopApp`（`App::update/ui/close_requested`）与 P1 最小状态窗口 |
| `src/backend/` | 同进程托管 `wr-server`（spawn / health_probe / build_settings / log_dir） |
| `src/client/` | `ManagementApi` trait + 23 方法表 + 同步 HTTP；SSE 帧解析/重连/停机；错误模型 |
| `src/runtime/` | `Update` 通道与 Waker、后台线程（SSE/RPC/静默刷新/定时唤醒）、定时表、失效表与合并器、取数槽 |
| `src/platform/` | 单实例、开机自启（HKCU Run `WRouter`，带引号路径）、外链白名单、导出落盘、系统消息框 |
| `src/ui/` | 主题 token 映射、版式常量、字体装配、lucide→cpui 图标映射、i18n（`TextKey` 穷尽双语） |
| `tests/` | `ui_smoke`（cpui-test）、`fonts_cjk_bold`、`sse_transport`、`backend_lifecycle` |
| `poc/` | P0 预研示例（保留作验证记录） |

## 常用命令

```bash
# 开发（仓库根）：cargo run -p wrouter-desktop，后端同进程；读写真实数据目录
npm run dev

# 质量门（desktop 目录）
cargo fmt -- --check
cargo clippy -- -D warnings
cargo test

# 构建 release 与 NSIS 安装包（仓库根）
node scripts/build-desktop.mjs
# 产物：build/dist/release-v<版本>/WRouter_<版本>_x64-setup.exe 与裸 exe
```

`WR_VERSION` 由 `scripts/{dev,build-desktop}.mjs` 从根 `package.json` 注入（编译期常量
`wr_server::VERSION` 与 exe 版本资源）；NSIS 本机复用 `%LOCALAPPDATA%\tauri\NSIS\makensis.exe`，
CI/新机器用 `choco install nsis`。

## 约束

- 界面侧不引入异步运行时；后台线程只经 `Update` 通道 + `Waker` 回主线程，`App::update` 是唯一排空与状态变更入口。
- 空闲 0 帧：SSE 1s 心跳不唤醒主循环；状态新鲜度由 3s 静默刷新维持（值不变不回传）。
- 关闭窗口先置排空态并保留窗口，后端退出后再退出进程；后端异常退出用窗口内 `alert_dialog`（未建窗时系统消息框）。
- 配置/凭据只在回环 HTTP（`x-wrouter-web-auth`）；`getConfig` 启动读一次用于 `launchAtLogin` 对账。
- 字体许可：MiSans 不得子集化、须随附版权声明与协议文本；软件内署名见 `ui/fonts.rs::FONT_NOTICE`（P4 关于页完整呈现）。
- P1 的状态窗口是最小验收界面（系统标题栏、单页状态 + 导出/重检）；P3 起替换为正式应用框架与自绘标题栏。
