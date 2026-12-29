//! 设置域交给应用执行的意图（`ShellActions` 聚合后在 `DesktopApp` 落地）。

use wr_viewmodel::dto::config::ProxyPreset;

use crate::features::prefs::UiPrefs;

#[derive(Clone, Debug, PartialEq)]
pub enum SettingsAction {
    /// 应用网关监听地址（`applyGatewayAddress`）。
    ApplyGatewayAddress { host: String, port: u16 },
    /// 清除上一次监听地址应用失败的错误提示（放弃修改时）。
    ClearAddressError,
    /// 暂停 / 恢复网关（`setGatewayEnabled`）。
    SetGatewayEnabled(bool),
    /// 停止服务（非内嵌形态，`stopService`）。
    StopService { restart_hint: String },
    /// 导出数据（`exportData` + 保存对话框）。
    StartExport,
    /// 界面偏好变更（写入 `ui-prefs.json` 并即时生效）。
    UpdatePrefs(UiPrefs),
    /// 测试单个代理预设（`testProxyPreset`）。
    TestProxyPreset { seq: u64, preset: ProxyPreset },
    /// 发起批量检测（按队列逐个探测）。
    StartProxyCheck { seq: u64 },
    /// 开始检查应用更新（查询 GitHub 最新 Release）。
    CheckUpdate { seq: u64 },
    /// 打开 Release 下载页（系统默认浏览器）。
    OpenReleasePage { url: String },
}
