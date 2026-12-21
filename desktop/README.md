# WRouter 桌面壳（CPUI 原生）

Windows 侧唯一的桌面与管理界面：CPUI（Rust 即时模式、CPU 渲染）原生窗口 + 同进程后端。
Linux 与 Docker 不提供桌面壳或网页界面（管理走 HTTP API，见 `docs/reference/08-无界面管理.md`）。
本目录是独立 Cargo workspace（`desktop/Cargo.toml`，自己的 `Cargo.lock`，固定 `x86_64-pc-windows-msvc`，`+crt-static`）。

## 结构

| 路径 | 作用 |
|---|---|
| `build.rs` | exe 图标（`assets/icons/icon.ico`）与 VERSIONINFO 版本资源（按 `WR_VERSION`） |
| `assets/fonts/` | 内嵌官方未修改 TTF：InterVariable + MiSans Regular/Semibold（不子集化）+ 许可文本 |
| `assets/icons/` | 应用图标集（`build:icons` 产出；exe/窗口图标 + 15 个 96×96 位图蒙版图标） |
| `assets/logo.png` | 图标源图（`npm run build:icons` 的输入） |
| `src/main.rs` | 入口：`SingleInstance::acquire("com.wrouter.desktop")` 为第一步（D9） |
| `src/lib.rs` | `run()`：装配设置 → 壳日志 → 起后端等就绪 → CPUI 窗口 |
| `src/app.rs` | `DesktopApp`（`App::update/ui/close_requested`）：全部状态与异步结果落地；路由切换、配置内核、RPC 槽、导出对话框等 |
| `src/backend/` | 同进程托管 `wr-server`（spawn / health_probe / build_settings / 随包契约定位 / log_dir） |
| `src/client/` | `ManagementApi` trait + 23 方法表 + 同步 HTTP；SSE 帧解析/重连/停机；错误信封解析 |
| `src/runtime/` | `Update` 通道与 Waker、后台线程（SSE/RPC/静默刷新/定时唤醒）、定时表、失效表与合并器、取数槽 |
| `src/platform/` | 单实例、开机自启（HKCU Run `WRouter`，带引号路径）、外链白名单、导出落盘、剪贴板、系统语言、系统消息框 |
| `src/ui/` | 主题 token 映射、版式常量、字体装配、lucide→cpui 图标映射、i18n（`TextKey` 795 条，zh/en 穷尽匹配，手工维护）、基础控件 |
| `src/features/` | 按域聚合的视图与状态：config（保存内核）/ shell / quickstart / settings / gateway / prefs / api_keys / model_groups / providers / call_logs / usage_stats / call_log_detail |
| `src/widgets/` | 自绘组件：宽表、图表、使用日历、排行、Markdown、JSON 树、会话查看器、日志正文查看器 |
| `tests/` | cpui-test 集成用例（按键定位、虚拟时钟、像素快照 64 张基线）、字体、SSE、后端生命周期 |
| `poc/` | P0 预研示例（保留作验证记录） |

## 常用命令

```bash
# 开发（仓库根）：cargo run -p wrouter-desktop，后端同进程；读写真实数据目录
npm run dev

# 质量门（desktop 目录）
cargo fmt -- --check
cargo clippy -- -D warnings
cargo test

# 更新/核对快照基线（改动界面后）
CPUI_UPDATE_SNAPSHOTS=1 cargo test --test <name>   # 重录后逐张目检差异
cargo test --test <name>                            # 默认模式逐像素对比

# 构建 release 与 NSIS 安装包（仓库根）
node scripts/build-desktop.mjs
# 产物：build/dist/release-v<版本>/WRouter_<版本>_x64-setup.exe 与裸 exe
```

`WR_VERSION` 由 `scripts/{dev,build-desktop}.mjs` 从根 `package.json` 注入（编译期常量
`wr_server::VERSION` 与 exe 版本资源）；NSIS 通过标准安装目录/PATH 或 `MAKENSIS` 指定
（CI/新机器用 `choco install nsis`）。

## 约束

- 界面侧不引入异步运行时；后台线程只经 `Update` 通道 + `Waker` 回主线程，`App::update` 是唯一排空与状态变更入口。
- 空闲 0 帧：SSE 1s 心跳不唤醒主循环；状态新鲜度由 3s 静默刷新维持（值不变不回传）。
- 配置编辑走单一保存通道 `ConfigKernel`（400ms 去抖、动作型立即保存、回包不覆盖未保存编辑、失败回滚、未加载只读）；`saveApiKeys` 走 `OptimisticEdit`。
- 关闭窗口先置排空态并保留窗口，后端退出后再退出进程；后端异常退出用窗口内 `alert_dialog`（未建窗时系统消息框）。
- 配置/凭据只在回环 HTTP（`x-wrouter-web-auth`，token 取数据目录 `auth_token`）；能力契约优先取 exe 同级 `wrouter-capabilities.json`（开发态回落源码树契约）。
- 字体许可：MiSans 不得子集化、须随附版权声明与协议文本；软件内署名见 `ui/fonts.rs::FONT_NOTICE`（关于页完整呈现）。
- 界面偏好（主题/语言/数字单位）存 `<data_dir>/ui-prefs.json`（临时文件 + 原子替换），变更即时生效。
- 快照测试含时间字段时必须固定时区/UTC 串，避免跨时区 CI 像素差异；宽内容页使用 `layout::inner_width(ui, compact)`（见 LESSONS L-043）。
