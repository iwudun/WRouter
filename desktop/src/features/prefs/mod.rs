//! 界面偏好（方案 D18）：主题、语言、数字单位统一存数据目录 `ui-prefs.json`。
//!
//! - 切换即时生效，重启后保留；
//! - `AppConfig.theme` 只在 `ui-prefs.json` 缺失时读一次作迁移种子，之后界面不再
//!   写后端配置的主题字段（后端字段保留）；
//! - 落盘用「同目录临时文件 + 原子替换」，失败如实返回原因（不静默）。

use std::fs;
use std::path::{Path, PathBuf};

use cpui::Appearance;
use serde::{Deserialize, Serialize};
use wr_viewmodel::format::NumberUnitPreference;

use crate::ui::i18n::Lang;

/// 偏好文件名（位于数据目录下）。
pub const PREFS_FILE: &str = "ui-prefs.json";

/// 主题偏好。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePreference {
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// 转成 CPUI 外观设置（`System` 跟随系统亮暗）。
    pub const fn appearance(self) -> Appearance {
        match self {
            Self::System => Appearance::System,
            Self::Light => Appearance::Light,
            Self::Dark => Appearance::Dark,
        }
    }
}

/// 语言偏好。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LanguagePreference {
    #[default]
    System,
    Zh,
    En,
}

impl LanguagePreference {
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "zh" => Self::Zh,
            "en" => Self::En,
            _ => Self::System,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Zh => "zh",
            Self::En => "en",
        }
    }

    /// 偏好 + 系统语言 → 实际界面语言。
    pub const fn resolve(self, system_lang: Lang) -> Lang {
        match self {
            Self::System => system_lang,
            Self::Zh => Lang::Zh,
            Self::En => Lang::En,
        }
    }
}

/// 数字单位偏好（万/亿 或 K/M/B/T）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UnitPreference {
    #[default]
    System,
    Zh,
    En,
}

impl UnitPreference {
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "zh" => Self::Zh,
            "en" => Self::En,
            _ => Self::System,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Zh => "zh",
            Self::En => "en",
        }
    }

    pub const fn number_unit_preference(self) -> NumberUnitPreference {
        match self {
            Self::System => NumberUnitPreference::System,
            Self::Zh => NumberUnitPreference::Zh,
            Self::En => NumberUnitPreference::En,
        }
    }
}

/// 全部界面偏好（`ui-prefs.json` 内容）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UiPrefs {
    pub theme: ThemePreference,
    pub language: LanguagePreference,
    pub number_units: UnitPreference,
    /// 快速开始页展示的外部网关地址（IP）；`None` 表示自动推荐。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub external_address: Option<String>,
}

impl UiPrefs {
    /// 从旧后端配置的主题字段迁移（只认 light / dark / system）。
    pub fn with_theme_seed(mut self, config_theme: &str) -> Self {
        self.theme = ThemePreference::parse(config_theme);
        self
    }

    pub fn effective_lang(&self, system_lang: Lang) -> Lang {
        self.language.resolve(system_lang)
    }

    /// 非空的已选外部网关地址。
    pub fn preferred_external_address(&self) -> Option<&str> {
        self.external_address
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }
}

/// 读取结果：`Missing` 才允许用 `AppConfig.theme` 作一次迁移种子。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrefsLoad {
    Loaded(UiPrefs),
    Missing,
    Invalid(String),
}

/// 偏好文件路径。
pub fn prefs_path(data_dir: &Path) -> PathBuf {
    data_dir.join(PREFS_FILE)
}

/// 从数据目录读取偏好文件（不创建目录）。
pub fn load_from_dir(data_dir: &Path) -> PrefsLoad {
    let path = prefs_path(data_dir);
    match fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str::<UiPrefs>(&text) {
            Ok(prefs) => PrefsLoad::Loaded(prefs),
            Err(error) => PrefsLoad::Invalid(format!("ui-prefs.json 解析失败: {error}")),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => PrefsLoad::Missing,
        Err(error) => PrefsLoad::Invalid(format!("读取 ui-prefs.json 失败: {error}")),
    }
}

/// 启动读取：缺失或损坏时回落默认值；返回 `(prefs, seed_pending)`。
/// 只有文件缺失才把 `seed_pending` 置真（首次启动读 `AppConfig.theme` 作迁移种子）。
pub fn load_or_default(data_dir: &Path) -> (UiPrefs, bool) {
    match load_from_dir(data_dir) {
        PrefsLoad::Loaded(prefs) => (prefs, false),
        PrefsLoad::Missing => (UiPrefs::default(), true),
        PrefsLoad::Invalid(message) => {
            crate::log::recoverable(&format!("{message}（回落默认偏好）"));
            (UiPrefs::default(), false)
        }
    }
}

/// 原子写入偏好文件：同目录临时文件 → `sync_all` → 替换目标文件。
pub fn save_to_dir(data_dir: &Path, prefs: &UiPrefs) -> Result<(), String> {
    fs::create_dir_all(data_dir)
        .map_err(|error| format!("创建数据目录失败（{}）: {error}", data_dir.display()))?;
    let target = prefs_path(data_dir);
    let temp = data_dir.join(format!("{PREFS_FILE}.tmp-{}", std::process::id()));
    let mut bytes =
        serde_json::to_vec_pretty(prefs).map_err(|error| format!("序列化界面偏好失败: {error}"))?;
    bytes.push(b'\n');
    {
        use std::io::Write;
        let mut file =
            fs::File::create(&temp).map_err(|error| format!("创建临时偏好文件失败: {error}"))?;
        file.write_all(&bytes)
            .map_err(|error| format!("写入临时偏好文件失败: {error}"))?;
        file.sync_all()
            .map_err(|error| format!("同步临时偏好文件失败: {error}"))?;
    }
    // Windows 的 `fs::rename` 使用 MoveFileExW + MOVEFILE_REPLACE_EXISTING，可原子覆盖。
    fs::rename(&temp, &target).map_err(|error| {
        let _ = fs::remove_file(&temp);
        format!("替换偏好文件失败: {error}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "wrouter-prefs-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn missing_file_falls_back_to_defaults_and_allows_seed() {
        let dir = temp_dir("missing");
        assert_eq!(load_from_dir(&dir), PrefsLoad::Missing);
        let (prefs, seed) = load_or_default(&dir);
        assert_eq!(prefs, UiPrefs::default());
        assert!(seed, "缺失文件才允许 AppConfig.theme 迁移种子");
    }

    #[test]
    fn save_then_load_roundtrips_and_atomically_replaces() {
        let dir = temp_dir("roundtrip");
        let prefs = UiPrefs {
            theme: ThemePreference::Dark,
            language: LanguagePreference::Zh,
            number_units: UnitPreference::En,
            external_address: Some("192.168.1.4".to_owned()),
        };
        save_to_dir(&dir, &prefs).unwrap();
        assert_eq!(load_from_dir(&dir), PrefsLoad::Loaded(prefs.clone()));
        // 覆盖写：原子替换后读到新值，且不残留临时文件。
        let next = UiPrefs {
            theme: ThemePreference::Light,
            ..prefs
        };
        save_to_dir(&dir, &next).unwrap();
        assert_eq!(load_from_dir(&dir), PrefsLoad::Loaded(next));
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "临时文件应被替换掉");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_json_is_reported_and_defaults_do_not_seed() {
        let dir = temp_dir("invalid");
        fs::create_dir_all(&dir).unwrap();
        fs::write(prefs_path(&dir), "{not json").unwrap();
        assert!(matches!(load_from_dir(&dir), PrefsLoad::Invalid(_)));
        let (prefs, seed) = load_or_default(&dir);
        assert_eq!(prefs, UiPrefs::default());
        assert!(!seed);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn theme_seed_only_applies_light_or_dark() {
        let prefs = UiPrefs::default().with_theme_seed("dark");
        assert_eq!(prefs.theme, ThemePreference::Dark);
        assert_eq!(
            UiPrefs::default().with_theme_seed("light").theme,
            ThemePreference::Light
        );
        assert_eq!(
            UiPrefs::default().with_theme_seed("bogus").theme,
            ThemePreference::System
        );
    }

    #[test]
    fn core_preferences_apply_immediately_and_persist() {
        let prefs = UiPrefs {
            theme: ThemePreference::Dark,
            language: LanguagePreference::Zh,
            number_units: UnitPreference::En,
            external_address: Some("192.168.1.4".to_owned()),
        };
        assert_eq!(prefs.effective_lang(Lang::En), Lang::Zh);
        assert_eq!(prefs.preferred_external_address(), Some("192.168.1.4"));
        let auto = UiPrefs {
            external_address: Some("   ".to_owned()),
            ..UiPrefs::default()
        };
        assert_eq!(auto.preferred_external_address(), None);
    }

    #[test]
    fn language_and_units_resolve() {
        assert_eq!(LanguagePreference::System.resolve(Lang::Zh), Lang::Zh);
        assert_eq!(LanguagePreference::En.resolve(Lang::Zh), Lang::En);
        assert_eq!(LanguagePreference::Zh.resolve(Lang::En), Lang::Zh);
        assert_eq!(
            UnitPreference::Zh.number_unit_preference(),
            NumberUnitPreference::Zh
        );
        assert_eq!(
            UnitPreference::parse("en").number_unit_preference(),
            NumberUnitPreference::En
        );
        assert_eq!(ThemePreference::Dark.appearance(), Appearance::Dark);
    }
}
