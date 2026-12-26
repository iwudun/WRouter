//! 请求来源分类（本地 / 局域网）。
//!
//! 口径：以 TCP 连接对端地址是否回环判定 —— 回环（`127.0.0.0/8`、`::1`，
//! 含 IPv4-mapped IPv6 规范化）为本地，其余（含缺失对端信息）为局域网。
//! 不读取 Host / X-Forwarded-For 等客户端可控头。

use std::net::IpAddr;

/// 网关请求来源（日志 payload `request_source` 与密钥配置 `allowedSource` 共用词表）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestSource {
    Local,
    Lan,
}

impl RequestSource {
    pub const ALL: [RequestSource; 2] = [RequestSource::Local, RequestSource::Lan];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Lan => "lan",
        }
    }

    /// 归一化解析：trim + 忽略大小写；仅认 `local` / `lan`，其余返回 `None`。
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "local" => Some(Self::Local),
            "lan" => Some(Self::Lan),
            _ => None,
        }
    }

    /// 由连接对端 IP 判定来源（IPv4-mapped IPv6 先规范化为 IPv4）。
    pub fn from_ip(ip: IpAddr) -> Self {
        let canonical = match ip {
            IpAddr::V6(v6) => v6
                .to_ipv4_mapped()
                .map(IpAddr::V4)
                .unwrap_or(IpAddr::V6(v6)),
            other => other,
        };
        if canonical.is_loopback() {
            Self::Local
        } else {
            Self::Lan
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    #[test]
    fn parse_is_trimmed_and_case_insensitive() {
        assert_eq!(RequestSource::parse("local"), Some(RequestSource::Local));
        assert_eq!(RequestSource::parse(" LAN "), Some(RequestSource::Lan));
        assert_eq!(RequestSource::parse(""), None);
        assert_eq!(RequestSource::parse("all"), None);
        assert_eq!(RequestSource::parse("external"), None);
        assert_eq!(RequestSource::Local.as_str(), "local");
        assert_eq!(RequestSource::Lan.as_str(), "lan");
    }

    #[test]
    fn loopback_peers_are_local_and_others_are_lan() {
        let local = [
            IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)),
            IpAddr::V4(Ipv4Addr::new(127, 255, 1, 2)),
            IpAddr::V6(Ipv6Addr::LOCALHOST),
            IpAddr::V6(Ipv6Addr::new(0, 0, 0, 0, 0, 0xffff, 0x7f00, 0x0001)),
        ];
        for ip in local {
            assert_eq!(RequestSource::from_ip(ip), RequestSource::Local, "{ip}");
        }
        let lan = [
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20)),
            IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2)),
            IpAddr::V6(Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1)),
            IpAddr::V6(Ipv6Addr::new(0, 0, 0, 0, 0, 0xffff, 0xc0a8, 0x0114)),
        ];
        for ip in lan {
            assert_eq!(RequestSource::from_ip(ip), RequestSource::Lan, "{ip}");
        }
    }
}
