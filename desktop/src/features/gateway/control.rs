//! 网关运行控制（方案 §8.1 / §8.2）：服务控制异步操作状态与纯函数。
//!
//! 运行状态数据（`RuntimeControl`）来自 `getRuntimeControl` 取数槽；这里放
//! 服务控制 / 地址应用的进行中与错误状态，以及状态文案、防火墙命令、输入校验
//! 等可脱离界面单测的纯逻辑。

use wr_viewmodel::common::is_loopback_host;

use crate::ui::i18n::{Lang, TextKey, t};

/// 服务控制 / 地址应用的异步操作状态（单一入口：`apply_rpc_done`）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GatewayControl {
    /// 暂停 / 恢复在途。
    pub toggle_in_flight: bool,
    /// 暂停 / 恢复失败原因（就地展示）。
    pub toggle_error: Option<String>,
    /// 地址应用在途（目标 host/port）。
    pub apply_in_flight: Option<(String, u16)>,
    /// 地址应用失败原因（就地展示，保留输入）。
    pub apply_error: Option<String>,
    /// 停止服务在途。
    pub stop_in_flight: bool,
    /// 退出 / 停止服务失败原因（U5：失败提示）。
    pub exit_error: Option<String>,
    /// 后端给出的重启命令（停止服务受理后展示）。
    pub restart_hint: String,
}

impl GatewayControl {
    /// 暂停 / 恢复或退出动作进行中（按钮禁用）。
    pub fn busy(&self) -> bool {
        self.toggle_in_flight || self.stop_in_flight
    }

    /// 地址应用进行中。
    pub fn applying(&self) -> bool {
        self.apply_in_flight.is_some()
    }
}

/// 网关状态文案（暂停语义 = 关掉监听；`gatewayEnabled=false` 或 `state=stopped`
/// 任一成立都按已暂停呈现）。
pub fn gateway_state_label(lang: Lang, state: &str, enabled: bool) -> String {
    if !enabled || state == "stopped" {
        return t(lang, TextKey::Paused).to_owned();
    }
    match state {
        "starting" => t(lang, TextKey::GatewayStarting).to_owned(),
        "applying" => t(lang, TextKey::SwitchingAddress).to_owned(),
        "error" => t(lang, TextKey::GatewayError).to_owned(),
        _ => t(lang, TextKey::Running).to_owned(),
    }
}

/// 地址来源文案（`env` / `config` / `default`）。
pub fn address_source_label(lang: Lang, source: &str) -> String {
    match source {
        "env" => t(lang, TextKey::EnvironmentVariable).to_owned(),
        "config" => t(lang, TextKey::SavedConfiguration).to_owned(),
        "default" => t(lang, TextKey::Default).to_owned(),
        _ => "-".to_owned(),
    }
}

/// 主机输入是否有效（非空、不含协议 / 路径 / 空白）。
pub fn valid_host(host: &str) -> bool {
    let normalized = host.trim();
    !normalized.is_empty()
        && !normalized.contains("://")
        && !normalized.contains('/')
        && !normalized.chars().any(char::is_whitespace)
}

/// 端口文本 → `u16`（1..=65535 的整数；空串 / 小数 / 越界为 `None`）。
pub fn parse_port(text: &str) -> Option<u16> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let port = trimmed.parse::<i64>().ok()?;
    (1..=65_535).contains(&port).then_some(port as u16)
}

/// 当前平台是否 Windows（防火墙命令分支）。
pub fn platform_is_windows() -> bool {
    cfg!(windows)
}

/// 外部区块的防火墙放行命令（方案 §8.2）。
pub fn firewall_command(port: u16, windows: bool) -> String {
    if windows {
        format!(
            "netsh advfirewall firewall add rule name=\"WRouter Gateway\" dir=in action=allow protocol=TCP localport={port} profile=private"
        )
    } else {
        format!("sudo firewall-cmd --add-port={port}/tcp --permanent && sudo firewall-cmd --reload")
    }
}

/// 已生效绑定地址（`gatewayBindHost` 非空优先，否则回落配置主机）。
pub fn effective_bound_host(control_bind_host: Option<&str>, config_host: &str) -> String {
    control_bind_host
        .map(str::trim)
        .filter(|host| !host.is_empty())
        .unwrap_or(config_host)
        .to_owned()
}

/// 外部网关开关状态：已生效绑定不是回环即开启。
pub fn external_enabled(control_bind_host: Option<&str>, config_host: &str) -> bool {
    !is_loopback_host(&effective_bound_host(control_bind_host, config_host))
}

/// 配置里生效的网关 host / port（顶层 `HOST`/`PORT` 优先，否则 `gateway` 块默认）。
pub fn config_host_port(config: &wr_viewmodel::dto::AppConfig) -> (String, i64) {
    let host = config
        .host
        .clone()
        .filter(|host| !host.trim().is_empty())
        .or_else(|| config.gateway.host.clone())
        .unwrap_or_else(|| "127.0.0.1".to_owned());
    let port = config.port.or(config.gateway.port).unwrap_or(3460);
    (host, port)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gateway_state_label_covers_paused_and_running_states() {
        assert_eq!(gateway_state_label(Lang::En, "running", true), "Running");
        assert_eq!(
            gateway_state_label(Lang::En, "starting", true),
            "Gateway starting"
        );
        assert_eq!(
            gateway_state_label(Lang::En, "applying", true),
            "Switching address"
        );
        assert_eq!(
            gateway_state_label(Lang::En, "error", true),
            "Gateway error"
        );
        assert_eq!(gateway_state_label(Lang::En, "stopped", false), "Paused");
        assert_eq!(
            gateway_state_label(Lang::Zh, "running", false),
            "已暂停",
            "未启用即已暂停"
        );
    }

    #[test]
    fn address_source_labels_match_sources() {
        assert_eq!(address_source_label(Lang::Zh, "env"), "环境变量");
        assert_eq!(
            address_source_label(Lang::En, "config"),
            "Saved configuration"
        );
        assert_eq!(address_source_label(Lang::En, "default"), "Default");
        assert_eq!(address_source_label(Lang::En, "other"), "-");
    }

    #[test]
    fn host_and_port_validation_matches_apply_conditions() {
        assert!(valid_host("127.0.0.1"));
        assert!(valid_host("0.0.0.0"));
        assert!(valid_host("gateway.lan"));
        assert!(!valid_host(""));
        assert!(!valid_host("http://127.0.0.1"));
        assert!(!valid_host("127.0.0.1/path"));
        assert!(!valid_host("127.0.0.1 3460"));
        assert_eq!(parse_port("3460"), Some(3460));
        assert_eq!(parse_port(" 65535 "), Some(65535));
        assert_eq!(parse_port("0"), None);
        assert_eq!(parse_port("65536"), None);
        assert_eq!(parse_port(""), None, "空端口不是 0（U2）");
        assert_eq!(parse_port("3.0"), None);
        assert_eq!(parse_port("abc"), None);
    }

    #[test]
    fn firewall_command_matches_platform() {
        assert_eq!(
            firewall_command(3460, true),
            "netsh advfirewall firewall add rule name=\"WRouter Gateway\" dir=in action=allow protocol=TCP localport=3460 profile=private"
        );
        assert_eq!(
            firewall_command(3460, false),
            "sudo firewall-cmd --add-port=3460/tcp --permanent && sudo firewall-cmd --reload"
        );
    }

    #[test]
    fn external_state_follows_effective_binding_not_draft() {
        assert!(!external_enabled(Some("127.0.0.1"), "0.0.0.0"));
        assert!(external_enabled(Some("0.0.0.0"), "127.0.0.1"));
        assert!(external_enabled(Some("192.168.1.2"), "127.0.0.1"));
        assert!(
            !external_enabled(Some(""), "127.0.0.1"),
            "空绑定回落配置主机"
        );
        assert!(external_enabled(Some(""), "0.0.0.0"));
        assert!(!external_enabled(None, "127.0.0.1"));
    }

    #[test]
    fn config_host_port_prefers_top_level_fields() {
        let mut config = wr_viewmodel::dto::AppConfig {
            host: Some("0.0.0.0".to_owned()),
            port: Some(4000),
            ..Default::default()
        };
        assert_eq!(config_host_port(&config), ("0.0.0.0".to_owned(), 4000));
        config.host = None;
        config.port = None;
        config.gateway.host = Some("127.0.0.1".to_owned());
        config.gateway.port = Some(3460);
        assert_eq!(config_host_port(&config), ("127.0.0.1".to_owned(), 3460));
    }
}
