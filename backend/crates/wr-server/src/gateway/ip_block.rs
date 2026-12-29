//! 全局 IP/CIDR 黑名单中间件（`security.blockedIps`）。
//!
//! 只挂在网关数据面、在读 body 与认证之前执行；对端地址取自
//! `ConnectInfo<SocketAddr>`（不读 X-Forwarded-For）。命中即 403
//! `ip_blocked`，不解析请求体、不写认证审计行（避免被刷库放大）。
//! 保存配置后 `invalidate_snapshot` 让下一次请求重新加载快照，黑名单
//! 立即生效（原子替换 `Arc<ConfigSnapshot>`）。

use std::net::SocketAddr;

use axum::Json;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::json;
use wr_domain::request_source::canonical_ip;

use crate::gateway_dispatch::AppState;

pub async fn blocked_ip_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let Some(peer_ip) = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| canonical_ip(addr.ip()))
    else {
        return next.run(req).await;
    };
    let Some(deps) = state.gateway.as_ref() else {
        return next.run(req).await;
    };
    match deps.snapshot().await {
        Ok(snapshot) if snapshot.is_ip_blocked(peer_ip) => {
            tracing::info!(
                target: "wrouter.gateway",
                peer_ip = %peer_ip,
                "gateway_request_blocked_by_ip"
            );
            (
                StatusCode::FORBIDDEN,
                Json(json!({
                    "error": {
                        "type": "ip_blocked",
                        "message": "Request source IP is blocked."
                    }
                })),
            )
                .into_response()
        }
        _ => next.run(req).await,
    }
}
