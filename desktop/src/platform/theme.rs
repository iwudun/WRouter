//! 系统外观（界面偏好「跟随系统」展示用）。
//!
//! CPUI 的主题解析不对外暴露系统外观本身，这里按 Windows 同口径读取
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize`
//! 的 `AppsUseLightTheme`；缺失或读取失败按浅色处理。
//!
//! Linux 的系统外观由 CPUI 通过 XDG Portal 解析，`shell/view.rs` 的
//! `apply_runtime_prefs` 每帧在「跟随系统」偏好下用 `ui.theme()` 回填
//! `system_theme_dark`；这里仅作为首帧前的浅色默认值。

/// 当前系统外观是否为暗色。
#[cfg(windows)]
pub fn system_theme_is_dark() -> bool {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::core::PCWSTR;

    const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    let subkey = crate::platform::opener::wide(PERSONALIZE);
    let value = crate::platform::opener::wide("AppsUseLightTheme");
    let mut data: u32 = 1;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: 两个宽字符串在调用期间存活；缓冲区为单个 DWORD 且尺寸匹配。
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut data as *mut u32).cast()),
            Some(&mut size),
        )
    };
    status == ERROR_SUCCESS && data == 0
}

#[cfg(not(windows))]
pub fn system_theme_is_dark() -> bool {
    false
}
