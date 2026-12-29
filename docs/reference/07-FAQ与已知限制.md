# 07 · FAQ 与已知限制

> 最后核验:2026-12-21。排障速查 + 已接受限制登记。Python 时代的历史 bug 记录已随重写消失,只保留仍适用的根因模式(完整历史见 git 与方案归档)。

## 1. 常见问题

### 1.1 管理界面打不开 / 管理接口 401

| 检查 | 方法 |
|---|---|
| 桌面应用起来了吗 | Windows 看 `wrouter-desktop.exe` 窗口与日志 `<日志目录>/backend.log`(事件 `shell_start` / `backend_ready`) |
| 后端活着吗 | `curl http://127.0.0.1:3462/api/v1/health`(免认证) |
| token 对吗 | 除 health/capabilities 外全部要求 `x-wrouter-web-auth` 头;token 在 `<data_dir>/auth_token` 文件,或被 `WROUTER_WEB_AUTH_TOKEN` 覆盖。Windows 为 `%APPDATA%\WRouter\data\auth_token`;Linux/Docker 见 [08](./08-无界面管理.md) |
| 端口对吗 | 管理面 3462、网关 3460;占用排查 `netstat -ano \| findstr <port>`(Windows)/ `ss -ltnp`(Linux) |

> **网关面(3460)401 `authentication_error` 是另一回事**:数据面强制路由密钥,
> 请求需带 `x-api-key` 或 `Authorization: Bearer <路由密钥>`;密钥在桌面端「路由密钥」页
> 创建/查看,首次使用会自动生成一条默认密钥(删光后不再自动重建)。详见 [03 §1](./03-网关协议与路由.md)。
>
> **403 `API key is restricted to local/external requests.`**（或 `API key is not allowed from this IP address.` / `API key source restriction is invalid.`）:该路由密钥设置了来源限制(`allowedSource`)或 IP 白名单(`allowedIps`),或配置了已弃用的 `lan` 旧值。来源按 TCP 对端地址判定:回环(`127.0.0.1`/`::1`)为「本地」,其他地址为「外部」;不读取 `X-Forwarded-For`。注意本机反向代理转发的公网流量会被算作本地、Docker 网桥 NAT 下宿主机访问会被算作外部、本机用局域网 IP 访问也算外部、反向代理后所有客户端共享代理 IP —— 来源与 IP 限制只用于本机/外部区分与简单白名单,**不是公网安全边界**。调用日志请求 ID 列第二行的「本地 / 外部」徽章与密钥设置同一口径(旧日志/旧 `lan` 行不显示徽章);`callerIp` 显示调用方 IP,旧日志为 `null`。
>
> **403 `Management token is restricted to local requests.`**：管理令牌在数据面仅允许回环来源使用；外部设备即使持有令牌也会被拒（请为外部客户端创建路由密钥）。

### 1.2 后端进程没起来

- Windows 桌面态:后端**同进程**跑在 CPUI 壳内,不存在「后端进程没起来」这件事 —— 壳起不来才会看不到窗口;看终端 `cargo run` 报错或 `<日志目录>/backend.log` 的 `backend_ready` / `backend_exited` 事件;壳会在窗口内弹失联/启动失败横幅(未建窗时系统消息框)。
- 纯后端形态(Linux / Docker / 手跑):查 `journalctl --user -u wrouter`(systemd)或前台 stdout / 日志文件。确认 `/usr/bin/wr-backend` 存在且能启动。
- `wr doctor` 子命令可做环境自检。

### 1.3 RPC 手工探测

```bash
TOKEN="$(cat ~/.wrouter/auth_token)"   # Windows: %APPDATA%\WRouter\data\auth_token
curl -s -X POST http://127.0.0.1:3462/api/wr/rpc \
  -H "x-wrouter-web-auth: $TOKEN" -H "content-type: application/json" \
  -d '{"method":"getGatewayStatus","args":[]}'
```

方法白名单、参数形状与错误信封见 [08 §4](./08-无界面管理.md);应用内没有浏览器 DevTools,界面行为用 `cd desktop && cargo test` 的 cpui-test 用例验证。

### 1.4 界面小问题

- **改界面没生效**:`npm run dev` 每次启动会重建 `wrouter-desktop`(壳与后端同进程,任何 Rust 改动都要重新编译);发布态确认安装包是新构建。
- **装的程序管理面异常**:确认随包 `wrouter-capabilities.json` 与 exe 同目录;`packaging/verify-resource-origin.ps1` 可复现核查。旧版本遗留的 `frontend\` 目录与 VC DLL 会由新安装器清理。
- **字体细节**:字体使用内嵌官方未修改 TTF(MiSans + Inter Variable),不会回落到系统字体;许可声明见关于页与 `THIRD_PARTY_NOTICES.md`。

### 1.5 Linux 桌面端与无界面形态 / Docker 没有 GUI

**Linux 桌面端（0.3.1 起）** 与 Windows 共用同一套 CPUI 原生桌面壳：安装 `wrouter-desktop-<ver>-1.el8.x86_64.rpm`，或运行 `wrouter-desktop-<ver>-x86_64.AppImage`（需 FUSE / libfuse2，无 FUSE 时可设 `APPIMAGE_EXTRACT_AND_RUN=1`）。壳内同进程托管后端，数据目录 `~/.wrouter/`；需要图形会话（X11，或 Wayland + XWayland），系统主题/文件对话框走 XDG Portal。AppImage 下开机自启写入 `$APPIMAGE` 路径，避免指向临时挂载目录。

**Linux 无界面形态** 继续交付纯后端（单 musl 静态二进制 + systemd 用户单元 + 能力契约），安装包为 `wrouter-<ver>-1.el8.x86_64.rpm`（0.3.2 起不随 Release 自动发布，可从源码执行 `npm run build:rpm` 手工构建），管理面用 **HTTP API** 访问 `http://127.0.0.1:3462/`，网关面在 `http://127.0.0.1:3460/`。令牌在 `~/.wrouter/auth_token`；完整 curl 示例见 [08-无界面管理](./08-无界面管理.md)。安装后启用服务（在登录会话中执行）:

```bash
systemctl --user enable --now wrouter.service
```

桌面壳内置后端与无界面 `wrouter.service` 都会占用 3460/3462，同一台机器只能运行其一：使用桌面端前先执行 `systemctl --user disable --now wrouter.service`。

Docker 镜像仍无界面，已设 `WROUTER_WEB_HOST=0.0.0.0`，可用 `-p 3462:3462` 从宿主机访问；令牌在容器 `/data/auth_token`。Linux 桌面自 0.3.2 起由 RPM / AppImage 交付。

### 1.5.1 怎么停止服务 / 暂停网关

桌面端 **设置 → 网关** 有服务控制;无界面环境通过 `POST /api/wr/rpc` 调用下列方法(25 个 RPC 的 `getRuntimeControl` / `setGatewayEnabled` / `applyGatewayAddress` / `stopService`):

| 动作 | 效果 | 能再拉起来吗 |
|---|---|---|
| **暂停服务 / 恢复服务** | 只关**网关面 3460**(不转发、不占端口;客户端会 connection refused),**管理面 3462 一直在线** | 能 —— 再点「恢复服务」或调 `setGatewayEnabled(true)` |
| **退出应用** | 仅桌面端:关窗口(后端与壳同进程,随之退出) | 能 —— 重开应用 |
| **停止服务** | 独立进程 / systemd 托管时:后端优雅停机并退出(退出码 0) | **外部不会自动拉起** —— 按 `restartHint` 用 `systemctl --user start wrouter.service` 等命令重启 |

- Linux systemd 交付形态下,「停止服务」= 服务真的停了(`Restart=on-failure` 不拉起退出码 0 的进程);回执 `restartHint` 给出重启命令。
- **桌面端没有「停止服务」动作**:后端与壳同进程(`managedBy=embedded`,`stopService` RPC 被拒)—— 关窗口即可。
- 命令行等价物:`systemctl --user stop wrouter.service`(停) / `systemctl --user start wrouter.service`(起)。
- **「正在停止」≠「已停止」**:`stopService` 的回执只代表**请求已受理**;直到管理面真的连不上才切「已停止」—— 受理与退出是两件事。
- **停机时后端会主动结束 SSE 长连接**并补发一帧 `service-stopping`,客户端应停止重连;否则 SSE 长连接会拖住优雅停机(回归测试见 `backend/crates/wr-server/tests/stop_drain.rs`)。
- **管理面连不上(旧版报 502)**:先确认 3462 是否在监听(`Get-NetTCPConnection -State Listen | Where-Object { $_.LocalPort -eq 3462 }`)。**不在监听 = 管理面已死**,网关面(3460)还在不代表管理面活着。若前面挂了反代,反代 502 也说明管理面连不上。桌面壳在管理面意外结束时弹窗告知并退出,不留空窗口。

### 1.5.2 怎么修改路由地址

桌面端 **设置 → 网关 → 网关地址** 可修改网关数据面的 Host/Port,点击「应用地址」后生效;无界面环境用 `applyGatewayAddress` RPC(见 08):

- 只改输入框不会自动保存,也不会触发配置的自动保存;必须显式应用。
- 应用时先校验地址与端口(不能使用管理面或代理保留端口),再预绑定新端口、保存配置、排空旧连接并切换;**管理面地址和监听保持不变**。
- 新地址立即写入配置,重启后继续使用;快速开始页、状态接口与 SSE 心跳都会读取新地址。
- 地址来源为「环境变量」时输入框只读,需修改 `WROUTER_HOST` / `WROUTER_GATEWAY_PORT` 后重启;网关暂停时需先恢复再修改。(systemd 单元默认不设 `WROUTER_GATEWAY_PORT`,来源为 `default`/`config`,可热切换。)
- 端口占用、绑定失败或切换失败会显示错误并保留输入;后端恢复旧配置,不会把旧监听提前关闭。
- 非回环 Host 会让网关监听外部/网卡地址。管理面仍有自己的 token 鉴权,但数据面路由密钥与暴露面也要按网络安全策略管理；可在「设置 › 网关 › IP 黑名单」或配置 `security.blockedIps` 中维护全局 IP/CIDR 黑名单（保存后立即生效）。
- **允许外部访问（外部网关）**:监听地址分区顶部的开关开启后直接把 Host 设为 `0.0.0.0`(关闭回 `127.0.0.1`),切换同样走 `applyGatewayAddress` 热生效。开启后面板列出主机各网卡的外部网关端点(`http://<IP>:<端口>`,来自 `getGatewayStatus.externalEndpoints` / `getRuntimeControl.externalEndpoints`)与接入三步(防火墙放行 TCP、其他电脑配置 Base URL + 路由密钥、`curl .../health` 验证),并给出对应平台的防火墙命令。通配绑定下界面展示端点统一回落为 `http://127.0.0.1:<端口>`,不再出现不可用的 `0.0.0.0`。原「局域网网关」术语、界面文案、变量与字段均已统一改名为「外部网关 / 外部」；快速开始选择的展示地址在 `ui-prefs.json` 的键由 `lanAddress` 改为 `externalAddress`（旧键不再读取，回退自动推荐）。
- **管理面绑定与环境变量解耦**:管理面只认 `WROUTER_WEB_HOST`(缺省 `127.0.0.1`),`WROUTER_HOST` 只影响网关面默认地址;为开外部访问设置 `WROUTER_HOST=0.0.0.0` 不会把管理面暴露到所有网卡。非回环 `WROUTER_WEB_HOST` 会在启动日志告警。

### 1.6 CPUI 桌面壳(Windows)

- **怎么起**:`npm run dev`(`cargo run -p wrouter-desktop`,后端同进程);质量门 `cd desktop && cargo fmt -- --check && cargo clippy -- -D warnings && cargo test`;安装包实测 `packaging/verify-installer.ps1 -InstallerPath <exe>`;服务控制冒烟 `packaging/smoke-test-service-control.ps1`。
- **形态**:CPUI 0.4.1 原生桌面壳(纯 Rust 即时模式 / CPU 渲染),没有 WebView2,不依赖浏览器;旧桌面壳与 Web 控制台已退场。
- **后端同进程**:壳不 spawn `wr-backend` 子进程,后端跑在壳内的**独立线程 + 独立 tokio runtime**上(依赖 `wr-server` 的 path 依赖)。因此桌面 dev 会**独占 3462/3460** → 单实例检测让二次启动只聚焦已有窗口。
- **端口 3462 被占用**:多半是另一个实例(systemd 服务 / 残留的旧进程)在跑,先停掉再起。
- **dev 数据目录**:debug 与发布构建共用 `%APPDATA%\WRouter\data`(见 01 §5);要隔离测试数据用 `WROUTER_DATA_DIR` 覆盖(`WROUTER_LOG_DIR` 可单独覆盖日志目录)。
- **字体与许可**:内嵌官方未修改 TTF(Inter Variable + MiSans Regular/Semibold),不子集化不切片;许可文本随包并在关于页署名。字体无关的界面测试在 cpui-test 里加载同一套字体。
- **自绘标题栏**:CPUI 窗口 `decorations(false)`,标题栏最小化/最大化/关闭三键与拖拽区由壳绘制;最大化状态每帧读 `ui.window_maximized()`,最大化按钮保留 Snap Layouts。
- **检查更新**:关于页「检查更新」查询 GitHub 最新 Release(使用全局默认代理,未配置则直连,不读系统/环境代理),有新版本时只打开 Release 页由用户下载安装;不下载、不自动安装,启动时不自动检查。
- **开机自启**:配置落盘在后端 `AppConfig.launchAtLogin`;壳启动时对账 OS 登录项(`HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run`,值名 `WRouter`,带引号 exe 路径),设置页改开关后立即同步。**注册表条目指向当前 exe** → dev 构建(`cargo run`)会指向 debug exe,正式安装后由安装版接管。
- **关闭行为**:关窗口进入排空态(保留窗口显示「正在停止服务」,转圈持续出帧),后端退出后再退出进程;后端异常退出在窗口内弹 `alert_dialog`(确认后退出),未建窗时系统消息框。
- **大响应内容预览**:调用日志详情的响应内容预览只渲染前 32,000 个字符（超出时预览上方提示）；完整正文仍保存在日志中，可切换到「JSON 原文」查看或下载，避免单条超大 Markdown 把桌面壳文本/布局缓存撑到上百 MB。
- **内存回收**:离开日志详情/使用统计页会释放其详情与派生缓存；窗口不可见或最小化满 60 秒后统一释放可重建缓存，并让 mimalloc 在各长期线程空闲时归还空闲页（RPC 池 300ms、内嵌后端 worker park 节流）。

### 1.6.1 管理面 RPC 不通 / 界面无数据：壳 → 客户端 → 后端

排查链路固定为 **壳 → 客户端 → 后端**,逐层确认:

1. **壳起来了吗** —— `npm run dev` / 运行已安装 exe;看终端报错与 `<日志目录>/backend.log` 的 `shell_start` / `backend_ready` / `backend_exited`。
2. **后端起来了吗** —— 后端**同进程**跑在壳内的独立线程 + 独立 tokio runtime;`curl http://127.0.0.1:3462/api/v1/health`(免认证)探活;起不来时日志出现「后端启动失败」或超时(60s)。
3. **客户端方法在表里吗** —— 桌面壳所有 RPC 走 `desktop/src/client/management.rs` 的 `ApiMethod`(23 个);新增/改名 RPC 必须三点同步(契约 JSON、后端 dispatch、桌面方法表)并跑 `node scripts/validate-capabilities.mjs`。未同步时请求方法名与后端注册表对不上(501)。
4. **鉴权头对吗** —— 壳用 `Settings.auth_token`(`<data_dir>/auth_token`)填 `x-wrouter-web-auth`;外部 curl 用的 token 若与数据目录不一致(如环境变量覆盖)会 401。
5. **端口被占了吗** —— 壳独占 3462/3460,别同时跑第二个实例;`netstat -ano | findstr 3462`。
6. **能力契约文件在吗(安装态)** —— 壳把 `capabilities_file` 指向 exe 同级的 `wrouter-capabilities.json`;缺失会退到内联 fallback(缺 `reliability` 等字段),用 `packaging/verify-resource-origin.ps1` 复现。
7. **界面读不到数据** —— 看日志的 `rpc_failed` 事件与错误信封 `detail.error.message`;配置保存失败/加载失败会由全局横幅显示原因。SSE 断开时壳自动 1s→30s 重连并降级轮询。

### 1.7 通用排障五步

1. curl 直探 HTTP API/health,排除界面因素(鉴权头见 §1.3);
2. 看壳日志事件与后端日志(配置保存、RPC 失败原因在 JSON 信封里);
3. netstat/ss 查端口占用;
4. `sqlite3 config.sqlite` 直查数据(表清单见 02 §4);
5. 核对方法名/参数形状(见 08 §4)与契约校验脚本输出。

### 费用为什么是 0 / 「未定价」

- 金额只在**写入时**按当时价格冻结，改价、改汇率都**不回溯**历史请求；
  需要重算历史时没有在线入口（可另做离线脚本）。
- 模型没配价（`modelPrices` 无该模型、`billing` 也为空）时：调用日志行与
  详情显示「未定价」而不是 `$0.00`，使用统计总览的费用徽标会内联未定价
  条数。
- 只配输入/输出两价时，缓存读取/写入按**输入价**计（中转站普遍不区分缓
  存、统一按输入计费）。要享受缓存折扣请显式把缓存价填低。
- **Anthropic 线格**（`input_tokens` 不含缓存）带缓存的请求：金额比旧公
  式（完全不计缓存 token）多出「缓存读写 × 输入价」—— 这是补漏而非回归
  （20261126_01 起）。
- 长上下文分档按「**整单命中一档**」：全量 prompt 严格大于阈值即整单用该
  档单价，不做区间累加。恰好等于阈值不进档。按区间累加计价的模型刚过阈
  值时会高估。
- 网关响应缓存已移除，不再产生 `x-wr-cost-saved` 或缓存命中零成本行；缓存写入价不拆 1h / 5m。
- 金额是**估算**：汇率是设置页的手改静态值（默认 7.2），已入账
  `cost_usd` 不随汇率变化，看板金额是「当前汇率下的估算」。
- 失败 / 客户端取消的请求**不记用量与费用**（上游可能已消耗，但无可用终
  态 usage，总费用偏低）。
- precheck 预算（`budget_max_cost_usd`）尚未接入模型价，不会 402。
- 多次尝试跨供应商（fallback 换别家）时整单按**应答模型**计价，早失败尝
  试的 token 已合并，无法按各自模型拆分。

### 路由密钥的金额限额 / 「总共」窗口为什么这样生效

- 路由密钥的**金额限额**（`limits.maxCost`）按 `usage_rollup` 里该密钥的
  **实际 `cost_usd` 累计**执行：转发前查一次，超限 402 `budget_exceeded`。
  所以日志落库有秒级滞后、并发在途不计入 —— **单个大请求可以一次性越过
  限额**，下一请求才被拦；这是预算语义（不是速率限制）。
- 未定价模型的请求 `costUsd` 为 0，**不计入**金额累计；给密钥配了金额限
  额但模型没配价 = 该限额形同虚设。
- CNY 限额按**当前汇率**换算成 USD 与累计比较；改汇率改变的是后续判定
  的折算值，不回溯已写进配置的限额数值。
- 窗口化 Token 额度（`maxTokens` + `quotaWindowMs`）仍是**内存估算预扣**
  （约 4 字符 1 token，进程重启清零）；只有「总共」窗口（`quotaLifetime`）
  和金额走持久实际用量。「总共」= 日志保留期内全部，启用保留期（默认 0
  = 永久）后随保留窗口收缩。
- 金额窗口按小时桶取整：<1h 的窗口统计偏宽至多 1h；密钥列表里设了额度
  的 Token / 成本列显示「已用 / 限额」+ 进度条，金额都按**限额录入币种**
  换算（已用金额按当前汇率折算，同币对照）；没设额度的列显示保留期内的
  **累计用量**（调用 / Token / 成本）。用量与「最后使用」进入页面/密钥
  增删时自动拉取，之后用工具行的刷新按钮一起手动更新（不做实时轮询）。
- 窗口化 Token 额度在列表里的「已用」是**实际用量**，而执行侧是内存估算
  预扣，两者可能对不上，所以「额度用尽」状态只认金额与「总共」Token 这
  两类持久额度。
- **按密钥的速率限制（每分钟/小时/天的请求数或 Token 数）已于 2026-12-05
  下线**：表单里没有入口，后端也不再执行；配置里残留的 `rpm`/`tpm` 等字
  段不生效，下次保存密钥时会被清掉。

### Google Interactions 为什么被拒绝 / 流为什么提前结束

- **只能用显式 `供应商/模型`**：聚合模型（`wrouter/...`）与 Interactions 上游的组合在请求前拒绝；不会退回全池或静默换供应商。
- **安全默认不可配置绕过**：调用 Interactions 上游时 `max_retries=0`，连接错误、429、5xx 都不重试、不 fallback；`Idempotency-Key` 不查旧响应、不写完成条目。`background:true` 请求前拒绝。
- **不是所有客户端都能转**：当前只开放原生 Interactions，以及 OpenAI Chat/Responses → Interactions 的 JSON + SSE；反向转换（P5）和 Anthropic/Gemini → Interactions（P6）尚未实施。
- **流式/非流媒体类型必须匹配**：`stream:true` 收到 2xx JSON，或 `stream:false` 收到 2xx SSE，返回 502 `UPSTREAM_PROTOCOL_ERROR`，不合成 JSON、不把 SSE 当非流响应。
- **终态后最多再等 500ms**：原生 Interactions 会继续原样输出完整尾随 frame，直到 EOF 或 500ms 截止；日志出现 `stream_incomplete` 表示截止时上游仍未 EOF，或 EOF 残片未构成完整事件。残片字节仍会输出，但不会判为成功。
- **Full URL 必须是 `/interactions` 结尾**：允许版本前缀与 query，拒绝 fragment；保存、检测、运行时使用同一校验。
- **原生错误与转换错误不同**：原生路径遇到可识别的 Google 非 2xx 错误体，状态码与字节 Raw 返回；Chat/Responses 转换路径按客户端协议重新编码错误。

### 模型管理：点击添加即落库

- 供应商与聚合模型的「添加」不再有草稿态：点击即生成默认名
  （`新增供应商N` / `新增聚合模型N`）并**立即写入配置**，随后在右侧面板
  里即时编辑；保存失败会自动回滚并给出错误提示。
- 新建供应商带占位 Base URL（`https://example.invalid/v1`）：后端要求
  provider 的 `id` 与 `api_base_url` 合法，缺任一都会让网关快照进入
  `provider_error`（所有转发 502），因此不能先存一个空地址。填真实地址
  前该供应商没有模型、也不可路由，不影响其他供应商。
- 新建聚合模型的目标列表为空：配置层可正常保存，但运行期路由会跳过空组
  （不可调用）；加入目标后按 `WRouter/<名称>` 解析。

## 2. 已接受限制与技术债登记

状态:Open(待处理)/ Accepted(接受现状)/ Watch(实际使用中观察)。

| # | 项 | 状态 | 说明 |
|---|---|---|---|
| TD-1 | 代码签名未启用 | Accepted | Windows 未签 Authenticode、Linux 未签 GPG;分发时会有 SmartScreen/来源告警 |
| TD-2 | 无自动更新通道 | Accepted | 不接更新通道/feed、不自动下载安装,无更新状态 RPC;仅关于页「检查更新」查询 GitHub 最新 Release 并打开下载页,升级仍靠手动下载安装包 |
| TD-3 | macOS 发布轨缺失 | Accepted | 无构建目标与验证 |
| TD-4 | systemd 服务文件打包链路 | Closed | RPM `%files` 直接拥有 `/usr/lib/systemd/user/wrouter.service` → 卸载随包删除 |
| TD-5 | NewStartOS / 麒麟 V10 实机验收 | Closed | Linux 无界面形态为纯后端(无 GUI 依赖);容器 glibc 2.28 基线 + RPM/systemd 两层冒烟已过;桌面形态二进制同为 glibc 2.28 基线 |
| TD-6 | 模型改名后历史用量分裂 | Watch | "名字即键",无稳定 model_id;影响面分析保留在归档 |
| TD-7 | ready file 临时权限 | Watch | ready file 写在系统临时目录,多用户机器上理论上可被本机其他用户读到内容(不含密钥) |
| TD-8 | 大日志正文捕获的磁盘占用 | Watch | 正文默认关闭;开启后 7 天自动过期,但高流量下 7 天正文仍可观 |
| TD-9 | Linux systemd 服务链路真机验收 | Open | 「停止服务」→ `systemctl --user status` 显示 inactive → `systemctl --user start` 恢复 的完整链路尚未在 Linux 机器上跑过(容器内只验到 `managedBy=process` 语义);自动化由 `stop_drain.rs` 等覆盖 |
| TD-10 | Windows 0.3.0 安装态验收 | Open | 自动化脚本(`verify-installer.ps1` / `verify-resource-origin.ps1`)可跑;**用户侧真实机器安装与日常使用验收**待确认 |
| TD-11 | 旧 WebView2 性能/限制项 | Closed | P10 起 CPUI 原生壳无 WebView2/GPU 进程,原 `--disable-gpu` 等条目不再适用 |
| TD-12 | 旧数据格式不兼容 | Accepted | 只保证**最新数据格式**可用:旧配置键不再读取、旧 SQLite 内嵌正文/采集行不再并回、旧代理模式不迁移;不自动迁移、不删除历史行。**升级前必须备份数据目录** |
| TD-13 | OAuth / RBAC 未实现 | Accepted | 无 OAuth 账户连接器、无多用户/RBAC |
| TD-14 | Linux 与 Docker 无网页控制台(0.3.0 破坏性变更) | Accepted | 网页控制台退场;Docker 与无界面 Linux 管理走 HTTP API(见 08);Linux 桌面端自 0.3.1 起使用与 Windows 相同的 CPUI 原生壳;旧 RPM `frontend` 目录随升级移除,手工复制的 systemd 单元需按新模板更新 |
| TD-15 | Interactions 反向转换与 P6 扩展 | Accepted | P5 的 Interactions → OpenAI Chat/Responses、P6 的 Anthropic/Gemini → Interactions 未实施;跨协议暂不支持多模态、签名/加密推理、内置工具、状态引用与未知 step。原生 Relay 与 Chat/Responses 正向 JSON+SSE 已实现 |
| TD-16 | CPUI 非文本选择与跨机视觉 | Accepted | 不做跨 widget 拖选(整块复制按钮 + 单段选择);跨机文字渲染可能有细微差异(像素快照基线已于 2026-12-25 全部裁剪) |
| TD-17 | Linux 桌面端真机交互验收 | Open | 已在 WSL + Xvfb 验证 glibc 2.28 二进制启动、内嵌后端、剪贴板回环与全部桌面测试;GNOME/KDE 的 X11 与 Wayland 实机（输入法、文件对话框、自定义标题栏/缩放）待确认 |

## 3. 快速链接

- 端口/数据目录/术语 → [01-项目概览](./01-项目概览.md)
- HTTP API 与无界面管理 → [08-无界面管理](./08-无界面管理.md)
- 请求不出去/路由不符预期 → [03-网关协议与路由](./03-网关协议与路由.md)
- 密钥/日志策略/上游代理 → [04-功能与兼容性](./04-功能与兼容性.md)
- 关键机制怎么实现(协议/吞吐/选路/韧性/生命周期/缓存)→ [../design/](../design/README.md)
- 打包故障 → [06-构建与发布](./06-构建与发布.md) §7
- 历史方案与决策 → git 历史与提交信息(方案档案不随本仓库发布)
