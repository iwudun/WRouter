# WRouter 内置模型库（`catalog.json`）

> 版本：schemaVersion 1 / revision 1 / 数据整理日期 2026-12-29。
> 当前状态：**已接入桌面代码（2026-12-29）**。同目录 `mod.rs` 通过 `include_str!` 内嵌本文件，负责字段/枚举/唯一性校验、预归一索引与「分隔符边界 + 最长优先」包含匹配（`resolve_model_catalog`），单测见 `tests.rs`；模型添加 / 编辑表单与「获取模型」批量添加已消费该目录。维护模型信息仍只需改 `catalog.json`（必要时递增 `revision`、更新 `updated` 并补下方变更记录）。

本目录按厂商维护内置模型信息，用于「添加模型」和「获取模型」的智能配置预填。**运行时不会按模型名读取本目录**：模型信息只在用户添加 / 确认批量添加时写入普通配置映射。

## 1. 结构与字段约定

顶层结构按厂商组织：

```json
{
  "schemaVersion": 1,
  "revision": 1,
  "updated": "YYYY-MM-DD",
  "vendors": [
    {
      "id": "vendor-key",
      "name": "厂商名称",
      "models": [ /* 模型项 */ ]
    }
  ]
}
```

每个模型项只放准确模型名与五组事实，**不存别名、正则、置信度或来源字段**（来源统一记录在本 README）：

```json
{
  "id": "准确模型 ID",
  "contextWindow": 1000000,
  "maxOutputTokens": 128000,
  "inputTypes": ["text", "image"],
  "outputTypes": ["text"],
  "capabilities": ["toolCall", "reasoning", "structuredOutput", "streaming"]
}
```

字段取值严格跟随 WRouter 现有归一规则（`wr-viewmodel/src/providers/metadata.rs`）：

| 字段 | 允许值 / 约束 |
|---|---|
| `id` | 非空准确模型 ID；不含 `/` 与空白；归一后全库唯一 |
| `contextWindow` | 正整数（token），且 `maxOutputTokens <= contextWindow` |
| `maxOutputTokens` | 正整数（token）。思考与非思考模式有不同上限时取**思考模式最大值**；有默认与最大之分时优先取官方最大输出（Gemini 4 系列例外，见下方口径） |
| `inputTypes` | 只能是 `text` / `image` / `video`，必须含 `text`。厂商支持 `audio` / `pdf` 时**只写 WRouter 能表达的子集**，不写 audio / pdf |
| `outputTypes` | `text` / `image` / `video` / `audio` / `vector`。本库当前都是文本生成模型，统一为 `["text"]` |
| `capabilities` | `toolCall` / `reasoning` / `structuredOutput` / `streaming` 的非空子集（纯流式非推理模型可只留 `["streaming"]`） |

Gemini 4 系列特殊口径：Google 官方给出 `64K / 1M`（默认同步 64K，后台长解码可到 1M）。本库把 `maxOutputTokens` 记为默认同步单次输出上限 **65,536**，避免把需要后台长解码模式才能达到的上限当成常规 `max_tokens` 上限。

模型排序与维护：

- 厂商顺序固定在上表与 `vendors` 数组顺序；新增厂商加在对应分组末尾或按维护顺序插入，键名 `id` 用稳定小写 ASCII（如 `openai`、`qwen`、`zhipu`）。
- 每个厂商内的 `models` 按 `id` 字典序排列，便于审查 diff。
- 同一模型的 `org/model` 前缀、`models/` 前缀、`-latest`、日期快照等变体**不另建条目**；直接由智能配置的「归一 + 分隔符边界 + 最长包含匹配」命中。只有参数 / 模态 / 容量确实不同的独立变体才单列条目。
- 改动数据后同步递增 `revision`、更新 `updated`，并在下文「变更记录」补一行。

## 2. 当前规模与厂商分布

共 **17 家厂商、146 个模型条目**：其中 **123 条提取自 ZCode 内置目录解析结果**，**23 条来自 2026-12-29 网络搜集补充**。

| 厂商键 | 厂商 | 模型数 | 主要来源 |
|---|---|---:|---|
| `openai` | OpenAI | 22 | ZCode + OpenAI 官方目录 / 变更日志补充 |
| `anthropic` | Anthropic | 17 | ZCode + Anthropic 官方模型概览 / 发布记录补充与修正 |
| `google` | Google | 5 | ZCode + Google Gemini 官方文档补充 |
| `xai` | xAI | 5 | ZCode + xAI 官方模型页补充 |
| `deepseek` | DeepSeek | 5 | ZCode（含第三方 / 聚合平台常见模型名） |
| `qwen` | 通义千问 Qwen | 17 | ZCode + 阿里云百炼官方模型页补充 |
| `zhipu` | 智谱 GLM | 27 | ZCode + 智谱 BigModel 官方更新记录校正 |
| `moonshot` | Kimi / Moonshot AI | 15 | ZCode + Kimi API / Kimi Code 官方文档补充 |
| `minimax` | MiniMax | 9 | ZCode + MiniMax 官方模型对比表补充 |
| `xiaomi` | 小米 MiMo | 5 | ZCode + 小米 MiMo 官方更新记录补充 |
| `tencent` | 腾讯混元 Hy | 4 | ZCode + 腾讯云官方模型列表补充 |
| `bytedance` | 字节跳动 豆包 Seed | 7 | ZCode + 火山方舟官方模型列表补充 |
| `stepfun` | 阶跃星辰 StepFun | 3 | ZCode + 阶跃星辰官方模型页校正 |
| `mistral` | Mistral AI | 1 | 网络补充（ZCode 未收录该厂商） |
| `meta` | Meta | 2 | 网络补充（ZCode 未收录该厂商） |
| `amazon` | Amazon | 1 | 网络补充（ZCode 未收录该厂商） |
| `baidu` | 百度文心 ERNIE | 1 | 网络补充（ZCode 未收录该厂商） |

### 2.1 ZCode 提取口径

- 数据源：`resources/reference-projects/ZCode-main/config/provider/zcode-builtin.json`（本快照 `revision 53`）。
- ZCode 不是「一行一个模型」的平面表：它是多层有序规则（模型、API、Endpoint、模板精确、账号精确）。本库**按 ZCode 的解析语义模拟各 Provider 模板解析后**，提取完整上下文、最大输出、输入模态、`supportsToolCall` 与 `supportsJsonSchemaOutput` 等事实，再映射到 WRouter 字段。
- 去重与筛选：
  - 按「去最后一个 `/` 前缀 + 小写 + `.`/`_` 转 `-`」归并同一模型名；选 ID 时优先用官方模板中的模型名（不带命名空间前缀、非纯日期快照）。
  - 剔除 `-free` 免费变体 7 个（`hy3-free`、`mimo-v2.5-free` 等），它们不是独立模型事实。
  - 剔除平台内部代号 `big-pickle`（非公开厂商模型名）。
  - 剔除与基础条目事实等价的纯快照重复项 3 个：`claude-haiku-4-5-20251001`、`qwen3.8-max-0902`、`qwen3.5-plus-20260420`（基础名条目已由包含匹配覆盖其快照输入）。
  - 同一基础名与官方快照若事实不同（如豆包 Coding Plan 基础名与火山方舟 `-260915` 快照输出上限不同），两者都保留，靠最长匹配区分。
- 字段映射：
  - `inputTypes`：取 ZCode 的 text + `supportsImage` + `supportsVideo`，忽略 audio / pdf（WRouter 输入类型不支持）。
  - `outputTypes`：ZCode 本批输出格式均为文本，写 `["text"]`。
  - `structuredOutput`：优先跟随 ZCode 的 `supportsJsonSchemaOutput`（偏 JSON Schema 严格语义）；已由官方结构化输出明确校正的模型除外。
  - `reasoning`：综合 ZCode 推理档位与映射、厂商官方思考能力判定；明确无推理能力的少数旧型号（如 `charglm-4`、`emohaa`、`codegeex-4`）不标 reasoning。注意 ZCode 的 `.*` 基线会给所有未知模型带一个默认 reasoning spec，**不能把基线存在当成模型支持推理的证据**。
  - `streaming`：本库模型均为标准文本聊天模型，标 `streaming`。

### 2.2 ZCode 旧数据已被官方信息校正的主要项

ZCode 快照里部分模板沿用了泛化默认或套餐端点值，与厂商当前官方文档不一致；本库做了显式覆盖并在代码实现测试中应锁定这些关键样本：

- `GLM-5.4`：ZCode 给 500K 上下文，智谱官方为 **1,000,000 上下文 / 128K 最大输出**，支持文本、图片、视频输入（本库不写 file，因 WRouter 无此类型），结构化输出与工具调用支持。
- `GLM-5.3`：ZCode 给 500K，官方为 **1,000,000 / 128K**；官方资料说明 GLM-5.4 才是 GLM-5.x 中首个原生图像理解旗舰，因此 `GLM-5.3` 本库记为仅文本输入；`GLM-5.3-Flash` / `FlashX` 保留多模态。
- `GLM-5.2`：补入官方当前在售型号，1,000,000 / 128K（本库沿用 131,072 表示 128K）并保留思考能力。
- `claude-opus-4-5` / `claude-sonnet-4-5`：按 Anthropic 官方模型概览修正为 **200,000 / 64,000**（ZCode 聚合模板解析成 1M / 128K）；`claude-opus-4-6+`、`claude-sonnet-4-6` 按官方修正为 **1,000,000 / 128,000**。
- `gpt-5.1` / `gpt-5.2`：按公开规格修正为 **400,000 上下文**并保留图像输入与结构化输出；`gpt-5.5` / `gpt-5.5-pro` 修正为 **1,050,000** 上下文。
- `qwen3.8-omni-flash`：按阿里云百炼模型广场官方页修正为 **1,000,000 / 131,072**，输入文本 / 图像 / 视频（厂商另有音频输入，WRouter 无法表达，省略）。
- `step-5-preview`：按 StepFun 官方模型页补充视频输入与结构化输出。
- `MiniMax-M3` / `MiniMax-M3.1-Flash`：按 MiniMax 官方模型对比表修正最大输出到 **524,288**（512K）。
- 豆包 `doubao-seed-2-1-*-260915`、`doubao-seed-evolving` 与腾讯 `hy3` / `hy4-preview`：按火山方舟与腾讯云官方模型列表核对容量上限。

## 3. 网络补充的 23 个新条目（ZCode 缺少）

重点补入 2026 年 11～12 月近期发布、ZCode 快照尚未收录的模型，以及 ZCode 未覆盖厂商的近期主力：

| 厂商 | 新增条目 | 关键规格与依据 |
|---|---|---|
| OpenAI | `gpt-6-sol`、`gpt-6.2-astra`、`gpt-6.2-sol`、`gpt-6.3-astra` | 均为 1.05M（1,050,000）上下文 / 128K 输出；文本+图像输入。`gpt-6.2-*` 于 2026-11-17 上线，`gpt-6.3-astra` 于 2026-12-11 上线（另有音频输入能力，WRouter 不表达 audio 输入，省略） |
| Anthropic | `claude-fable-5-2`、`claude-opus-5-6`、`claude-sonnet-5-6` | Fable 5.2 于 2026-11-09 发布；Opus 5.6 / Sonnet 5.6 于 2026-12-21 发布；均 1M / 128K、文本+图像输入、自适应思考 |
| Google | `gemini-helium` | 2026-12-18 GA，接替 `gemini-4-hydrogen`；1M 上下文、默认同步 64K 输出、文本/图像/视频输入、思考档位 |
| xAI | `grok-4.5` | 官方模型页在役的 Grok 4.5（ZCode 只列了 4.3 / 4.6 / 4.7）；500K 上下文、文本+图像输入；最大输出保守沿用 ZCode Grok 同档 128K |
| 通义千问 | `qwen4-max`、`qwen4-35b-a3b` | `qwen4-max` 于 2026-11-16 上架（preview 已下线），1M 上下文，思考模式最大输出 262,144；`qwen4-35b-a3b` 于 2026-12-04 上架，同为 1M / 思考最大 256K；均支持图像+视频、工具、结构化输出、深度思考与流式 |
| Moonshot / Kimi | `k3.2-flash`、`kimi-k3.2-flash` | 分别为 Kimi Code 与 Kimi API 的官方模型 ID；1M 上下文（定价文档给 1,048,576），原生图像+视频输入，始终思考、五档 `reasoning_effort`。注意：Kimi 官方页面写明 `kimi-k3.2-flash` 在 Kimi API 平台仍需联系销售 / 逐步开放，但模型事实已明确，故收录 |
| MiniMax | `MiniMax-M4-Highspeed` | M4 高速版；1M 上下文，默认 128K / 最大 256K（262,144），文本/图像/视频输入，adaptive 思考 |
| 小米 MiMo | `mimo-v2.6-pro-ultraspeed` | 官方 V2.6 系列第三个成员；与 V2.6-Pro 同档 1M / 128K、全模态理解（WRouter 取文本/图像/视频）、工具 / 结构化输出 / 流式 |
| 腾讯混元 | `hy4`、`hy4-flash` | 官方当前在役正式版（`hy4-preview` 已于 2026-12-07 下线，但作为 ZCode 提取历史项仍保留）；1M（1024K）上下文、64K 最大输出、图片理解、思考与结构化输出 |
| 字节跳动豆包 | `doubao-seed-2-2-turbo-261215` | 2026-12-15 新一代 Seed 2.2 Turbo；1024K 上下文、256K 最大输出、文本/图像/视频（另有音频输入，省略），深度思考 / 工具 / 结构化输出 |
| Mistral AI | `mistral-large-4` | Mistral Large 4（Le Chonk）近期 GA；模型页 ID `mistral-large-4-0`、代码示例 ID `mistral-large-4`，目录用较短基础名 `mistral-large-4` 同时覆盖两者。1M 上下文、最大输出按公开规格取 262,144，图像输入，混合推理（low/medium/high）、结构化输出与函数调用 |
| Meta | `muse-ember-1.1`、`muse-ember-1.0` | Meta Model API 官方页：1,048,576 上下文、524,288 最大输出，文本/图像/视频（另有 audio/pdf 输入，省略），推理档位 minimal～max，支持工具与结构化输出；1.1 为最新版 |
| Amazon | `ergo-1.0` | 2026-12-01 发布；Bedrock ID 为 `amazon.ergo-1.0`（及 `global.` 等前缀），OpenRouter / 其他平台为 `ergo-1.0`，目录用 `ergo-1.0` 同时命中。1,048,576 上下文、131,072 最大输出、纯文本输入，推理 / 工具 / JSON Schema / 流式 |
| 百度文心 | `ERNIE-5.5-Flash-Preview` | 千帆最新基础模型预览版：1M 上下文、默认输出 64K（本库记 65,536），纯文本输入输出；能力按可调用工具 / 结构化输出 / 流式记录，未把未明确确认的思考能力写入 reasoning |

**明确不收录的传闻或未公开型号**：

- `GLM-5.5` / `GLM-6.0`：截至核对日只有传闻 / 灰度转述，智谱官方未发布，不录入。
- `Grok 5`：xAI 官方最新公开文本模型仍是 `grok-4.7`，不录入未发布型号。
- 受限申请制或内部模型（如未公开 API ID 的医疗 / 安全专用变体、Token Plan 已下线 preview 等）不作为常规目录项。

## 4. 资料来源（核对日期 2026-12-29）

优先官方文档 / 模型页 / 变更日志；仅用于交叉参考的第三方汇总表在最后一组单独列出。

- ZCode：`resources/reference-projects/ZCode-main/config/provider/zcode-builtin.json`、`packages/shared/src/model-config.ts`、`packages/provider/src/config/model-config.ts`
- OpenAI：
  - https://platform.openai.com/docs/models
  - https://developers.openai.com/zh-Hans/api/docs/changelog?product=developers
- Anthropic：
  - https://platform.claude.com/docs/en/models/overview
  - https://platform.claude.com/docs/en/release-notes/overview
  - https://platform.claude.com/docs/en/models/opus-5-6/overview
  - https://platform.claude.com/docs/en/models/sonnet-5-6/overview
- Google：
  - https://ai.google.dev/gemini-api/docs/models
  - https://ai.google.dev/gemini-api/docs/changelog
- DeepSeek：
  - https://api-docs.deepseek.com/zh-cn/updates
  - https://api-docs.deepseek.com/zh-cn/quick_start/pricing
- 通义千问 / 阿里云百炼：
  - https://help.aliyun.com/zh/model-studio/newly-released-models
  - https://www.aliyun.com/product/news/32095
  - https://docs.modelstudio.console.alibabacloud.com/tc/model-studio/qwen4-max
  - https://docs.modelstudio.console.alibabacloud.com/tc/model-studio/qwen4-35b-a3b
  - https://bailian.console.aliyun.com/cn-beijing/model/market/detail/qwen4-max
- 智谱：
  - https://docs.bigmodel.cn/cn/update
  - https://datawhalechina.github.io/ai-wiki/chapter03/03-model-api.html （交叉参考：GLM-5.4 开放时间、GLM-5.x 视觉能力与国产近期模型列表）
- Kimi / Moonshot：
  - https://platform.kimi.com/docs/guide/use-thinking-models
  - https://platform.kimi.com/docs/api/models-overview
  - https://platform.kimi.ai/docs/guide/kimi-k3-2-flash-quickstart
  - https://platform.moonshot.ai/docs/pricing/chat
  - https://www.kimi.ai/help/kimi-code/models
- MiniMax：
  - https://platform.minimax.io/docs/guides/text-models-matrix
  - https://platform.minimax.io/docs/api-reference/api-overview
  - https://www.minimax.io/blog/m4
- 小米 MiMo：
  - https://mimo.mi.com/platform/docs/zh-CN/updates/model
- 腾讯云 / TokenHub：
  - https://www.cloud.tencent.com/document/api/296/130051
  - https://cloud.tencent.com.cn/document/api/460/132252
- 火山方舟 / 豆包：
  - https://console.volcengine.com/ark/region:cn-beijing/docs/82379/1330310?lang=zh
  - https://docs.volcengine.com/docs/ark/coze-seed-2-2-turbo
- 阶跃星辰：
  - https://platform.stepfun.com/docs/zh/guides/models/step-5-preview
- Mistral AI：
  - https://docs.mistral.ai/models/mistral-large-4-0
  - https://mistral.ai/news/mistral-large-4-oss/
  - https://docs.mistral.ai/fr/resources/cookbooks/mistral-reasoning
- Meta：
  - https://dev.meta.ai/docs/muse-ember
- Amazon：
  - https://docs.aws.amazon.com/zh_cn/bedrock/latest/userguide/model-card-amazon-ergo-1-0.html
  - https://openapi.felo.ai/zh-CN/models/amazon/ergo-1.0 （交叉参考非 Bedrock ID `ergo-1.0` 的工具 / JSON Schema 与推理字段）
- 百度千帆：
  - https://cloud.baidu.com/product/qianfan_home/model_3.html
  - https://ernie.baidu.com/zh/release/ernie-5-5-flash-preview/
- 仅作交叉参考的第三方目录 / 规格汇总：
  - https://artificialwatch.com/llm-context-windows （每日从 models.dev 拉取的上下文与输出对比）
  - https://www.aimodel.directory/models/ergo-1-0
  - https://token.app/compare/mistral-large-4-0-vs-muse-ember
  - https://llmmodels.org/api-providers/openai

## 5. 维护流程

1. 先在对应厂商的 `vendors[]` 分组内新增 / 修改条目；**不要新建全局 aliases 字段**，把常见写法差异交给智能配置匹配规则（大小写、`.`/`_`→`-`、边界包含、最长优先）。
2. 新模型入目录前确认四件事：准确 API 模型 ID、官方上下文、官方最大输出（思考模式最大值）、官方输入模态与能力。未确认能力宁可不标，不用同家族数据猜。
3. 发现基础名与变体冲突时（如 `gpt-4o` 与 `gpt-4o-mini`），依赖最长匹配而非加前缀排除正则；高混淆变体（mini / flash / pro / vision / code / thinking 等）优先各自入目录。
4. 每次改动更新 `revision` / `updated`，跑下方校验并执行与目录相关的桌面单测（P2 实施后）。

本地快速校验（Node 18+，无需依赖）：

```bash
node -e '
const fs = require("fs");
const c = JSON.parse(fs.readFileSync("desktop/src/features/providers/model_catalog/catalog.json", "utf8"));
const inEnum = new Set(["text", "image", "video"]);
const outEnum = new Set(["text", "image", "video", "audio", "vector"]);
const capEnum = new Set(["toolCall", "reasoning", "structuredOutput", "streaming"]);
const seen = new Set();
let count = 0;
for (const v of c.vendors) {
  if (!v.id || !v.name || !Array.isArray(v.models) || !v.models.length) throw new Error("空厂商分组: " + v.id);
  for (const m of v.models) {
    count++;
    const k = m.id.toLowerCase().replace(/[._]/g, "-");
    if (!m.id || m.id.includes("/") || /\s/.test(m.id) || seen.has(k)) throw new Error("非法或重复 ID: " + m.id);
    seen.add(k);
    if (!Number.isInteger(m.contextWindow) || m.contextWindow <= 0) throw new Error("上下文非法: " + m.id);
    if (!Number.isInteger(m.maxOutputTokens) || m.maxOutputTokens <= 0 || m.maxOutputTokens > m.contextWindow) throw new Error("最大输出非法: " + m.id);
    if (!m.inputTypes.includes("text") || m.inputTypes.some(t => !inEnum.has(t))) throw new Error("输入类型非法: " + m.id);
    if (!m.outputTypes.length || m.outputTypes.some(t => !outEnum.has(t))) throw new Error("输出类型非法: " + m.id);
    if (m.capabilities.some(t => !capEnum.has(t))) throw new Error("能力非法: " + m.id);
  }
}
console.log(`OK: ${c.vendors.length} vendors, ${count} models, schemaVersion=${c.schemaVersion}, revision=${c.revision}`);
'
```

## 6. 变更记录

- **2026-12-29 / revision 1**：首版模型库。从 ZCode revision 53 解析提取 123 个非 free 基础模型条目（剔除 7 个 free、内部代号 `big-pickle` 与 3 个等价纯快照重复项），按 13 家既有厂商 + 4 家新增厂商（Mistral、Meta、Amazon、百度）共 17 组组织；根据官网检索补充 23 个近期缺失模型并校正 ZCode 部分陈旧容量数据。
