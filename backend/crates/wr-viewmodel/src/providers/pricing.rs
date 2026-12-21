use super::*;

// ---------------------------------------------------------------------------
// 每模型价格目录（20261126_01 §5.1/§7.1）
// ---------------------------------------------------------------------------

/// 单价上限（与后端 `wr-domain::pricing::validate_model_prices` 的上限一致；
/// L9：保存期最终权威是后端，本函数只是界面即时提示）。
const MAX_PRICE_PER_MILLION: f64 = 1_000_000.0;

fn is_valid_price_number(value: &Value) -> bool {
    value
        .as_f64()
        .is_some_and(|number| number.is_finite() && (0.0..=MAX_PRICE_PER_MILLION).contains(&number))
}

/// 条目是否值得落库：input/output 必填且非负有限；分档按后端同规则校验。
pub fn is_valid_model_price_entry(value: &Value) -> bool {
    let Some(price) = value.as_object() else {
        return false;
    };
    if !price
        .get("inputPerMillion")
        .is_some_and(is_valid_price_number)
        || !price
            .get("outputPerMillion")
            .is_some_and(is_valid_price_number)
    {
        return false;
    }
    if let Some(currency) = price.get("currency")
        && !matches!(currency.as_str(), Some("CNY") | Some("USD"))
    {
        return false;
    }
    for field in ["cacheReadPerMillion", "cacheWritePerMillion"] {
        if let Some(raw) = price.get(field)
            && !is_valid_price_number(raw)
        {
            return false;
        }
    }
    if let Some(tiers) = price.get("tiers") {
        let Some(items) = tiers.as_array() else {
            return false;
        };
        let mut previous = 0.0_f64;
        for tier in items {
            let Some(tier_map) = tier.as_object() else {
                return false;
            };
            let Some(above) = tier_map
                .get("aboveTokens")
                .and_then(Value::as_f64)
                .filter(|above| above.is_finite())
            else {
                return false;
            };
            if above <= 0.0 || above <= previous {
                return false;
            }
            previous = above;
            // 档位没有任何单价覆盖 = 坏档（与后端 validate_model_prices 同规则）。
            let mut covered = false;
            for field in [
                "inputPerMillion",
                "outputPerMillion",
                "cacheReadPerMillion",
                "cacheWritePerMillion",
            ] {
                if let Some(raw) = tier_map.get(field) {
                    if !is_valid_price_number(raw) {
                        return false;
                    }
                    covered = true;
                }
            }
            if !covered {
                return false;
            }
        }
    }
    true
}

/// 过滤出仍在 `models` 里的有效价格条目；空则 `None`。
pub fn model_prices_for_models(value: Option<&Value>, models: &[String]) -> Option<Value> {
    let model_ids = model_id_set(models);
    let entries = value.and_then(Value::as_object)?;
    let mut out = Map::new();
    for (raw_model, price) in entries {
        let model = raw_model.trim();
        if model.is_empty() || !model_ids.contains(model) || !is_valid_model_price_entry(price) {
            continue;
        }
        out.insert(model.to_owned(), price.clone());
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

/// 录入币种换算（切币种即换数值）：CNY↔USD 按当前汇率，保留 6 位小数。
pub fn convert_price_value(
    value: f64,
    from: DisplayCurrency,
    to: DisplayCurrency,
    rate: f64,
) -> f64 {
    if !value.is_finite() || from == to {
        return value;
    }
    let safe_rate = if rate.is_finite() && rate > 0.0 {
        rate
    } else {
        7.2
    };
    let converted = if from == DisplayCurrency::Cny {
        value / safe_rate
    } else {
        value * safe_rate
    };
    (converted * 1_000_000.0).round() / 1_000_000.0
}

/// 读某模型的价格条目（缺省 = `None`，界面显示「未定价」）。
pub fn provider_model_price<'a>(
    provider: &'a GatewayProviderConfig,
    model: &str,
) -> Option<&'a Value> {
    let price = provider.model_prices.as_ref()?.get(model)?;
    is_valid_model_price_entry(price).then_some(price)
}
