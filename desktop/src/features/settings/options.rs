//! 设置页与管理面板共用的偏好选项，避免两处文案与取值漂移。

use crate::ui::i18n::{Lang, TextKey, t};

pub fn theme_options(lang: Lang, system_dark: bool) -> [(&'static str, String); 3] {
    let system_value = if system_dark {
        t(lang, TextKey::SettingsThemeDark)
    } else {
        t(lang, TextKey::SettingsThemeLight)
    };
    [
        (
            "system",
            format!("{} ({system_value})", t(lang, TextKey::SettingsThemeSystem)),
        ),
        ("light", t(lang, TextKey::SettingsThemeLight).to_owned()),
        ("dark", t(lang, TextKey::SettingsThemeDark).to_owned()),
    ]
}

pub fn language_options(lang: Lang, system_lang: Lang) -> [(&'static str, String); 3] {
    let system_value = if system_lang == Lang::Zh {
        t(lang, TextKey::SettingsLanguageChinese)
    } else {
        t(lang, TextKey::SettingsLanguageEnglish)
    };
    [
        (
            "system",
            format!(
                "{} ({system_value})",
                t(lang, TextKey::SettingsLanguageSystem)
            ),
        ),
        ("zh", t(lang, TextKey::SettingsLanguageChinese).to_owned()),
        ("en", t(lang, TextKey::SettingsLanguageEnglish).to_owned()),
    ]
}

pub fn unit_options(lang: Lang) -> [(&'static str, String); 3] {
    [
        (
            "system",
            t(lang, TextKey::SettingsNumberUnitsSystem).to_owned(),
        ),
        ("zh", t(lang, TextKey::SettingsNumberUnitsZh).to_owned()),
        ("en", t(lang, TextKey::SettingsNumberUnitsEn).to_owned()),
    ]
}

pub fn currency_options(lang: Lang) -> [(&'static str, String); 2] {
    [
        ("CNY", t(lang, TextKey::CNY).to_owned()),
        ("USD", t(lang, TextKey::USD).to_owned()),
    ]
}
