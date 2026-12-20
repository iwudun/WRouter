//! 字体装配（D6 / P0 字体拍板）。
//!
//! 桌面壳嵌官方未修改的 TTF：Inter Variable（拉丁与数字，可变字重 100–900）、
//! MiSans Regular + Semibold（CJK；字形回落链在 Inter 之后）。
//! CPUI 的 `FontSpec::Bytes` 字重族按「所有已登记的内嵌字体」查找同族 600–800
//! 档位（`weight::sibling`），所以 Semibold 必须一并列入 `FontSet::ui`。
//! `cjk_language = zh-CN` 固定汉字字形。

use cpui::{FontSet, FontSpec};

const INTER_VARIABLE: &[u8] = include_bytes!("../../assets/fonts/InterVariable.ttf");
const MISANS_REGULAR: &[u8] = include_bytes!("../../assets/fonts/MiSans-Regular.ttf");
const MISANS_SEMIBOLD: &[u8] = include_bytes!("../../assets/fonts/MiSans-Semibold.ttf");

/// 壳的界面字体集（编译期内嵌，运行时不可更换字体）。
pub fn font_set() -> FontSet {
    let mut fonts = FontSet::default();
    fonts.cjk_language = Some("zh-CN".to_owned());
    fonts.ui = vec![
        FontSpec::Bytes(INTER_VARIABLE),
        FontSpec::Bytes(MISANS_REGULAR),
        FontSpec::Bytes(MISANS_SEMIBOLD),
    ];
    fonts
}

/// 关于页/署名用的字体声明（MiSans 许可条款 1：须声明使用 MiSans）。
pub const FONT_NOTICE: &str = "Interface fonts: Inter (SIL Open Font License 1.1), MiSans (Xiaomi MiSans Free Commercial License; see LICENSE-MiSans.txt).";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_fonts_are_listed_and_usable() {
        let fonts = font_set();
        assert_eq!(fonts.ui.len(), 3);
        assert_eq!(fonts.cjk_language.as_deref(), Some("zh-CN"));
        for spec in &fonts.ui {
            spec.check()
                .unwrap_or_else(|error| panic!("内嵌字体不可用: {error:?}"));
        }
    }
}
