//! 网关调用方信息提取：从 axum `ConnectInfo<SocketAddr>` 取得对端 IP，
//! 判定本地 / 外部来源（不再丢弃原始 IP，供日志落库与 IP 白名单使用）。
//!
//! 生产路径由 `run_gateway_face` 的 `into_make_service_with_connect_info`
//! 注入连接信息；单测直接 `oneshot` 路由时缺失该扩展，按 `External` 处理
//! （fail-closed：未证明本机即不视为本地，保护「仅本地」密钥），`peer_ip`
//! 为 `None`。

use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;
use wr_domain::request_source::{RequestSource, canonical_ip};

/// 网关调用方：来源分类 + 原始对端 IP（IPv4-mapped IPv6 已规范化）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GatewayCaller {
    pub source: RequestSource,
    pub peer_ip: Option<IpAddr>,
}

impl GatewayCaller {
    /// 从请求扩展提取（缺失连接信息时按 External + None）。
    pub fn from_parts(parts: &Parts) -> Self {
        caller_from_parts(parts)
    }
}

impl<S> FromRequestParts<S> for GatewayCaller
where
    S: Send + Sync,
{
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(caller_from_parts(parts))
    }
}

fn caller_from_parts(parts: &Parts) -> GatewayCaller {
    match parts.extensions.get::<ConnectInfo<SocketAddr>>() {
        Some(ConnectInfo(addr)) => {
            let ip = canonical_ip(addr.ip());
            GatewayCaller {
                source: RequestSource::from_ip(ip),
                peer_ip: Some(ip),
            }
        }
        None => GatewayCaller {
            source: RequestSource::External,
            peer_ip: None,
        },
    }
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
    fn loopback_peer_is_local_and_remote_or_missing_is_external() {
        let local = caller_from_parts(&parts_with_peer(Some("127.0.0.1:50000")));
        assert_eq!(local.source, RequestSource::Local);
        assert_eq!(local.peer_ip, Some("127.0.0.1".parse().unwrap()));

        let v6 = caller_from_parts(&parts_with_peer(Some("[::1]:50000")));
        assert_eq!(v6.source, RequestSource::Local);
        assert_eq!(v6.peer_ip, Some("::1".parse().unwrap()));

        let mapped = caller_from_parts(&parts_with_peer(Some("[::ffff:127.0.0.1]:50000")));
        assert_eq!(mapped.source, RequestSource::Local);
        assert_eq!(mapped.peer_ip, Some("127.0.0.1".parse().unwrap()));

        let remote = caller_from_parts(&parts_with_peer(Some("192.168.1.20:50000")));
        assert_eq!(remote.source, RequestSource::External);
        assert_eq!(remote.peer_ip, Some("192.168.1.20".parse().unwrap()));

        let missing = caller_from_parts(&parts_with_peer(None));
        assert_eq!(missing.source, RequestSource::External);
        assert_eq!(missing.peer_ip, None);
    }
}
