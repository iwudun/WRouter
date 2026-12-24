//! 开机自启（D9）：配置 `launchAtLogin` 为准，启动时对账一次（幂等），
//! 设置页改动后可再调 [`apply`] 立即生效。
//!
//! - Windows：`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`，值名 `WRouter`，
//!   数据为**带引号**的 exe 路径（旧壳写的值不带引号，路径含空格时有歧义）。
//! - Linux：XDG autostart `~/.config/autostart/wrouter.desktop`（`XDG_CONFIG_HOME`
//!   优先），`Exec=` 写带引号的 exe 路径；AppImage 运行时改用 `$APPIMAGE`
//!   指向的 AppImage 文件，避免把临时挂载路径写进登录项；对账与 Windows 共用同一套纯逻辑。

use std::path::Path;
#[cfg(target_os = "linux")]
use std::path::PathBuf;

/// Windows `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`。
pub const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// 注册表值名（沿用旧壳的 `WRouter`）。
pub const VALUE_NAME: &str = "WRouter";
/// Linux XDG autostart 文件名（位于 `$XDG_CONFIG_HOME/autostart/`）。
pub const AUTOSTART_FILE: &str = "wrouter.desktop";

/// 自启命令文本：带引号的 exe 路径。
pub fn command_for_exe(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

/// 对账结论（纯逻辑，可单测）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reconcile {
    /// 当前状态与目标一致，无需改注册表/自启文件。
    Unchanged,
    /// 写入/覆盖自启项。
    Write,
    /// 删除自启项。
    Delete,
}

/// 配置为准：决定对当前自启项做什么。
pub fn reconcile(enabled: bool, current: Option<&str>, desired: &str) -> Reconcile {
    match (enabled, current) {
        (true, Some(existing)) if existing == desired => Reconcile::Unchanged,
        (true, _) => Reconcile::Write,
        (false, None) => Reconcile::Unchanged,
        (false, Some(_)) => Reconcile::Delete,
    }
}

/// 读取当前自启项（不存在返回 `None`）。
pub fn current_command() -> Result<Option<String>, String> {
    platform_read()
}

/// 把 OS 登录项同步到 `enabled`（幂等）；返回是否实际改动了自启项。
pub fn apply(enabled: bool) -> Result<bool, String> {
    let exe = std::env::current_exe().map_err(|error| format!("读取当前 exe 路径失败: {error}"))?;
    #[cfg(target_os = "linux")]
    let exe = preferred_executable(&exe, std::env::var_os("APPIMAGE").as_deref());
    let desired = command_for_exe(&exe);
    let current = current_command()?;
    match reconcile(enabled, current.as_deref(), &desired) {
        Reconcile::Unchanged => Ok(false),
        Reconcile::Write => {
            platform_write(&desired)?;
            Ok(true)
        }
        Reconcile::Delete => {
            platform_delete()?;
            Ok(true)
        }
    }
}

// ---------------------------------------------------------------------------
// Windows：HKCU Run 注册表值
// ---------------------------------------------------------------------------

#[cfg(windows)]
fn platform_read() -> Result<Option<String>, String> {
    registry_read(VALUE_NAME)
}

#[cfg(windows)]
fn platform_write(command: &str) -> Result<(), String> {
    registry_write(VALUE_NAME, command)
}

#[cfg(windows)]
fn platform_delete() -> Result<(), String> {
    registry_delete(VALUE_NAME)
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

// ---------------------------------------------------------------------------
// Linux：XDG autostart desktop entry
// ---------------------------------------------------------------------------

#[cfg(target_os = "linux")]
fn platform_read() -> Result<Option<String>, String> {
    let Some(path) = autostart_path() else {
        return Ok(None);
    };
    match std::fs::read_to_string(&path) {
        Ok(content) => Ok(parse_exec(&content)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("读取开机自启文件失败: {error}")),
    }
}

#[cfg(target_os = "linux")]
fn platform_write(command: &str) -> Result<(), String> {
    let Some(path) = autostart_path() else {
        return Err("无法定位 XDG autostart 目录（缺少 HOME / XDG_CONFIG_HOME）".to_owned());
    };
    let Some(dir) = path.parent() else {
        return Err("开机自启路径缺少目录".to_owned());
    };
    std::fs::create_dir_all(dir)
        .map_err(|error| format!("创建 XDG autostart 目录失败: {error}"))?;
    let temp = path.with_extension("desktop.tmp");
    std::fs::write(&temp, desktop_entry(command))
        .map_err(|error| format!("写入开机自启文件失败: {error}"))?;
    std::fs::rename(&temp, &path).map_err(|error| {
        let _ = std::fs::remove_file(&temp);
        format!("替换开机自启文件失败: {error}")
    })
}

#[cfg(target_os = "linux")]
fn platform_delete() -> Result<(), String> {
    let Some(path) = autostart_path() else {
        return Ok(());
    };
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("删除开机自启文件失败: {error}")),
    }
}

#[cfg(target_os = "linux")]
fn autostart_path() -> Option<PathBuf> {
    autostart_path_from(
        std::env::var_os("XDG_CONFIG_HOME").as_deref(),
        std::env::var_os("HOME").as_deref(),
    )
}

#[cfg(target_os = "linux")]
fn preferred_executable(current_exe: &Path, appimage: Option<&std::ffi::OsStr>) -> PathBuf {
    appimage
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| current_exe.to_path_buf())
}

#[cfg(target_os = "linux")]
fn autostart_path_from(
    xdg_config_home: Option<&std::ffi::OsStr>,
    home: Option<&std::ffi::OsStr>,
) -> Option<PathBuf> {
    let base = xdg_config_home
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            home.filter(|value| !value.is_empty())
                .map(|value| PathBuf::from(value).join(".config"))
        })?;
    Some(base.join("autostart").join(AUTOSTART_FILE))
}

#[cfg(target_os = "linux")]
fn desktop_entry(command: &str) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Version=1.0\n\
         Name=WRouter\n\
         Comment=WRouter local AI gateway manager\n\
         Exec={command}\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n"
    )
}

#[cfg(target_os = "linux")]
fn parse_exec(content: &str) -> Option<String> {
    content.lines().find_map(|line| {
        line.strip_prefix("Exec=")
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    })
}

// ---------------------------------------------------------------------------
// 其他平台：不支持的占位实现
// ---------------------------------------------------------------------------

#[cfg(not(any(windows, target_os = "linux")))]
fn platform_read() -> Result<Option<String>, String> {
    Ok(None)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn platform_write(_command: &str) -> Result<(), String> {
    Err("当前平台不支持开机自启".to_owned())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn platform_delete() -> Result<(), String> {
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

    #[cfg(target_os = "linux")]
    #[test]
    fn autostart_path_prefers_xdg_config_home_then_home() {
        let xdg = autostart_path_from(Some(std::ffi::OsStr::new("/tmp/xdg")), None).unwrap();
        assert_eq!(xdg, PathBuf::from("/tmp/xdg/autostart/wrouter.desktop"));
        let home = autostart_path_from(None, Some(std::ffi::OsStr::new("/home/alice"))).unwrap();
        assert_eq!(
            home,
            PathBuf::from("/home/alice/.config/autostart/wrouter.desktop")
        );
        assert!(autostart_path_from(None, None).is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn appimage_path_wins_over_ephemeral_mount_exe() {
        let exe = Path::new("/tmp/.mount_wrouter/usr/bin/wrouter-desktop");
        let appimage = Path::new("/home/alice/Apps/WRouter.AppImage");
        assert_eq!(
            preferred_executable(exe, Some(appimage.as_os_str())),
            PathBuf::from(appimage)
        );
        assert_eq!(preferred_executable(exe, None), exe.to_path_buf());
        assert_eq!(
            preferred_executable(exe, Some(std::ffi::OsStr::new(""))),
            exe.to_path_buf()
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn desktop_entry_roundtrips_exec_line() {
        let command = command_for_exe(Path::new("/opt/wrouter/wrouter-desktop"));
        let entry = desktop_entry(&command);
        assert_eq!(parse_exec(&entry).as_deref(), Some(command.as_str()));
        assert!(entry.contains("Type=Application"));
        assert!(entry.contains("[Desktop Entry]"));
    }
}
