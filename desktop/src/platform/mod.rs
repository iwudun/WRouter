//! 桌面平台能力（D9）：单实例、开机自启、外链白名单、导出落盘、系统消息框。
//!
//! 文件对话框使用 CPUI 内建（`ui.show_file_dialog` + `ui.file_dialog_result`），
//! 不另起模块。

pub mod autostart;
pub mod clipboard;
pub mod export;
pub mod locale;
pub mod opener;
pub mod single_instance;
pub mod theme;

/// 系统模态消息框（窗口尚未创建时的启动失败提示）。
pub fn system_error_box(title: &str, message: &str) {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
        use windows::core::PCWSTR;

        let caption = opener::wide(title);
        let text = opener::wide(message);
        // SAFETY: 两个宽字符串在调用期间存活；无父窗口的同步消息框。
        unsafe {
            MessageBoxW(
                None,
                PCWSTR(text.as_ptr()),
                PCWSTR(caption.as_ptr()),
                MB_OK | MB_ICONERROR,
            );
        }
    }
    #[cfg(not(windows))]
    {
        eprintln!("{title}: {message}");
    }
}
