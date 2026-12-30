# Vendored `cpui` 0.4.3 — WRouter 本地补丁说明

本目录是 crates.io 上 `cpui` **0.4.3** 发布包的源码副本，通过 `desktop/Cargo.toml` 的
`[patch.crates-io]` 以路径依赖全局替换 `cpui`（版本号保持 `0.4.3` 不变），使
`wrouter-desktop`、`cpui-desktop`、`cpui-test` 解析到同一个 `cpui` 实例。

- 上游包：`cpui-0.4.3.crate`（crates.io）
- 上游包 SHA-256：`0b3466031864764c2d591821e232f716909dae43a9414613b539726e42946acc`
- 许可证：Apache-2.0（见 `LICENSE`、`NOTICE`）
- 保留内容：`Cargo.toml`（原样未改）、`src/`、`examples/`、`LICENSE`、`NOTICE`、`README.md`；
  未复制发布包中的 `Cargo.lock`、`.cargo-ok`、`.cargo_vcs_info.json` 与 `tests/`（`autotests = false`）。
- 本目录已被 `desktop/Cargo.toml` 的 `[workspace] exclude = ["vendor/*"]` 排除，不是工作区成员，
  不参与仓库 `cargo fmt` / `cargo clippy --all-targets` / `cargo test` 的包级执行。

## 补丁清单（相对上游 0.4.3 的全部差异）

### `src/ui/scroll.rs` — 细滚动条宽度与沟槽最小预留

1. 宽度常量（上）与下述 `make_room` 同处 `scroll.rs`：
   ```diff
   -const BAR: f32 = 6.0;
   -const BAR_WIDE: f32 = 10.0;
   +const BAR: f32 = 4.0;
   +const BAR_WIDE: f32 = 6.0;
   ```
2. `make_room` 的沟槽改为「下限预留」而非「累加」（`BAR_INSET=2`、最小滑块 24px、透明度公式、`GUTTER` 公式均不变，`GUTTER` 自动为 10 逻辑像素）：
   ```diff
    if self.gutter && self.show != Scrollbar::Never {
   -    style.padding.right += if down { GUTTER } else { 0.0 };
   -    style.padding.bottom += if across { GUTTER } else { 0.0 };
   +    if down {
   +        style.padding.right = style.padding.right.max(GUTTER);
   +    }
   +    if across {
   +        style.padding.bottom = style.padding.bottom.max(GUTTER);
   +    }
    }
   ```

- **原因**：原宽 6/10 逻辑像素在 DPI 缩放后过粗；且框架滚动条是 overlay（覆盖式）绘制，默认 `gutter=false` 时滑块直接压在 `.w_fill()` 输入框、右对齐数值（如排行榜数值末位、价格单位）之上。
- **影响面**：`scrollbar()` 是唯一绘制滑块的位置；`make_room` 改为 `max` 后，自带内边距的容器（如 `.px(8)`、`.p(8)`）右内边距只提到 10 而不叠成 16/18，保持接近对称；`ui.table` / `ui.list` 用零 padding style 计算沟槽数值处（如 `across_bar`）结果与原完全一致。

3. `scroll_offset_x` / `set_scroll_offset_x` 兼容纯横向 `flex_row` 滚动区（上游键值缺陷修复）：
   - 上游 `scroll_area` 对纯横向 `flex_row`（非 `both_axes`）以原始 `id` 注册进 `scrollers` 并把 `ScrollState` 存入 `ctx.scroll[id]`，但 `scroll_offset_x` / `set_scroll_offset_x` 固定读写 `across(id)`（只有 `both_axes` 才存在该键），导致 `wide_table` 表头用 `set_scroll_offset_x` 同步表体横向偏移时完全打不中表头滚动状态。
   - 补丁：当 `ctx.scroll.get(&area.id).is_some_and(|s| s.horizontal)` 为真时读写 `area.id`，否则保持读写 `across(area.id)`（双轴与纵向行为与上游完全一致）。修复后 `wide_table` 表头横向滚动可与表体对齐（有 `scrollbar_gutter.rs` 回归测试锁定）。

### `src/ui/container.rs` — 纯竖向 `ui.scroll` 默认预留右侧沟槽 + `scrollbar_overlay()`

- 新增 `Container` 内部字段 `gutter_explicit: bool`（`scrollbar_gutter()` 与新增的 `scrollbar_overlay()` 均把它置 `true`）。
- `Container::scrollbar_overlay()`（新增公开方法）：`setup.gutter = false`，显式退回覆盖式滚动条。
- `Mode::Scroll` 调 `scroll_area` 前：若未显式调用过 `scrollbar_gutter()` / `scrollbar_overlay()`，则 `setup.gutter = !self.both_axes && self.style.direction != Direction::Row`（**纯竖向 `ui.scroll()` 默认预留右侧沟槽**；纯横向 `flex_row`、双轴 `both_axes` 保持原默认 `false`）。
- **原因与取舍**：
  - 一次修好全站所有弹窗、排行榜组件、详情/设置/列表页等未开沟槽的竖向滚动区，并让以后新写的竖向 `ui.scroll()` 默认不遮右侧内容；固定预留沟槽也保证滚动条淡入淡出时内容不横向跳动。
  - 不改 `ScrollSetup::default()`（仍为 `gutter=false`），因此 `ui.table` 默认高度公式、`ui.list` 行布局、下拉菜单 / `combobox` / 弹层的默认宽度与行高完全不变。
  - 不默认作用于 `flex_row` / `both_axes`，避免横向代码块/侧栏底栏多出底部空白、以及 `wide_table` 表头表体横向偏移错位。
- **业务层配合**：
  - 侧栏导航 `sidebar.rs`（自带 `.px(8)`，需保持左右 8px 对称）显式调用 `.scrollbar_overlay()`。
  - 使用统计外层竖向滚动内部固定宽列改为 `page_width - 10.0`，给右侧 10px 沟槽精确让位、不产生横向滚动。
  - JSON 树 `ui.list`（`log_body/view.rs`）显式调用 `.scrollbar_gutter()`。

### `src/ui/sidebar.rs` — 分组章节标题轻量化（`sidebar_label`）

- 将 `sidebar_label` 的文本样式由 `.text_sm().muted().font_bold()`（12px + `muted_foreground` + 粗体 700）改为：
  - 字重统一改为 `.font_normal()`（400）：未选中导航项文字是 400 字重 + `muted_foreground`（`sidebar_theme`），原粗体 700 组标题反而比下属导航项更粗更深、层级倒置；
  - 深色主题字色用 `muted_foreground.alpha(0.87)`（在 `chrome` / `background` 底色上对比度仍 ≥4.5:1），浅色主题保持 `muted_foreground`（浅色该 token 对比度本身约 3.6～3.8:1，不再压 alpha 以免小字看不清）。
- **影响面**：`Ui::sidebar_label` 目前仅被主侧栏分组（开始/概览/接入/可观测）与设置侧栏五个分组标题调用，统一轻量化、保持一致。

### `src/ui/form.rs` — `Field::label_badge`

- 为 `Field` 新增 `label_badge: Option<String>` 字段与 `label_badge(text)` builder 方法，并在
  `Field::children` 的非 `ui.form()` 分支把标签与 `success()`（绿色）徽标放进
  `ui.row().items_center().gap(8.0)`。
- **原因**：模型添加/编辑弹窗要求匹配提示徽标「已智能匹配到模型信息」放在「模型名称」标题行旁边、
  用绿色更醒目，同时必须保留 `Field` 原生的标签字体（MEDIUM）、点击标签聚焦输入框、`access.invalid`
  与重名错误红框。
   CPUI 0.4.3 的 `Field` 标签只接受纯文本字符串，业务层无法在不放弃这些原生行为的前提下在标签行插控件。
- **影响面**：纯增量 API，未调用 `.label_badge(...)` 的 `Field` 走原 `None` 分支，渲染与行为逐字节不变。

## 升级记录

- **2026-12-30：0.4.1 → 0.4.3**。使用 crates.io `cpui-0.4.3.crate`，SHA-256 已校验；4 组补丁全部重贴，上游 0.4.3 尚未吸收对应能力。
- 验证：`cargo tree -i cpui` 仅一个 `cpui 0.4.3`；`cargo check`、桌面壳 643 项测试、`cargo clippy --all-targets -- -D warnings`、`cargo fmt -- --check` 均通过。
- Windows 临时实例深色/浅色目检通过；Linux 实机未执行。

## 升级 CPUI 版本时的步骤

1. 将 `desktop/Cargo.toml` 中 `cpui` / `cpui-desktop` / `cpui-test` 版本改为目标版本；
2. 从 crates.io 下载对应版本 `.crate`，用全新解压副本替换本目录的 `Cargo.toml`、`src/`、
   `examples/`、`LICENSE`、`NOTICE`、`README.md`（重新计算上方 SHA-256）；
3. 核对上游 `src/ui/scroll.rs` 是否已支持主题配置滚动条宽度/默认沟槽、`src/ui/container.rs` 是否已有竖向沟槽
   与 overlay 开关、`src/ui/form.rs` 的 `Field` 是否已原生支持标签旁徽标、`src/ui/sidebar.rs` 的 `sidebar_label`
   是否已改为常规字重：已支持的部分优先改用上游能力并移除对应补丁；仍不支持的在新源码上重新套用上述对应补丁，
   并更新本说明（若上游分组标题样式已调整，需重新评估本补丁是否保留）；
4. 运行 `cargo tree -i cpui` 确认全图只有一个 `cpui` 实例，再执行桌面壳完整门禁与 UI 测试。
