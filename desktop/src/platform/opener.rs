//! 外链白名单与系统浏览器打开（移植自旧壳 `bridge_core::normalize_external_http_url`）。
//!
//! 只允许 http / https 且 host 非空；CPUI 没有内置 opener，Windows 用 `ShellExecuteW`，
//! Linux 用 `xdg-open`（缺失时回落 `gio open`）。

/// 校验并归一外部链接：只允许 http / https，且必须有非空 host。
pub fn normalize_external_http_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return Err("只允许打开 http / https 链接".to_string());
    }
    let rest = trimmed
        .split_once("://")
        .map(|(_, tail)| tail)
        .unwrap_or("");
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() {
        return Err(format!("URL 格式非法: {trimmed}"));
    }
    Ok(trimmed.to_string())
}

/// 用系统默认浏览器打开外链（仅 http / https）。
pub fn open_external(raw: &str) -> Result<(), String> {
    let url = normalize_external_http_url(raw)?;
    open_normalized(&url)
}

#[cfg(windows)]
fn open_normalized(url: &str) -> Result<(), String> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::PCWSTR;

    let operation = wide("open");
    let file = wide(url);
    // SAFETY: 两个字符串在调用期间存活，其余参数为空指针是 ShellExecuteW 的合法用法。
    let result = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(operation.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    let code = result.0 as isize;
    if code > 32 {
        Ok(())
    } else {
        Err(format!("打开外部链接失败（code {code}）"))
    }
}

#[cfg(target_os = "linux")]
fn open_normalized(url: &str) -> Result<(), String> {
    use std::process::{Command, Stdio};

    let spawn = |program: &str, args: &[&str]| {
        Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    };
    match spawn("xdg-open", &[url]) {
        Ok(_) => return Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("打开外部链接失败（xdg-open: {error}）")),
    }
    match spawn("gio", &["open", url]) {
        Ok(_) => Ok(()),
        Err(error) => Err(format!("打开外部链接失败（gio open: {error}）")),
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn open_normalized(url: &str) -> Result<(), String> {
    Err(format!("当前平台不支持直接打开外部链接: {url}"))
}

#[cfg(windows)]
pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_http_and_https_with_host() {
        assert_eq!(
            normalize_external_http_url(" https://example.com/a?b=1 ").unwrap(),
            "https://example.com/a?b=1"
        );
        assert_eq!(
            normalize_external_http_url("http://127.0.0.1:3460/").unwrap(),
            "http://127.0.0.1:3460/"
        );
    }

    #[test]
    fn rejects_other_schemes_and_empty_host() {
        assert!(normalize_external_http_url("file:///C:/Windows/win.ini").is_err());
        assert!(normalize_external_http_url("javascript:alert(1)").is_err());
        assert!(normalize_external_http_url("https://").is_err());
        assert!(normalize_external_http_url("https:///path").is_err());
        assert!(open_external("ftp://example.com").is_err());
    }
}
