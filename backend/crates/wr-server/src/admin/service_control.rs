//! 服务控制组(20261102_01 P6):暂停 / 恢复 / 退出服务。
//!
//! 三个管理 RPC(全部**通用能力**,不限运行时):
//! - `getRuntimeControl`:自报后端的托管方式与可执行的控制动作;
//! - `setGatewayEnabled`:暂停 / 恢复**网关面**(3460);管理面(3462)不受影响;
//! - `stopService`:优雅停机整进程(仅独立进程 / systemd 托管时可用)。
//!
//! 语义要点(与前端契约 `RuntimeControl` 对齐):
//! - **暂停网关 = 关闭 3460 监听**(不占端口、不转发流量)→ 客户端得到
//!   connection refused;管理面保持在线,可随时恢复;
//! - **停止服务 = 进程退出**(退出码 0)→ systemd `Restart=on-failure`
//!   不会把它拉起来,即服务真的停了;页面给出重新拉起的提示命令;
//! - **桌面壳内嵌模式**(`managedBy=embedded`)下 `stopService` 一律拒绝 ——
//!   后端与壳同进程,停后端只会让窗口变废,应由用户关窗口(壳退出时后端随之停机)。
//!
//! 「受理」与「退出」是两件事(2026-11-03):
//! - `stopService` 的回执只代表**请求已受理**(`stopping: true`);
//! - 进程真正退出要等收尾完成(SSE 收流 → 两面排空 → 落日志 → 关库),
//!   期间页面应显示「正在停止」,**不得**把「已受理」当成「已退出」。

use std::time::Duration;

use tokio::net::TcpListener;

use serde_json::{Value, json};

use super::AdminState;
use crate::service_control::ManagedBy;

/// 停机前的延迟(毫秒):先让 HTTP 响应落地,再优雅停机。
///
/// 前端收到响应后立刻切到「服务已停止」落地页;这 1.2s 留给响应写回 +
/// 浏览器渲染,避免页面先断、提示后到。
const STOP_DELAY_MS: u64 = 1200;

/// 管理面展示端点:管理面绑定地址独立于网关地址(`web_host`)。
fn management_endpoint(state: &AdminState) -> String {
    crate::external::display_endpoint(&state.settings.web_host, state.settings.web_port)
}

/// RPC `getRuntimeControl`:后端自报运行时控制能力。
pub fn svc_runtime_control(state: &AdminState) -> Value {
    let managed: ManagedBy = state.settings.managed_by;
    let gateway = state.control.gateway_address();
    json!({
        "ok": true,
        "managedBy": managed.as_str(),
        // 暂停网关:所有运行时都支持(桌面壳内嵌时管理面与网关面同进程,
        // 暂停只关 3460 → 窗口与 API 不受影响)。
        "canPause": true,
        // 停止服务:仅独立进程 / systemd 托管可用(桌面壳内嵌请关窗口)。
        "canExit": managed.can_stop_from_page(),
        "exitAction": if managed.can_stop_from_page() { "stopService" } else { "exitApp" },
        "restartHint": managed.restart_hint(),
        // 停机**已受理但进程尚未退出** —— 页面据此显示「正在停止」,
        // 而不是把「请求已受理」当成「进程已退出」。
        "stopping": state.control.stopping(),
        "gatewayState": state.control.gateway_state(),
        "gatewayEnabled": state.control.gateway_enabled(),
        "gatewayError": state.control.gateway_error(),
        // 展示用端点:通配绑定回落 127.0.0.1;实际绑定地址见 gatewayBindHost。
        "gatewayEndpoint": gateway.display_endpoint_url(),
        "gatewayBindHost": gateway.host,
        "externalEndpoints": crate::external::external_endpoints(&gateway.host, gateway.port),
        "managementEndpoint": management_endpoint(state),
        "gatewayAddressSource": gateway.source.as_str(),
    })
}

/// RPC `setGatewayEnabled`:暂停 / 恢复网关面。
pub fn svc_set_gateway_enabled(state: &AdminState, args: &[Value]) -> Result<Value, String> {
    let enabled = args
        .first()
        .and_then(Value::as_bool)
        .ok_or_else(|| "setGatewayEnabled 需要布尔参数 enabled".to_string())?;
    state.control.set_gateway_enabled(enabled);
    tracing::info!(
        target: "wrouter.admin",
        enabled,
        "网关面启停请求已受理"
    );
    Ok(json!({
        "ok": true,
        "enabled": enabled,
        // 真正的停/启是异步的 → 回执按**意图**给状态,不按瞬时监听态。
        "state": state.control.gateway_state_intent(),
    }))
}

/// RPC `applyGatewayAddress`:校验网关地址并热切换网关面。换端口时预绑定新
/// listener；同端口换 host 时新旧绑定地址重叠，交给网关任务排空旧监听后自绑。
/// 管理面监听保持不变；失败时恢复旧配置并重新绑回旧地址。
pub async fn svc_apply_gateway_address(
    state: &AdminState,
    args: &[Value],
) -> Result<Value, String> {
    use crate::service_control::{GatewayAddress, GatewayAddressSource};

    let _apply_lock = state.control.gateway_apply_lock().lock().await;
    let request = args
        .first()
        .and_then(Value::as_object)
        .ok_or_else(|| "applyGatewayAddress 需要对象参数 { host, port }".to_owned())?;
    let host = request
        .get("host")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "host 不能为空".to_owned())?
        .trim_matches(['[', ']'])
        .to_owned();
    if host.contains("://") || host.contains('/') || host.chars().any(char::is_whitespace) {
        return Err("host 必须是 IP 或主机名，不能包含协议、路径或空格".to_owned());
    }
    let port = request
        .get("port")
        .and_then(Value::as_u64)
        .filter(|value| (1..=65_535).contains(value))
        .ok_or_else(|| "port 必须是 1-65535 的整数".to_owned())? as u16;
    if port == state.settings.web_port {
        return Err(format!("port {port} 是管理面端口，不能作为网关端口"));
    }
    if port == state.settings.proxy_port {
        return Err(format!("port {port} 是代理保留端口，不能作为网关端口"));
    }

    let current = state.control.gateway_address();
    if current.source == GatewayAddressSource::Env {
        return Err(
            "当前网关地址由环境变量固定，请修改 WROUTER_HOST / WROUTER_GATEWAY_PORT 后重启"
                .to_owned(),
        );
    }
    if !state.control.gateway_enabled() {
        return Err("网关当前处于暂停状态，请先恢复网关再修改地址".to_owned());
    }
    if current.host == host && current.port == port {
        return Ok(json!({
            "ok": true,
            "state": state.control.gateway_state(),
            "gatewayEndpoint": current.display_endpoint_url(),
            "gatewayBindHost": current.host,
            "externalEndpoints": crate::external::external_endpoints(&current.host, current.port),
            "managementEndpoint": management_endpoint(state),
            "gatewayAddressSource": current.source.as_str(),
        }));
    }

    // 换端口时先真正绑定新端口，失败时旧监听完全不受影响。
    // 同端口换 host 时新旧绑定地址重叠（如 127.0.0.1 ↔ 0.0.0.0），
    // 旧监听释放前无法预绑定，交给网关任务排空旧监听后再自绑。
    let listener = if port == current.port {
        None
    } else {
        Some(
            TcpListener::bind((host.as_str(), port))
                .await
                .map_err(|error| format!("无法绑定 {host}:{port}：{error}"))?,
        )
    };
    let address = GatewayAddress {
        host: host.clone(),
        port,
        source: GatewayAddressSource::Config,
    };

    let snapshot = state.deps.snapshot().await?;
    let previous = snapshot.config.clone();
    let mut next = previous.clone();
    next.host = host.clone();
    next.port = i64::from(port);
    next.gateway.insert("host".to_owned(), json!(host));
    next.gateway.insert("port".to_owned(), json!(next.port));
    // 展示字段存回环/实际可用地址,绑定地址仍由 host/gateway.host 保存。
    next.router_endpoint = address.display_endpoint_url();
    next.gateway_address_present = true;
    super::config::persist_and_reload(state, &next, "config").await?;

    let receiver = match state
        .control
        .apply_gateway_address(address.clone(), listener)
    {
        Ok(receiver) => receiver,
        Err(error) => {
            let _ = super::config::persist_and_reload(state, &previous, "config").await;
            return Err(format!("应用路由地址失败：{error}"));
        }
    };
    let applied = tokio::time::timeout(Duration::from_secs(20), receiver).await;
    let apply_result = match applied {
        Ok(Ok(result)) => result,
        Ok(Err(error)) => Err(error.to_string()),
        Err(_) => Err("切换超时，请检查网关状态".to_owned()),
    };
    if let Err(error) = apply_result {
        let _ = super::config::persist_and_reload(state, &previous, "config").await;
        return Err(format!("应用路由地址失败：{error}"));
    }
    let _ = crate::write_ready_file(&state.settings, port);
    Ok(json!({
        "ok": true,
        "state": state.control.gateway_state(),
        "gatewayEndpoint": address.display_endpoint_url(),
        "gatewayBindHost": address.host,
        "externalEndpoints": crate::external::external_endpoints(&address.host, address.port),
        "managementEndpoint": management_endpoint(state),
        "gatewayAddressSource": address.source.as_str(),
    }))
}

/// RPC `stopService`:优雅停机整进程(页面「停止服务」)。
///
/// 桌面壳内嵌模式直接拒绝(见模块文档)。
///
/// 回执语义:「**停机请求已受理**」,**不是**「进程已退出」。
/// 真正的退出发生在 [`STOP_DELAY_MS`] 之后,由 [`crate::service_control::ServiceControl`]
/// 的停机信号驱动整进程收尾(管理面 SSE 主动收流 → 两面排空 → 落日志 → 关库)。
pub fn svc_stop_service(state: &AdminState) -> Result<Value, String> {
    let managed: ManagedBy = state.settings.managed_by;
    if !managed.can_stop_from_page() {
        return Err(
            "桌面端请直接关闭应用窗口(后端与应用同进程,随应用退出)".to_string(),
        );
    }
    let control = state.control.clone();
    // 受理即刻可见 → 页面能立刻显示「正在停止」,而不是等进程真的退出。
    control.accept_stop();
    tokio::spawn(async move {
        // 给 HTTP 响应留落地时间,再真正开始停机收尾。
        tokio::time::sleep(Duration::from_millis(STOP_DELAY_MS)).await;
        control.request_stop();
    });
    Ok(json!({
        "ok": true,
        "stopping": true,
        "restartHint": managed.restart_hint(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_service_is_refused_for_embedded_runtime() {
        // 桌面壳内嵌:后端与壳同进程 → 页面不得停后端。
        assert!(!ManagedBy::Embedded.can_stop_from_page());
        assert!(ManagedBy::Process.can_stop_from_page());
    }
}
