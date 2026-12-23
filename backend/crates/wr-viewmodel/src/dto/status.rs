//! 状态 / 应用信息 / 服务控制契约 DTO（`getGatewayStatus`、`getAppInfo`、
//! `getRuntimeControl`、`applyGatewayAddress`、`setGatewayEnabled`、
//! `stopService` 的实际回包形状）。

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// 端口三元组（`ports: {gateway, web, proxy}`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Ports {
    #[serde(default)]
    pub gateway: i64,
    #[serde(default)]
    pub web: i64,
    #[serde(default)]
    pub proxy: i64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// 局域网端点（`GatewayNetworkEndpoint`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayNetworkEndpoint {
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub interface_name: String,
    #[serde(default)]
    pub endpoint: String,
    /// 默认推荐地址（默认路由所在物理网卡优先）。
    #[serde(default)]
    pub recommended: bool,
    /// 虚拟网卡（Hyper-V / WSL / VMware / VirtualBox / Docker 等）。
    #[serde(default)]
    pub virtual_adapter: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `getGatewayStatus` 回包。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayStatus {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub endpoint: String,
    /// `stopped` | `starting` | `running` | `applying` | `error`。
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub gateway_enabled: bool,
    /// 正常时后端写 `null`（保留键，故不加 `skip_serializing_if`）。
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub core_managed_externally: bool,
    #[serde(default)]
    pub generated_config_file: String,
    #[serde(default)]
    pub network_endpoints: Vec<GatewayNetworkEndpoint>,
    #[serde(default)]
    pub ports: Ports,
    #[serde(default)]
    pub data_dir: String,
    #[serde(default)]
    pub compat_gateway: Value,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl GatewayStatus {
    /// 局域网端点非空列表（仅非回环监听时有值）。
    pub fn lan_endpoints(&self) -> &[GatewayNetworkEndpoint] {
        &self.network_endpoints
    }
}

/// `getAppInfo` 回包。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub platform: String,
    /// 历史字段（Python 兼容位，Rust 返回 `rust (<version>)`）。
    #[serde(default)]
    pub python: String,
    #[serde(default)]
    pub ports: Ports,
    #[serde(default)]
    pub data_dir: String,
    #[serde(default)]
    pub config_dir: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `getRuntimeControl` 回包（服务控制能力自报）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeControl {
    #[serde(default)]
    pub ok: bool,
    /// `embedded` | `process` | `systemd`。
    #[serde(default)]
    pub managed_by: String,
    #[serde(default)]
    pub can_pause: bool,
    #[serde(default)]
    pub can_exit: bool,
    /// `stopService` | `exitApp`。
    #[serde(default)]
    pub exit_action: String,
    #[serde(default)]
    pub restart_hint: String,
    #[serde(default)]
    pub stopping: bool,
    /// `running` | `stopped` | `starting` | `applying` | `error`。
    #[serde(default)]
    pub gateway_state: String,
    #[serde(default)]
    pub gateway_enabled: bool,
    #[serde(default)]
    pub gateway_error: Option<String>,
    #[serde(default)]
    pub gateway_endpoint: String,
    #[serde(default)]
    pub gateway_bind_host: String,
    #[serde(default)]
    pub network_endpoints: Vec<GatewayNetworkEndpoint>,
    #[serde(default)]
    pub management_endpoint: String,
    /// `env` | `config` | `default`。
    #[serde(default)]
    pub gateway_address_source: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `applyGatewayAddress` 回包。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyGatewayAddressResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub gateway_endpoint: String,
    #[serde(default)]
    pub gateway_bind_host: String,
    #[serde(default)]
    pub network_endpoints: Vec<GatewayNetworkEndpoint>,
    #[serde(default)]
    pub management_endpoint: String,
    #[serde(default)]
    pub gateway_address_source: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `setGatewayEnabled` 回包。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetGatewayEnabledResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub state: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `stopService` 回包（「已受理」回执，不代表进程已退出）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StopServiceResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub stopping: bool,
    #[serde(default)]
    pub restart_hint: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn gateway_status_roundtrips_backend_shape() {
        let sample = json!({
            "ok": true,
            "name": "WRouter",
            "version": "0.2.6",
            "endpoint": "http://127.0.0.1:3460",
            "state": "running",
            "gatewayEnabled": true,
            "lastError": null,
            "coreManagedExternally": false,
            "generatedConfigFile": "",
            "networkEndpoints": [{
                "address": "192.168.1.5",
                "interfaceName": "Wi-Fi",
                "endpoint": "http://192.168.1.5:3460",
                "recommended": true,
                "virtualAdapter": false
            }],
            "ports": {"gateway": 3460, "web": 3462, "proxy": 3463},
            "dataDir": "/data",
            "compatGateway": {"state": "running"}
        });
        let status: GatewayStatus = serde_json::from_value(sample.clone()).unwrap();
        assert_eq!(status.name, "WRouter");
        assert_eq!(status.version, "0.2.6");
        assert_eq!(status.endpoint, "http://127.0.0.1:3460");
        assert_eq!(status.state, "running");
        assert!(status.gateway_enabled);
        assert_eq!(status.last_error, None);
        assert!(!status.core_managed_externally);
        assert_eq!(status.network_endpoints.len(), 1);
        assert_eq!(status.network_endpoints[0].interface_name, "Wi-Fi");
        assert!(status.network_endpoints[0].recommended);
        assert!(!status.network_endpoints[0].virtual_adapter);
        assert_eq!(status.ports.web, 3462);
        assert_eq!(status.data_dir, "/data");
        assert_eq!(serde_json::to_value(&status).unwrap(), sample);
    }

    #[test]
    fn runtime_control_roundtrips_backend_shape() {
        let sample = json!({
            "ok": true,
            "managedBy": "embedded",
            "canPause": true,
            "canExit": false,
            "exitAction": "exitApp",
            "restartHint": "",
            "stopping": false,
            "gatewayState": "running",
            "gatewayEnabled": true,
            "gatewayError": null,
            "gatewayEndpoint": "http://127.0.0.1:3460",
            "gatewayBindHost": "127.0.0.1",
            "networkEndpoints": [],
            "managementEndpoint": "http://127.0.0.1:3462",
            "gatewayAddressSource": "default"
        });
        let control: RuntimeControl = serde_json::from_value(sample.clone()).unwrap();
        assert_eq!(control.managed_by, "embedded");
        assert!(control.can_pause);
        assert!(!control.can_exit);
        assert_eq!(control.exit_action, "exitApp");
        assert_eq!(control.gateway_state, "running");
        assert_eq!(control.gateway_error, None);
        assert_eq!(control.gateway_address_source, "default");
        assert_eq!(serde_json::to_value(&control).unwrap(), sample);
    }

    #[test]
    fn app_info_roundtrips_backend_shape() {
        let sample = json!({
            "name": "WRouter",
            "version": "0.2.6",
            "platform": "windows-x86_64",
            "python": "rust (0.2.6)",
            "ports": {"gateway": 3460, "web": 3462, "proxy": 3463},
            "dataDir": "C:/data",
            "configDir": "C:/config"
        });
        let info: AppInfo = serde_json::from_value(sample.clone()).unwrap();
        assert_eq!(info.name, "WRouter");
        assert_eq!(info.data_dir, "C:/data");
        assert_eq!(info.config_dir, "C:/config");
        assert_eq!(info.ports.gateway, 3460);
        assert_eq!(serde_json::to_value(&info).unwrap(), sample);
    }

    #[test]
    fn service_control_results_roundtrip() {
        let apply = json!({
            "ok": true,
            "state": "running",
            "gatewayEndpoint": "http://127.0.0.1:3460",
            "gatewayBindHost": "127.0.0.1",
            "networkEndpoints": [],
            "managementEndpoint": "http://127.0.0.1:3462",
            "gatewayAddressSource": "config"
        });
        let parsed: ApplyGatewayAddressResult = serde_json::from_value(apply.clone()).unwrap();
        assert_eq!(parsed.gateway_address_source, "config");
        assert_eq!(serde_json::to_value(&parsed).unwrap(), apply);

        let toggle = json!({"ok": true, "enabled": false, "state": "stopped"});
        let parsed: SetGatewayEnabledResult = serde_json::from_value(toggle.clone()).unwrap();
        assert!(!parsed.enabled);
        assert_eq!(parsed.state, "stopped");
        assert_eq!(serde_json::to_value(&parsed).unwrap(), toggle);

        let stop = json!({"ok": true, "stopping": true, "restartHint": "systemctl --user start wrouter.service"});
        let parsed: StopServiceResult = serde_json::from_value(stop.clone()).unwrap();
        assert!(parsed.stopping);
        assert_eq!(serde_json::to_value(&parsed).unwrap(), stop);
    }
}
