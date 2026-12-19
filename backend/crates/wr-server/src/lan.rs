//! 局域网访问辅助:网卡地址枚举与「展示用端点」计算。
//!
//! 网关绑定通配地址(`0.0.0.0` / `::`)时,对客户端可用的地址不是
//! `0.0.0.0` 本身,而是主机各网卡的局域网 IP;展示与接入引导统一走
//! 本模块,避免 `http://0.0.0.0:3460` 这类不可用地址出现在界面上。

use std::net::{IpAddr, Ipv4Addr};

use serde::Serialize;

/// 其他电脑可用的网关端点(对应前端 `GatewayNetworkEndpoint`)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkEndpoint {
    pub address: String,
    pub interface_name: String,
    pub endpoint: String,
}

/// 是否通配监听地址(所有 IPv4/IPv6 网卡)。
pub fn is_wildcard_host(host: &str) -> bool {
    matches!(host.trim().trim_matches(['[', ']']), "0.0.0.0" | "::")
}

/// 是否回环地址(localhost / 127.0.0.0/8 / ::1)。
pub fn is_loopback_host(host: &str) -> bool {
    let trimmed = host.trim().trim_matches(['[', ']']);
    if trimmed.eq_ignore_ascii_case("localhost") {
        return true;
    }
    trimmed
        .parse::<IpAddr>()
        .map(|ip| ip.is_loopback())
        .unwrap_or(false)
}

/// 面向界面展示的主机:通配地址回落到 `127.0.0.1`(本机入口)。
pub fn display_host(host: &str) -> &str {
    let trimmed = host.trim();
    if is_wildcard_host(trimmed) {
        "127.0.0.1"
    } else {
        trimmed
    }
}

/// 面向界面展示的端点 URL(通配地址回落本机回环)。
pub fn display_endpoint(host: &str, port: u16) -> String {
    format_endpoint(display_host(host), port)
}

fn format_endpoint(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("http://[{host}]:{port}")
    } else {
        format!("http://{host}:{port}")
    }
}

/// 枚举本机可供局域网访问的非回环 IPv4 地址(按 IP 排序、去重)。
///
/// 过滤回环、link-local(169.254.0.0/16)与未指定地址;接口名用于界面
/// 区分多网卡(如「以太网」「WLAN」)。
pub fn local_ipv4_addresses() -> Vec<(String, Ipv4Addr)> {
    let Ok(interfaces) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    let mut addresses: Vec<(String, Ipv4Addr)> = Vec::new();
    for interface in interfaces {
        if interface.is_loopback() {
            continue;
        }
        let if_addrs::IfAddr::V4(v4) = interface.addr else {
            continue;
        };
        let ip = v4.ip;
        if ip.is_loopback()
            || ip.is_link_local()
            || ip.is_unspecified()
            || ip == Ipv4Addr::BROADCAST
        {
            continue;
        }
        if addresses.iter().any(|(_, existing)| *existing == ip) {
            continue;
        }
        addresses.push((interface.name, ip));
    }
    addresses.sort_by_key(|(_, ip)| *ip);
    addresses
}

/// 当前网关地址下其他电脑可用的端点列表。
///
/// - 回环监听:空(没有对外暴露);
/// - 通配监听(`0.0.0.0`):枚举本机所有非回环 IPv4 网卡;
/// - 指定非回环地址:返回该地址本身(接口名按枚举结果回填,未知留空)。
pub fn network_endpoints(host: &str, port: u16) -> Vec<NetworkEndpoint> {
    let host = host.trim();
    if is_loopback_host(host) {
        return Vec::new();
    }
    if is_wildcard_host(host) {
        return local_ipv4_addresses()
            .into_iter()
            .map(|(interface_name, ip)| {
                let address = ip.to_string();
                NetworkEndpoint {
                    endpoint: format_endpoint(&address, port),
                    address,
                    interface_name,
                }
            })
            .collect();
    }
    let address = host.trim_matches(['[', ']']).to_owned();
    let interface_name = local_ipv4_addresses()
        .into_iter()
        .find(|(_, ip)| ip.to_string() == address)
        .map(|(name, _)| name)
        .unwrap_or_default();
    vec![NetworkEndpoint {
        endpoint: format_endpoint(host, port),
        address,
        interface_name,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcard_displays_as_loopback() {
        assert_eq!(display_endpoint("0.0.0.0", 3460), "http://127.0.0.1:3460");
        assert_eq!(display_endpoint("::", 3460), "http://127.0.0.1:3460");
        assert_eq!(display_endpoint("127.0.0.1", 3460), "http://127.0.0.1:3460");
        assert_eq!(
            display_endpoint("192.168.1.10", 3460),
            "http://192.168.1.10:3460"
        );
    }

    #[test]
    fn loopback_has_no_network_endpoints() {
        assert!(network_endpoints("127.0.0.1", 3460).is_empty());
        assert!(network_endpoints("localhost", 3460).is_empty());
        assert!(network_endpoints("::1", 3460).is_empty());
    }

    #[test]
    fn specific_lan_host_is_listed_as_endpoint() {
        let endpoints = network_endpoints("192.168.1.10", 3460);
        assert_eq!(endpoints.len(), 1);
        assert_eq!(endpoints[0].address, "192.168.1.10");
        assert_eq!(endpoints[0].endpoint, "http://192.168.1.10:3460");
    }

    #[test]
    fn wildcard_endpoints_never_include_loopback_or_wildcard() {
        for endpoint in network_endpoints("0.0.0.0", 3460) {
            assert_ne!(endpoint.address, "127.0.0.1");
            assert_ne!(endpoint.address, "0.0.0.0");
            assert!(endpoint.endpoint.starts_with("http://"));
            assert!(endpoint.endpoint.ends_with(":3460"));
        }
    }

    #[test]
    fn host_classification() {
        assert!(is_loopback_host("127.0.0.1"));
        assert!(is_loopback_host("localhost"));
        assert!(is_loopback_host("::1"));
        assert!(!is_loopback_host("0.0.0.0"));
        assert!(is_wildcard_host("0.0.0.0"));
        assert!(is_wildcard_host("::"));
        assert!(!is_wildcard_host("192.168.1.10"));
    }
}
