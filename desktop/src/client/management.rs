//! 管理面 RPC 客户端（方案 §3.5 / §5.1）。
//!
//! - [`ApiMethod`]：界面实际调用的 23 个方法（D11）。P10 契约校验以它为
//!   桌面客户端方法表；不发请求、后端不产出的方法不在此列。
//! - [`ManagementApi`]：trait；界面测试用同步执行的假客户端，不发真请求。
//! - [`HttpClient`]：`POST /api/wr/rpc` + `x-wrouter-web-auth` 的同步实现，
//!   由后台线程调用（界面侧不引入异步运行时，D3）。

use std::time::{Duration, Instant};

use serde_json::Value;

use crate::client::error::{ManagementError, parse_envelope};

/// 单次 RPC 的默认超时（`client` 层设置，§3.2）。
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15);

/// 界面调用的管理面 RPC 方法表（23 个，顺序与契约 `managementRpc` 去重后的
/// 调用面一致）。方法名即线格式字符串。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ApiMethod {
    ApplyGatewayAddress,
    CheckProviderConnectivity,
    ClearCredentialCooldown,
    DetectProviderEndpoints,
    ExportData,
    FetchProviderModels,
    GetApiKeyLastUsed,
    GetApiKeyQuotaUsage,
    GetAppInfo,
    GetCallLogs,
    GetConfig,
    GetGatewayStatus,
    GetProviderCredentialStats,
    GetRequestLogDetail,
    GetRequestLogTrace,
    GetRuntimeControl,
    GetUsageStats,
    SaveApiKeys,
    SaveConfig,
    SetGatewayEnabled,
    StopService,
    TestApiEndpoints,
    TestProxyPreset,
}

impl ApiMethod {
    /// 界面实际调用的全部方法（23 个）。
    pub const ALL: [ApiMethod; 23] = [
        ApiMethod::ApplyGatewayAddress,
        ApiMethod::CheckProviderConnectivity,
        ApiMethod::ClearCredentialCooldown,
        ApiMethod::DetectProviderEndpoints,
        ApiMethod::ExportData,
        ApiMethod::FetchProviderModels,
        ApiMethod::GetApiKeyLastUsed,
        ApiMethod::GetApiKeyQuotaUsage,
        ApiMethod::GetAppInfo,
        ApiMethod::GetCallLogs,
        ApiMethod::GetConfig,
        ApiMethod::GetGatewayStatus,
        ApiMethod::GetProviderCredentialStats,
        ApiMethod::GetRequestLogDetail,
        ApiMethod::GetRequestLogTrace,
        ApiMethod::GetRuntimeControl,
        ApiMethod::GetUsageStats,
        ApiMethod::SaveApiKeys,
        ApiMethod::SaveConfig,
        ApiMethod::SetGatewayEnabled,
        ApiMethod::StopService,
        ApiMethod::TestApiEndpoints,
        ApiMethod::TestProxyPreset,
    ];

    /// 线格式方法名（与后端 dispatch 的方法名字符串一致）。
    pub const fn name(self) -> &'static str {
        match self {
            ApiMethod::ApplyGatewayAddress => "applyGatewayAddress",
            ApiMethod::CheckProviderConnectivity => "checkProviderConnectivity",
            ApiMethod::ClearCredentialCooldown => "clearCredentialCooldown",
            ApiMethod::DetectProviderEndpoints => "detectProviderEndpoints",
            ApiMethod::ExportData => "exportData",
            ApiMethod::FetchProviderModels => "fetchProviderModels",
            ApiMethod::GetApiKeyLastUsed => "getApiKeyLastUsed",
            ApiMethod::GetApiKeyQuotaUsage => "getApiKeyQuotaUsage",
            ApiMethod::GetAppInfo => "getAppInfo",
            ApiMethod::GetCallLogs => "getCallLogs",
            ApiMethod::GetConfig => "getConfig",
            ApiMethod::GetGatewayStatus => "getGatewayStatus",
            ApiMethod::GetProviderCredentialStats => "getProviderCredentialStats",
            ApiMethod::GetRequestLogDetail => "getRequestLogDetail",
            ApiMethod::GetRequestLogTrace => "getRequestLogTrace",
            ApiMethod::GetRuntimeControl => "getRuntimeControl",
            ApiMethod::GetUsageStats => "getUsageStats",
            ApiMethod::SaveApiKeys => "saveApiKeys",
            ApiMethod::SaveConfig => "saveConfig",
            ApiMethod::SetGatewayEnabled => "setGatewayEnabled",
            ApiMethod::StopService => "stopService",
            ApiMethod::TestApiEndpoints => "testApiEndpoints",
            ApiMethod::TestProxyPreset => "testProxyPreset",
        }
    }

    pub fn from_name(name: &str) -> Option<ApiMethod> {
        ApiMethod::ALL
            .into_iter()
            .find(|method| method.name() == name)
    }
}

/// 管理面客户端接口。P2 起 DTO 类型化方法包在这层之上（`wr-viewmodel`）。
pub trait ManagementApi: Send + Sync {
    /// 调用 `method`，`args` 为 RPC 的参数数组（与 `POST /api/wr/rpc` 的 `args` 同形）。
    fn call(&self, method: ApiMethod, args: Vec<Value>) -> Result<Value, ManagementError>;
}

/// 同进程后端管理面的同步 HTTP 客户端（`reqwest::blocking`，只连回环）。
pub struct HttpClient {
    rpc_url: String,
    token: String,
    timeout: Duration,
    client: reqwest::blocking::Client,
}

impl HttpClient {
    pub fn new(web_port: u16, token: impl Into<String>, timeout: Duration) -> Result<Self, String> {
        let client = reqwest::blocking::Client::builder()
            .timeout(timeout)
            .build()
            .map_err(|error| format!("构建 HTTP 客户端失败: {error}"))?;
        Ok(Self {
            rpc_url: format!("http://127.0.0.1:{web_port}/api/wr/rpc"),
            token: token.into(),
            timeout,
            client,
        })
    }

    /// 单次 RPC 超时（诊断与测试用）。
    pub fn timeout(&self) -> Duration {
        self.timeout
    }
}

impl ManagementApi for HttpClient {
    fn call(&self, method: ApiMethod, args: Vec<Value>) -> Result<Value, ManagementError> {
        let started = Instant::now();
        let body = serde_json::json!({ "method": method.name(), "args": args });
        let response = self
            .client
            .post(&self.rpc_url)
            .header("x-wrouter-web-auth", &self.token)
            .json(&body)
            .send()
            .map_err(|error| {
                if error.is_timeout() {
                    ManagementError::Timeout {
                        method,
                        after_ms: started.elapsed().as_millis() as u64,
                    }
                } else {
                    ManagementError::Transport {
                        method,
                        message: error.to_string(),
                    }
                }
            })?;
        let status = response.status().as_u16();
        let text = response
            .text()
            .map_err(|error| ManagementError::Transport {
                method,
                message: format!("读取响应失败: {error}"),
            })?;
        parse_envelope(method, status, &text)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn method_table_has_23_unique_names() {
        assert_eq!(ApiMethod::ALL.len(), 23);
        let names: BTreeSet<&str> = ApiMethod::ALL.iter().map(|m| m.name()).collect();
        assert_eq!(names.len(), 23);
        for method in ApiMethod::ALL {
            assert_eq!(ApiMethod::from_name(method.name()), Some(method));
        }
        assert_eq!(ApiMethod::from_name("getUpdateStatus"), None);
        assert_eq!(ApiMethod::from_name("getProviderAccountSnapshots"), None);
    }

    #[test]
    fn timeout_can_be_configured() {
        let client = HttpClient::new(3462, "token", Duration::from_millis(100));
        assert!(client.is_ok());
        assert_eq!(
            client.unwrap().timeout(),
            Duration::from_millis(100),
            "超时由 client 层设置"
        );
    }
}
