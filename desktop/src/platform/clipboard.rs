//! 系统剪贴板写入与回读校验（修 U1：复制失败不再提示「已复制」）。
//!
//! CPUI 的 `Ui::copy_text` 把写入推迟到帧末且没有成功回执；这里直接走平台剪贴板 API，
//! 写入后立刻回读比对，失败如实返回 `false`。
//! - Windows：Win32 `CF_UNICODETEXT`。
//! - Linux：X11/XWayland `CLIPBOARD`（后台线程持有 selection owner 并响应请求；
//!   无 X11 时回落 `wl-copy` / `wl-paste`）。

/// 写入文本并回读校验；只有读回内容与写入一致才返回 `true`。
#[cfg(windows)]
pub fn copy_text(text: &str) -> bool {
    write_text(text) && read_text().as_deref() == Some(text)
}

#[cfg(target_os = "linux")]
pub fn copy_text(text: &str) -> bool {
    linux::copy_text(text)
}

#[cfg(not(any(windows, target_os = "linux")))]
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

#[cfg(target_os = "linux")]
mod linux {
    use std::io::Write;
    use std::process::{Command, Stdio};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use x11rb::connection::Connection;
    use x11rb::protocol::Event;
    use x11rb::protocol::xproto::{
        Atom, AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, PropMode,
        SELECTION_NOTIFY_EVENT, SelectionNotifyEvent, SelectionRequestEvent, Window,
    };
    use x11rb::rust_connection::RustConnection;
    use x11rb::wrapper::ConnectionExt as _;
    use x11rb::{COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, CURRENT_TIME, NONE};

    /// 回读 selection 的超时上限（正常回环应答在毫秒级完成）。
    const CHECK_TIMEOUT: Duration = Duration::from_millis(600);

    struct Atoms {
        clipboard: Atom,
        utf8: Atom,
        string: Atom,
        targets: Atom,
        check: Atom,
    }

    impl Atoms {
        fn intern(conn: &RustConnection) -> Option<Self> {
            let atom = |name: &[u8]| Some(conn.intern_atom(false, name).ok()?.reply().ok()?.atom);
            Some(Self {
                clipboard: atom(b"CLIPBOARD")?,
                utf8: atom(b"UTF8_STRING")?,
                string: atom(b"STRING")?,
                targets: atom(b"TARGETS")?,
                check: atom(b"WROUTER_CLIPBOARD_CHECK")?,
            })
        }
    }

    pub(super) fn copy_text(text: &str) -> bool {
        if let Some(result) = x11_copy_text(text) {
            return result;
        }
        wayland_copy_text(text)
    }

    /// 返回 `None` 表示当前没有可用的 X11 显示（交由 Wayland 工具链兜底）。
    fn x11_copy_text(text: &str) -> Option<bool> {
        let (conn, screen) = RustConnection::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        let window = conn.generate_id().ok()?;
        let created = conn
            .create_window(
                COPY_DEPTH_FROM_PARENT,
                window,
                root,
                0,
                0,
                1,
                1,
                0,
                x11rb::protocol::xproto::WindowClass::INPUT_ONLY,
                COPY_FROM_PARENT,
                &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
            )
            .ok()?;
        let atoms = Atoms::intern(&conn)?;
        created.check().ok()?;
        conn.set_selection_owner(window, atoms.clipboard, CURRENT_TIME)
            .ok()?
            .check()
            .ok()?;
        conn.flush().ok()?;
        let owner = conn
            .get_selection_owner(atoms.clipboard)
            .ok()?
            .reply()
            .ok()?
            .owner;
        if owner != window {
            return Some(false);
        }
        if !verify_readback(&conn, window, &atoms, text) {
            return Some(false);
        }
        let data = Arc::<[u8]>::from(text.as_bytes().to_vec());
        let spawned = std::thread::Builder::new()
            .name("wrouter-clipboard".into())
            .spawn(move || serve(conn, atoms, data));
        Some(spawned.is_ok())
    }

    /// 通过 selection 回读校验刚写入的文本；期间顺带应答自身与其他客户端的请求。
    fn verify_readback(conn: &RustConnection, window: Window, atoms: &Atoms, text: &str) -> bool {
        if conn
            .convert_selection(
                window,
                atoms.clipboard,
                atoms.utf8,
                atoms.check,
                CURRENT_TIME,
            )
            .is_err()
            || conn.flush().is_err()
        {
            return false;
        }
        let deadline = Instant::now() + CHECK_TIMEOUT;
        while Instant::now() < deadline {
            match conn.poll_for_event() {
                Ok(Some(event)) => match event {
                    Event::SelectionRequest(request) => {
                        answer(conn, &request, atoms, text.as_bytes());
                    }
                    Event::SelectionNotify(notify) => {
                        if notify.requestor != window
                            || notify.selection != atoms.clipboard
                            || notify.target != atoms.utf8
                        {
                            continue;
                        }
                        if notify.property == NONE {
                            return false;
                        }
                        let Ok(cookie) =
                            conn.get_property(true, window, atoms.check, AtomEnum::ANY, 0, 1 << 20)
                        else {
                            return false;
                        };
                        let Ok(reply) = cookie.reply() else {
                            return false;
                        };
                        return reply.value == text.as_bytes();
                    }
                    Event::SelectionClear(clear) if clear.selection == atoms.clipboard => {
                        return false;
                    }
                    _ => {}
                },
                Ok(None) => std::thread::sleep(Duration::from_millis(1)),
                Err(_) => return false,
            }
        }
        false
    }

    /// 后台持有 selection owner：应答 `TARGETS` / `UTF8_STRING` / `STRING`，
    /// 被其他程序抢走 owner 后退出并释放连接。
    fn serve(conn: RustConnection, atoms: Atoms, data: Arc<[u8]>) {
        while let Ok(event) = conn.wait_for_event() {
            match event {
                Event::SelectionRequest(request) => answer(&conn, &request, &atoms, &data),
                Event::SelectionClear(clear) if clear.selection == atoms.clipboard => break,
                _ => {}
            }
        }
    }

    fn answer(conn: &RustConnection, request: &SelectionRequestEvent, atoms: &Atoms, data: &[u8]) {
        let (target, property, requestor) = (request.target, request.property, request.requestor);
        let answered = if target == atoms.targets {
            let formats = [atoms.targets, atoms.utf8, atoms.string];
            conn.change_property32(
                PropMode::REPLACE,
                requestor,
                property,
                AtomEnum::ATOM,
                &formats,
            )
            .is_ok()
        } else if target == atoms.utf8 || target == atoms.string {
            conn.change_property8(PropMode::REPLACE, requestor, property, target, data)
                .is_ok()
        } else {
            false
        };
        let notify = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: request.time,
            requestor,
            selection: request.selection,
            target,
            property: if answered { property } else { NONE },
        };
        let _ = conn.send_event(false, requestor, EventMask::NO_EVENT, notify);
        let _ = conn.flush();
    }

    /// 纯 Wayland 且没有 XWayland 时的兜底：调用 `wl-copy`，能用 `wl-paste` 时回读校验。
    fn wayland_copy_text(text: &str) -> bool {
        let Ok(mut child) = Command::new("wl-copy")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return false;
        };
        let wrote = child
            .stdin
            .take()
            .is_some_and(|mut stdin| stdin.write_all(text.as_bytes()).is_ok());
        if !wrote {
            let _ = child.kill();
            let _ = child.wait();
            return false;
        }
        if !child.wait().is_ok_and(|status| status.success()) {
            return false;
        }
        match Command::new("wl-paste").args(["--no-newline"]).output() {
            Ok(output) if output.status.success() => output.stdout == text.as_bytes(),
            _ => true,
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn x11_clipboard_roundtrip_when_display_available() {
        if std::env::var_os("DISPLAY").is_none() {
            return;
        }
        assert!(copy_text("WRouter 剪贴板测试 http://127.0.0.1:3460/v1"));
    }
}
