# WRouter 桌面壳（CPUI 原生）

Windows 与 Linux 桌面端共用的唯一管理界面：CPUI（Rust 即时模式、CPU 渲染）原生窗口 + 同进程后端。
Windows 产出 NSIS 安装包；Linux 产出 AppImage 与 RPM（glibc 2.28 基线，`cargo zigbuild`）。
Linux 仍保留无桌面壳的纯后端 RPM 源码构建路径（systemd 用户单元 + HTTP API，见 `docs/reference/08-无界面管理.md`），
0.3.2 起不随 Release 发布；同一台机器上不能与桌面壳同时运行（都会占用 127.0.0.1:3460 / 3462）。
本目录是独立 Cargo workspace（`desktop/Cargo.toml`，自己的 `Cargo.lock`；`.cargo/config.toml` 默认固定
Windows `x86_64-pc-windows-msvc` + `+crt-static`，Linux 构建/测试用 `--target x86_64-unknown-linux-gnu`
或 `CARGO_BUILD_TARGET=x86_64-unknown-linux-gnu` 覆盖）。

## 结构

| 路径 | 作用 |
|---|---|
| `build.rs` | exe 图标（`assets/icons/icon.ico`）与 VERSIONINFO 版本资源（按 `WR_VERSION`） |
| `assets/fonts/` | 内嵌官方未修改 TTF：InterVariable + MiSans Regular/Semibold（不子集化）+ 许可文本 |
| `assets/icons/` | 应用图标集（`build:icons` 产出；exe/窗口图标 + 15 个 96×96 位图蒙版图标） |
| `assets/logo.png` | 图标源图（`npm run build:icons` 的输入） |
| `src/main.rs` | 入口：`SingleInstance::acquire("com.wrouter.desktop")` 为第一步（D9）；注册 mimalloc 全局分配器 |
| `src/lib.rs` | `run()`：装配设置 → 壳日志 → 起后端等就绪 → CPUI 窗口 |
| `src/app/` | `DesktopApp` 装配与生命周期（`mod.rs`）、`AppState`（`state.rs`）、RPC 发送与结果按域分发（`rpc.rs` + `rpc/{shell,gateway,proxy,settings,api_keys,providers,call_logs,usage_stats}.rs`）、动作/定时/对话框（`actions.rs`/`timers.rs`/`dialogs.rs`）、测试（`tests.rs`） |
| `src/backend/` | 同进程托管 `wr-server`（spawn / health_probe / build_settings / 随包契约定位 / log_dir） |
| `src/client/` | `ManagementApi` trait + 23 方法表 + 同步 HTTP；SSE 帧解析/重连/停机；错误信封解析 |
| `src/runtime/` | `Update` 通道与 Waker、后台线程（SSE/RPC/静默刷新/定时唤醒）、定时表、失效表与合并器、取数槽 |
| `src/platform/` | 单实例、开机自启（Windows HKCU Run / Linux XDG autostart）、外链白名单（Windows ShellExecuteW / Linux xdg-open）、导出落盘、剪贴板（Win32 / Linux X11/XWayland + wl-copy 兜底，均回读校验）、系统语言（Windows / POSIX locale）、系统消息框 |
| `src/ui/` | 主题 token 映射、版式常量、字体装配、lucide→cpui 图标映射、i18n（`TextKey` 791 条，zh/en 穷尽匹配，手工维护）、基础控件、`format.rs`（`number_text`/`format_weight`） |
| `src/features/` | 按域聚合的视图与状态：config / shell / quickstart / settings / gateway / prefs / api_keys / model_groups / providers / call_logs / usage_stats / call_log_detail。`providers/` 内分 `detail/`（视图+状态）、`state/`、`model/`、`model_ops/`；`api_keys/`、`model_groups/`、`call_log_detail/` 等长域同样按子模块组织（公开路径由 `mod.rs` re-export 保持） |
| `src/widgets/` | 自绘组件：宽表、图表、使用日历、排行、Markdown（`markdown/`）、JSON 树、会话查看器（`conversation/`）、日志正文查看器（`log_body/`） |
| `tests/` | cpui-test 集成用例（按键定位、虚拟时钟、像素快照基线按 OS 分目录 `snapshots/{windows,linux}`，各 68 张）、字体、SSE、后端生命周期；快照测试按域命名：`api_keys_model_groups_snapshots.rs`、`providers_list_snapshots.rs`、`provider_detail_snapshots.rs`、`call_logs_usage_stats_snapshots.rs`、`call_log_detail_snapshots.rs`、`quickstart_snapshots.rs`、`settings_snapshots.rs` |

## 按问题找入口

| 要改什么 | 入口与链路 |
|---|---|
| 管理面 RPC / 结果落地 | `client/management.rs` 方法表 → `app/rpc.rs` 分发 → `app/rpc/<域>.rs` → `features/<域>/state*` → `view*.rs` → `wr-viewmodel` → `desktop/tests/` 对应用例 |
| 文案 / i18n | `ui/i18n/{keys,zh,en}.rs` 四步（枚举 → zh → en → `ALL`）+ `ui/i18n/mod.rs` 守卫测试；改键前全仓 grep 引用 |
| 界面区块 | `features/<域>/view*.rs` 或 `ui/components/` / `widgets/`；对应快照：路由密钥/模型分组 → `api_keys_model_groups_snapshots.rs`；供应商列表 → `providers_list_snapshots.rs`；供应商详情 → `provider_detail_snapshots.rs`；调用日志/用量统计 → `call_logs_usage_stats_snapshots.rs`；日志详情 → `call_log_detail_snapshots.rs`；快速开始/设置 → `quickstart_snapshots.rs` / `settings_snapshots.rs` |
| 供应商域 | `features/providers/{page,detail,list,endpoints,models,model_form,models_fetch,credentials,connectivity,speedtest,advanced,dialogs}.rs`；状态/逻辑在 `detail/`、`state/`、`model/`、`model_ops/` |
| 日志解析/预览 | `wr-viewmodel/src/logs/{stream_aggregate,body_preview,body_core,format,partial_json}.rs` + `dto/logs.rs`；界面 `widgets/{log_body,conversation,json_tree}` 与 `features/call_log_detail/` |

## 代码组织与拆分规则

- 生产文件目标 ≤ 800 行、硬上限 1,000 行（i18n 三表与测试文件豁免）；生产 ≥ 200 行函数清零为硬门，≥ 100 行函数仅作观察、不作门禁。
- 子模块命名不得与同级视图模块同名；拆目录后保持原模块路径（`mod.rs` re-export 既有公开项）。
- 新代码测试放置：状态机/纯逻辑单测用外挂 `*_tests.rs` 或 `<模块>/tests.rs`；视图辅助、快照与交互测试放 `desktop/tests/`；不批量迁移存量内联测试。
- 公共组件仅抽「≥ 3 个 feature 且 ≥ 20 行、视觉完全同构」的块（当前确认弹窗/section helper 未达门槛，不抽）。

## 常用命令

```bash
# 开发（仓库根）：cargo run -p wrouter-desktop，后端同进程；读写真实数据目录
npm run dev

# 质量门（desktop 目录）
cargo fmt -- --check
cargo clippy -- -D warnings    # Windows；Linux 加 --target x86_64-unknown-linux-gnu --all-targets
cargo test

# Linux 本机（需 libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev
# libfontconfig1-dev libx11-dev libxcb1-dev）：
CARGO_BUILD_TARGET=x86_64-unknown-linux-gnu cargo fmt -- --check
CARGO_BUILD_TARGET=x86_64-unknown-linux-gnu cargo clippy --all-targets -- -D warnings
CARGO_BUILD_TARGET=x86_64-unknown-linux-gnu cargo test

# 更新/核对快照基线（改动界面后；按当前 OS 写 snapshots/<system>/）
CPUI_UPDATE_SNAPSHOTS=1 cargo test --test <name>   # 重录后逐张目检差异
cargo test --test <name>                            # 默认模式逐像素对比

# 构建 release 与安装包（仓库根）
node scripts/build-desktop.mjs        # Windows：NSIS 安装包 + 裸 exe
node scripts/build-linux-desktop.mjs  # Linux：zigbuild glibc 2.28 + AppImage（自动下载并校验 appimagetool）
bash packaging/build-linux-desktop-rpm.sh  # Linux 桌面 RPM（解包 AppImage 后 Docker 内 rpmbuild）
```

`WR_VERSION` 由 `scripts/{dev,build-desktop,build-linux-desktop}.mjs` 从根 `package.json` 注入（编译期常量
`wr_server::VERSION` 与 exe 版本资源）；NSIS 通过标准安装目录/PATH 或 `MAKENSIS` 指定
（CI/新机器用 `choco install nsis`）。Linux 桌面 AppImage 由 `scripts/build-linux-desktop.mjs` 组装
（可执行文件 + 同级 `wrouter-capabilities.json` + AppDir/AppRun + `wrouter.desktop` + 图标 + 许可），
`packaging/build-linux-desktop-rpm.sh` 解包 AppImage 后复用共享镜像 `wrouter-linux-builder:v2` 打 `.el8` RPM。
AppImage 工具固定为 1.9.1 并校验 SHA-256；离线环境可用 `APPIMAGETOOL=/path/to/appimagetool` 覆盖。

## 约束

- 界面侧不引入异步运行时；后台线程只经 `Update` 通道 + `Waker` 回主线程，`App::update` 是唯一排空与状态变更入口。
- 空闲 0 帧：SSE 1s 心跳不唤醒主循环；状态新鲜度由 3s 静默刷新维持（值不变不回传）。
- 配置编辑走单一保存通道 `ConfigKernel`（400ms 去抖、动作型立即保存、回包不覆盖未保存编辑、失败回滚、未加载只读）；`saveApiKeys` 走 `OptimisticEdit`。
- 关闭窗口先置排空态并保留窗口，后端退出后再退出进程；后端异常退出用窗口内 `alert_dialog`（未建窗时系统消息框）。
- 配置/凭据只在回环 HTTP（`x-wrouter-web-auth`，token 取数据目录 `auth_token`）；能力契约优先取 exe 同级 `wrouter-capabilities.json`（开发态回落源码树契约）。
- 字体许可：MiSans 不得子集化、须随附版权声明与协议文本；软件内署名见 `ui/fonts.rs::FONT_NOTICE`（关于页完整呈现）。
- 界面偏好（主题/语言/数字单位）存 `<data_dir>/ui-prefs.json`（临时文件 + 原子替换），变更即时生效。
- Linux 平台差异：数据目录 `~/.wrouter`、日志 `~/.wrouter/logs`；系统外观由 CPUI XDG Portal 解析并在「跟随系统」下回填；剪贴板走 X11/XWayland（无 X11 时 `wl-copy` 兜底）；开机自启写 `~/.config/autostart/wrouter.desktop`（AppImage 下 `Exec` 指向 `$APPIMAGE` 而非临时挂载路径）；外链走 `xdg-open`。Linux 桌面二进制仅动态依赖 glibc ≥ 2.28（其余图形库 dlopen）。
- 分配器：桌面壳与 `wr-cli` 入口均注册 mimalloc 全局分配器，避免 glibc 多 arena 跨线程释放后的 RSS 高水位留存。
- 桌面壳内置后端，与无界面 `wrouter.service` 不能同时运行；Linux 上先停 systemd 用户服务再启动桌面壳。
- 快照测试含时间字段时必须固定时区/UTC 串，避免跨时区 CI 像素差异；宽内容页使用 `layout::inner_width(ui, compact)`（见 LESSONS L-043）。
