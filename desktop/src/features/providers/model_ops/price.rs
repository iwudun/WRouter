use super::*;

/// 数值转 JSON number：整数写成整数（与旧前端 JS 序列化口径一致）。
pub fn json_number(value: f64) -> Value {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 9_007_199_254_740_992.0 {
        json!(value as i64)
    } else {
        json!(value)
    }
}

/// 模型价格字段解析结果（与后端保存期校验同规则的前端即时提示）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PriceField {
    Empty,
    Valid(f64),
    Invalid,
}

/// 单价上限（与后端 `wr-domain::pricing::validate_model_prices` 一致）。
pub const MAX_PRICE_PER_MILLION: f64 = 1_000_000.0;

pub fn parse_price_field(raw: &str) -> PriceField {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return PriceField::Empty;
    }
    match trimmed.parse::<f64>() {
        Ok(value) if value.is_finite() && (0.0..=MAX_PRICE_PER_MILLION).contains(&value) => {
            PriceField::Valid(value)
        }
        _ => PriceField::Invalid,
    }
}

/// 币种切换换算（CNY↔USD 按汇率换数值，保留 6 位小数去尾零；非法输入原样保留）。
pub fn convert_price_text(raw: &str, from: &str, to: &str, rate: f64) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || from == to {
        return raw.to_owned();
    }
    let Ok(value) = trimmed.parse::<f64>() else {
        return raw.to_owned();
    };
    if !value.is_finite() || value < 0.0 {
        return raw.to_owned();
    }
    let safe_rate = if rate.is_finite() && rate > 0.0 {
        rate
    } else {
        7.2
    };
    let converted = if from == "CNY" {
        value / safe_rate
    } else {
        value * safe_rate
    };
    let rounded = (converted * 1_000_000.0).round() / 1_000_000.0;
    let mut text = format!("{rounded:.6}");
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text == "-0" { "0".to_owned() } else { text }
}
