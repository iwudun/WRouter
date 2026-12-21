//! 文案与语言（D7 / §5.1）。
//!
//! `keys.rs` / `zh.rs` / `en.rs` 自 P10 起手工维护（前端删除、生成器随之移除），
//! 双语文案对 `TextKey` 穷尽匹配：新增键不补译文即编译失败。

pub mod en;
pub mod keys;
pub mod zh;

pub use keys::TextKey;

/// 界面语言（语言偏好存 `ui-prefs.json`，P4 落地）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    Zh,
    #[default]
    En,
}

impl Lang {
    /// 取某个稳定 ID 的文案。
    pub const fn text(self, key: TextKey) -> &'static str {
        match self {
            Lang::Zh => zh::text(key),
            Lang::En => en::text(key),
        }
    }

    /// 系统区域标签 → 界面语言（`zh*` 用中文，其余英文，D7 首次启动回落）。
    pub fn from_locale(tag: &str) -> Self {
        if tag.trim().to_ascii_lowercase().starts_with("zh") {
            Lang::Zh
        } else {
            Lang::En
        }
    }

    /// 视图模型语言（日期时间/数字单位格式化等 `wr-viewmodel` 调用用）。
    pub fn to_viewmodel(self) -> wr_viewmodel::Lang {
        if self.is_zh() {
            wr_viewmodel::Lang::Zh
        } else {
            wr_viewmodel::Lang::En
        }
    }

    /// 是否中文（数字单位等口径判断用）。
    pub const fn is_zh(self) -> bool {
        matches!(self, Lang::Zh)
    }
}

/// 便捷取文案。
pub const fn t(lang: Lang, key: TextKey) -> &'static str {
    lang.text(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_has_non_empty_text_in_both_languages() {
        assert!(!TextKey::ALL.is_empty());
        for &key in TextKey::ALL {
            assert!(!zh::text(key).trim().is_empty(), "{key:?} 缺中文");
            assert!(!en::text(key).trim().is_empty(), "{key:?} 缺英文");
        }
    }

    #[test]
    fn u6_missing_translations_are_filled() {
        assert_eq!(Lang::Zh.text(TextKey::Detecting), "检测中");
        assert_eq!(Lang::En.text(TextKey::Detecting), "Detecting");
        assert_eq!(Lang::Zh.text(TextKey::Disable), "禁用");
        assert_eq!(Lang::Zh.text(TextKey::CacheRead), "缓存读取");
        assert_eq!(Lang::En.text(TextKey::CacheRead), "Cache read");
        assert_eq!(Lang::Zh.text(TextKey::EnterAName), "请输入名称。");
        assert_eq!(Lang::Zh.text(TextKey::Download), "下载");
        assert_eq!(Lang::Zh.text(TextKey::NoResponse), "无响应");
    }

    #[test]
    fn structured_sections_are_available() {
        assert_eq!(Lang::Zh.text(TextKey::NavProviders), "模型管理");
        assert_eq!(Lang::En.text(TextKey::NavProviders), "Model management");
        assert_eq!(Lang::Zh.text(TextKey::SettingsTitle), "设置");
        assert_eq!(Lang::En.text(TextKey::SettingsTitle), "Settings");
    }

    #[test]
    fn all_matches_enum_variants_without_duplicates() {
        let source = include_str!("keys.rs");
        let (enum_src, all_src) = source
            .split_once("pub const ALL")
            .expect("keys.rs 缺少 TextKey::ALL");
        let variants: std::collections::HashSet<&str> = enum_src
            .lines()
            .filter_map(|line| {
                let trimmed = line.trim();
                if trimmed.starts_with("///") || !trimmed.ends_with(',') {
                    return None;
                }
                let name = trimmed.trim_end_matches(',');
                if !name.is_empty() && name.chars().all(|ch| ch.is_ascii_alphanumeric()) {
                    Some(name)
                } else {
                    None
                }
            })
            .collect();
        let all: Vec<&str> = all_src
            .split("TextKey::")
            .skip(1)
            .filter_map(|part| part.split(|ch: char| !ch.is_ascii_alphanumeric()).next())
            .collect();
        let unique: std::collections::HashSet<&str> = all.iter().copied().collect();
        assert_eq!(unique.len(), all.len(), "TextKey::ALL 含重复项");
        assert_eq!(
            unique.len(),
            variants.len(),
            "TextKey::ALL 与枚举变体数量不一致"
        );
        assert_eq!(unique, variants, "TextKey::ALL 与枚举变体集合不一致");
    }
}
