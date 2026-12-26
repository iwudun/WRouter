//! 网关请求来源提取：从 axum `ConnectInfo<SocketAddr>` 判定本地 / 局域网。
//!
//! 生产路径由 `run_gateway_face` 的 `into_make_service_with_connect_info`
//! 注入连接信息；单测直接 `oneshot` 路由时缺失该扩展，按 `Lan` 处理
//! （fail-closed：未证明本机即不视为本地，保护「仅本地」密钥）。

use std::convert::Infallible;
use std::net::SocketAddr;

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;
use wr_domain::request_source::RequestSource;

/// 网关处理器提取器（`FromRequestParts`，不消耗请求体）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GatewayRequestSource(pub RequestSource);

impl<S> FromRequestParts<S> for GatewayRequestSource
where
    S: Send + Sync,
{
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(Self(request_source_from_parts(parts)))
    }
}

fn request_source_from_parts(parts: &Parts) -> RequestSource {
    parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| RequestSource::from_ip(addr.ip()))
        .unwrap_or(RequestSource::Lan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::Request;

    fn parts_with_peer(peer: Option<&str>) -> Parts {
        let mut request = Request::builder().body(()).unwrap();
        if let Some(peer) = peer {
            let addr: SocketAddr = peer.parse().unwrap();
            request.extensions_mut().insert(ConnectInfo(addr));
        }
        request.into_parts().0
    }

    #[test]
    fn loopback_peer_is_local_and_remote_or_missing_is_lan() {
        assert_eq!(
            request_source_from_parts(&parts_with_peer(Some("127.0.0.1:50000"))),
            RequestSource::Local
        );
        assert_eq!(
            request_source_from_parts(&parts_with_peer(Some("[::1]:50000"))),
            RequestSource::Local
        );
        assert_eq!(
            request_source_from_parts(&parts_with_peer(Some("[::ffff:127.0.0.1]:50000"))),
            RequestSource::Local
        );
        assert_eq!(
            request_source_from_parts(&parts_with_peer(Some("192.168.1.20:50000"))),
            RequestSource::Lan
        );
        assert_eq!(
            request_source_from_parts(&parts_with_peer(None)),
            RequestSource::Lan
        );
    }
}
