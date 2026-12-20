//! 数字 / 金额 / 百分比 / 耗时 / 字节格式化（移植 `lib/format.ts`、
//! `shared/network.ts` 与 `lib/numberUnits.ts` 的纯逻辑）。
//!
//! 口径统一（L12）：耗时只保留 [`format_duration`] 一个函数；缓存率只保留
//! [`cache_hit_rate`] 一个函数（L4）。CPUI 没有 `Intl`，本模块自己实现
//! 中文 / 英文两种 NumberFormat 输出。

use serde::{Deserialize, Serialize};

/// 展示币种（`CostDisplayCurrency`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DisplayCurrency {
    #[default]
    #[serde(rename = "CNY")]
    Cny,
    #[serde(rename = "USD")]
    Usd,
}

impl DisplayCurrency {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "CNY" => Some(Self::Cny),
            "USD" => Some(Self::Usd),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cny => "CNY",
            Self::Usd => "USD",
        }
    }
}

/// 数字单位偏好（`NumberUnitPreference`）：跟随界面语言或显式指定。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NumberUnitPreference {
    #[default]
    System,
    Zh,
    En,
}

impl NumberUnitPreference {
    pub fn parse(value: Option<&str>) -> Self {
        match value {
            Some("zh") => Self::Zh,
            Some("en") => Self::En,
            _ => Self::System,
        }
    }
}

/// compact 数字使用的 locale（`resolveNumberUnitLocale` 的输出）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumberUnitLocale {
    /// zh-CN：1 万起用万 / 亿 / 万亿。
    ZhCn,
    /// en-US：1,000 起用 K / M / B / T。
    EnUs,
}

/// 数字单位偏好 + 界面语言 → locale（`resolveNumberUnitLocale`）。
pub fn resolve_number_unit_locale(
    preference: NumberUnitPreference,
    language_zh: bool,
) -> NumberUnitLocale {
    match preference {
        NumberUnitPreference::Zh => NumberUnitLocale::ZhCn,
        NumberUnitPreference::En => NumberUnitLocale::EnUs,
        NumberUnitPreference::System => {
            if language_zh {
                NumberUnitLocale::ZhCn
            } else {
                NumberUnitLocale::EnUs
            }
        }
    }
}

/// 千分位分组（对已经取整的十进制整数字符串）。
fn group_integer_digits(digits: &str) -> String {
    let bytes = digits.as_bytes();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (bytes.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn group_fixed(fixed: &str) -> String {
    let (sign, rest) = match fixed.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", fixed),
    };
    match rest.split_once('.') {
        Some((int_part, frac_part)) => {
            format!("{sign}{}.{frac_part}", group_integer_digits(int_part))
        }
        None => format!("{sign}{}", group_integer_digits(rest)),
    }
}

/// 精确整数（千分位分组，不进位小数）：`formatExactNumber`。
pub fn format_exact_number(value: f64, _locale: NumberUnitLocale) -> String {
    if !value.is_finite() {
        return "NaN".to_owned();
    }
    let rounded = value.round();
    if rounded == 0.0 {
        return "0".to_owned();
    }
    let sign = if rounded < 0.0 { "-" } else { "" };
    format!(
        "{sign}{}",
        group_integer_digits(&format!("{:.0}", rounded.abs()))
    )
}

/// 保留一位小数并去掉无意义的 `.0`。
fn format_one_decimal(value: f64) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    if (rounded - rounded.round()).abs() < 1e-9 {
        format!("{rounded:.0}")
    } else {
        format!("{rounded:.1}")
    }
}

/// compact 数字（`formatCompactNumber`）：zh ≥ 10,000 用万 / 亿 / 万亿，
/// en ≥ 1,000 用 K / M / B / T；小数位最多 1 位（≥1000 时）。
pub fn format_compact_number(value: f64, locale: NumberUnitLocale) -> String {
    if !value.is_finite() {
        return "NaN".to_owned();
    }
    let (threshold, units): (f64, &[(f64, &str)]) = match locale {
        NumberUnitLocale::EnUs => (1_000.0, &[(1e12, "T"), (1e9, "B"), (1e6, "M"), (1e3, "K")]),
        NumberUnitLocale::ZhCn => (10_000.0, &[(1e12, "万亿"), (1e8, "亿"), (1e4, "万")]),
    };
    if value.abs() < threshold {
        return format_exact_number(value, locale);
    }
    for (scale, suffix) in units {
        if value.abs() >= *scale {
            return format!("{}{suffix}", format_one_decimal(value / scale));
        }
    }
    format_exact_number(value, locale)
}

/// 十进制正确舍入（对齐 JS `Intl.NumberFormat` 的 halfExpand 语义）：
/// 取 f64 的最短往返十进制串，再按 `digits` 位小数四舍五入（进位时向上）。
fn round_decimal(value: f64, digits: usize) -> String {
    if !value.is_finite() {
        return "NaN".to_owned();
    }
    let negative = value < 0.0;
    let text = format!("{}", value.abs());
    let (int_part, frac_part) = match text.split_once('.') {
        Some((int_part, frac_part)) => (int_part, frac_part),
        None => (text.as_str(), ""),
    };
    let mut frac: Vec<u8> = frac_part.bytes().collect();
    let mut int_digits: Vec<u8> = int_part.bytes().collect();
    if frac.len() <= digits {
        while frac.len() < digits {
            frac.push(b'0');
        }
    } else {
        let round_up = frac[digits] >= b'5';
        frac.truncate(digits);
        if round_up {
            let mut carry = true;
            for index in (0..frac.len()).rev() {
                if !carry {
                    break;
                }
                if frac[index] == b'9' {
                    frac[index] = b'0';
                } else {
                    frac[index] += 1;
                    carry = false;
                }
            }
            if carry {
                let mut int_carry = true;
                for index in (0..int_digits.len()).rev() {
                    if !int_carry {
                        break;
                    }
                    if int_digits[index] == b'9' {
                        int_digits[index] = b'0';
                    } else {
                        int_digits[index] += 1;
                        int_carry = false;
                    }
                }
                if int_carry {
                    int_digits.insert(0, b'1');
                }
            }
        }
    }
    let int_text = String::from_utf8(int_digits).unwrap_or_default();
    let frac_text = String::from_utf8(frac).unwrap_or_default();
    let sign = if negative { "-" } else { "" };
    if digits == 0 {
        format!("{sign}{int_text}")
    } else {
        format!("{sign}{int_text}.{frac_text}")
    }
}

fn format_amount(symbol: &str, value: f64, _locale: NumberUnitLocale) -> String {
    if value >= 100.0 {
        format!("{symbol}{}", group_integer_digits(&round_decimal(value, 0)))
    } else {
        format!("{symbol}{}", group_fixed(&round_decimal(value, 2)))
    }
}

/// 金额格式化（`formatCost`，20261126_01 §7.5）：金额入账恒为 USD，
/// 按展示币种与汇率换算；汇率非法时回退 USD（显示金额而不隐藏）。
/// 小数位阈值按**换算后**的金额判断。
pub fn format_cost(
    value_usd: Option<f64>,
    currency: DisplayCurrency,
    rate: f64,
    locale: NumberUnitLocale,
) -> String {
    let normalized = match value_usd {
        Some(value) if value.is_finite() && value > 0.0 => value,
        _ => 0.0,
    };
    let rate_valid = rate.is_finite() && rate > 0.0;
    if currency == DisplayCurrency::Cny && rate_valid {
        let cny = normalized * rate;
        if cny == 0.0 {
            return "¥0.00".to_owned();
        }
        if cny < 0.01 {
            return format!("¥{}", round_decimal(cny, 6));
        }
        return format_amount("¥", cny, locale);
    }
    if normalized == 0.0 {
        return "$0.00".to_owned();
    }
    if normalized < 0.01 {
        return format!("${}", round_decimal(normalized, 6));
    }
    format_amount("$", normalized, locale)
}

/// `formatUsdCost`：USD 直显快捷分支。
pub fn format_usd_cost(value: Option<f64>) -> String {
    format_cost(value, DisplayCurrency::Usd, 1.0, NumberUnitLocale::EnUs)
}

/// 百分比（`formatPercent`）：输入为 0..1 的比例，夹到 0..1 后四舍五入到整数。
pub fn format_percent(value: f64) -> String {
    let clamped = if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    };
    format!("{}%", (clamped * 100.0).round() as i64)
}

/// 统一耗时格式化（L12）：`<1s` 用毫秒（`820ms`）、`<1min` 用秒
/// （`3.2s` / `23s`）、`≥1min` 用「分+秒」（`1m12s`，秒四舍五入进位）。
///
/// 现版 `network.ts` 的 `formatDuration`（毫秒带空格小数、≥1min 仍按秒）
/// 与 `call-logs.tsx` 的 `formatCompactDuration` 两套口径收敛到这一个函数；
/// 缺省占位（`-` / `pending`）由调用方决定。
pub fn format_duration(value: f64) -> String {
    if !value.is_finite() {
        return "-".to_owned();
    }
    let value = value.max(0.0);
    if value < 1_000.0 {
        return format!("{}ms", value.round() as i64);
    }
    if value < 60_000.0 {
        let seconds = value / 1_000.0;
        return if value < 10_000.0 {
            format!("{seconds:.1}s")
        } else {
            format!("{seconds:.0}s")
        };
    }
    let minutes = (value / 60_000.0).floor() as i64;
    let seconds = ((value % 60_000.0) / 1_000.0).round() as i64;
    if seconds == 60 {
        format!("{}m0s", minutes + 1)
    } else {
        format!("{minutes}m{seconds}s")
    }
}

/// 字节格式化（`formatBytes`）：B / KB / MB。
pub fn format_bytes(value: f64) -> String {
    let value = if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    };
    let trim_int = |number: f64| -> String {
        if (number - number.round()).abs() < 1e-9 {
            format!("{number:.0}")
        } else {
            format!("{number}")
        }
    };
    if value < 1024.0 {
        return format!("{} B", trim_int(value));
    }
    if value < 1024.0 * 1024.0 {
        let kb = value / 1024.0;
        return if value < 10.0 * 1024.0 {
            format!("{kb:.1} KB")
        } else {
            format!("{kb:.0} KB")
        };
    }
    format!("{:.1} MB", value / (1024.0 * 1024.0))
}

/// 缓存率计算结果（L4 单一口径）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CacheHitRate {
    /// 命中率（0..1，上限 100%）。
    pub ratio: f64,
    pub numerator: i64,
    pub denominator: i64,
    /// Anthropic 行：分母为 input + cache_read + cache_write 三段和。
    pub expanded: bool,
}

/// 缓存命中率（L4）：`缓存读 ÷ 输入侧总量`，三处（列表、详情、统计页）
/// 共用这一口径。输入侧口径随协议：OpenAI / Gemini 的 prompt 口径已含
/// 缓存读，直接除 `input`；Anthropic 的 `input_tokens` 不含缓存（且带
/// `cache_write`），分母补齐三段。
///
/// 没有缓存读或分母非正时返回 `None`（调用方显示占位）。
pub fn cache_hit_rate(
    cache_read_tokens: i64,
    input_tokens: i64,
    cache_write_tokens: i64,
    protocol: &str,
) -> Option<CacheHitRate> {
    if cache_read_tokens <= 0 {
        return None;
    }
    let expanded = protocol.starts_with("anthropic");
    let denominator = if expanded {
        input_tokens
            .saturating_add(cache_read_tokens)
            .saturating_add(cache_write_tokens)
    } else {
        input_tokens
    };
    if denominator <= 0 {
        return None;
    }
    let ratio = (cache_read_tokens as f64 / denominator as f64).min(1.0);
    Some(CacheHitRate {
        ratio,
        numerator: cache_read_tokens,
        denominator,
        expanded,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_number_zh_uses_wan_yi() {
        let zh = NumberUnitLocale::ZhCn;
        assert_eq!(format_compact_number(999.0, zh), "999");
        assert_eq!(format_compact_number(1_500.0, zh), "1,500");
        assert_eq!(format_compact_number(10_000.0, zh), "1万");
        assert_eq!(format_compact_number(100_000_000.0, zh), "1亿");
        assert_eq!(format_compact_number(1_000_000_000_000.0, zh), "1万亿");
        assert_eq!(format_compact_number(15_000.0, zh), "1.5万");
    }

    #[test]
    fn compact_number_en_uses_k_m_b_t() {
        let en = NumberUnitLocale::EnUs;
        assert_eq!(format_compact_number(999.0, en), "999");
        assert_eq!(format_compact_number(1_000.0, en), "1K");
        assert_eq!(format_compact_number(1_500.0, en), "1.5K");
        assert_eq!(format_compact_number(1_000_000.0, en), "1M");
        assert_eq!(format_compact_number(1_000_000_000.0, en), "1B");
        assert_eq!(format_compact_number(1_000_000_000_000.0, en), "1T");
    }

    #[test]
    fn number_unit_preference_resolves_locale() {
        assert_eq!(
            resolve_number_unit_locale(NumberUnitPreference::System, true),
            NumberUnitLocale::ZhCn
        );
        assert_eq!(
            resolve_number_unit_locale(NumberUnitPreference::System, false),
            NumberUnitLocale::EnUs
        );
        assert_eq!(
            resolve_number_unit_locale(NumberUnitPreference::Zh, false),
            NumberUnitLocale::ZhCn
        );
        assert_eq!(
            resolve_number_unit_locale(NumberUnitPreference::En, true),
            NumberUnitLocale::EnUs
        );
        assert_eq!(
            NumberUnitPreference::parse(Some("zh")),
            NumberUnitPreference::Zh
        );
        assert_eq!(
            NumberUnitPreference::parse(Some("en")),
            NumberUnitPreference::En
        );
        assert_eq!(
            NumberUnitPreference::parse(Some("system")),
            NumberUnitPreference::System
        );
        assert_eq!(
            NumberUnitPreference::parse(Some("unknown")),
            NumberUnitPreference::System
        );
    }

    #[test]
    fn exact_number_groups_thousands() {
        let zh = NumberUnitLocale::ZhCn;
        assert_eq!(format_exact_number(1_234_567.0, zh), "1,234,567");
        assert_eq!(format_exact_number(999.0, zh), "999");
        assert_eq!(format_exact_number(0.0, zh), "0");
        assert_eq!(format_exact_number(-12_345.0, zh), "-12,345");
    }

    #[test]
    fn cost_converts_by_currency_and_rate() {
        let en = NumberUnitLocale::EnUs;
        assert_eq!(
            format_cost(Some(0.045), DisplayCurrency::Usd, 7.2, en),
            "$0.05"
        );
        assert_eq!(
            format_cost(Some(0.0), DisplayCurrency::Usd, 7.2, en),
            "$0.00"
        );
        assert_eq!(format_cost(None, DisplayCurrency::Usd, 7.2, en), "$0.00");
        assert_eq!(
            format_cost(Some(0.005), DisplayCurrency::Usd, 1.0, en),
            "$0.005000"
        );
        assert_eq!(
            format_cost(Some(1.0), DisplayCurrency::Cny, 7.2, en),
            "¥7.20"
        );
        assert_eq!(
            format_cost(Some(0.001), DisplayCurrency::Cny, 7.2, en),
            "¥0.007200"
        );
        // 汇率非法回退 USD。
        assert_eq!(
            format_cost(Some(1.0), DisplayCurrency::Cny, 0.0, en),
            "$1.00"
        );
        assert_eq!(
            format_cost(Some(1.0), DisplayCurrency::Cny, f64::NAN, en),
            "$1.00"
        );
        assert_eq!(
            format_cost(Some(1.0), DisplayCurrency::Cny, -3.0, en),
            "$1.00"
        );
        assert_eq!(format_usd_cost(Some(0.045)), "$0.05");
        assert_eq!(format_usd_cost(Some(0.0)), "$0.00");
        // >=100 不带小数并分组。
        assert_eq!(
            format_cost(Some(1234.5), DisplayCurrency::Usd, 1.0, en),
            "$1,235"
        );
    }

    #[test]
    fn percent_clamps_and_rounds() {
        assert_eq!(format_percent(0.9832), "98%");
        assert_eq!(format_percent(1.5), "100%");
        assert_eq!(format_percent(-0.2), "0%");
        assert_eq!(format_percent(0.5), "50%");
    }

    #[test]
    fn duration_unifies_ms_seconds_and_minutes() {
        assert_eq!(format_duration(0.0), "0ms");
        assert_eq!(format_duration(820.4), "820ms");
        assert_eq!(format_duration(999.6), "1000ms");
        assert_eq!(format_duration(1_500.0), "1.5s");
        assert_eq!(format_duration(3_200.0), "3.2s");
        assert_eq!(format_duration(23_400.0), "23s");
        assert_eq!(format_duration(60_000.0), "1m0s");
        assert_eq!(format_duration(72_000.0), "1m12s");
        // 秒四舍五入进位：1m59.7s → 2m0s。
        assert_eq!(format_duration(119_700.0), "2m0s");
    }

    #[test]
    fn bytes_switch_units() {
        assert_eq!(format_bytes(512.0), "512 B");
        assert_eq!(format_bytes(2048.0), "2.0 KB");
        assert_eq!(format_bytes(20_480.0), "20 KB");
        assert_eq!(format_bytes(3.5 * 1024.0 * 1024.0), "3.5 MB");
    }

    #[test]
    fn cache_hit_rate_uses_anthropic_three_part_denominator() {
        let openai = cache_hit_rate(50, 200, 0, "openai_chat").unwrap();
        assert_eq!(openai.numerator, 50);
        assert_eq!(openai.denominator, 200);
        assert!(!openai.expanded);
        assert!((openai.ratio - 0.25).abs() < 1e-12);

        let anthropic = cache_hit_rate(50, 100, 50, "anthropic_messages").unwrap();
        assert!(anthropic.expanded);
        assert_eq!(anthropic.denominator, 200);
        assert!((anthropic.ratio - 0.25).abs() < 1e-12);
        // 分母为三段和：input=0 且只读缓存也不会超过 100%。
        assert!((cache_hit_rate(80, 0, 20, "anthropic").unwrap().ratio - 0.8).abs() < 1e-12);
        // 上限夹到 1。
        assert_eq!(cache_hit_rate(150, 100, 0, "openai").unwrap().ratio, 1.0);
        assert!(cache_hit_rate(0, 100, 0, "openai_chat").is_none());
        assert!(cache_hit_rate(10, 0, 0, "openai_chat").is_none());
        // Anthropic 分母含三段：只有缓存读时仍可算（分母 = cache_read）。
        assert_eq!(cache_hit_rate(10, 0, 0, "anthropic").unwrap().ratio, 1.0);
    }
}
