# LESSONS —— 仓库内踩坑活文档

> **性质**：对**任何 agent 与人**都可见的踩坑知识库。每条教训 = **规则 + why + 证据（seen 次数 / 首次出现日）**。
> **来源**：内部方案《magpie 借鉴优化实施方案》阶段一～五的实施记录、本地门禁实践，以及 2026-11-05 补做 §7「贯穿工程实践」时的实测。
> **维护规则**：
>
> 1. 每次实施方案的「坑」段落**顺手追加**到本文件，不必另起文档；
> 2. 同一条教训在 **3 个不同日子**重复出现 → **晋升**进 [`AGENTS.md`](../AGENTS.md)（工程约定）或 [`docs/reference/05-开发指南.md`](reference/05-开发指南.md) §8 高频陷阱（用户可见的坑），本文件标注「已晋升」并保留原文；
> 3. 只在**规则层面**成立的才写进来 —— 一次性事故写进对应方案文档的实施记录即可，不要污染本文件；
> 4. `seen` 只统计**不同日子**的重复（magpie 口径）；同一天撞两次不计数。

---

## 索引

| ID | 教训 | seen | 状态 |
|---|---|---|---|
| [L-001](#l-001) | rustfmt 单文件检查会连带整个模块树 | 2 | 已晋升 |
| [L-002](#l-002) | 统计 rustfmt/clippy 输出必须显式 UTF-8 读 | 2 | 候选（再 1 次即晋升） |
| [L-003](#l-003) | clippy 增量判定要看告警指向哪个文件 | 2 | 候选 |
| [L-004](#l-004) | 前端门禁禁「cd + 输出重定向落盘」 | 1 | — |
| [L-005](#l-005) | 原位互换别用 `git checkout --` | 1 | — |
| [L-006](#l-006) | Windows 下 `rm` 是 `Remove-Item` 别名 | 2 | 候选 |
| [L-007](#l-007) | 质量门在 master 上既有红是基线事实 | 2 | 已晋升 |
| [L-008](#l-008) | 改了后端 crate 不等于重链了 `wr.exe` | 1 | — |
| [L-009](#l-009) | 用编辑工具写中文后必须扫 U+FFFD | 1 | — |
| [L-010](#l-010) | PowerShell 5.1 的落盘与读取编码 | 2 | 候选 |
| [L-011](#l-011) | `.ps1` 要 BOM+CRLF，容器内 `.sh` 要 LF | 1 | 已晋升 |
| [L-012](#l-012) | 内嵌 TCP mock：请求体可能与请求头同包到达 | 1 | — |
| [L-013](#l-013) | 制造「传输中断」的最确定构造 | 1 | — |
| [L-014](#l-014) | 红测即 bug —— 但先核对量纲 | 1 | — |
| [L-015](#l-015) | `%TEMP%` 残留目录造成 schema 测试假红 | 1 | — |
| [L-016](#l-016) | 时间类测试两边留余量 | 0 | — |
| [L-017](#l-017) | Tailwind v4 裸 `border` 落到 currentColor | 1 | 已晋升 |
| [L-018](#l-018) | Tailwind v4 preflight `svg { display: block }` | 1 | 已晋升 |
| [L-019](#l-019) | 浮层被祖先 `overflow` 裁掉 | 1 | 已晋升 |
| [L-020](#l-020) | 前端不认识后端合法取值就回落默认值 | 1 | — |
| [L-021](#l-021) | 字体 preload 的挑选与 crossorigin 剥离是耦合的 | 1 | — |
| [L-022](#l-022) | 修一处要遍历同族 | 1 | — |
| [L-023](#l-023) | 配置项不是轻量改动 | 1 | — |
| [L-024](#l-024) | 语义泵重建客户端流时，终止字段整条流只能有一个 | 1 | — |
| [L-025](#l-025) | 黄金基线会把既有缺陷固化下来 | 1 | — |
| [L-026](#l-026) | 编译期常量 `option_env!` 的每个编译入口都要注入 | 1 | — |
| [L-027](#l-027) | 门禁红在早期 crate 时，后续 crate 的 lint 永远没被检查过 | 1 | — |
| [L-028](#l-028) | 归一规则必须幂等，否则历史数据与新数据对不上 | 1 | — |
| [L-029](#l-029) | 收口帧不是内容帧：done 事件只收口、不重发 | 1 | — |
| [L-030](#l-030) | 分析记录里的「根因编号」不等于实际可触发的路径 | 1 | — |
| [L-031](#l-031) | 缓存值必须与读取路径的表示一致，有状态引用不进缓存 | 1 | — |
| [L-032](#l-032) | Windows 上 `child.kill()` 杀不掉 npx 底下的真实进程 | 1 | — |
| [L-033](#l-033) | 集成测试共用固定临时目录，并行时撞 SQLite 锁 | 1 | — |
| [L-034](#l-034) | 探测入口必须复用凭据池选钥函数 | 1 | — |
| [L-036](#l-036) | 网关不应压缩上游 Prompt；缓存亲和优于请求改写 | 1 | — |
| [L-037](#l-037) | 并行测试的临时端口分配不能只 bind 后立即释放 | 1 | — |
| [L-038](#l-038) | CPUI `overflow_hidden` 沿布局方向不撑开，不给尺寸会塌成 0 高 | 1 | — |
| [L-039](#l-039) | CPUI 表单字段与弹窗的无障碍名不在 `Role::Label` 上 | 1 | — |
| [L-040](#l-040) | CPUI 纯图标按钮只有 `tooltip` 不进无障碍名，必须显式 `aria_label` | 1 | — |
| [L-041](#l-041) | CPUI `ui.select` 无障碍 value 是显示文案；本地缓冲不要每帧清 | 1 | — |
| [L-042](#l-042) | 行内编辑别用失焦触发改布局提交；密码框角色；带文案按钮别写 `aria_label` | 1 | — |
| [L-043](#l-043) | CPUI 宽内容按 min-content 撑开；overlay 挡浮层；Dialog 宽度固定 | 1 | — |
| [L-044](#l-044) | 含时间展示的 cpui-test 夹具必须用固定 UTC 串 | 1 | — |
| [L-045](#l-045) | 删除旧界面/构建链前先清隐藏耦合的脚本与产物 | 1 | — |
| [L-046](#l-046) | 纯结构拆分先冻结测试清单、只做等价搬家，断言差异先回退定位 | 1 | — |
| [L-047](#l-047) | 同端口换 host 不能预绑定；切换失败立即回退旧地址 | 1 | — |
| [L-048](#l-048) | 大响应预览须设预算；mimalloc 留存按分配线程回收 | 1 | — |
| [L-049](#l-049) | CPUI select 弹层宽度锁死触发框；长选项用自适应下拉 | 1 | — |
| [L-050](#l-050) | CPUI 问号提示只挂一层浮窗：tooltip 与 hover_card 不同用 | 1 | — |
| [L-051](#l-051) | CPUI `LoaderCircle` 是静态字形；busy 态必须用 `.loading(true)` / `ui.spinner()` | 1 | — |
| [L-052](#l-052) | 卡片/弹窗内嵌套框统一 `surface::inset_box`，别写只有边框的盒子 | 1 | — |
| [L-053](#l-053) | CPUI 禁用按钮鼠标悬停 tooltip 不弹：非禁用容器锚点 + `focus_trigger` | 1 | — |
| [L-054](#l-054) | CPUI 覆盖式滚动条默认压右侧内容；`set_scroll_offset_x` 对纯横向 `flex_row` 键值不匹配 | 1 | — |

---

## A · 门禁与工具链

### L-001

**rustfmt 单文件检查会连带整个模块树**

- **规则**：`rustfmt --check <某个文件>.rs` **不能**用来判断「这个文件有没有格式漂移」—— 它顺着 crate 根的 `mod` 声明把整个模块树一起格式化，输出里混进大量无关文件的 hunk。判定增量漂移必须**原位互换**：备份当前版本 → 覆盖基线版本 → 跑同一条命令 → 还原 → SHA256 校验还原无误。
- **还原时不要保留 mtime**（别用 `cp -p`；还原后对换过的文件 `touch` 一遍）。cargo 按 mtime 判定「自上次构建后是否变过」：还原出的旧 mtime 早于基线构建产物时，cargo 认为源码没变、复用**基线**的编译产物。
- **why**：把文件抽到临时目录单独跑，模块树丢了 → rustfmt 不再跟进 `mod` → 得到**假的「0 漂移」**结论。
- **why（mtime）**：2026-12-06 质量门比对还原后，只改了 `wr-server`，`wr-infra` 因 mtime 未前进被判「未变」，`wr-server` 对着缺新方法的基线 metadata 编译，报出并不存在的 `E0599: no method named api_key_usage_totals`。反过来更危险：若只有上游 crate 改动，会静默拿基线产物得出「无新增」的假结论。
- **证据**：seen 2（2026-11-04 阶段四、2026-11-05 阶段五）；mtime 陷阱 seen 1（2026-12-06，路由密钥页优化的 fmt/clippy 增量判定）。**已晋升** → `AGENTS.md` §质量门在 master 上既有红。
- **应用**：任何 Rust 仓库的 fmt 增量判定；同理适用于 clippy。

### L-002

**统计 rustfmt/clippy 输出必须显式 UTF-8 读**

- **规则**：读门禁输出文件时必须 `Get-Content -Encoding UTF8`；统计 hunk 数按行数 `^Diff in `，别把整段拼成单字符串再计数（会恒为 1）。
- **why**：PowerShell 5.1 默认按 **GBK** 解码 → 中文行被解码坏 → **相邻行粘连** → `Diff in` 标记落到行首之外被漏计。同一份输出，默认编码统计得 334/338 hunk、per-file 3/4；UTF-8 下真实值是 362/362、per-file 5/7。**用错编码会同时低估总数和单文件数** → 增量判定结论直接错。
- **证据**：seen 2（2026-11-04 阶段四、2026-11-05 阶段五）。
- **应用**：所有「统计门禁输出再对比基线」的动作。

### L-003

**clippy 增量判定要看告警指向哪个文件**

- **规则**：判定「本次是否新增 clippy 告警」要比**两栏**：告警总数 + 逐文件条数。两栏都一致才算零新增。
- **why**：只看总数会把「A 文件少 1 条、B 文件多 1 条」误判成没变；而 `-D warnings` 下**新增文件**自身必须零漂移。
- **证据**：seen 2（2026-11-04 阶段四、2026-11-05 阶段五）。
- **应用**：后端改动收尾。

### L-004

**前端门禁禁「cd + 输出重定向落盘」**

- **规则**：跑前端门禁用 `cmd /c "cd /d <dir> && npx vitest run 2>&1" | Select-Object -Last N`（重定向留在 cmd 内部、**不落盘**），不要用「cd 进子目录再把输出重定向到文件」。
- **why**：本地硬安全策略会拦「命令切换工作目录 + 写/删目标」的组合，报 `write/delete targets cannot be verified safely after a command working directory change`；落盘重定向同样触发，不只是写源文件。
- **证据**：seen 1（2026-11-05 阶段五）。
- **应用**：前端 vitest / tsc / vite 构建。后端 cargo 命令若工作目录不变，落盘仍可用。

### L-005

**原位互换别用 `git checkout --`**

- **规则**：做基线对比时用 `Copy-Item` 备份 → 覆盖基线版本 → 跑命令 → `Copy-Item` 还原 → SHA256 比对；**不要用 `git checkout -- <file>`**。
- **why**：本地硬安全策略会拦「工作目录切换 + 写/删目标」的组合，`git checkout --` 正好命中，报 `recursive write/delete target cannot be verified inside the workspace`。
- **证据**：seen 1（2026-11-05 阶段五）。同一次拦截也会打到「用 bash 直接改源文件」→ 改源码用编辑工具，别硬怼 shell。
- **应用**：L-001 / L-003 的原位互换流程。

### L-006

**Windows 下 `rm` 是 `Remove-Item` 别名**

- **规则**：删除文件/目录走 `& "<activeDataDir>\bin\mavis-trash.cmd" "<绝对路径>"`（移入回收站，可恢复）；**不要用 `rm`/`Remove-Item`**。
- **why**：`rm` 在 PowerShell 里是 `Remove-Item` 的别名 → 触发本地硬安全策略的「永久删除禁止」拦截。`mavis-trash.cmd` 的目标直接跟在命令后、**不带 `--`**（`--help` 会被当成相对路径解析而报错）。
- **证据**：seen 2（2026-10、2026-11-05）。
- **应用**：任何需要清理临时文件/目录的动作。

### L-007

**质量门在 master 上既有红是基线事实**

- **规则**：`cargo fmt --check` / `cargo clippy -D warnings` / `npm run typecheck:unused` 在 master 上**本来就有红**（rustfmt/clippy 版本差异、既有的未用符号）。**不要全仓格式化、不要顺手清既有告警** —— 那会改动上百个无关文件。
- **why**：既有红不是本次引入的回归；「顺手修」会把一次功能改动变成一次全仓重排，评审成本与回滚成本都不可控。
- **证据**：seen 2（2026-11-04 阶段四、2026-11-05 阶段五；基线 525 hunk / 80 文件、clippy 31 处 / 14 文件）。
- **晋升**：`AGENTS.md` §质量门在 master 上既有红。
- **应用**：每次后端改动的收尾。

### L-008

**改了后端 crate 不等于重链了 `wr.exe`**

- **规则**：要重链最终的 `wr.exe` 必须构建 **`-p wr-cli`**；只构建 `wr-backend` 之类的子 crate 不会更新最终可执行文件。
- **why**：可执行文件由 `wr-cli` 产出，子 crate 只是依赖 —— 只编依赖不编入口，产物仍是旧的。
- **证据**：seen 1（2026-10）。
- **应用**：本地验证「改动是否真的进了可执行文件」。

### L-026

**编译期常量 `option_env!` 的每个编译入口都要注入**

- **规则**：用 `option_env!("WR_VERSION")` 这类**编译期**常量承载版本号时，**每一个会编译该 crate 的入口**（dev 编排脚本、各打包脚本、容器构建）都必须在编译前注入对应环境变量，且这些注入点要**逐个守门**（`scripts/sync-version.mjs --check` 逐个检查注入语句还在不在）。运行期再设环境变量**无效** —— 值在 rustc 编译那一步就固化了。
- **why**：2026-11-05 —— 开发态设置页「当前版本」长期显示 `0.0.0-dev`。根因是 `scripts/dev.mjs` 启动 `cargo run` 时没注入 `WR_VERSION`，编译 `wr-server` 时 `option_env!` 取到 `None` → 回退硬编码占位符。发布链路（`packaging/build-rust.sh` / `scripts/build-desktop.mjs`）注入正常，所以**只看发布产物发现不了**，只有开发态可见 —— 而且这类缺陷是**静默**的：不报错、不崩，只是数字不对。（cargo 会把 `option_env!` 记成 `# env-dep:WR_VERSION` 写进 `target/**/wr_server-*.d`，版本值一变就自动重编该 crate，不需 `cargo clean`。）
- **证据**：seen 1（2026-11-05，开发态设置页显示 `0.0.0-dev`）。
- **应用**：任何「编译期注入型常量」（版本号、构建渠道、commit）的注入链路；新增编译入口时同步补注入 + 守门条目。

### L-027

**门禁红在早期 crate 时，后续 crate 的 lint 永远没被检查过**

- **规则**：质量门（`cargo clippy --workspace --all-targets -- -D warnings`）里若**前面的 crate 先失败**，cargo 会中止整个编译 —— 排在后面的 crate 的 lint **一次都没跑过**。所以「门禁绿/红」不能代表后面 crate 的 lint 状态；要检查后段 crate 的 lint，得单独跑 `cargo check -p <crate> --all-targets`。
- **why**：2026-11-05 —— `wr-domain` 的 clippy 常年 28~30 个 error，门禁永远在这一步就断。排在后面的 `wr-server` / `wr-infra` 因此带着 5 条 rustc warning（死变量、dead_code）长期无人发现，**只在开发态 `npm run dev` 的终端里冒出来**。另一层：`cargo build`（只编 lib 目标）与 `--all-targets`（含测试目标）的 warning 集合**不同** —— 只被同文件单测用到的私有方法在 clippy 下不算 dead_code，但 `cargo build` 会报。所以「dev 终端看到的 dead_code」在门禁输出里根本不会出现，两边都要看。
- **证据**：seen 1（2026-11-05，dev 终端 5 条 warning；`cargo clippy --workspace --all-targets` 在 `wr-domain` 即中止，`cargo check --workspace --all-targets` 才暴露全量）。
- **应用**：判断「某 crate 的 lint 状态」时；清理开发态终端噪音时；任何「门禁红了但报错位置与改动无关」的排查。

---

## B · 编码与文本

### L-009

**用编辑工具写中文后必须扫 U+FFFD**

- **规则**：往源文件写中文注释后，**必须**扫一遍 U+FFFD（Unicode 替换字符，UTF-8 解码失败时的兜底字符）—— 编辑工具在写入含中文的替换文本时可能把个别字符写坏。
- **why**：损坏是**静默**的：编译通过、测试通过，只有肉眼读注释才发现（2026-11-05 实测：「绑定」的第二个字被写成了 U+FFFD）。
- **证据**：seen 1（2026-11-05 阶段五，写注释时「绑定」损坏）。
- **应用**：任何含中文的源码/文档写入。

### L-010

**PowerShell 5.1 的落盘与读取编码**

- **规则**：捕获命令输出落盘用 `cmd /c "... > file 2>&1"`（`cmd` 写出的字节 rustfmt/node 读得了）；**不要用 PowerShell 的 `>` 重定向**（PS 5.1 写 UTF-16LE，rustfmt/node 读不了）。读取时显式 `-Encoding UTF8`（见 L-002）。
- **why**：PS 5.1 的 `>` 产出 UTF-16LE 带 BOM，后续统计脚本按行匹配 `Diff in` / `--> ` 全部落空 → 误判「零告警」。
- **证据**：seen 2（2026-11-04 阶段四、2026-11-05 阶段五）。
- **应用**：门禁输出落盘与统计。

### L-011

**`.ps1` 要 BOM+CRLF，容器内 `.sh` 要 LF**

- **规则**：`.ps1` 必须存 **UTF-8 with BOM + CRLF**（PowerShell 5.1 对 LF 中文注释按 GBK 解析会炸）；容器内执行的 `.sh` 必须是 **LF**。
- **why**：Windows 的 `WriteAllLines` 默认写 CRLF → 容器内 bash 报 `set: pipefail: invalid option name`（**报错信息极具误导性**，实际是行尾问题）。
- **证据**：seen 1（2026-10）。
- **晋升**：`AGENTS.md` §行尾与脚本约定。
- **应用**：写脚本、提交前 `git ls-files --eol` 自查。

---

## C · 测试与集成

### L-012

**内嵌 TCP mock：请求体可能与请求头同包到达**

- **规则**：读请求体要**从已读缓冲里按 `\r\n\r\n` 切出 body**，不要再单独循环读 `content-length`。
- **why**：请求体可能与请求头**同包到达**。若先读完头就另起一轮读 body，会一直等一个**已经到齐**的 body → mock 永不响应 → 网关只等到读超时，表现为「upstream read timed out」而不是断流，排查方向被带偏。
- **证据**：seen 1（2026-11-05 阶段五的断流续写端到端用例）。
- **应用**：任何用内嵌 TCP 上游构造请求的集成测试。

### L-013

**制造「传输中断」的最确定构造**

- **规则**：用「**Content-Length 声明远大于实际内容 + 写完即 `shutdown(Both)` + drop**」制造传输中断；**不要**用「chunked 缺终止符」。
- **why**：chunked 缺终止符在 Windows 上可能挂到超时（而不是立刻断），测出来的行为不稳定。
- **证据**：seen 1（2026-11-05 阶段五）。
- **应用**：断流 / 半截响应的测试构造。

### L-014

**红测即 bug —— 但先核对量纲**

- **规则**：测试变红时，**先核对测试自己的期望值**（单位、量纲、时区），再改实现。
- **why**：2026-11-05 补 C-9 单测时，`formatQuotaWindowDuration(90_000)` 期望 `"90m"` 变红 —— 但 90 000 ms 是 **90 秒**不是 90 分钟，实现是对的、测试写错了。红测是信号，不是判决。
- **证据**：seen 1（2026-11-05）。
- **应用**：所有「测试红了 → 改实现」的动作。

### L-015

**`%TEMP%` 残留目录造成 schema 测试假红**

- **规则**：`cargo test -p wr-infra` 里 `sqlite::schema::tests::bootstrap_accepts_legacy_snapshot_db_verbatim` 偶发报 `table account_snapshots already exists` 时，**先重跑一次**再判定回归。
- **why**：该测试的临时目录用 `std::process::id()` 当唯一键且**从不清理** → Windows 复用 PID → 新一轮测试拿到旧 PID 就撞上残留库。
- **证据**：seen 1（2026-11-04；残留库创建于 08:33，失败发生在 21:10，PID 跨 13 小时被复用）。
- **应用**：wr-infra 的 schema 测试；该失败只在 wr-infra 出现，`git diff -- backend/crates/wr-infra` 为空即可排除自身改动。

### L-016

**时间类测试两边留余量**

- **规则**：涉及时间/窗口的断言，**上下界都留余量**（不要断言到毫秒级相等）。
- **why**：CI 与本机负载不同，边界上的等值断言会在别人机器上偶发失败，而这种失败无法复现、无法定位。
- **证据**：seen 0（来自 magpie 的核心十条，本仓库尚未实际踩到；先立规则）。
- **应用**：任何 `now` / 窗口 / TTL 相关断言。

### L-025

**黄金基线会把既有缺陷固化下来**

- **规则**：基线红了先判「本次回归」还是「基线里本来就有的错」。**基线不是真理** —— 它可能是既有缺陷被录进去的。重采（把新行为录成基线）之前必须**人工过一遍旧基线内容**，问一句「这个旧行为本身对吗」。采集脚本的纪律与它同源：`scripts/verify/README.md` 的「补样本前先人工过一遍基线」。
- **why**：2026-11-05 —— `openai-chat-stream-tool-first-fragment` 的黄金基线里本来就写着两个 `finish_reason`（上游的 `tool_calls` + 网关补的 `stop`）。重采它等于把「两个终止原因」这个缺陷**固化成「正确行为」**，此后谁再修这个 case 都会被基线挡回来。单测里还另有一条 `chat_client_rebuilds_envelope_and_double_finish` 把双块行为写成了断言 —— **缺陷被基线 + 单测双重锁死**。
- **证据**：seen 1（2026-11-05，Qoder CN 经 WRouter 调 DeepSeek 工具调用报 `conflicting_finish_reason`）。
- **应用**：任何「基线红了 → 重采」的场合；新增黄金 case 时人工核对内容；发现基线与单测同时锁住某个行为时，先问「这个行为对吗」。

---

## D · 前端与 UI

### L-017

**Tailwind v4 裸 `border` 落到 currentColor**

- **规则**：写 `border` 一定要同时写颜色类（如 `border border-border`），全仓统一用 `--border` token，不要写死 `white` / 具体色值。
- **why**：Tailwind v4 的裸 `border` 只输出 `border-style` + `border-width`，**不输出 `border-color`** → 颜色落到 CSS 初始值 `currentColor` → 暗色主题下描边变成 `#ededf1` 近白。
- **证据**：seen 1（2026-11-04 的路由密钥页 / 调用日志页）。
- **晋升**：`AGENTS.md` §前端样式：Tailwind v4 的裸 `border` 陷阱。
- **应用**：所有前端样式改动。

### L-018

**Tailwind v4 preflight `svg { display: block }`**

- **规则**：按钮里放图标必须显式给 `inline-flex items-center`；`Button` 的 `unstyled` 分支不带任何基础类。
- **why**：Tailwind v4 的 preflight 把 `img, svg, video…` 统一设成 `display: block` → 图标在非 flex 容器里独占一行。`gap-*` 在非 flex 容器里是**空操作**。
- **证据**：seen 1（2026-11-04 的「使用统计」自定义段）。
- **晋升**：`AGENTS.md` §前端样式：Tailwind v4 的 `svg { display: block }` 陷阱。

### L-019

**浮层被祖先 `overflow` 裁掉**

- **规则**：浮层走 `fixed` + `createPortal(document.body)` 逃出滚动容器，位置按 `getBoundingClientRect()` 实测算并夹在视口内。
- **why**：主内容区是 `overflow-auto` 的滚动容器，绝对定位浮层挂在容器内元素上时，越过边界的部分会被裁掉。浮层用 portal 后，「点外面收起」的判定要把 portal 节点算进去。
- **证据**：seen 1（2026-11-04 的选日面板左缘 x=237 vs 容器左界 x=248）。
- **晋升**：`AGENTS.md` §浮层：绝对定位会被祖先的 `overflow` 裁掉。

### L-020

**前端不认识后端合法取值就回落默认值**

- **规则**：后端字段的取值范围比前端 UI 宽时（如 `quotaWindowMs` 是任意毫秒数），前端**不得**把不认识的值回落成某个默认档位再写回 —— 必须**原样保留**；要新增档位就把档位补齐，不认识的走「自定义」原值回写。
- **why**：2026-11-05 实测：后端 `limits.rs` 直接采纳写入的 `quotaWindowMs`（任意毫秒），而前端只认 minute/hour/day 三档，其余回落 day。后果是**用户手改配置写进去的周配额，在 UI 里编辑保存时被静默改写成日配额** —— 典型的「静默失败」，数据损坏且无任何提示。
- **证据**：seen 1（2026-11-05 C-9）。
- **应用**：所有「后端取值域 ⊋ 前端档位」的字段（限额窗口、过期预设、枚举透传）。

### L-021

**字体 preload 的挑选与 crossorigin 剥离是耦合的**

- **规则**：改字体 / 改 preload 时，`frontend/vite.config.ts` 里的 **`pickPreloads()`（构建后从 CSS 的 `@font-face` 块挑）** 与 **`stripCrossOrigin()`（去掉 Vite 加的 `crossorigin`）** 要一起看。
- **why**：字体是 hash 资产（由 CSS `url()` 引用产出），源模板无法按名 preload → 只能在 bundle 写完后解析 CSS；同一批 `<link rel="preload">` 又会被 Vite 加上 `crossorigin` → 而本项目把该属性剥掉（`file://` 场景下会黑屏）。两处都作用于同一批标签。
- **证据**：seen 1（2026-10）。
- **应用**：调整字体集或首屏加载策略时。

---

## E · 语义与架构

### L-022

**修一处要遍历同族**

- **规则**：同一语义在**多条路径**上各有一份实现时（如流式 `forward/stream.rs` 与非流式 `forward/json.rs`），修一处必须**遍历同族**；两条路径的口径差异本身就是缺陷（要显式统一，不许各修各的）。
- **why**：2026-11-04 复核发现「流式只在握手期 4xx 记冷却、非流式对所有状态都记且 2xx 清冷却」—— 同一 provider 在两条路径上的冷却行为不同，任何单侧修复都会留下不一致。
- **证据**：seen 1（2026-11-04 复核 → 2026-11-05 阶段五 5b 统一）。
- **应用**：任何「同一语义在多处实现」的改动。

### L-023

**配置项不是轻量改动**

- **规则**：加一个配置项要牵出**配置 schema + 宽松解析 + 落盘序列化 + 前端契约 + 前端表单 + 兜底默认值**；评估工作量时按这条链算，别按「加个字段」算。
- **why**：2026-11-05 阶段五 5a 原本打算用 provider 配置项做「粘性 cache 价值量化」的开关，最终**放弃**该方案改用协议族判定 —— 因为配置项会把改动面从 3 个文件扩到 6 层，还带来迁移问题，而收益并不更高。
- **证据**：seen 1（2026-11-05 阶段五 5a）。
- **应用**：任何「加个开关」的方案评估。

### L-024

**语义泵重建客户端流时，终止字段整条流只能有一个**

- **规则**：客户端状态机**必须记住**上游给过的结束原因（`finish_reason` / `stop_reason` / `finishReason`），收尾时**只补不含终止字段的尾块**（OpenAI 的 `choices: []` + usage 尾块）+ 哨兵，**绝不再补第二个终止帧**；上游没给结束原因时才兜底补一个默认值。终止字段一旦在一条流里出现两次、且值不同，严格客户端会直接判冲突并拒绝整条流。
- **why**：2026-11-05 —— `ChatClient` 不记上游给过什么，收尾无条件补一个**硬编码** `finish_reason: "stop"` 终块。上游给 `tool_calls` 时，客户端看到 `tool_calls` + `stop` 两个不同值 → Qoder CN 报 `conflicting_finish_reason`；短文本对话因上游也是 `stop`、两值相同而**侥幸正常**（症状随内容而变，最难自查的一类）。同族的 `AnthropicClient` / `ResponsesClient` 都存了 `self.finish` 并在收尾复用 —— **只有 Chat 分支漏了**，这个不对称本身就是缺陷（L-022 的同族遍历）。模块文档里当年写的「黄金基线:上游 finish chunk 与 finalize stop chunk 双块并存」把缺陷写成了规格。
- **证据**：seen 1（2026-11-05，Qoder CN 经 WRouter 调 DeepSeek 工具调用报 `MALFORMED_TOOL_CALL_STREAM: conflicting_finish_reason`；仓库内黄金基线与单测两处复现）。
- **应用**：任何「语义泵重建客户端流」的改动；**新增客户端协议状态机时照抄 Anthropic 分支的 `self.finish` 模式**，不要自己另发明收尾逻辑；改收尾逻辑前先确认同族其它状态机的口径一致。

### L-028

**归一规则必须幂等，否则历史数据与新数据对不上**

- **规则**：任何「把原始值收敛成规范 id」的归一函数都必须满足 **`normalize(normalize(x)) == normalize(x)`**。做不到就别在读侧做第二次归一 —— 幂等是「历史行存原始值、新行存 id」能在**同一个函数**里收敛的前提。
- **why**：2026-11-06 做客户端 UA 归一（`wr_domain::protocol::client_identity`）：写侧存归一 id、读侧再归一次 → 才能让归一落地前的**历史行**（列里是原始 UA）也合并，不用加列、不用迁移。但归一若**不幂等**就会翻车：规范名 `Claude Code` 含空格，而规则第一步是「按空白切首个 token」→ 再归一变成 `Claude` → **两侧对不上**，「按客户端筛选」恒空（且只在选了某个客户端时才复现，不选就一切正常）。解法：别名表同时登记**规范名自身**（`claude code` → `Claude Code`），并在切词**之前**先整串查一次表。
- **证据**：seen 1（2026-11-06，WRouter 客户端维度归一 B-1b）。
- **应用**：任何「写侧存 id / 读侧兜底历史数据」的归一改造；别名/映射表要同时能命中**输入形态**与**输出形态**。

### L-029

**收口帧不是内容帧：done 事件只收口、不重发**

- **规则**：上游协议里带 `done` / `completed` 后缀的事件，默认语义是**收口**（这个 item 到此为止），**不是**「再发一次内容」。解码层遇到这类事件时：① **不得重发开场**（不得再推一次 `ToolCallStart` / `PartStart`）；② 帧里携带的**全文 / 完整参数只作校验**，不进增量通道；③ 已经开过场的 item **只收口一次**。确实需要「上游没给增量、只给了终值」时，走**显式的补齐**通道，且只在「一个字符都没推过」时补一次 —— 绝不重发。
- **why**：2026-11-06 —— Responses 原生上游对同一个 `function_call` 推两次开场（`response.output_item.added` + `response.output_item.done`，后者带**最终**参数），旧解码层两次都当 `ToolCallStart` → 客户端把完整参数收到两遍 → 工具参数被污染成 `{}`（ZCode 实测：8 次子智能体 + 3 次 Bash 全部执行失败）。同族第二处：`response.content_part.done` 携带的是该 part 的**全文**，旧实现当 `PartStart` 重发 → 文本被开两次、说两遍（Qoder 判 `inconsistent_text` 后断连，WRouter 记 499）。第三处：`ResponsesClient` 的 opaque 分支判定写的是 `"output_item.done"`、生产端写的是 `"response.output_item.done"` → **字符串不等，这一支从未命中**（死代码）—— 一旦有人「修好」它，旧逻辑（收口后再把上游 item 推一遍 done）就会让**同一条消息被完成两次**；所以「修死分支」比「留着死分支」更危险。第四处（请求面）：chat 转 Responses 时把 `call_` 开头的来源 id 同时填进 `function_call` 的 `id` 与 `call_id`，违反 Responses 规范（`id` 必须 `fc_` 前缀）→ 严格校验节点 400（`Invalid 'input[7].id': 'call_yDez…'. Expected an ID that begins with 'fc'`）。根因是**同一个**：把「终值帧」当「增量帧」。
- **证据**：seen 1（2026-11-06，ZCode 会话 sess_243861c5 与 Qoder CN 会话 6526b00b 的实测复现）。
- **应用**：任何「多事件协议 → 客户端流」的解码层；新增协议适配器时先确认上游哪些事件是**收口**语义；规范要求 id 前缀的协议（Responses 的 `fc_`）要在**请求面与响应面的全部渲染路径**上统一（L-022 同族遍历：本次共修了 3 条渲染路径）。

### L-030

**分析记录里的「根因编号」不等于实际可触发的路径**

- **规则**：拿到一份「原因 1/2/3/4」的缺陷分析记录后，**先逐条实测坐实可触发路径**，再决定改哪里。记录里的描述可能指向一个**从未被触发的分支**（死代码），而真正在生产里发作的是另一条同族路径。
- **why**：2026-11-06 —— 分析记录把「Qoder 文本重复两遍 + 同一条消息被完成两次」归到 `ResponsesClient` 的 opaque 分支（`close_text_item()` 后透传上游 done item），但实测该分支的判定字符串是 `"output_item.done"`、生产端写的是 `"response.output_item.done"` → **永不命中**。真正让文本重复两遍的是 `content_part.done` 的全文被当 `PartStart` 重发（第二个 `msg_xxx` item 被创建并收口）。若照记录直接去「修好 opaque 分支」，反而会把「同一条消息完成两次」从不可达变成可达 —— 修得越准，越要先证明这条路径真的会被走到。
- **证据**：seen 1（2026-11-06，WRouter 四条 Responses 流式协议缺陷分析）。
- **应用**：任何按外部分析记录排期的缺陷修复；先写最小复现脚本把每条根因跑一遍，再决定落点。

### L-031

**缓存值必须与读取路径的表示一致，有状态引用不进缓存**

- **规则**：响应缓存只能存**读取路径声明的那一种表示**。流式入口不能把上游原始 SSE 字节直接交给非流 JSON 解码器再入缓存；必须先聚合成语义响应，再编码成客户端完整响应 JSON。缓存键还必须在 `previous_response_id` / `conversation` 等有状态引用存在时直接 miss —— 重放无法证明引用归属，宁可不命中。未观察到的 usage 不得写成全零对象。
- **why**：2026-11-07 P5 复核发现：流式缓存把整段 `data: ...` SSE 当 JSON 调 `decode_upstream_json`，解析失败后包成 `{"error":{"message":"<整段 SSE>"}}` 写入缓存；命中时又按客户端 JSON 合成帧，语义完全错误。另有一个同源问题：`semantic_to_domain` 只取 `usage.total`，Anthropic 不报 total 时流式终帧把用量当 0 而省略，但非流 JSON 却按 input+output 算出非零值，违反 C14 跨表示一致。修复即：缓存存聚合后的客户端 JSON、stateful 请求禁用缓存、total 缺省按 input+output 计算。
- **证据**：seen 1（2026-11-07 P5 缓存/A6 接线；旧路径 `forward/stream.rs` 的 `upstream_raw` + `decode_upstream_json` 组合）。
- **应用**：任何「写缓存/重放」路径；任何在多种表示之间共享缓存条目的设计；任何 usage 全 Option 的协议适配。

### L-032

**Windows 上 `child.kill()` 杀不掉 npx 底下的真实进程**

- **规则**：Windows + `shell: true` 启动的子进程，`child.kill()` 只结束 `cmd.exe` 包装层；`npx -> node -> vite` 这条链上的真实进程会变成孤儿。清理必须用 `taskkill /PID <pid> /T /F` 杀整棵树，并放在同步的 `process.once("exit")` 钩子里；不要依赖异步 `setTimeout` 清理，父进程会先退出。
- **why**：2026-11-08 排查 `npm run dev` 起不来：5281/5282 上残留着前几次 dev 的 vite，父进程是仍活着的 `cmd.exe`/`npx`，正是旧代码在旧桌面壳退出时 `fe.kill()` 只杀包装层留下的。随后单靠扩大端口候选只会让每次中断多留一个孤儿，最终耗尽 5280–5285。（P1/P10 起已无 vite dev server，此条作为进程树清理的历史教训保留。）
- **证据**：seen 1（2026-11-08，`scripts/dev.mjs` 退出清理；实测 taskkill /T 后 5280 无监听、无残留 node）。
- **应用**：任何 Windows 上通过 `shell:true`/`npx`/`cargo run` 启动的开发编排脚本；退出路径必须覆盖正常退出、SIGINT/SIGTERM/SIGHUP/SIGBREAK 与异常退出。

### L-033

**集成测试共用固定临时目录，并行时撞 SQLite 锁**

- **规则**：集成测试的 `data_dir` / `config_dir` 必须唯一化 —— 用「进程 id + 递增序号」或 `tag + pid`，不要写死 `temp_dir().join("xxx-test-data")`。
- **why**：2026-11-14 —— `tests/health.rs` 的 `test_settings()` 让三个测试共用 `wr-server-test-data`，CI 上并行执行同时打开同一个 SQLite 文件，在 `PRAGMA journal_mode=WAL` 阶段争抢锁，报 `Storage("pragma failed: database is locked")`，`unknown_route_is_404` 与 `management_health_matches_python_shape` 偶发失败（`-p wr-server --test health`）。本地 CPU 并发低，前两次 CI 都通过，第三次才暴露，一度被误判成网络抖动去重跑。
- **证据**：seen 1（2026-11-14，run 43609690913 日志；修复见 `fix(test): health 测试改用独立临时目录`）。
- **应用**：任何新建的集成测试、任何在测试里 `SqliteStore::open` 或写配置文件的地方。`gateway/common.rs` 与 `routing.rs` 是靠调用点覆盖 `settings.data_dir` 才没踩，新代码不要依赖这种隐式约定。

### L-034

**探测入口必须复用凭据池选钥函数**

- **规则**：供应商探测、协议检测、模型拉取等管理面入口必须复用 `providerProbeApiKey`，不能直接读 legacy `providerApiKey`；解析不到可用密钥时应在前端明确中止，而不是发无认证请求。
- **why**：2026-12-02 协议检测三个协议均返回 `HTTP 401: 未提供令牌`。根因是密钥已迁入 `accounts` 凭据池，但 `provider-endpoints.tsx` 仍只读 `api_key`，导致空密钥进入探测请求。直接修 URL 或协议编码会完全误判。
- **证据**：seen 1（2026-12-02，`provider-endpoints.tsx` 的 `detect()` 使用 `providerApiKey`；同仓 `providerProbeApiKey.test.ts` 已覆盖池优先语义）。
- **应用**：任何新增探测/检测/拉模型入口；改凭据池或 legacy 密钥兼容逻辑时，遍历所有探测调用点确认走同一选钥函数。

### L-035

**提交防重入标记必须用 ref，不能用 state**

- **规则**：弹窗「保存」的防重入标记用 `useRef`（`ref.current` 读、写、`finally` 复位）；`useState` 只用于驱动按钮禁用态。不要用 `if (saving) return; setSaving(true)` 拦重复提交。
- **why**：state 更新要等下一次渲染才反映到闭包，同一事件循环内连调两次 `submit` 两次读到的都是旧值 `false`，防重入完全失效——会发出两次保存请求，第二次可能重复创建或覆盖第一次的结果。2026-12-06 路由密钥新建/编辑弹窗首版就是这样写的，单测连点两次才暴露。
- **证据**：seen 1（2026-12-06，`frontend/src/pages/home/hooks/useApiKeysState.ts` 的 `apiKeySavingRef`；`frontend/tests/hooks/apiKeysState.test.tsx` 覆盖）。
- **应用**：任何带异步提交的弹窗/按钮（新建、编辑、删除、导入）；review 时看到 `useState` 布尔量直接做 `if (x) return` 守卫即判错。

### L-036

**网关不应压缩上游 Prompt；缓存亲和优于请求改写**

- **规则**：不要在网关数据面做 Token 压缩、工具输出裁剪或响应重放。提高缓存命中应通过会话粘性、前缀钉扎和真实缓存指标完成；Prompt 压缩由客户端或 Agent 在发送前决定。
- **why**：压缩会改变消息前缀，可能让上游 Prompt Cache miss；省下的输入 Token 往往抵不过缓存折扣损失，工具输出裁剪还有语义损失。响应缓存则需要跨协议维护完整 key，漏字段会错误命中。2026-12-06 用户决定删除这两类机制，只保留上游缓存与亲和。
- **证据**：seen 1（2026-12-06，Token 压缩/响应缓存下线；`docs/design/缓存亲和与上游缓存.md`）。
- **应用**：任何“省钱”优化先问是否改变请求或响应语义；优先选不改变 Prompt 的亲和路由，而不是请求改写。

### L-037

**并行测试的临时端口分配不能只 bind 后立即释放**

- **规则**：`bind(("127.0.0.1", 0)) → 读端口 → drop` 不是原子分配；并行测试可能拿到同一个临时端口。测试进程内应维护已分配端口集合，分配后不再回收，命中重复时重新申请。
- **why**：释放监听器到服务真正 bind 之间存在窗口，其他测试或系统进程可能复用该端口，表现为偶发 `Address already in use`，与业务代码无关。2026-12-07 GitHub Actions 的 `stop_drain::sse_stream_ends_with_a_service_stopping_notice` 因此在管理面启动阶段失败。
- **证据**：seen 1（2026-12-07，CI run 47850548582；`backend/crates/wr-server/tests/stop_drain.rs` 的 `free_port()`）。
- **应用**：集成测试、并行测试及任何“先探测空闲端口再稍后绑定”的场景。

### L-038

**CPUI `overflow_hidden` 沿布局方向不撑开，不给尺寸会塌成 0 高**

- **规则**：CPUI `Style::overflow_hidden()` 会让容器在布局主轴方向不再随内容生长；纵向容器必须显式给高度、`max_h` 或让它 grow，否则高度只剩 padding，子控件同时被裁出命中区。需要圆角裁切又不想固定高度时，宁可去掉 `overflow_hidden`，或改为只裁横向。
- **why**：P3 快速开始顶部三步卡片容器用 `overflow_hidden()` 做圆角裁切且未给高度，整块塌成 0 高：文字仍在无障碍树（`full` rect）里，但命中区 `clips ∩ full` 为空，cpui-test 点页签/管理按钮全部无效；去掉 `overflow_hidden` 后恢复。同类风险在路由密钥列表、模型面板等所有圆角容器。
- **证据**：seen 2（2026-12-20，`desktop/src/features/quickstart/view.rs` 的三步卡片容器；cpui 0.4.1 `Style::overflow_hidden` 文档与 `Context::after_layout` 的 `clips` 计算；2026-12-21 P8 `desktop/src/features/call_logs/details.rs` 尝试表容器加 `overflow_hidden()` 后高度塌成 1px，行溢出并被下一条日志行盖住，展开行「查看详情」点击被吞；去掉后恢复）。
- **应用**：任何用 `overflow_hidden` 的 CPUI 容器；cpui-test 里「可访问树有名字但点击不生效」先查裁剪区与容器高度。

### L-039

**CPUI 表单字段与弹窗的无障碍名不在 `Role::Label` 上**

- **规则**：`ui.field("名称")` 的可见标题会作为内部控件的无障碍名（`Role::TextInput` / `Role::ComboBox`），本身不作为独立 `Role::Label` 暴露；`ui.alert_dialog(key, title)` 的标题是 `Role::Dialog` 的名字。cpui-test 断言字段/弹窗时用 `find(Role::TextInput, "字段名")`、`find(Role::ComboBox, "字段名")` 或 `find(Role::Dialog, "标题")`；`has_label` 只适用于 `ui.text` / `section_header` / 开关行标题。另 `Badge` 没有 `.outline()`（默认中性即描边样式）。
- **why**：P4 设置页测试首版用 `has_label("全局失败回退")` 与 `has_label("确定删除此代理？")` 均失败，实际元素分别挂在 ComboBox 的无障碍名与 Dialog 名字上；`Badge::outline()` 不存在，直接用默认 Badge 或 `.success()/.warning()`。
- **证据**：seen 1（2026-12-21，`desktop/src/features/settings/cache_page.rs`、`proxy_dialog.rs`；`desktop/tests/settings_cache.rs`、`settings_network.rs`）。
- **应用**：所有用 `ui.field(...)` 与 `ui.alert_dialog(...)` 的 cpui-test 用例；写断言前先确认目标角色。

### L-040

**CPUI 纯图标按钮只有 `tooltip` 不进无障碍名，必须显式 `aria_label`**

- **规则**：`ui.button("").icon(...).icon_only().tooltip(text)` 在无障碍树里的名字仍为空（或只有空标签）；cpui-test 按 `Role::Button` + 名称定位时找不到。纯图标按钮一律同时写 `.tooltip(...)` 与 `.aria_label(...)`（标题栏三键、复制按钮、`field_label_hint` 问号按钮均如此）。另外 `Container`（`ui.row()` / `ui.column()` / `ui.container(Style…)`）没有 `.tooltip()` 方法，提示要挂到其中的 `ui.text(...)` / `ui.button(...)` 上。
- **why**：P5 密钥弹窗测试 `find(Role::Button, "Leave empty to allow all models")` 失败；`field_label_hint` 只设了 tooltip。补 `aria_label` 后通过且读屏可用。把 `.tooltip()` 写在 `ui.column()` 上则直接编译失败。
- **证据**：seen 1（2026-12-21，`desktop/src/ui/components/field.rs` 的 `field_label_hint`；`desktop/tests/api_keys.rs`）。
- **应用**：所有纯图标按钮与自定义小件；断言无障碍名前先确认按钮同时有 tooltip 与 aria_label。

### L-041

**CPUI `ui.select` 的无障碍 value 是选项显示文案；本地缓冲输入不要每帧清缓冲**

- **规则**：① `ui.select(&mut value, &options)` 在无障碍树里的 `node.value()` 是当前选项的**显示 label**（例如 `"Third"`），不是回传的内部值（`"p3"`）；cpui-test 断言下拉当前值要用 label，内部值看应用状态。② 立即模式里边输入边缓冲的字段（如权重）不能在渲染前 `remove` 缓冲再按 `response.changed()` 重插：没有输入的帧 `changed()` 为 false，缓冲会在下一帧丢失；应只读取缓冲、仅在输入变化时写入、在失焦 / 回车 / 提交时清除。
- **why**：P5 面板测试首版断言 `combo.node.value() == "p3"` 与实际 `"Third"` 不符；权重输入在 `type_text` 的后续无输入帧被清掉缓冲，失焦时按旧值 1.0 落库而不是 5。
- **证据**：seen 1（2026-12-21，`desktop/src/features/model_groups/panel.rs` 的权重输入与 `desktop/tests/model_group_panel.rs`）。
- **应用**：所有 `ui.select` 断言与带本地文本缓冲的立即模式输入（数值、名称、搜索词）。

### L-042

**立即模式行内编辑不要用「失焦」触发会切换布局的提交；密码框是 `Role::PasswordInput`；带可见文案的按钮别写 `aria_label`**

- **规则**：① 行内编辑（密钥名称 / 密钥 / 权重）的提交只由回车或 Save 按钮、取消由 Cancel/Esc 触发，**不因 `lost_focus` 立即提交**：鼠标点击 Save 时按下帧先触发输入框失焦，若失焦帧就提交并退出编辑态，原位置会换成另一个控件（掩码按钮），同一帧的释放事件会命中新控件（重新进入编辑）——出现「点保存却重开编辑」。② CPUI `text_input(...).password()` 的无障碍角色是 `Role::PasswordInput`（不是 `Role::TextInput`），切到明文后才回到 `Role::TextInput`。③ 带可见文案的按钮不要再写 `.aria_label(...)`：`aria_label` 会覆盖可见文本成为无障碍名，cpui-test 就无法按显示值（掩码、`Weight 2`、`Key 4`）定位或断言按钮文本；只有纯图标按钮才需要 `aria_label`。
- **why**：P7 密钥池测试 `inline_key_edit_reveal_and_empty_keeps_old` 出现「保存成功但编辑态仍在」；追查发现 press 帧失焦已提交、release 帧命中位置上的掩码按钮重开编辑（draft 为刚保存的新密钥）。密码输入断言 `Role::TextInput` 找不到，改 `Role::PasswordInput` 后通过；掩码与权重按钮因 `aria_label` 覆盖文本而无法按显示值定位。
- **证据**：seen 1（2026-12-21，`desktop/src/features/providers/credentials.rs`、`desktop/src/ui/components/password_field.rs`、`desktop/tests/provider_api_keys.rs`）。
- **应用**：CPUI 立即模式里所有「失焦会改布局」的编辑交互；处理密码输入与带文案按钮的无障碍名 / 断言时。

### L-043

**CPUI 宽内容会按 min-content 撑开主内容列；表头 overlay 会拦截后续浮层；Dialog 宽度固定**

- **规则**：① 页面内含宽内容（1310 宽表、53 周热力图、两列 284 高卡片）时，给页面根列与滚动内容列**固定宽度** `layout::inner_width(ui, compact)`（窗口宽 − 侧栏 − 页面左右内边距；紧凑态无侧栏），否则 CPUI 会按子内容的 min-content 把 `page_frame` 与主内容列整体撑出视口，卡片半宽、热力图格尺寸与工具栏位置全部错位。② `ui.overlay(...)` 参与命中测试并按声明顺序盖住之后声明的内容：用 overlay 做粘性表头会盖住工具栏展开的下拉选项，点选项被吞。表头改为正常布局流 + 上一帧横向偏移回传（`ui.local_mut` 存偏移 + 不一致时 `request_repaint` 追帧），不再用 overlay。③ CPUI `Dialog` 宽度固定且不可配，弹窗内容列不要写死大于对话框的 `.w(...)`，用 `.w_fill()` + 两列等自适应布局，否则右侧列被裁。
- **why**：P8 使用统计页在 1280 宽度下双列卡片被撑到 1268 宽、活跃度格按 24px 上限撑出窗口（「客户端」维度页签与热力图格子坐标 x>1490 点不到）；调用日志页表头 overlay 挡住工具栏密钥下拉的选项点击（选完仍显示「全部密钥」）；当明细弹窗 `w(520)` 右列被裁；尝试表容器 `overflow_hidden()` 复现 L-038。
- **证据**：seen 1（2026-12-21，`desktop/src/widgets/wide_table.rs`、`desktop/src/ui/layout.rs` 的 `inner_width`、`desktop/src/features/usage_stats/{view,activity}.rs`、`desktop/tests/{call_logs,usage_stats}.rs`）。
- **应用**：CPUI 新页面含宽表 / 固定高度卡片 / 固定表头 / 自绘区间；cpui-test 报「元素在窗口外」或下拉选项点不中时先查这两点。

### L-044

**含时间展示的 cpui-test 夹具必须用固定 UTC 串**

- **规则**：界面按原文直接展示（不经本地时区格式化）的时间字段，测试夹具必须写固定 UTC 字符串（如 `"2026-08-15T15:42:00Z"`），不能用本地时间构造；经界面本地化格式化的字段才用 `wr_viewmodel::datetime::local_datetime_iso`。
- **why**：尝试卡的 `startedAt` 按原文展示，P9 夹具用 `local_datetime_iso` 在本地（Asia/Shanghai）输出 `+08:00`、CI（UTC）输出 `+00:00`，当时两张尝试卡快照在 CI 逐像素对比失败（72 pixels differ）。像素快照基线已于 2026-12-25 裁剪，但固定 UTC 串仍保证跨时区时间断言稳定。
- **证据**：seen 1（2026-12-21，P9 CI run 50750993337 失败，`fa0cb5b` 改固定 UTC 串并重录 `p9-detail-attempts{,-expanded}-zh.png` 后通过）；2026-12-25 基线裁剪后规则保留。
- **应用**：所有含时间展示的 cpui-test 夹具；写夹具时先确认该字段是「原文展示」还是「本地格式化」。

### L-045

**删除旧界面/构建链前先清隐藏耦合的脚本与产物**

- **规则**：删除一个被弃用的子系统或界面层（如 `frontend/`、旧桌面壳）前，先全仓 grep 脚本、CI、根 `package.json`、版本同步器、i18n 生成器、图标管线、构建预检与测试夹具对它的引用，逐项决定删除或把源资源迁到新位置；同时清理被旧 `.gitignore` 藏住的未跟踪残留目录。
- **why**：P10 删除 `frontend/` 时暴露出多处隐式依赖：`gen-i18n.mjs` 读前端词表/源码、`build-icon-assets.mjs` 读 `frontend/node_modules/lucide-react`、`packaging/build-icons.mjs` 的 logo 源在 `frontend/src/assets/logo.png`、`scripts/build.mjs` 预检要求 `frontend/node_modules`、`sync-version.mjs` 同步前端包与 `fallbacks.ts`、`validate-capabilities.mjs` 解析前端桥、`setup-dev.mjs` 安装前端依赖；另外旧壳目录与 `desktop/node_modules/` 作为未跟踪残留仍在磁盘上。直接删目录会让 i18n:check、build:icons、build:rpm、契约校验全挂。
- **证据**：seen 1（2026-12-21，P10 收口：删除 `frontend/` 与旧桌面壳残留，同步改写 10+ 脚本/工作流与文档、清理旧壳与 `desktop/node_modules` 未跟踪目录）。
- **应用**：任何「前端退场 / 壳替换 / 子系统删除」的收口阶段；先列引用清单再删，删完跑全量质量门与残留 grep。

### L-046

**纯结构拆分先冻结测试清单、只做等价搬家，断言差异先回退定位**

- **规则**：纯结构/清理重构（拆文件、拆函数、合并重复小工具、改名）前先冻结测试计数与测试名清单；每次搬家后立即编译+测试；任一行行为断言差异视为行为改变，回退该处定位；小工具合并前逐份比对语义并补边界单测（差异如 NaN/inf/`-0.0` 写入注释）。
- **why**：纯结构改动不应改变任何可观察行为，测试清单与断言是唯一回归护栏；CPUI 视图 builder 拆分若隐式改动了控件顺序/间距/文案，行为断言可能仍通过，需靠交互测试与实运行目检补齐。历史上曾以 64 张像素快照守卫，2026-12-25 应用户决定全部裁剪（快照维护成本高、真实缺陷仍靠目检发现）。
- **证据**：seen 1（2026-12-21，CPUI 收口 S0~S5：`desktop/src` 11 个 >1,000 行文件清零、生产 ≥200 行函数清零；桌面测试 569→572、后端 1273→1275，64 张快照全程零重录；S1~S4 提交 `d953c31`/`b5b72cf`/`6241b06`/`92a2b8d`）；2026-12-25 裁剪基线与 `*_snapshots.rs`。
- **应用**：任何大规模代码收口/拆目录/抽函数任务；先按 `git log` 固定基线 commit，再按阶段验证并回写方案实施记录。

### L-047

**同端口换 host 不能在旧监听未释放时预绑定；切换失败立即回退旧地址**

- **规则**：网关热切换地址时，“先 bind 新 listener、排空旧监听后再切换”的零中断策略只适用于不会与旧监听重叠的新地址（换端口）；同端口换 host（如 `127.0.0.1 ↔ 0.0.0.0`，或 IPv6 双栈通配）新旧监听地址重叠，旧监听释放前 bind 必然 `EADDRINUSE`（`SO_REUSEADDR` 无法让活跃监听重叠）。同端口场景应跳过预绑定，让网关任务排空并释放旧监听后再自行 bind；新地址 bind 失败时立即重绑旧地址（不要走普通恢复的 3 秒退避），管理面同步回滚配置。
- **why**：开启「允许局域网访问」把 host 从 `127.0.0.1` 改为 `0.0.0.0`（端口不变 3460）时，`applyGatewayAddress` 预绑定 `0.0.0.0:3460` 与自身仍在监听的 `127.0.0.1:3460` 重叠，报 HTTP 400 `Address already in use (os error 98)`；原实现把预绑定当成了所有地址切换的前置校验，忽略了同端口重叠场景。
- **证据**：seen 1（2026-12-25，`backend/crates/wr-server/src/admin/service_control.rs` 的 `svc_apply_gateway_address` 同端口跳过预绑定；`src/lib.rs` 的 `run_gateway_face` 失败快速回退；`tests/service_control.rs::apply_gateway_address_same_port_switches_host`，Windows 与 WSL Linux 均通过）。
- **应用**：所有“新旧 listener 同时存在或热切换”的服务控制逻辑；先判断新地址是否可能与旧监听重叠，重叠时只能先释放再绑定，并准备回滚重绑路径。

### L-048

**大响应预览必须设渲染预算；mimalloc 跨线程留存要按分配线程回收**

- **规则**：① 日志详情的响应 Markdown 预览只渲染前 32,000 字符（完整正文仍在「JSON 原文」/下载），避免 CPUI 为一整段超大 Markdown 建出巨量文本/布局节点且 `clear()` 不缩容导致高水位常驻。② 离开日志详情/使用统计页时释放详情、派生与正文解析缓存，窗口不可见/最小化满 60 秒再统一释放并回收空闲内存。③ 用 mimalloc 时 UI 线程调用 `mi_collect(true)` 收不到其他线程堆里的留存：RPC 复用 worker 池空闲 300ms 后在自己的线程回收，内嵌 Tokio worker 用 `on_thread_park` 节流回收；单次请求新建线程也会制造独立堆，应改固定复用池。
- **why**：0.3.2 Linux 实测 WRouter 空闲 100+MB、使用约 200MB；385KB 合成响应在旧版打开详情响应标签峰值 208MB、离开后仍 184MB。排查发现 CPUI `Context` 大量布局/文本缓存分配为大块且离开后不释放，同时 mimalloc 的 `malloc_huge/committed` 在 UI 线程 `mi_collect` 后几乎不降（留存来自 RPC/Tokio 线程堆）。加预览预算、页面/隐藏释放与线程级空闲回收后，同流程峰值 131MB、离开后 104MB，冷启动空闲 64MB。
- **证据**：seen 1（2026-12-25，`desktop/src/features/call_log_detail/{state,response_tab}.rs`、`desktop/src/platform/memory.rs`、`desktop/src/runtime/threads.rs`、`desktop/src/backend/mod.rs`；WSL Ubuntu Xvfb 对照 0.3.2 AppImage 与本地 release 二进制）。
- **应用**：给 CPUI 即时模式页面加大预览/大列表时先做字符或条目预算；使用 mimalloc 且存在多线程分配/跨线程释放时，回收点要放在各长期线程；页面切换/窗口不可见是释放可重建缓存的时机。

### L-049

**CPUI 0.4.1 的 `ui.select` 弹层宽度锁死触发框；长选项必须改用自适应下拉**

- **规则**：项目内下拉交互统一用 `ui::components::select::UiSelectExt::select_adaptive`（`use crate::ui::components::select::UiSelectExt;`）：触发框仍可 `.w(168.0)` / `.w_fill()` / `.small()` / `.disabled()` / `.disabled_options()` / `.aria_label()`，弹层改用 `ui.dropdown_menu` 按最长选项自动撑开并保留 `Role::ComboBox` / `Role::ListBoxOption` 与 `aria_value` 当前显示值；构建器标 `#[must_use]` 且不会自动占位，链尾必须调用 `.changed()` 或 `.response()`。不要再新增裸 `ui.select`。
- **why**：CPUI 0.4.1 `select.rs` 把弹层宽度设为触发框本地宽度，调用日志模型筛选固定 168px 时 `Agnes/agnes-2.5-flash` 等长模型名在面板中被截断；`dropdown_menu` 的 `Place::Anchored` 面板按内容宽度自适应。
- **证据**：seen 1（2026-12-25，`desktop/src/ui/components/select.rs`、`desktop/tests/call_logs.rs::model_filter_popup_width_adapts_to_long_options`）。
- **应用**：新增或改造 CPUI 下拉筛选 / 表单选择；先确认弹层是否随最长选项自适应，再检查触发框与无障碍语义是否保留。

### L-050

**CPUI 问号提示只挂一层浮窗：内建 tooltip 与 hover_card 不能同时使用**

- **规则**：`field_label_hint` 这类提示小件只保留 CPUI 内建 `tooltip`（延迟 100ms、最大宽 320 自动换行、支持 `\n`）；不要在同一触发控件上再声明 `ui.hover_card`。若确需 hover_card，必须设 `.w(...)` 固定宽度，且不能保留 icon-only 按钮的 `.tooltip`（CPUI 调试断言要求 icon-only 按钮必须有 tooltip，二者共存会出双层浮窗）。
- **why**：2026-12-26 快速开始两个网关卡问号提示出现「刚出现正常、随即变单行长条」：内建 tooltip 100ms 先弹出并按 320 宽换行（304×31），500ms 后 hover_card 打开、因未设宽按内容单行自适应（348×14）叠在 tooltip 上，观感即单行长条。`field_label_hint` 原先同时调用 `.tooltip(text)` 与 `ui.hover_card(...)`，两套计时与宽度策略叠加。
- **证据**：seen 1（2026-12-26，`desktop/src/ui/components/field.rs` 改为仅内建 tooltip；cpui-test 150ms/700ms 悬停几何由双标签（304×31 + 348×14）变为单标签 304×31）。
- **应用**：新增/调整 CPUI 提示浮窗（tooltip / hover_card / popover）时只保留一种实现；用 cpui-test `hover` + `advance` 分别检查 150ms 与 700ms 的标签数量与矩形，避免双层浮窗。

### L-051

**CPUI 的 `LoaderCircle` 只是静态字形；进行中状态必须用 `.loading(true)` 或 `ui.spinner()`**

- **规则**：CPUI 0.4.1 里 `icons::draw(ui, "LoaderCircle", …)` 与 `.icon(icon_source("LoaderCircle", …))` 映射到内建 `IconName::Loader`，**不会旋转、也不请求重绘**。按钮的进行中状态统一写成 `.disabled(其它禁用条件).loading(busy)`（CPUI 自动禁用、忽略点击、不变暗，并在图标位画持续旋转的 spinner）并**同时把文案切成进行时**；图标只在非 busy 时挂（busy 时挂了也会被 `.loading` 吞掉）。非按钮位置的指示器用 `ui.spinner().size(…)`。不要用「busy 时换成 `LoaderCircle` + `.disabled(busy)`」表达进行中——那只会得到一个变灰的静态圆圈。
- **why**：2026-12-27 用户反馈模型列表「开始检测」在检测期间既不变「检测中」、左侧圆圈也不转：`models.rs` 正是这种写法，叠加 `.disabled` 后主色按钮还被压成灰色。全仓排查出同族 7 处（端点测速按钮与逐条目指示、端点检测按钮、代理检测弹窗「开始检测」文案、获取模型 / 调用日志详情加载卡、网关地址「切换中」按钮上一处被 `.loading` 吞掉的死图标）。
- **证据**：seen 1（2026-12-27，`desktop/src/features/providers/{models,speedtest,endpoints,models_fetch}.rs`、`desktop/src/features/call_log_detail/view.rs`、`desktop/src/features/settings/{proxy_check,gateway_page}.rs`；回归测试 `desktop/tests/provider_probes.rs::busy_probe_buttons_switch_to_progress_labels`；临时数据目录实运行连拍两帧，按钮图标区像素变化而旁侧静止文字为 0）。
- **应用**：新增任何「发起 RPC / 耗时操作」的按钮或加载指示时；排查「转圈不动」先 grep `"LoaderCircle"`，出现处必须换成 `.loading(true)` 或 `ui.spinner()`。

### L-052

**卡片 / 弹窗内的嵌套框统一 `surface::inset_box`，不要写「只有边框」的盒子**

- **规则**：叠在卡片（`theme.surface`）或弹窗上的带边框盒子（结果条目、空态框、折叠分区、列表组框、展示区）一律用 `ui::components::surface::inset_box(ui, 基础样式)`；`ui.scroll()` 等链式容器用同一文件的 `inset_style` 取色（`tokens().surface_inset` 底 + `tokens().border_subtle` 边 + `radius` 圆角）。不要写 `.border(…)` 而不留 `.bg(…)` 的容器：CPUI 弹窗底色就是 `theme.surface`，与页面卡片同色，只有边框的盒子在深浅色下都与父级完全同色。盒子里再套盒子时内层再深一级取 `theme.muted`（阶梯分档卡），否则两层同色。
- **why**：2026-12-27 用户反馈可用性检测结果弹窗「卡片背景和结果展示区颜色一样，没有色差和层次感」：结果卡与空态框只有 1px 边框。全仓扫描出同族 19 处（供应商的端点检测结果、模型范围、获取模型、阶梯定价、密钥/端点/模型列表组框；调用日志详情的执行轨迹、折叠分区、请求头、对话视图、捕获区；快速开始的密钥列表与供应商/模型浏览框）。这些位置各自手写样式，没有共同入口，零散修补容易再次漂移。
- **证据**：seen 1（2026-12-27，`desktop/src/ui/components/surface.rs` 新增 `inset_box` / `inset_style`；上述 19 处改为调用它，`models.rs` 模型列表组框的 `muted.alpha(0.12)` 一并统一；实运行像素：深色弹窗 `#1e1d23` → 卡片 `#232429`，浅色 `#ffffff` → `#f7f8fb`）。两张纯表格框（调用日志尝试表、Markdown 表格）表头已有底色，按表格惯例未改。
- **应用**：新增卡片/弹窗内的条目、分区、组框时；排查「没有层次感」用脚本扫 `ui.container/row/column/scroll` 链里含 `.border(` 且无 `.bg(` 的位置（注意 `ui.row()`/`ui.scroll()` 空括号后接链式样式也要扫）。
### L-053

**CPUI 禁用按钮的鼠标悬停 tooltip 不弹：非禁用容器锚点 + `focus_trigger`，弹窗底部用 `Side::Top`**

- **规则**：CPUI 0.4.1 里按钮禁用后 `respond_with_focus` 的 `live = !self.disabled` 使 `response.hovered` 恒为 false；即便加 `.focusable_when_disabled(true)`，按钮也在 `focus_only` 分支以 `ui.widget(id, node, true)`（passive）注册、不进 `ctx.hits`，因此按钮自身的 `.tooltip(...)` 在禁用态**只响应键盘聚焦、不响应鼠标悬停**。要让禁用说明在鼠标悬停与键盘聚焦下都弹出且只有一层浮窗：按钮保留 `.disabled(cond).focusable_when_disabled(true)` 但**不写 `.tooltip`**；外面套非禁用的 `ui.container(Style::row().items_center())` 并用 `children_with_response` 返回按钮 `Response`、拿到容器锚点 `Response`（`response.hovered` 覆盖子控件，启用态同样为 true）；最后调用 `ui.tooltip_with(&anchor, text).side(Side::Top).focus_trigger(&button_response)`。页脚等贴底按钮建议 `.side(Side::Top)` 向上弹，避免底部 tooltip 压在弹窗下边框上。同一控件不要同时再挂 `Element::tooltip`。
- **why**：2026-12-29 实现模型「智能配置」按钮（未命中禁用 + tooltip 说明匹配依据）时，按 CPUI 文档示例写 `.disabled(true).focusable_when_disabled(true).tooltip(...)` 导致 cpui-test 悬停断言失败；读源码确认 `respond_with_focus` 的 `live` 与 `passive` 后改容器锚点方案通过。目检还发现两处视觉问题：模型名旁徽标右缘紧贴弹窗滚动条（行尾补 `.pr(8.0)` 让开），底部按钮默认向下 tooltip 压到弹窗边框（改 `Side::Top`）。
- **证据**：seen 1（2026-12-29，`desktop/src/features/providers/model_form.rs` 的 `model_form_footer` 与 `model_form_basics`；回归测试 `desktop/tests/provider_models.rs::add_model_smart_config_auto_manual_button_and_tooltip` 断言禁用态悬停后提示标签数量恰为 1；CPUI 0.4.1 源码 `src/ui.rs` `respond_with_focus`、`src/ui/button.rs` `focus_only`、`src/context.rs` `hits` 跳过 `passive`；实运行离屏渲染截图复核）。
- **应用**：所有「禁用态也要展示不可用原因」的按钮 tooltip；弹窗底部边缘按钮的 tooltip 方向选择；写 tooltip 测试时用悬停标签数量断言防双浮窗。
### L-054

**CPUI 滚动条是覆盖式绘制（默认 `gutter=false` 会压右侧内容）；`set_scroll_offset_x` 对纯横向 `flex_row` 打不中滚动状态**

- **规则**：
  1. CPUI 的 `ui.scroll()` 滑块用 `Pin::Right` 画在内容上方且默认 `gutter=false` 不占宽度，`.w_fill()` 输入框/下拉框与右对齐数字会一直排到滚动容器最右缘而被滑块压住（模型弹窗滑块穿入输入框聚焦环、排行榜数值末位与滑块像素重叠）。WRouter 已在 `desktop/vendor/cpui` 让未显式指定沟槽的**纯竖向** `ui.scroll()` 默认预留右侧 `GUTTER`（`make_room` 用 `padding.right.max(GUTTER)` 下限预留而非累加），横向 `flex_row` 与双轴 `both_axes` 默认不加。**不要把 `ScrollSetup::default().gutter` 全局改成 `true`**：`ui.table` 默认高度公式（`table.rs` 的 `across_bar`）与 `ui.list` 直接消费 `make_room` 结果，会把沟槽算进默认行高/表格总高并挤压横向滚动区。自带内边距且需左右严格对称的容器（如侧栏 `.px(8)` 导航）显式用 `.scrollbar_overlay()` 豁免；`ui.list` 需要让位时显式 `.scrollbar_gutter()`；内部是固定宽 `w(W)` 子列的滚动区（如使用统计外层页）子列宽需同步减去沟槽宽，否则固定子列不收缩仍伸到滑块下并可能撑出横向滚动。
  2. CPUI 0.4.1 上游键值缺陷：纯横向 `flex_row`（非 `both_axes`）在 `scroll_area` 里以原始 `id` 注册进 `ctx.scrollers` 并把 `ScrollState` 存入 `ctx.scroll[id]`，而 `scroll_offset_x` / `set_scroll_offset_x` 固定读写 `across(id)`（只有 `both_axes` 才存在该键），导致对纯横向容器调用 `set_scroll_offset_x` 完全无效（`wide_table` 表头因此不随表体横向滚动）。vendor `scroll.rs` 已按 `ctx.scroll.get(&area.id).is_some_and(|s| s.horizontal)` 分支兼容；不要绕过 vendor 自写偏移同步。
- **why**：细滚动条把宽度从 6/10 改为 4/6 后，原本被粗滑块盖住的不显眼重叠变成了细线穿入输入框圆角光环与数字笔画的明显错位；排查时发现单独修弹窗不够，排行榜卡片（`widgets/ranking.rs`）同样压数字末位，且 `wide_table` 还叠加了上游横向偏移键值 bug。
- **证据**：seen 1（2026-12-29：用户截图实测模型弹窗名称输入框聚焦环与滑块在 x=583..589 处相交并被圆角环切出凹口；排行榜 `7,453` 白色笔画像素与滑块同落在 x=845..849；`scroll.rs` `make_room`/`scrollbar`/`set_scroll_offset_x` 与 `container.rs` `make_room` 源码核对；修复后回归测试 `desktop/tests/scrollbar_gutter.rs` 4 项覆盖排行榜数值让位、默认沟槽与 overlay 豁免、横向滚动高度居中不被挤压、宽表横滚表头对齐，全量测试通过）。
- **应用**：新增竖向滚动容器默认自带右侧沟槽，无需逐个手写 `.scrollbar_gutter()`；只有自带对称内边距或特殊固定宽同步场景才考虑 `.scrollbar_overlay()` 并注明理由；升级 `desktop/vendor/cpui` 时按 `PATCHES.md` 重贴全部滚动与 Field 补丁。
