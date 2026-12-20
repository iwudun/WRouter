//! 系统剪贴板写入与回读校验（修 U1：复制失败不再提示「已复制」）。
//!
//! CPUI 的 `Ui::copy_text` 把写入推迟到帧末且没有成功回执；这里直接走
//! Win32 剪贴板 API，写入后立刻回读比对，失败如实返回 `false`。

/// 写入文本并回读校验；只有读回内容与写入一致才返回 `true`。
#[cfg(windows)]
pub fn copy_text(text: &str) -> bool {
    write_text(text) && read_text().as_deref() == Some(text)
}

#[cfg(not(windows))]
pub fn copy_text(_text: &str) -> bool {
    false
}

#[cfg(windows)]
fn write_text(text: &str) -> bool {
    use windows::Win32::Foundation::{GlobalFree, HANDLE};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    use windows::Win32::System::Ole::CF_UNICODETEXT;

    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    let bytes = wide.len() * std::mem::size_of::<u16>();

    // SAFETY: 剪贴板句柄在本次调用内申请并在成功后移交系统；所有指针在锁定期间有效。
    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let written = (|| -> bool {
            if EmptyClipboard().is_err() {
                return false;
            }
            let Ok(handle) = GlobalAlloc(GMEM_MOVEABLE, bytes) else {
                return false;
            };
            let ptr = GlobalLock(handle);
            if ptr.is_null() {
                let _ = GlobalFree(Some(handle));
                return false;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr as *mut u16, wide.len());
            let _ = GlobalUnlock(handle);
            match SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(handle.0))) {
                Ok(_) => true,
                Err(_) => {
                    let _ = GlobalFree(Some(handle));
                    false
                }
            }
        })();
        let _ = CloseClipboard();
        written
    }
}

#[cfg(windows)]
fn read_text() -> Option<String> {
    use windows::Win32::Foundation::{HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    use windows::Win32::System::Ole::CF_UNICODETEXT;

    // SAFETY: 回读期间剪贴板保持打开，锁定指针只在读取范围内使用。
    unsafe {
        OpenClipboard(None).ok()?;
        let result = (|| -> Option<String> {
            let handle = GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?;
            let global = HGLOBAL(handle.0);
            let ptr = GlobalLock(global);
            if ptr.is_null() {
                return None;
            }
            let wide = ptr as *const u16;
            let mut len = 0usize;
            // 防御异常数据：最多读到 16M 个 UTF-16 单元。
            while len < (16 << 20) && *wide.add(len) != 0 {
                len += 1;
            }
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(wide, len));
            let _ = GlobalUnlock(global);
            let _ = HANDLE(global.0);
            Some(text)
        })();
        let _ = CloseClipboard();
        result
    }
}
