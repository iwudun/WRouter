//! 数字/权重文本格式化（D7 收敛）：整数不带小数点，非有限值返回空串。
//!
//! 合并自 `providers/{connectivity,detail_state,speedtest}.rs` 的 `number_text`
//! 与 `providers/detail_state.rs`、`model_groups/panel.rs` 的 `format_weight`：
//! 旧实现差异仅在不可达边界——`connectivity`/`speedtest` 对 NaN/inf 输出
//! `NaN`/`inf`，`panel::format_weight` 对 `-0.0` 输出 `-0`、NaN 输出 `NaN`；
//! 现统一为 finite 守卫版（非有限→空串、`-0.0`→`0`）。

/// 数字按 JS `String(number)` 口径转文本（整数不带小数点）。
pub fn number_text(value: f64) -> String {
    if !value.is_finite() {
        return String::new();
    }
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// 权重显示文本（整数不带小数点；行内权重按钮与初始草稿共用）。
pub fn format_weight(value: f64) -> String {
    number_text(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_text_handles_integers_decimals_and_boundaries() {
        assert_eq!(number_text(42.0), "42");
        assert_eq!(number_text(1.5), "1.5");
        assert_eq!(number_text(-0.0), "0");
        assert_eq!(number_text(0.0), "0");
        assert_eq!(number_text(f64::NAN), "");
        assert_eq!(number_text(f64::INFINITY), "");
        assert_eq!(number_text(f64::NEG_INFINITY), "");
    }

    #[test]
    fn format_weight_matches_number_text() {
        assert_eq!(format_weight(2.0), "2");
        assert_eq!(format_weight(2.5), "2.5");
        assert_eq!(format_weight(-0.0), "0");
        assert_eq!(format_weight(f64::NAN), "");
    }
}
