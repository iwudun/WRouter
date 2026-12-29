//! 请求来源分类（本地 / 外部）。
//!
//! 口径：以 TCP 连接对端地址是否回环判定 —— 回环（`127.0.0.0/8`、`::1`，
//! 含 IPv4-mapped IPv6 规范化）为本地，其余（含缺失对端信息）为外部。
//! 不读取 Host / X-Forwarded-For 等客户端可控头。

use std::net::IpAddr;

/// 网关请求来源（日志 payload `request_source` 与密钥配置 `allowedSource` 共用词表）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestSource {
    Local,
    External,
}

impl RequestSource {
    pub const ALL: [RequestSource; 2] = [RequestSource::Local, RequestSource::External];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::External => "external",
        }
    }

    /// 归一化解析：trim + 忽略大小写；仅认 `local` / `external`，其余返回 `None`。
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "local" => Some(Self::Local),
            "external" => Some(Self::External),
            _ => None,
        }
    }

    /// 由连接对端 IP 判定来源（IPv4-mapped IPv6 先规范化为 IPv4）。
    pub fn from_ip(ip: IpAddr) -> Self {
        let canonical = canonical_ip(ip);
        if canonical.is_loopback() {
            Self::Local
        } else {
            Self::External
        }
    }
}

/// IPv4-mapped IPv6（`::ffff:a.b.c.d`）规范化为 IPv4，其余原样返回。
pub fn canonical_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6
            .to_ipv4_mapped()
            .map(IpAddr::V4)
            .unwrap_or(IpAddr::V6(v6)),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    #[test]
    fn parse_is_trimmed_and_case_insensitive() {
        assert_eq!(RequestSource::parse("local"), Some(RequestSource::Local));
        assert_eq!(
            RequestSource::parse(" EXTERNAL "),
            Some(RequestSource::External)
        );
        assert_eq!(RequestSource::parse(""), None);
        assert_eq!(RequestSource::parse("all"), None);
        assert_eq!(RequestSource::parse("lan"), None);
        assert_eq!(RequestSource::Local.as_str(), "local");
        assert_eq!(RequestSource::External.as_str(), "external");
    }

    #[test]
    fn loopback_peers_are_local_and_others_are_external() {
        let local = [
            IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)),
            IpAddr::V4(Ipv4Addr::new(127, 255, 1, 2)),
            IpAddr::V6(Ipv6Addr::LOCALHOST),
            IpAddr::V6(Ipv6Addr::new(0, 0, 0, 0, 0, 0xffff, 0x7f00, 0x0001)),
        ];
        for ip in local {
            assert_eq!(RequestSource::from_ip(ip), RequestSource::Local, "{ip}");
        }
        let external = [
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20)),
            IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2)),
            IpAddr::V6(Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1)),
            IpAddr::V6(Ipv6Addr::new(0, 0, 0, 0, 0, 0xffff, 0xc0a8, 0x0114)),
        ];
        for ip in external {
            assert_eq!(RequestSource::from_ip(ip), RequestSource::External, "{ip}");
        }
    }

    #[test]
    fn canonical_ip_folds_ipv4_mapped_only() {
        let mapped: IpAddr = "::ffff:192.168.1.20".parse().unwrap();
        assert_eq!(
            canonical_ip(mapped),
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20))
        );
        let v6: IpAddr = "fe80::1".parse().unwrap();
        assert_eq!(canonical_ip(v6), v6);
    }
}
