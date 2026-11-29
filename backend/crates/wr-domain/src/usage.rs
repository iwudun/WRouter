//! 用量归一化(镜像 Python `domain/protocol/usage.py` 的 relay 子集)。
//!
//! relay 从流式终态事件里捕获 token 用量;上游命名惯例不一
//! (OpenAI `prompt_tokens` / Anthropic `input_tokens` / Gemini
//! `promptTokenCount`),归一后按「计数器取 max」合并——上游 usage
//! 事件是累计快照,重复终态块不得重复计数。

use serde_json::Value;

/// 归一化后的用量计数器(内部命名,镜像 Python `empty_usage()` 键;
/// `reasoning_tokens` 是 Rust 新增计数器,无 Python 镜像 —— OpenAI
/// `completion_tokens_details.reasoning_tokens` / Gemini
/// `thoughts_token_count` 方言,Anthropic 的思考计入 output 无独立键)。
///
/// 两个布尔标记(20261126_01 §4.2)只参与计费、不落盘:数值来自上游
/// 语义,标记同样在上游解码侧定死,计费公式不感知客户端协议。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_write_tokens: i64,
    pub total_tokens: i64,
    pub reasoning_tokens: i64,
    /// `input_tokens` 是否已含缓存读 / 写(OpenAI / Gemini / Responses
    /// 系 `prompt_tokens`/`promptTokenCount`/`input_tokens_details` 语义
    /// = true;Anthropic 互斥语义 = false)。
    pub input_includes_cache: bool,
    /// `output_tokens` 是否已含推理 token(OpenAI / Anthropic = true;
    /// Gemini `candidatesTokenCount` 不含 `thoughtsTokenCount` = false,
    /// 计费时须把思考并回输出)。
    pub output_includes_reasoning: bool,
}

impl Default for Usage {
    fn default() -> Self {
        Self {
            input_tokens: 0,
            output_tokens: 0,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            total_tokens: 0,
            reasoning_tokens: 0,
            // 无缓存计数时两种语义等价,取互斥(false)为保守缺省;
            // 缺省推理视为已含 output(OpenAI / Anthropic 是多数)。
            input_includes_cache: false,
            output_includes_reasoning: true,
        }
    }
}

impl Usage {
    pub fn empty() -> Self {
        Self::default()
    }

    /// 按「逐计数器取 max」合并一次归一化用量(镜像 `record_usage`)。
    ///
    /// 计费标记合并(20261126_01 §4.2):`input_includes_cache` 取「或」
    /// (任一来源声明含缓存即按含缓存扣除);`output_includes_reasoning`
    /// 取「与」——缺省 true,唯有全部来源声明已含才不加回,任一 Gemini
    /// 来源(false)都要把 thoughts 并回计费输出。多供应商混合尝试时
    /// 标记对其中一部分可能不准 —— 已知边界(方案 R2)。
    pub fn merge_max(&mut self, other: Usage) {
        self.input_tokens = self.input_tokens.max(other.input_tokens);
        self.output_tokens = self.output_tokens.max(other.output_tokens);
        self.cache_read_tokens = self.cache_read_tokens.max(other.cache_read_tokens);
        self.cache_write_tokens = self.cache_write_tokens.max(other.cache_write_tokens);
        self.reasoning_tokens = self.reasoning_tokens.max(other.reasoning_tokens);
        self.total_tokens = self
            .total_tokens
            .max(other.total_tokens)
            .max(self.input_tokens + self.output_tokens);
        self.input_includes_cache = self.input_includes_cache || other.input_includes_cache;
        self.output_includes_reasoning =
            self.output_includes_reasoning && other.output_includes_reasoning;
    }

    /// 逐计数器**相加**合并一次用量(阶段五 C-3 续写场景)。
    ///
    /// 与 [`Usage::merge_max`] 的语义相反:两次上游尝试的用量是**累加**
    /// 关系(各花各的额度),不是同一份快照的重复上报 —— 断流续写后
    /// 两次尝试的 input/output/cache token 都要计入总账。计费标记合并
    /// 规则同 [`Usage::merge_max`]。
    pub fn merge_add(&mut self, other: Usage) {
        self.input_tokens = self.input_tokens.saturating_add(other.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(other.output_tokens);
        self.cache_read_tokens = self
            .cache_read_tokens
            .saturating_add(other.cache_read_tokens);
        self.cache_write_tokens = self
            .cache_write_tokens
            .saturating_add(other.cache_write_tokens);
        self.reasoning_tokens = self.reasoning_tokens.saturating_add(other.reasoning_tokens);
        self.total_tokens = self.total_tokens.saturating_add(other.total_tokens);
        self.input_includes_cache = self.input_includes_cache || other.input_includes_cache;
        self.output_includes_reasoning =
            self.output_includes_reasoning && other.output_includes_reasoning;
    }
}

/// Python `_as_int`:bool/None → 0;数值/数字字符串走 `int()` 并向零截断;
/// 负数夹到 0;解析失败 0。
fn py_as_int(value: Option<&Value>) -> i64 {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(_)) => 0,
        Some(v) => crate::python_semantics::py_int(v).unwrap_or(0).max(0),
    }
}

/// `field` 支持点路径(元组形态);任一环节非 dict/缺键 → None。
fn lookup<'a>(data: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut node = data;
    for key in path {
        node = node.get(*key)?;
    }
    Some(node)
}

/// `_first_int`:沿字段序找第一个**非零**值。
fn first_int(data: &Value, paths: &[&[&str]]) -> i64 {
    for path in paths {
        let n = py_as_int(lookup(data, path));
        if n != 0 {
            return n;
        }
    }
    0
}

/// `_cache_read`:全部已知方言按序取首个非零;返回值附带来源键名
/// (计费归属判定用,20261126_01 §4.2)。
fn cache_read(raw: &Value) -> (i64, &'static str) {
    const PATHS: [&[&str]; 7] = [
        &["cache_read_tokens"],
        &["cache_read_input_tokens"],
        &["prompt_tokens_details", "cached_tokens"],
        &["input_tokens_details", "cached_tokens"],
        &["cached_tokens"],
        &["cachedContentTokenCount"],
        &["total_cached_tokens"],
    ];
    for path in PATHS {
        let n = py_as_int(lookup(raw, &path));
        if n != 0 {
            return (n, cache_key_family(path));
        }
    }
    (0, "")
}

/// `_cache_write`:总键优先,回退 Anthropic per-TTL 分解;附带来源键族。
fn cache_write(raw: &Value) -> (i64, &'static str) {
    const TOTAL_PATHS: [&[&str]; 3] = [
        &["cache_write_tokens"],
        &["cache_creation_input_tokens"],
        &["input_tokens_details", "cache_write_tokens"],
    ];
    for path in TOTAL_PATHS {
        let n = py_as_int(lookup(raw, &path));
        if n != 0 {
            return (n, cache_key_family(path));
        }
    }
    let Some(creation) = raw.get("cache_creation").filter(|v| v.is_object()) else {
        return (0, "");
    };
    let breakdown = py_as_int(creation.get("ephemeral_5m_input_tokens"))
        + py_as_int(creation.get("ephemeral_1h_input_tokens"));
    let n = if breakdown != 0 {
        breakdown
    } else {
        py_as_int(creation.get("ephemeral_input_tokens"))
    };
    if n != 0 {
        (n, "anthropic_cache_creation")
    } else {
        (0, "")
    }
}

/// 缓存键族(计费归属判定用):`responses` = OpenAI Responses 的
/// `input_tokens_details.*`(inclusive,输入计数已含缓存);`anthropic_*`
/// = Anthropic 互斥族;其余键(`prompt_tokens_details` / 裸
/// `cached_tokens` / Gemini)不属于两族,返回空 —— 只有输入计数本身来自
/// inclusive 键才判 inclusive。
fn cache_key_family(path: &[&str]) -> &'static str {
    match path {
        ["input_tokens_details", _] => "responses",
        ["cache_read_tokens"]
        | ["cache_read_input_tokens"]
        | ["cache_creation_input_tokens"]
        | ["cache_write_tokens"] => "anthropic",
        _ => "",
    }
}

/// 推理(思考)token:输出中用于推理的部分。方言链:OpenAI chat 的
/// `completion_tokens_details.reasoning_tokens`、Responses 的
/// `output_tokens_details.reasoning_tokens`、SGLang 等的顶层
/// `reasoning_tokens`、Gemini 的 `thoughts_token_count` /
/// `thoughtsTokenCount`。Anthropic 无独立字段(思考已计入 output)。
///
/// 返回 (计数, 计数是否来自 Gemini thoughts 键):Gemini 的
/// `candidatesTokenCount` 不含 thoughts,计费时须把思考并回输出
/// (20261126_01 §4.4),该事实由第二个返回值带给
/// `output_includes_reasoning`。
fn reasoning_tokens(raw: &Value) -> (i64, bool) {
    const PATHS: [&[&str]; 5] = [
        &["completion_tokens_details", "reasoning_tokens"],
        &["output_tokens_details", "reasoning_tokens"],
        &["reasoning_tokens"],
        &["thoughts_token_count"],
        &["thoughtsTokenCount"],
    ];
    for (index, path) in PATHS.iter().enumerate() {
        let n = py_as_int(lookup(raw, path));
        if n != 0 {
            // index 3/4 = thoughts 键 → 计费输出要加回。
            return (n, index >= 3);
        }
    }
    (0, false)
}

/// 从任意协议的 usage dict 提取归一化用量;非 dict 返回空
/// (镜像 `normalize_usage`:逐字段「首个非零」方言链)。
///
/// 计费归属判定(§4.2,**先看输入键,再看缓存键族**):
/// 1. 输入计数来自 `prompt_tokens` / `promptTokenCount` → inclusive
///    (这两个协议的定义就是「含缓存」,中转站夹带别的缓存键也不改变
///    含义);
/// 2. 输入计数来自 `input_tokens` / `total_input_tokens` → 看缓存键族:
///    Responses 族(`input_tokens_details.*`)→ inclusive;Anthropic 族
///    或其他键 → exclusive;
/// 3. 没有缓存计数 → exclusive(两种语义结果相同)。
pub fn normalize_usage(value: Option<&Value>) -> Usage {
    let Some(map) = value.filter(|v| v.is_object()) else {
        return Usage::empty();
    };
    const INPUT_PATHS: [&[&str]; 4] = [
        &["input_tokens"],
        &["prompt_tokens"],
        &["promptTokenCount"],
        &["total_input_tokens"],
    ];
    let mut input_tokens = 0i64;
    let mut input_includes_cache = false;
    for path in INPUT_PATHS {
        let n = py_as_int(lookup(map, &path));
        if n != 0 {
            input_tokens = n;
            let key = path[path.len() - 1];
            input_includes_cache = key == "prompt_tokens" || key == "promptTokenCount";
            break;
        }
    }
    let output_tokens = first_int(
        map,
        &[
            &["output_tokens"],
            &["completion_tokens"],
            &["candidatesTokenCount"],
            &["total_output_tokens"],
        ],
    );
    let (cache_read_tokens, cache_read_family) = cache_read(map);
    let (cache_write_tokens, cache_write_family) = cache_write(map);
    // 规则 2:输入来自 exclusive 键时,仅 Responses 族缓存键给出 inclusive
    // 事实;Anthropic 族与其余键(含方言混合)保持 exclusive(R6)。
    if !input_includes_cache
        && (cache_read_family == "responses" || cache_write_family == "responses")
    {
        input_includes_cache = true;
    }
    let (reasoning, reasoning_is_gemini_thoughts) = reasoning_tokens(map);
    // Python `_first_int(...) or (...)`:0 时回退,非零直接采用。
    let total_tokens = first_int(map, &[&["total_tokens"], &["totalTokenCount"]]);
    let total_tokens = if total_tokens != 0 {
        total_tokens
    } else if input_tokens != 0 || output_tokens != 0 {
        input_tokens + output_tokens
    } else {
        0
    };
    Usage {
        input_tokens,
        output_tokens,
        cache_read_tokens,
        cache_write_tokens,
        total_tokens,
        reasoning_tokens: reasoning,
        input_includes_cache,
        output_includes_reasoning: !reasoning_is_gemini_thoughts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalizes_openai_names() {
        let usage = normalize_usage(Some(&json!({
            "prompt_tokens": 3, "completion_tokens": 5, "total_tokens": 8,
        })));
        assert_eq!(usage.input_tokens, 3);
        assert_eq!(usage.output_tokens, 5);
        assert_eq!(usage.total_tokens, 8);
    }

    #[test]
    fn normalizes_anthropic_and_cache_fields() {
        let usage = normalize_usage(Some(&json!({
            "input_tokens": 8, "output_tokens": 3,
            "cache_read_input_tokens": 4, "cache_creation_input_tokens": 2,
        })));
        assert_eq!(usage.input_tokens, 8);
        assert_eq!(usage.cache_read_tokens, 4);
        assert_eq!(usage.cache_write_tokens, 2);
    }

    /// Rust 新增计数器:OpenAI details 嵌套与 Gemini 方言;Anthropic 形态
    /// 无独立键,推理留在 output(不得误报)。
    #[test]
    fn normalizes_reasoning_token_dialects() {
        let openai = normalize_usage(Some(&json!({
            "prompt_tokens": 10, "completion_tokens": 20,
            "completion_tokens_details": {"reasoning_tokens": 7},
        })));
        assert_eq!(openai.reasoning_tokens, 7);
        let responses = normalize_usage(Some(&json!({
            "input_tokens": 10, "output_tokens": 20,
            "output_tokens_details": {"reasoning_tokens": 5},
        })));
        assert_eq!(responses.reasoning_tokens, 5);
        let sglang = normalize_usage(Some(&json!({
            "prompt_tokens": 10, "completion_tokens": 20, "reasoning_tokens": 3,
        })));
        assert_eq!(sglang.reasoning_tokens, 3);
        let gemini = normalize_usage(Some(&json!({
            "promptTokenCount": 10, "candidatesTokenCount": 20,
            "thoughtsTokenCount": 9,
        })));
        assert_eq!(gemini.reasoning_tokens, 9);
        let anthropic = normalize_usage(Some(&json!({
            "input_tokens": 8, "output_tokens": 3,
        })));
        assert_eq!(anthropic.reasoning_tokens, 0);
    }

    #[test]
    fn merge_max_never_double_counts() {
        let mut usage = Usage::empty();
        usage.merge_max(normalize_usage(Some(&json!({"input_tokens": 8}))));
        usage.merge_max(normalize_usage(Some(
            &json!({"input_tokens": 8, "output_tokens": 3}),
        )));
        usage.merge_max(normalize_usage(Some(&json!(
            {"output_tokens": 9, "completion_tokens_details": {"reasoning_tokens": 4}}
        ))));
        assert_eq!(usage.input_tokens, 8);
        assert_eq!(usage.output_tokens, 9);
        assert_eq!(usage.reasoning_tokens, 4);
        assert_eq!(usage.total_tokens, 17);
    }

    /// §4.2 规则 1:输入键是 `prompt_tokens` / `promptTokenCount` →
    /// inclusive;中转站夹带 Anthropic 键名的缓存计数也不改变含义。
    #[test]
    fn prompt_tokens_key_implies_inclusive_cache() {
        let usage = normalize_usage(Some(&json!({
            "prompt_tokens": 100_000, "completion_tokens": 5,
            "prompt_tokens_details": {"cached_tokens": 80_000},
        })));
        assert!(usage.input_includes_cache);
        // 混合体:prompt_tokens 输入 + Anthropic 键名的缓存计数。
        let mixed = normalize_usage(Some(&json!({
            "prompt_tokens": 100_000,
            "cache_read_input_tokens": 80_000,
        })));
        assert!(mixed.input_includes_cache);
        let gemini = normalize_usage(Some(&json!({
            "promptTokenCount": 100_000, "cachedContentTokenCount": 80_000,
        })));
        assert!(gemini.input_includes_cache);
    }

    /// §4.2 规则 2:输入键是 `input_tokens` → 看缓存键族;Responses 族
    /// (`input_tokens_details.*`)inclusive,Anthropic 族 exclusive。
    #[test]
    fn input_tokens_key_resolves_family_from_cache_keys() {
        let anthropic = normalize_usage(Some(&json!({
            "input_tokens": 20_000, "output_tokens": 3,
            "cache_read_input_tokens": 80_000,
            "cache_creation_input_tokens": 10_000,
        })));
        assert!(!anthropic.input_includes_cache);
        let responses = normalize_usage(Some(&json!({
            "input_tokens": 100_000, "output_tokens": 3,
            "input_tokens_details": {"cached_tokens": 80_000},
        })));
        assert!(responses.input_includes_cache);
        // 未知/方言混合键(如 prompt_tokens_details 配 input_tokens):保守
        // 按 exclusive(R6)。
        let unknown_family = normalize_usage(Some(&json!({
            "input_tokens": 100_000,
            "prompt_tokens_details": {"cached_tokens": 80_000},
        })));
        assert!(!unknown_family.input_includes_cache);
    }

    /// §4.2 规则 3:无缓存计数 → exclusive(与缺省一致)。
    #[test]
    fn no_cache_counts_defaults_to_exclusive() {
        let usage = normalize_usage(Some(&json!({
            "input_tokens": 10, "output_tokens": 3,
        })));
        assert!(!usage.input_includes_cache);
        assert!(usage.output_includes_reasoning);
        assert_eq!(normalize_usage(None), Usage::empty());
    }

    /// §4.4:推理计数来自 Gemini thoughts 键 → output 不含推理(计费时
    /// 加回);OpenAI details 键 → 已含(不加回)。
    #[test]
    fn gemini_thoughts_mark_output_excludes_reasoning() {
        let gemini = normalize_usage(Some(&json!({
            "promptTokenCount": 10, "candidatesTokenCount": 20,
            "thoughtsTokenCount": 9,
        })));
        assert!(!gemini.output_includes_reasoning);
        let gemini_snake = normalize_usage(Some(&json!({
            "thoughts_token_count": 4,
        })));
        assert!(!gemini_snake.output_includes_reasoning);
        let openai = normalize_usage(Some(&json!({
            "prompt_tokens": 10, "completion_tokens": 20,
            "completion_tokens_details": {"reasoning_tokens": 7},
        })));
        assert!(openai.output_includes_reasoning);
    }

    /// 合并规则:两个标记都取「或」。
    #[test]
    fn merges_or_the_billing_flags() {
        let exclusive = normalize_usage(Some(&json!({
            "input_tokens": 20_000, "cache_read_input_tokens": 80_000,
        })));
        assert!(!exclusive.input_includes_cache);
        let inclusive = normalize_usage(Some(&json!({
            "prompt_tokens": 100_000, "cached_tokens": 80_000,
        })));
        assert!(inclusive.input_includes_cache);

        let mut merged_max = Usage::empty();
        merged_max.merge_max(exclusive);
        merged_max.merge_max(inclusive);
        assert!(merged_max.input_includes_cache);

        let mut merged_add = Usage::empty();
        merged_add.merge_add(exclusive);
        merged_add.merge_add(inclusive);
        assert!(merged_add.input_includes_cache);
        // thoughts 标记取「与」:任一 Gemini 来源(false)都声明「输出不含
        // 推理」,混入普通来源后仍把 thoughts 并回计费输出。
        let mut thoughts = Usage::empty();
        thoughts.merge_max(normalize_usage(Some(&json!({"thoughtsTokenCount": 3}))));
        assert!(!thoughts.output_includes_reasoning);
        thoughts.merge_max(normalize_usage(Some(&json!({"completion_tokens": 5}))));
        assert!(!thoughts.output_includes_reasoning);
    }
}
