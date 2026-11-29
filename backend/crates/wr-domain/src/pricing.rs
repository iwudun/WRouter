//! 模型定价与费用计算(20261126_01 §4/§5/§6.1)。
//!
//! 定价挂在 provider 配置的 `modelPrices` 键上(camelCase,与
//! `modelContextWindow` 同层),`billing` 作为 provider 级兜底(恒按 USD
//! 解释)。计算在写入时冻结(方案定案):按「选档 → 币种归一 → 计价」
//! 的顺序把用量换算成 USD,内部用整数 nano-USD 累计避免 f64 逐项漂移。
//!
//! 纯度:本模块零 I/O、零日志依赖 —— 解析失败走宽容丢弃,坏条目的
//! 告警由 wr-infra 读路径用 [`validate_model_prices`] 自行发出。

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::provider::Provider;
use crate::usage::Usage;

/// 全局默认汇率(1 USD 折合 CNY;设置页 `cost.usdCnyRate` 的缺省)。
pub const DEFAULT_USD_CNY_RATE: f64 = 7.2;

/// 单价上限(USD 或 CNY / 1M tokens;保存期与宽容解析共用,超过视为坏值)。
pub const PRICE_PER_MILLION_MAX: f64 = 1_000_000.0;

// ---------------------------------------------------------------------------
// 类型
// ---------------------------------------------------------------------------

/// 价格录入币种。缺省 CNY(与模型弹窗默认一致);未知值宽容归 CNY。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PriceCurrency {
    #[default]
    Cny,
    Usd,
}

impl PriceCurrency {
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_uppercase().as_str() {
            "USD" => Self::Usd,
            _ => Self::Cny,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cny => "CNY",
            Self::Usd => "USD",
        }
    }
}

/// 单价来源(缓存命中不取价,不在此枚举里)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PriceSource {
    /// 命中 `modelPrices[模型名]`。
    Model,
    /// 命中 provider 级 `billing` 兜底(恒 USD,无分档)。
    Billing,
    /// 未定价:`cost_usd` 记 0,`costUnpriced` 标记。
    None,
}

impl PriceSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Model => "model",
            Self::Billing => "billing",
            Self::None => "none",
        }
    }
}

/// 长上下文分档(整单命中一档;`above_tokens` 严格大于)。
#[derive(Debug, Clone, PartialEq)]
pub struct ModelPriceTier {
    pub above_tokens: i64,
    pub input_per_million: Option<f64>,
    pub output_per_million: Option<f64>,
    pub cache_read_per_million: Option<f64>,
    pub cache_write_per_million: Option<f64>,
}

/// 单模型价格(基础价 + 可选分档;基础 input/output 必填)。
#[derive(Debug, Clone, PartialEq)]
pub struct ModelPrice {
    pub currency: PriceCurrency,
    pub input_per_million: f64,
    pub output_per_million: f64,
    pub cache_read_per_million: Option<f64>,
    pub cache_write_per_million: Option<f64>,
    /// `above_tokens` 升序。
    pub tiers: Vec<ModelPriceTier>,
}

/// provider 级价格目录:精确键 + 规范化键(规范化冲突取字典序最小键,
/// 行为确定可复现)。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModelPrices {
    exact: BTreeMap<String, ModelPrice>,
    /// 规范化键 → 原键(冲突保留字典序较小的原键)。
    normalized: BTreeMap<String, String>,
}

/// 选档、币种归一后的单价(nano-USD / 1M tokens;`tokens × nano / 1e9`
/// 即该项小计)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UnitPrices {
    pub input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_write: i64,
}

impl UnitPrices {
    /// USD / 1M 形态(payload `costBreakdown.unitPrices` 的事实源)。
    pub fn as_f64(self) -> [f64; 4] {
        [
            self.input as f64 / 1e9,
            self.output as f64 / 1e9,
            self.cache_read as f64 / 1e9,
            self.cache_write as f64 / 1e9,
        ]
    }
}

/// 计费输入 / 输出 token 与四项小计(USD)。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CostParts {
    pub billable_input_tokens: i64,
    pub billable_output_tokens: i64,
    /// `input_tokens` 是否已含缓存读 / 写(排障:识别上游计数语义)。
    pub cache_in_input: bool,
    pub input_usd: f64,
    pub output_usd: f64,
    pub cache_read_usd: f64,
    pub cache_write_usd: f64,
}

/// 一次计费的全部事实(写入时冻结;明细进 payload `costBreakdown`)。
#[derive(Debug, Clone, PartialEq)]
pub struct CostOutcome {
    pub usd: f64,
    pub source: PriceSource,
    /// 命中的 `modelPrices` 键或 `"billing"`;未定价为 None。
    pub matched_key: Option<String>,
    /// 命中的 `aboveTokens`;None = 基础价。
    pub tier: Option<i64>,
    /// 价格录入币种(明细展示用)。
    pub currency: PriceCurrency,
    /// 折算时使用的汇率(CNY 录入时;审计用)。
    pub rate: f64,
    pub unpriced: bool,
    /// 计费输入被钳到 0(上游计数不自洽;不静默,进 `costBreakdown.clamped`)。
    pub clamped: bool,
    pub unit_prices: UnitPrices,
    pub parts: CostParts,
}

impl CostOutcome {
    /// 未定价的零值结果(缓存命中分支不取价时也用它表达「未计价」)。
    pub fn unpriced(rate: f64) -> Self {
        Self {
            usd: 0.0,
            source: PriceSource::None,
            matched_key: None,
            tier: None,
            currency: PriceCurrency::default(),
            rate,
            unpriced: true,
            clamped: false,
            unit_prices: UnitPrices::default(),
            parts: CostParts::default(),
        }
    }
}

// ---------------------------------------------------------------------------
// 模型名规范化(§5.3 回退链第 2 级)
// ---------------------------------------------------------------------------

/// 规范化模型名:去 `@YYYYMMDD` 快照后缀、去尾部 effort / 标记后缀
/// (`-high/-medium/-low/-thinking/-reasoning`、`:batch/:free/:thinking`)、
/// 点号↔连字符互换、大小写不敏感。
pub fn normalize_model_key(key: &str) -> String {
    let mut s = key.trim().to_ascii_lowercase();
    // @YYYYMMDD 快照后缀(8 位纯数字才算;带其他 @ 的名字不动)。
    if let Some(pos) = s.rfind('@') {
        let suffix = &s[pos + 1..];
        if suffix.len() == 8 && suffix.bytes().all(|b| b.is_ascii_digit()) {
            s.truncate(pos);
        }
    }
    // 循环剥尾部后缀(容忍组合,如 `:free` 之后还挂 `-high`)。
    const SUFFIXES: [&str; 8] = [
        "-high",
        "-medium",
        "-low",
        "-thinking",
        "-reasoning",
        ":batch",
        ":free",
        ":thinking",
    ];
    loop {
        let mut stripped = None;
        for suffix in SUFFIXES {
            if let Some(head) = s.strip_suffix(suffix)
                && !head.is_empty()
            {
                stripped = Some(head.to_owned());
                break;
            }
        }
        match stripped {
            Some(head) => s = head,
            None => break,
        }
    }
    s.replace('.', "-")
}

// ---------------------------------------------------------------------------
// 解析(读路径宽容:坏条目跳过并保留其余)
// ---------------------------------------------------------------------------

impl ModelPrices {
    /// `modelPrices` dict → 目录。非 dict / 坏条目跳过;未知币种归 CNY;
    /// tiers 排序后逐条校验,坏档位丢弃。
    pub fn from_raw(value: Option<&Value>) -> Self {
        let Some(Value::Object(map)) = value else {
            return Self::default();
        };
        let mut prices = Self::default();
        for (key, entry) in map {
            let Some(raw) = entry.as_object() else {
                continue;
            };
            if let Some(price) = parse_model_price(raw) {
                prices.insert(key.clone(), price);
            }
        }
        prices
    }

    fn insert(&mut self, key: String, price: ModelPrice) {
        let normalized = normalize_model_key(&key);
        match self.normalized.get(&normalized) {
            // 规范化冲突:保留字典序最小的原键(可复现)。
            Some(existing) if *existing <= key => {}
            _ => {
                self.normalized.insert(normalized, key.clone());
            }
        }
        self.exact.insert(key, price);
    }

    pub fn is_empty(&self) -> bool {
        self.exact.is_empty()
    }

    /// 回退链前两级:精确键 → 规范化键。
    pub fn lookup(&self, model: &str) -> Option<(&String, &ModelPrice)> {
        if let Some((key, price)) = self.exact.get_key_value(model) {
            return Some((key, price));
        }
        let normalized = normalize_model_key(model);
        self.normalized
            .get(&normalized)
            .and_then(|key| self.exact.get_key_value(key))
    }

    /// 规范化序列化(provider `to_dict`;空目录由调用方决定不写键)。
    pub fn to_value(&self) -> Value {
        let mut root = Map::new();
        for (key, price) in &self.exact {
            root.insert(key.clone(), price.to_value());
        }
        Value::Object(root)
    }
}

impl ModelPrice {
    fn to_value(&self) -> Value {
        let mut m = Map::new();
        m.insert(
            "currency".to_owned(),
            Value::String(self.currency.as_str().to_owned()),
        );
        m.insert("inputPerMillion".to_owned(), json!(self.input_per_million));
        m.insert(
            "outputPerMillion".to_owned(),
            json!(self.output_per_million),
        );
        if let Some(value) = self.cache_read_per_million {
            m.insert("cacheReadPerMillion".to_owned(), json!(value));
        }
        if let Some(value) = self.cache_write_per_million {
            m.insert("cacheWritePerMillion".to_owned(), json!(value));
        }
        if !self.tiers.is_empty() {
            m.insert(
                "tiers".to_owned(),
                Value::Array(self.tiers.iter().map(tier_to_value).collect()),
            );
        }
        Value::Object(m)
    }
}

fn tier_to_value(tier: &ModelPriceTier) -> Value {
    let mut m = Map::new();
    m.insert("aboveTokens".to_owned(), json!(tier.above_tokens));
    if let Some(value) = tier.input_per_million {
        m.insert("inputPerMillion".to_owned(), json!(value));
    }
    if let Some(value) = tier.output_per_million {
        m.insert("outputPerMillion".to_owned(), json!(value));
    }
    if let Some(value) = tier.cache_read_per_million {
        m.insert("cacheReadPerMillion".to_owned(), json!(value));
    }
    if let Some(value) = tier.cache_write_per_million {
        m.insert("cacheWritePerMillion".to_owned(), json!(value));
    }
    Value::Object(m)
}

fn valid_price_value(value: &Value) -> Option<f64> {
    let number = value.as_f64()?;
    if !number.is_finite() || number < 0.0 || number > PRICE_PER_MILLION_MAX {
        return None;
    }
    Some(number)
}

fn parse_optional_price(raw: &Map<String, Value>, key: &str) -> Option<Option<f64>> {
    match raw.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(value) => valid_price_value(value).map(Some),
    }
}

fn parse_model_price(raw: &Map<String, Value>) -> Option<ModelPrice> {
    let input = raw.get("inputPerMillion").and_then(valid_price_value)?;
    let output = raw.get("outputPerMillion").and_then(valid_price_value)?;
    let currency = raw
        .get("currency")
        .and_then(Value::as_str)
        .map(PriceCurrency::parse)
        .unwrap_or_default();
    let mut tiers = Vec::new();
    if let Some(Value::Array(items)) = raw.get("tiers") {
        for item in items {
            let Some(tier_raw) = item.as_object() else {
                continue;
            };
            // aboveTokens 必填且 > 0。
            let Some(above) = tier_raw
                .get("aboveTokens")
                .and_then(Value::as_i64)
                .filter(|v| *v > 0)
            else {
                continue;
            };
            let (Some(input), Some(output)) = (
                parse_optional_price(tier_raw, "inputPerMillion"),
                parse_optional_price(tier_raw, "outputPerMillion"),
            ) else {
                continue;
            };
            let (Some(cache_read), Some(cache_write)) = (
                parse_optional_price(tier_raw, "cacheReadPerMillion"),
                parse_optional_price(tier_raw, "cacheWritePerMillion"),
            ) else {
                continue;
            };
            tiers.push(ModelPriceTier {
                above_tokens: above,
                input_per_million: input,
                output_per_million: output,
                cache_read_per_million: cache_read,
                cache_write_per_million: cache_write,
            });
        }
    }
    tiers.sort_by_key(|tier| tier.above_tokens);
    tiers.dedup_by_key(|tier| tier.above_tokens);
    Some(ModelPrice {
        currency,
        input_per_million: input,
        output_per_million: output,
        cache_read_per_million: parse_optional_price(raw, "cacheReadPerMillion")?,
        cache_write_per_million: parse_optional_price(raw, "cacheWritePerMillion")?,
        tiers,
    })
}

// ---------------------------------------------------------------------------
// 只读校验(读路径告警 + 保存期拒绝共用;wr-infra 调用并发告警)
// ---------------------------------------------------------------------------

/// 校验 `modelPrices` dict,返回**坏字段的相对路径**列表(相对
/// `modelPrices` 本身,如 `gpt-5.inputPerMillion` / `claude.tiers[1]`)。
/// 空 Vec = 全部合法。宽容解析与本校验共用同一套规则,保证「读路径丢弃
/// 的条目」与「保存期拒绝的字段」一致。
pub fn validate_model_prices(value: &Value) -> Vec<String> {
    let mut bad = Vec::new();
    let Some(map) = value.as_object() else {
        if value.is_null() {
            return bad;
        }
        bad.push(String::new());
        return bad;
    };
    for (key, entry) in map {
        let Some(raw) = entry.as_object() else {
            bad.push(key.clone());
            continue;
        };
        for field in ["inputPerMillion", "outputPerMillion"] {
            match raw.get(field) {
                None => bad.push(format!("{key}.{field}")),
                Some(value) if valid_price_value(value).is_none() => {
                    bad.push(format!("{key}.{field}"));
                }
                _ => {}
            }
        }
        for field in ["cacheReadPerMillion", "cacheWritePerMillion"] {
            if let Some(value) = raw.get(field).filter(|v| !v.is_null())
                && valid_price_value(value).is_none()
            {
                bad.push(format!("{key}.{field}"));
            }
        }
        match raw.get("currency") {
            None => {}
            Some(Value::String(text)) => {
                let upper = text.trim().to_ascii_uppercase();
                if upper != "CNY" && upper != "USD" {
                    bad.push(format!("{key}.currency"));
                }
            }
            Some(_) => bad.push(format!("{key}.currency")),
        }
        if let Some(Value::Array(items)) = raw.get("tiers") {
            for (index, item) in items.iter().enumerate() {
                let Some(tier_raw) = item.as_object() else {
                    bad.push(format!("{key}.tiers[{index}]"));
                    continue;
                };
                match tier_raw.get("aboveTokens") {
                    Some(v) if v.as_i64().is_some_and(|n| n > 0) => {}
                    _ => bad.push(format!("{key}.tiers[{index}].aboveTokens")),
                }
                let mut covered = false;
                for field in [
                    "inputPerMillion",
                    "outputPerMillion",
                    "cacheReadPerMillion",
                    "cacheWritePerMillion",
                ] {
                    match tier_raw.get(field) {
                        None => continue,
                        Some(Value::Null) => continue,
                        Some(value) => {
                            if valid_price_value(value).is_none() {
                                bad.push(format!("{key}.tiers[{index}].{field}"));
                            } else {
                                covered = true;
                            }
                        }
                    }
                }
                // 档位没有任何单价覆盖 = 坏档(保存期拒绝;宽容解析丢弃)。
                if !covered {
                    bad.push(format!("{key}.tiers[{index}]"));
                }
            }
        }
    }
    bad
}

// ---------------------------------------------------------------------------
// 费用计算(§4.1:选档 → 归一币种 → 计价)
// ---------------------------------------------------------------------------

/// provider 级 `billing` 兜底的取价(恒按 USD 解释;缺省 0 与旧公式一致)。
fn billing_per_million(provider: &Provider, key: &str) -> Option<f64> {
    provider
        .billing
        .get(key)
        .and_then(crate::python_semantics::py_float)
        .filter(|value| value.is_finite() && *value >= 0.0 && *value <= PRICE_PER_MILLION_MAX)
}

/// nano-USD / 1M:价格 × 1e9 四舍五入到整数 nano。
fn nano_per_million(price: f64) -> i64 {
    let nano = price * 1e9;
    if !nano.is_finite() {
        return 0;
    }
    // i64 上限 9.2e18 ≫ 价格上限 1e6 × 1e9 = 1e15,不会溢出。
    nano.round_ties_even() as i64
}

/// 单请求费用(方案 §4.1;用量一律取上游语义,标记见 `Usage`)。
pub fn cost(provider: &Provider, model: &str, usage: &Usage, usd_cny_rate: f64) -> CostOutcome {
    // 汇率防御:非有限 / 非正回退默认(展示与折算同一防线)。
    let rate = if usd_cny_rate.is_finite() && usd_cny_rate > 0.0 {
        usd_cny_rate
    } else {
        DEFAULT_USD_CNY_RATE
    };
    // 1) 取价:modelPrices(精确/规范化)→ billing 兜底 → 未定价。
    let (source, matched_key, currency, p_input, p_output, p_cache_read, p_cache_write, tiers) =
        if let Some((key, price)) = provider.model_prices.lookup(model) {
            (
                PriceSource::Model,
                Some(key.clone()),
                price.currency,
                price.input_per_million,
                price.output_per_million,
                price.cache_read_per_million,
                price.cache_write_per_million,
                price.tiers.as_slice(),
            )
        } else if provider.billing.iter().any(|(key, value)| {
            matches!(
                key.as_str(),
                "input_per_million"
                    | "output_per_million"
                    | "cache_read_per_million"
                    | "cache_write_per_million"
            ) && crate::python_semantics::py_float(value).is_some()
        }) {
            (
                PriceSource::Billing,
                Some("billing".to_owned()),
                PriceCurrency::Usd,
                billing_per_million(provider, "input_per_million").unwrap_or(0.0),
                billing_per_million(provider, "output_per_million").unwrap_or(0.0),
                billing_per_million(provider, "cache_read_per_million"),
                billing_per_million(provider, "cache_write_per_million"),
                [].as_slice(),
            )
        } else {
            return CostOutcome::unpriced(rate);
        };

    // 2) 选档:全量 prompt(含缓存读/写)严格大于阈值才命中,取满足的
    //    最后一档(tiers 已升序);无命中 → 基础价。
    let cache_total = usage
        .cache_read_tokens
        .saturating_add(usage.cache_write_tokens);
    let prompt_total = usage
        .input_tokens
        .saturating_add(if usage.input_includes_cache {
            0
        } else {
            cache_total
        });
    let tier = tiers
        .iter()
        .rev()
        .find(|tier| prompt_total > tier.above_tokens);
    let tier_above = tier.map(|tier| tier.above_tokens);

    // 档内取值顺序:档内字段 → 基础价同名字段;缓存两项仍缺 → 该档已
    // 解析的 P_input(§5.3 缓存缺省回退)。
    let tier_value = |tier: Option<&ModelPriceTier>,
                      field: fn(&ModelPriceTier) -> Option<f64>,
                      base: Option<f64>|
     -> Option<f64> { tier.and_then(field).or(base) };
    let base_input = p_input;
    let p_input_eff = tier_value(tier, |t| t.input_per_million, Some(p_input));
    let p_output_eff = tier_value(tier, |t| t.output_per_million, Some(p_output));
    let p_cache_read_eff =
        tier_value(tier, |t| t.cache_read_per_million, p_cache_read).or(p_input_eff);
    let p_cache_write_eff =
        tier_value(tier, |t| t.cache_write_per_million, p_cache_write).or(p_input_eff);

    // 3) 币种归一:CNY 录入按写入时汇率折 USD;`billing` 恒 USD(rate 传 1)。
    let to_usd = |price: f64| -> f64 {
        if currency == PriceCurrency::Cny {
            price / rate
        } else {
            price
        }
    };
    let unit_prices = UnitPrices {
        input: nano_per_million(to_usd(p_input_eff.unwrap_or(base_input))),
        output: nano_per_million(to_usd(p_output_eff.unwrap_or(p_output))),
        cache_read: nano_per_million(to_usd(p_cache_read_eff.unwrap_or(0.0))),
        cache_write: nano_per_million(to_usd(p_cache_write_eff.unwrap_or(0.0))),
    };

    // 4) token 归属:input 含缓存时先扣除(负数钳 0 并标记);输出按
    //    标记决定是否加回推理(Gemini thoughts,§4.4)。
    let (billable_input, clamped) = if usage.input_includes_cache {
        let raw = usage
            .input_tokens
            .saturating_sub(usage.cache_read_tokens)
            .saturating_sub(usage.cache_write_tokens);
        (raw.max(0), raw < 0)
    } else {
        (usage.input_tokens, false)
    };
    let billable_output = if usage.output_includes_reasoning {
        usage.output_tokens
    } else {
        usage.output_tokens.saturating_add(usage.reasoning_tokens)
    };

    // 5) 各项换 nano 累计(i128):tokens × (nano/1M) = tokens × nano / 1e6;
    //    求和后 /1e9 得 USD;落库口径 round 到 1e-10(与旧 cost_of 一致)。
    let part = |tokens: i64, nano: i64| -> i128 {
        (tokens as i128).saturating_mul(nano as i128) / 1_000_000
    };
    let input_nano = part(billable_input, unit_prices.input);
    let output_nano = part(billable_output, unit_prices.output);
    let cache_read_nano = part(usage.cache_read_tokens, unit_prices.cache_read);
    let cache_write_nano = part(usage.cache_write_tokens, unit_prices.cache_write);
    let usd_raw = (input_nano + output_nano + cache_read_nano + cache_write_nano) as f64 / 1e9;
    let usd = (usd_raw * 1e10).round_ties_even() / 1e10;

    CostOutcome {
        usd,
        source,
        matched_key,
        tier: tier_above,
        currency,
        rate: if currency == PriceCurrency::Cny {
            rate
        } else {
            1.0
        },
        unpriced: false,
        clamped,
        unit_prices,
        parts: CostParts {
            billable_input_tokens: billable_input,
            billable_output_tokens: billable_output,
            cache_in_input: usage.input_includes_cache,
            input_usd: input_nano as f64 / 1e9,
            output_usd: output_nano as f64 / 1e9,
            cache_read_usd: cache_read_nano as f64 / 1e9,
            cache_write_usd: cache_write_nano as f64 / 1e9,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn price_entry(value: Value) -> ModelPrices {
        ModelPrices::from_raw(Some(&value))
    }

    fn usage(input: i64, output: i64, cache_read: i64, cache_write: i64, reasoning: i64) -> Usage {
        Usage {
            input_tokens: input,
            output_tokens: output,
            cache_read_tokens: cache_read,
            cache_write_tokens: cache_write,
            reasoning_tokens: reasoning,
            ..Usage::empty()
        }
    }

    fn provider_with(prices: Value) -> Provider {
        let mut provider = crate::provider::Provider::from_raw(
            json!({
                "id": "p", "api_base_url": "https://x.example", "protocol": "openai",
            })
            .as_object()
            .expect("provider dict"),
        )
        .expect("provider");
        provider.model_prices = price_entry(prices);
        provider
    }

    #[test]
    fn openai_inclusive_cache_usage_costs_cache_read_separately() {
        // P1 验收 1:input=100000(含 cache_read=80000)、四价 USD。
        let provider = provider_with(json!({
            "gpt-5": {
                "currency": "USD",
                "inputPerMillion": 1.25, "outputPerMillion": 10.0,
                "cacheReadPerMillion": 0.125, "cacheWritePerMillion": 1.25,
            }
        }));
        let mut u = usage(100_000, 1_000, 80_000, 0, 0);
        u.input_includes_cache = true;
        let outcome = cost(&provider, "gpt-5", &u, DEFAULT_USD_CNY_RATE);
        assert_eq!(outcome.source, PriceSource::Model);
        assert!((outcome.usd - 0.045).abs() < 1e-9);
        assert!((outcome.parts.input_usd - 0.025).abs() < 1e-9);
        assert!((outcome.parts.cache_read_usd - 0.01).abs() < 1e-9);
    }

    #[test]
    fn anthropic_exclusive_usage_counts_cache_write() {
        // P1 验收 2:互斥语义,input=20000、cache_read=80000、cache_write=10000。
        let provider = provider_with(json!({
            "claude-opus-4-6": {
                "currency": "USD",
                "inputPerMillion": 1.25, "outputPerMillion": 10.0,
                "cacheReadPerMillion": 0.125, "cacheWritePerMillion": 1.25,
            }
        }));
        let u = usage(20_000, 1_000, 80_000, 10_000, 0);
        let outcome = cost(&provider, "claude-opus-4-6", &u, DEFAULT_USD_CNY_RATE);
        assert!((outcome.usd - 0.0575).abs() < 1e-9);
    }

    #[test]
    fn cross_protocol_usage_prices_by_upstream_semantics_not_key_names() {
        // 同一笔含缓存用量:标记为 inclusive(上游 OpenAI 语义)时,即便
        // 模型名/键名换过,仍按「扣除后计缓存读」计价($0.045 而非 $0.145)。
        let provider = provider_with(json!({
            "gpt-5": {
                "currency": "USD",
                "inputPerMillion": 1.25, "outputPerMillion": 10.0,
                "cacheReadPerMillion": 0.125, "cacheWritePerMillion": 1.25,
            }
        }));
        let mut u = usage(100_000, 1_000, 80_000, 0, 0);
        u.input_includes_cache = true;
        assert!((cost(&provider, "gpt-5", &u, 7.2).usd - 0.045).abs() < 1e-9);
        // 同数值但标记为互斥(上游 Anthropic 语义):缓存写 0、读不再重复计。
        let mut u_exclusive = u;
        u_exclusive.input_includes_cache = false;
        assert!((cost(&provider, "gpt-5", &u_exclusive, 7.2).usd - 0.145).abs() < 1e-9);
    }

    #[test]
    fn gemini_thoughts_merge_into_billable_output() {
        // P1 验收 4:candidates=1000、thoughts=8000、P_output=10 → 输出项 $0.09。
        let provider = provider_with(json!({
            "gemini-3-pro": {
                "currency": "USD",
                "inputPerMillion": 1.0, "outputPerMillion": 10.0,
            }
        }));
        let mut u = usage(0, 1_000, 0, 0, 8_000);
        u.output_includes_reasoning = false;
        let outcome = cost(&provider, "gemini-3-pro", &u, DEFAULT_USD_CNY_RATE);
        assert!((outcome.parts.output_usd - 0.09).abs() < 1e-9);
        assert_eq!(outcome.parts.billable_output_tokens, 9_000);
    }

    #[test]
    fn two_price_entry_matches_legacy_formula_for_inclusive_usage() {
        // P1 验收 5:只配 input/output,含缓存语义与旧公式逐位一致($0.135)。
        let provider = provider_with(json!({
            "gpt-5": { "currency": "USD", "inputPerMillion": 1.25, "outputPerMillion": 10.0 }
        }));
        let mut u = usage(100_000, 1_000, 80_000, 0, 0);
        u.input_includes_cache = true;
        let outcome = cost(&provider, "gpt-5", &u, DEFAULT_USD_CNY_RATE);
        assert!((outcome.usd - 0.135).abs() < 1e-9);
        // 互斥语义带缓存:旧公式漏计缓存 → 新公式多出「缓存读写 × input 价」。
        let u_exclusive = usage(20_000, 1_000, 80_000, 10_000, 0);
        let outcome = cost(&provider, "gpt-5", &u_exclusive, DEFAULT_USD_CNY_RATE);
        assert!((outcome.usd - 0.1475).abs() < 1e-9);
    }

    #[test]
    fn cny_pricing_divides_by_rate() {
        // P1 验收 6:9/72/0.9/9 CNY @ 7.2 与 1.25/10/0.125/1.25 USD 等值。
        let provider = provider_with(json!({
            "gpt-5": {
                "currency": "CNY",
                "inputPerMillion": 9.0, "outputPerMillion": 72.0,
                "cacheReadPerMillion": 0.9, "cacheWritePerMillion": 9.0,
            }
        }));
        let mut u = usage(100_000, 1_000, 80_000, 0, 0);
        u.input_includes_cache = true;
        let outcome = cost(&provider, "gpt-5", &u, 7.2);
        assert_eq!(outcome.currency, PriceCurrency::Cny);
        assert!((outcome.rate - 7.2).abs() < 1e-12);
        assert!((outcome.usd - 0.045).abs() < 1e-9);
    }

    #[test]
    fn long_context_tier_strictly_greater_and_whole_order() {
        // P1 验收 7:prompt=300000 命中 272000 档 → $1.215;恰好等于不进档。
        let provider = provider_with(json!({
            "gemini-3-pro": {
                "currency": "USD",
                "inputPerMillion": 2.0, "outputPerMillion": 10.0,
                "tiers": [
                    { "aboveTokens": 200_000, "inputPerMillion": 3.0, "outputPerMillion": 12.0 },
                    { "aboveTokens": 272_000, "inputPerMillion": 4.0, "outputPerMillion": 15.0 }
                ]
            }
        }));
        let u = usage(300_000, 1_000, 0, 0, 0);
        let outcome = cost(&provider, "gemini-3-pro", &u, DEFAULT_USD_CNY_RATE);
        assert_eq!(outcome.tier, Some(272_000));
        assert!((outcome.usd - 1.215).abs() < 1e-9);
        // 恰好等于最高档阈值:不进最高档,但落入次档(200000)。
        let boundary = usage(272_000, 1_000, 0, 0, 0);
        let outcome = cost(&provider, "gemini-3-pro", &boundary, DEFAULT_USD_CNY_RATE);
        assert_eq!(outcome.tier, Some(200_000));
        assert!((outcome.usd - (272_000.0 * 3.0 + 1_000.0 * 12.0) / 1e6).abs() < 1e-9);
        // 单档价目下,恰好等于阈值不进档、低于阈值走基础价。
        let single = provider_with(json!({
            "gemini-3-pro": {
                "currency": "USD",
                "inputPerMillion": 2.0, "outputPerMillion": 10.0,
                "tiers": [ { "aboveTokens": 272_000, "inputPerMillion": 4.0, "outputPerMillion": 15.0 } ]
            }
        }));
        let at_edge = usage(272_000, 1_000, 0, 0, 0);
        let outcome = cost(&single, "gemini-3-pro", &at_edge, DEFAULT_USD_CNY_RATE);
        assert_eq!(outcome.tier, None);
        let below = usage(150_000, 1_000, 0, 0, 0);
        let outcome = cost(&single, "gemini-3-pro", &below, DEFAULT_USD_CNY_RATE);
        assert_eq!(outcome.tier, None);
    }

    #[test]
    fn tier_missing_fields_fall_back_to_base_then_input_price() {
        // 档内只覆盖 output;input 回退基础价;缓存两项都缺 → 回退该档已
        // 解析的 P_input(= 基础 input,因为档内未覆盖)。
        let provider = provider_with(json!({
            "claude-opus-4-6": {
                "currency": "USD",
                "inputPerMillion": 5.0, "outputPerMillion": 25.0,
                "tiers": [ { "aboveTokens": 100_000, "outputPerMillion": 40.0 } ]
            }
        }));
        // 全量 prompt 含缓存写,选档用全量(20000+80000+10000=110000 >
        // 100000 命中);input 与缓存读/写都按 5。
        let u = usage(20_000, 1_000, 80_000, 10_000, 0);
        let outcome = cost(&provider, "claude-opus-4-6", &u, DEFAULT_USD_CNY_RATE);
        assert_eq!(outcome.tier, Some(100_000));
        assert!((outcome.parts.input_usd - 20_000.0 * 5.0 / 1e6).abs() < 1e-9);
        assert!((outcome.parts.cache_read_usd - 80_000.0 * 5.0 / 1e6).abs() < 1e-9);
        assert!((outcome.parts.output_usd - 1_000.0 * 40.0 / 1e6).abs() < 1e-9);
    }

    #[test]
    fn unpriced_model_marks_outcome() {
        // P1 验收 8:未配价 → usd=0、unpriced、source=none。
        let provider = provider_with(json!({}));
        let u = usage(1000, 100, 0, 0, 0);
        let outcome = cost(&provider, "unknown-model", &u, DEFAULT_USD_CNY_RATE);
        assert_eq!(outcome.source, PriceSource::None);
        assert!(outcome.unpriced);
        assert_eq!(outcome.usd, 0.0);
        assert_eq!(outcome.matched_key, None);
    }

    #[test]
    fn billing_fallback_is_usd_and_matches_legacy_formula() {
        // billing 兜底:恒 USD、无分档、缓存价回退 input → 与旧公式一致。
        let mut provider = crate::provider::Provider::from_raw(
            json!({
                "id": "p", "api_base_url": "https://x.example", "protocol": "openai",
                "billing": { "input_per_million": 1.25, "output_per_million": 10.0 },
            })
            .as_object()
            .expect("provider dict"),
        )
        .expect("provider");
        assert!(provider.model_prices.is_empty());
        let mut u = usage(100_000, 1_000, 80_000, 0, 0);
        u.input_includes_cache = true;
        let outcome = cost(&provider, "gpt-5", &u, DEFAULT_USD_CNY_RATE);
        assert_eq!(outcome.source, PriceSource::Billing);
        assert_eq!(outcome.matched_key.as_deref(), Some("billing"));
        assert!((outcome.usd - 0.135).abs() < 1e-9);
        // 零缓存行与旧 cost_of 完全一致。
        let plain = usage(1_000, 500, 0, 0, 0);
        let outcome = cost(&provider, "gpt-5", &plain, DEFAULT_USD_CNY_RATE);
        assert!((outcome.usd - (1_000.0 * 1.25 + 500.0 * 10.0) / 1e6).abs() < 1e-9);
    }

    #[test]
    fn clamped_negative_billable_input_is_flagged() {
        let provider = provider_with(json!({
            "gpt-5": {
                "currency": "USD",
                "inputPerMillion": 1.25, "outputPerMillion": 10.0,
                "cacheReadPerMillion": 0.125, "cacheWritePerMillion": 1.25,
            }
        }));
        // input=100 < cache_read=200:计费输入钳 0,clamped=true。
        let mut u = usage(100, 1_000, 200, 0, 0);
        u.input_includes_cache = true;
        let outcome = cost(&provider, "gpt-5", &u, DEFAULT_USD_CNY_RATE);
        assert!(outcome.clamped);
        assert_eq!(outcome.parts.billable_input_tokens, 0);
    }

    #[test]
    fn model_key_normalization_fallback_chain() {
        let prices = price_entry(json!({
            "Claude.Opus.4.6": { "currency": "USD", "inputPerMillion": 5.0, "outputPerMillion": 25.0 },
        }));
        // 精确键(大小写不敏感走规范化)。
        assert!(prices.lookup("Claude.Opus.4.6").is_some());
        // 点横互换 + effort 后缀 + batch 标记 + 快照后缀。
        assert!(prices.lookup("claude-opus-4-6-high").is_some());
        assert!(prices.lookup("claude-opus-4-6:free").is_some());
        assert!(prices.lookup("claude-opus-4-6@20261101").is_some());
        assert!(prices.lookup("unknown").is_none());
    }

    #[test]
    fn normalized_key_conflict_keeps_lexicographically_smallest() {
        // 规范化后同键:'-'(0x2D) < '.'(0x2E),保留字典序更小的原键。
        let prices = price_entry(json!({
            "claude-opus-4-6": { "currency": "USD", "inputPerMillion": 1.0, "outputPerMillion": 2.0 },
            "claude.opus.4.6": { "currency": "USD", "inputPerMillion": 3.0, "outputPerMillion": 4.0 },
        }));
        let (_, price) = prices.lookup("claude-opus-4.6").expect("normalized hit");
        assert!((price.input_per_million - 1.0).abs() < 1e-12);
    }

    #[test]
    fn invalid_entries_are_skipped_and_valid_kept() {
        let prices = price_entry(json!({
            "good": { "currency": "USD", "inputPerMillion": 1.0, "outputPerMillion": 2.0 },
            "bad-missing": { "currency": "USD", "outputPerMillion": 2.0 },
            "bad-negative": { "inputPerMillion": -1.0, "outputPerMillion": 2.0 },
            "not-object": 3,
            "bad-tier": {
                "inputPerMillion": 1.0, "outputPerMillion": 2.0,
                "tiers": [ { "aboveTokens": 0 } ],
            },
        }));
        assert!(prices.lookup("good").is_some());
        assert!(prices.lookup("bad-missing").is_none());
        assert!(prices.lookup("bad-negative").is_none());
        assert!(prices.lookup("not-object").is_none());
        // 坏档丢弃后其余档位保留。
        assert!(prices.lookup("bad-tier").is_some());
    }

    #[test]
    fn validate_reports_field_paths() {
        let bad = validate_model_prices(&json!({
            "good": { "currency": "USD", "inputPerMillion": 1.0, "outputPerMillion": 2.0 },
            "missing-input": { "outputPerMillion": 2.0 },
            "bad-currency": { "currency": "EUR", "inputPerMillion": 1.0, "outputPerMillion": 2.0 },
            "bad-tier": {
                "inputPerMillion": 1.0, "outputPerMillion": 2.0,
                "tiers": [ { "aboveTokens": 1000, "inputPerMillion": -2.0 } ],
            },
        }));
        assert!(bad.contains(&"missing-input.inputPerMillion".to_owned()));
        assert!(bad.contains(&"bad-currency.currency".to_owned()));
        assert!(bad.contains(&"bad-tier.tiers[0].inputPerMillion".to_owned()));
        assert!(!bad.iter().any(|path| path.starts_with("good")));
    }

    #[test]
    fn huge_tokens_do_not_overflow_i128() {
        let provider = provider_with(json!({
            "m": { "currency": "USD", "inputPerMillion": 1_000_000.0, "outputPerMillion": 1_000_000.0 }
        }));
        let u = usage(1_000_000_000, 1_000_000_000, 0, 0, 0);
        let outcome = cost(&provider, "m", &u, DEFAULT_USD_CNY_RATE);
        // 1e9 tokens × 1e6 USD/1M = 1e9 USD;nano 合计 2e9×1e15=2e24,与
        // i128 上限相距多个量级。
        assert!((outcome.usd - 2_000_000_000.0).abs() < 1.0);
    }

    #[test]
    fn single_token_rounds_to_tiny_amount() {
        let provider = provider_with(json!({
            "m": { "currency": "USD", "inputPerMillion": 1.0, "outputPerMillion": 3.0 }
        }));
        let u = usage(1, 1, 0, 0, 0);
        let outcome = cost(&provider, "m", &u, DEFAULT_USD_CNY_RATE);
        assert_eq!(outcome.parts.billable_input_tokens, 1);
        assert!(outcome.usd > 0.0);
        assert!(outcome.usd < 1e-5);
    }
}
