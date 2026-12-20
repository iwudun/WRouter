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

#[cfg(not(windows))]
pub fn system_locale() -> String {
    std::env::var("LANG").unwrap_or_default()
}
