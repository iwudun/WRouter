//! 文案与语言（D7 / §5.1）。
//!
//! 生成物 `keys.rs` / `zh.rs` / `en.rs` 由 `scripts/gen-i18n.mjs` 产出，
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
        assert_eq!(Lang::Zh.text(TextKey::SidebarCollapse), "收起侧边栏");
    }
}
