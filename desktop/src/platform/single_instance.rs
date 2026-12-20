//! 单实例（D9）：用 `cpui-desktop` 的 `SingleInstance`，在 `main` 第一步取得。
//!
//! 首个进程持有实例；二次启动把参数交给首进程后立即退出。首进程收到激活
//! 只聚焦已有窗口，不使用转发来的参数。

use cpui_desktop::Acquired as DesktopAcquired;
use cpui_desktop::SingleInstance;

/// 应用身份（沿用旧壳的 identifier / app_id）。
pub const APP_ID: &str = "com.wrouter.desktop";

/// 获取单实例的结果。
pub enum AcquireResult {
    /// 本进程是唯一实例；持有句柄直到退出。
    Held(SingleInstance),
    /// 已有实例在运行并已收到本次启动的参数；本进程应直接退出。
    Forwarded,
}

pub fn acquire() -> Result<AcquireResult, String> {
    match SingleInstance::acquire(APP_ID) {
        Ok(DesktopAcquired::Held(instance)) => Ok(AcquireResult::Held(instance)),
        Ok(DesktopAcquired::Forwarded) => Ok(AcquireResult::Forwarded),
        Err(error) => Err(format!("单实例检测失败: {error}")),
    }
}
