//! 外部访问辅助:网卡地址枚举与「展示用端点」计算。
//!
//! 网关绑定通配地址(`0.0.0.0` / `::`)时,对客户端可用的地址不是
//! `0.0.0.0` 本身,而是主机各网卡的外部 IP;展示与接入引导统一走
//! 本模块,避免 `http://0.0.0.0:3460` 这类不可用地址出现在界面上。

use std::net::{IpAddr, Ipv4Addr, UdpSocket};

use serde::Serialize;

/// 其他电脑可用的网关端点(对应前端 `GatewayExternalEndpoint`)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalEndpoint {
    pub address: String,
    pub interface_name: String,
    pub endpoint: String,
    /// 默认推荐地址(默认路由所在物理网卡优先)。
    pub recommended: bool,
    /// 虚拟网卡(Hyper-V / WSL / VMware / VirtualBox / Docker 等)。
    pub virtual_adapter: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LocalIpv4Interface {
    name: String,
    ip: Ipv4Addr,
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

/// 枚举本机可供外部访问的非回环 IPv4 地址(按 IP 排序、去重)。
///
/// 过滤回环、link-local(169.254.0.0/16)与未指定地址;接口名用于界面
/// 区分多网卡(如「以太网」「WLAN」)。
fn local_ipv4_interfaces() -> Vec<LocalIpv4Interface> {
    let Ok(interfaces) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    let mut addresses: Vec<LocalIpv4Interface> = Vec::new();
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
        if addresses.iter().any(|existing| existing.ip == ip) {
            continue;
        }
        addresses.push(LocalIpv4Interface {
            name: interface.name,
            ip,
        });
    }
    addresses.sort_by_key(|interface| interface.ip);
    addresses
}

/// 接口名是否典型的虚拟 / 隧道网卡(大小写不敏感的子串与环境名前缀)。
fn is_virtual_adapter_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    const MARKERS: [&str; 12] = [
        "vethernet",
        "hyper-v",
        "wsl",
        "vmware",
        "vmnet",
        "virtualbox",
        "vbox",
        "parallels",
        "docker",
        "podman",
        "veth",
        "virbr",
    ];
    lower.starts_with("br-") || MARKERS.iter().any(|marker| lower.contains(marker))
}

/// 操作系统默认路由选用的 IPv4 源地址(仅路由查找,不发送数据包)。
fn default_route_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(8, 8, 8, 8), 80)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

fn wildcard_endpoints(
    port: u16,
    interfaces: &[LocalIpv4Interface],
    default_route: Option<Ipv4Addr>,
) -> Vec<ExternalEndpoint> {
    let mut entries: Vec<(LocalIpv4Interface, ExternalEndpoint)> = interfaces
        .iter()
        .map(|interface| {
            let address = interface.ip.to_string();
            (
                interface.clone(),
                ExternalEndpoint {
                    endpoint: format_endpoint(&address, port),
                    address,
                    interface_name: interface.name.clone(),
                    recommended: false,
                    virtual_adapter: is_virtual_adapter_name(&interface.name),
                },
            )
        })
        .collect();
    let recommended_index = default_route
        .and_then(|ip| {
            entries
                .iter()
                .position(|(interface, endpoint)| !endpoint.virtual_adapter && interface.ip == ip)
        })
        .or_else(|| {
            entries
                .iter()
                .position(|(_, endpoint)| !endpoint.virtual_adapter)
        })
        .or_else(|| {
            default_route
                .and_then(|ip| entries.iter().position(|(interface, _)| interface.ip == ip))
        })
        .or_else(|| (!entries.is_empty()).then_some(0));
    if let Some(index) = recommended_index {
        entries[index].1.recommended = true;
    }
    entries.sort_by(|(left_interface, left), (right_interface, right)| {
        right
            .recommended
            .cmp(&left.recommended)
            .then_with(|| left.virtual_adapter.cmp(&right.virtual_adapter))
            .then_with(|| left_interface.ip.cmp(&right_interface.ip))
    });
    entries.into_iter().map(|(_, endpoint)| endpoint).collect()
}

/// 当前网关地址下其他电脑可用的端点列表。
///
/// - 回环监听:空(没有对外暴露);
/// - 通配监听(`0.0.0.0`):枚举本机所有非回环 IPv4 网卡,推荐地址排首位;
/// - 指定非回环地址:返回该地址本身(接口名按枚举结果回填,未知留空)。
pub fn external_endpoints(host: &str, port: u16) -> Vec<ExternalEndpoint> {
    let host = host.trim();
    if is_loopback_host(host) {
        return Vec::new();
    }
    let interfaces = local_ipv4_interfaces();
    if is_wildcard_host(host) {
        return wildcard_endpoints(port, &interfaces, default_route_ipv4());
    }
    let address = host.trim_matches(['[', ']']).to_owned();
    let interface = interfaces
        .iter()
        .find(|interface| interface.ip.to_string() == address);
    let interface_name = interface
        .map(|interface| interface.name.clone())
        .unwrap_or_default();
    let virtual_adapter = is_virtual_adapter_name(&interface_name);
    vec![ExternalEndpoint {
        endpoint: format_endpoint(host, port),
        address,
        interface_name,
        recommended: true,
        virtual_adapter,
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
    fn loopback_has_no_external_endpoints() {
        assert!(external_endpoints("127.0.0.1", 3460).is_empty());
        assert!(external_endpoints("localhost", 3460).is_empty());
        assert!(external_endpoints("::1", 3460).is_empty());
    }

    #[test]
    fn specific_external_host_is_listed_as_endpoint() {
        let endpoints = external_endpoints("192.168.1.10", 3460);
        assert_eq!(endpoints.len(), 1);
        assert_eq!(endpoints[0].address, "192.168.1.10");
        assert_eq!(endpoints[0].endpoint, "http://192.168.1.10:3460");
        assert!(endpoints[0].recommended);
    }

    #[test]
    fn wildcard_recommends_default_route_physical_adapter_and_marks_virtual_adapters() {
        let interfaces = vec![
            LocalIpv4Interface {
                name: "vEthernet (Default Switch)".to_owned(),
                ip: Ipv4Addr::new(172, 22, 64, 1),
            },
            LocalIpv4Interface {
                name: "vEthernet (WSL (Hyper-V firewall))".to_owned(),
                ip: Ipv4Addr::new(172, 25, 176, 1),
            },
            LocalIpv4Interface {
                name: "VMware Network Adapter VMnet1".to_owned(),
                ip: Ipv4Addr::new(192, 168, 162, 1),
            },
            LocalIpv4Interface {
                name: "VMware Network Adapter VMnet8".to_owned(),
                ip: Ipv4Addr::new(192, 168, 150, 1),
            },
            LocalIpv4Interface {
                name: "以太网 2".to_owned(),
                ip: Ipv4Addr::new(192, 168, 1, 4),
            },
        ];
        let endpoints = wildcard_endpoints(3460, &interfaces, Some(Ipv4Addr::new(192, 168, 1, 4)));
        assert_eq!(endpoints.len(), 5);
        assert_eq!(endpoints[0].address, "192.168.1.4");
        assert_eq!(endpoints[0].endpoint, "http://192.168.1.4:3460");
        assert!(endpoints[0].recommended);
        assert!(!endpoints[0].virtual_adapter);
        assert_eq!(
            endpoints.iter().filter(|e| e.recommended).count(),
            1,
            "只标记一个推荐地址"
        );
        assert!(
            endpoints[1..]
                .iter()
                .all(|endpoint| !endpoint.recommended && endpoint.virtual_adapter),
            "其余虚拟网卡排在后面并带标记: {endpoints:?}"
        );
    }

    #[test]
    fn wildcard_falls_back_to_first_physical_adapter_without_default_route() {
        let interfaces = vec![
            LocalIpv4Interface {
                name: "vEthernet (Default Switch)".to_owned(),
                ip: Ipv4Addr::new(172, 22, 64, 1),
            },
            LocalIpv4Interface {
                name: "以太网".to_owned(),
                ip: Ipv4Addr::new(192, 168, 1, 4),
            },
        ];
        let endpoints = wildcard_endpoints(3460, &interfaces, None);
        assert_eq!(endpoints[0].address, "192.168.1.4");
        assert!(endpoints[0].recommended);
        assert!(!endpoints[0].virtual_adapter);
        assert!(endpoints[1].virtual_adapter);
        assert!(!endpoints[1].recommended);
    }

    #[test]
    fn virtual_adapter_names_are_classified_without_hiding_primary_adapters() {
        for name in [
            "vEthernet (Default Switch)",
            "vEthernet (WSL (Hyper-V firewall))",
            "VMware Network Adapter VMnet8",
            "VirtualBox Host-Only Network",
            "docker0",
            "br-1a2b3c",
            "veth1234",
            "virbr0",
        ] {
            assert!(is_virtual_adapter_name(name), "{name} 应判为虚拟网卡");
        }
        for name in ["以太网 2", "Ethernet", "WLAN", "Wi-Fi", "eth0", "enp3s0"] {
            assert!(!is_virtual_adapter_name(name), "{name} 不应判为虚拟网卡");
        }
    }

    #[test]
    fn wildcard_endpoints_never_include_loopback_or_wildcard() {
        for endpoint in external_endpoints("0.0.0.0", 3460) {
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
