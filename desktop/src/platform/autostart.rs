//! 开机自启（D9）：HKCU Run 键、值名 `WRouter`、数据为**带引号**的 exe 路径。
//!
//! 与旧壳（`tauri-plugin-autostart` / `auto-launch`）同口径：配置 `launchAtLogin`
//! 为准，启动时对账一次（幂等），设置页改动后（P4）可再调 [`apply`] 立即生效。
//! 旧插件写的值不带引号，路径含空格时有歧义；这里统一写带引号形式。

use std::path::Path;

/// `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`。
pub const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// 注册表值名（沿用旧壳的 `WRouter`）。
pub const VALUE_NAME: &str = "WRouter";

/// 注册表里应有的命令文本：带引号的 exe 路径。
pub fn command_for_exe(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

/// 对账结论（纯逻辑，可单测）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reconcile {
    /// 当前状态与目标一致，无需改注册表。
    Unchanged,
    /// 写入/覆盖注册表值。
    Write,
    /// 删除注册表值。
    Delete,
}

/// 配置为准：决定对当前注册表值做什么。
pub fn reconcile(enabled: bool, current: Option<&str>, desired: &str) -> Reconcile {
    match (enabled, current) {
        (true, Some(existing)) if existing == desired => Reconcile::Unchanged,
        (true, _) => Reconcile::Write,
        (false, None) => Reconcile::Unchanged,
        (false, Some(_)) => Reconcile::Delete,
    }
}

/// 读取当前注册表值（不存在返回 `None`）。
pub fn current_command() -> Result<Option<String>, String> {
    registry_read(VALUE_NAME)
}

/// 把 OS 登录项同步到 `enabled`（幂等）；返回是否实际改动了注册表。
pub fn apply(enabled: bool) -> Result<bool, String> {
    let exe = std::env::current_exe().map_err(|error| format!("读取当前 exe 路径失败: {error}"))?;
    let desired = command_for_exe(&exe);
    let current = current_command()?;
    match reconcile(enabled, current.as_deref(), &desired) {
        Reconcile::Unchanged => Ok(false),
        Reconcile::Write => {
            registry_write(VALUE_NAME, &desired)?;
            Ok(true)
        }
        Reconcile::Delete => {
            registry_delete(VALUE_NAME)?;
            Ok(true)
        }
    }
}

#[cfg(windows)]
fn registry_read(value_name: &str) -> Result<Option<String>, String> {
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::PCWSTR;

    let subkey = crate::platform::opener::wide(RUN_SUBKEY);
    let value = crate::platform::opener::wide(value_name);
    let mut size: u32 = 0;
    // SAFETY: 第一次调用只取所需缓冲区字节数（pvdata 为空）。
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS || size == 0 {
        return Err(format!("读取开机自启状态失败（code {}）", status.0));
    }
    let mut buffer = vec![0u16; (size as usize).div_ceil(2)];
    // SAFETY: 缓冲区按注册表要求的大小分配。
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!("读取开机自启状态失败（code {}）", status.0));
    }
    let len = buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(buffer.len());
    Ok(Some(String::from_utf16_lossy(&buffer[..len])))
}

#[cfg(windows)]
fn registry_write(value_name: &str, command: &str) -> Result<(), String> {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
    use windows::core::PCWSTR;

    let subkey = crate::platform::opener::wide(RUN_SUBKEY);
    let value = crate::platform::opener::wide(value_name);
    let data = crate::platform::opener::wide(command);
    let bytes = (data.len() * std::mem::size_of::<u16>()) as u32;
    // SAFETY: 三个宽字符串在调用期间存活，字节数与缓冲区一致。
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            REG_SZ.0,
            Some(data.as_ptr().cast()),
            bytes,
        )
    };
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("写入开机自启失败（code {}）", status.0))
    }
}

#[cfg(windows)]
fn registry_delete(value_name: &str) -> Result<(), String> {
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, RegCloseKey, RegDeleteValueW, RegOpenKeyExW,
    };
    use windows::core::PCWSTR;

    // RegDeleteValueW 需要已打开的键句柄（不是根巢 HKEY_CURRENT_USER）。
    let subkey = crate::platform::opener::wide(RUN_SUBKEY);
    let mut key = HKEY::default();
    // SAFETY: 宽字符串在调用期间存活，key 由系统写入句柄。
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            None,
            KEY_SET_VALUE,
            &mut key,
        )
    };
    if opened == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    if opened != ERROR_SUCCESS {
        return Err(format!("打开开机自启注册表键失败（code {}）", opened.0));
    }
    let value = crate::platform::opener::wide(value_name);
    // SAFETY: key 已成功打开、宽字符串在调用期间存活；随后关闭句柄。
    let status = unsafe { RegDeleteValueW(key, PCWSTR(value.as_ptr())) };
    unsafe {
        let _ = RegCloseKey(key);
    }
    if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(format!("删除开机自启失败（code {}）", status.0))
    }
}

#[cfg(not(windows))]
fn registry_read(_value_name: &str) -> Result<Option<String>, String> {
    Ok(None)
}

#[cfg(not(windows))]
fn registry_write(_value_name: &str, _command: &str) -> Result<(), String> {
    Err("开机自启仅支持 Windows".to_owned())
}

#[cfg(not(windows))]
fn registry_delete(_value_name: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_is_quoted_exe_path() {
        let exe = Path::new(r"D:\Program Files\WRouter\wrouter-desktop.exe");
        assert_eq!(
            command_for_exe(exe),
            "\"D:\\Program Files\\WRouter\\wrouter-desktop.exe\""
        );
        assert_eq!(
            command_for_exe(Path::new("C:/a b/app.exe")),
            "\"C:/a b/app.exe\""
        );
    }

    #[test]
    fn reconcile_is_idempotent_and_config_driven() {
        let desired = "\"C:\\WRouter\\wrouter-desktop.exe\"";
        // 已是目标值 → 不动；旧的不带引号值 → 重写成带引号。
        assert_eq!(
            reconcile(true, Some(desired), desired),
            Reconcile::Unchanged
        );
        assert_eq!(
            reconcile(true, Some("C:\\WRouter\\wrouter-desktop.exe"), desired),
            Reconcile::Write
        );
        assert_eq!(reconcile(true, None, desired), Reconcile::Write);
        // 配置为关：有值则删，无值不动。
        assert_eq!(reconcile(false, Some(desired), desired), Reconcile::Delete);
        assert_eq!(reconcile(false, None, desired), Reconcile::Unchanged);
    }

    #[cfg(windows)]
    #[test]
    fn registry_roundtrip_write_read_delete() {
        let name = format!("WRouterDesktopSelfTest{}", std::process::id());
        registry_delete(&name).unwrap();
        assert_eq!(registry_read(&name).unwrap(), None);
        let command = "\"C:\\Program Files\\WRouter\\wrouter-desktop.exe\"";
        registry_write(&name, command).unwrap();
        assert_eq!(registry_read(&name).unwrap().as_deref(), Some(command));
        registry_delete(&name).unwrap();
        assert_eq!(registry_read(&name).unwrap(), None, "删除后应读不到");
    }
}
