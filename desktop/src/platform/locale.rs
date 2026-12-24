//! 系统界面语言区域标签（D7：语言偏好未落地前回落系统默认）。

/// 取当前用户的默认区域标签（如 `zh-CN`、`en-US`）；取不到返回空串。
#[cfg(windows)]
pub fn system_locale() -> String {
    use windows::Win32::Globalization::GetUserDefaultLocaleName;

    let mut buffer = [0u16; 85];
    // SAFETY: 缓冲区长度由 API 约定（LOCALE_NAME_MAX_LENGTH = 85）。
    let len = unsafe { GetUserDefaultLocaleName(&mut buffer) };
    if len <= 0 {
        return String::new();
    }
    let units = (len as usize).saturating_sub(1).min(buffer.len());
    String::from_utf16_lossy(&buffer[..units])
}

/// Linux/Unix：按 POSIX 优先级读取 `LC_ALL` → `LC_MESSAGES` → `LANG`，
/// 归一成 `语言-地区` 形式（`zh_CN.UTF-8` → `zh-CN`）。
#[cfg(not(windows))]
pub fn system_locale() -> String {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        let Ok(raw) = std::env::var(key) else {
            continue;
        };
        let normalized = normalize_locale(&raw);
        if !normalized.is_empty() {
            return normalized;
        }
    }
    String::new()
}

/// POSIX locale 值 → 稳定区域标签；`C` / `POSIX` / 空串返回空。
#[cfg(not(windows))]
fn normalize_locale(raw: &str) -> String {
    let base = raw.trim().split(['.', '@']).next().unwrap_or("").trim();
    if base.is_empty() || base.eq_ignore_ascii_case("C") || base.eq_ignore_ascii_case("POSIX") {
        return String::new();
    }
    let mut parts = base.split(['_', '-']).filter(|part| !part.is_empty());
    let Some(language) = parts.next() else {
        return String::new();
    };
    let language = language.to_ascii_lowercase();
    match parts.next() {
        Some(region) => format!("{language}-{}", region.to_ascii_uppercase()),
        None => language,
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    #[test]
    fn normalizes_posix_locale_tags() {
        assert_eq!(normalize_locale("zh_CN.UTF-8"), "zh-CN");
        assert_eq!(normalize_locale("zh_TW.UTF-8@euro"), "zh-TW");
        assert_eq!(normalize_locale("en_US.utf8"), "en-US");
        assert_eq!(normalize_locale("zh-CN"), "zh-CN");
        assert_eq!(normalize_locale("en"), "en");
    }

    #[test]
    fn c_and_posix_locales_are_empty() {
        assert_eq!(normalize_locale("C"), "");
        assert_eq!(normalize_locale("C.UTF-8"), "");
        assert_eq!(normalize_locale("POSIX"), "");
        assert_eq!(normalize_locale(""), "");
    }
}
