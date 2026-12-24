//! WRouter 桌面壳入口（方案 20261219_02 P1）。
//!
//! 单实例检测必须是 `main` 的第一步（D9）：首个进程持有实例，二次启动把参数
//! 交给首进程后立即退出（首进程只聚焦已有窗口，不使用转发的参数）。

// release 构建不弹控制台窗口（仅 Windows）；debug 保留控制台便于开发查看输出。
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use mimalloc::MiMalloc;

// Linux glibc 多 arena 跨线程释放后留存会抬高 RSS；统一改用 mimalloc。
#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

fn main() {
    let instance = match wrouter_desktop::platform::single_instance::acquire() {
        Ok(wrouter_desktop::platform::single_instance::AcquireResult::Held(instance)) => {
            Some(instance)
        }
        Ok(wrouter_desktop::platform::single_instance::AcquireResult::Forwarded) => return,
        Err(error) => {
            // 单实例检测不可用时继续运行（失去单实例保证，但不阻止启动）。
            eprintln!("[wrouter-desktop] {error}");
            None
        }
    };
    let code = wrouter_desktop::run(instance);
    if code != 0 {
        std::process::exit(code);
    }
}
