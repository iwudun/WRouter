//! IP / CIDR 匹配（密钥 IP 白名单与全局 IP 黑名单共用）。
//!
//! 口径：只接受单个 IP（`10.118.0.5`、`::1`）或 CIDR（`10.118.0.0/16`）；
//! IPv4-mapped IPv6 先规范化为 IPv4（与请求来源判定同口径）。非法输入
//! 一律返回 `None`，由调用方按各自的安全语义处理（白名单 fail-closed）。

use std::net::IpAddr;

use crate::request_source::canonical_ip;

/// 已解析的单个 IP / CIDR 规则。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IpCidr {
    network: IpAddr,
    prefix: u8,
}

impl IpCidr {
    /// 解析 IP 或 CIDR；非法输入返回 `None`。
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        let (address_text, prefix_text) = match text.split_once('/') {
            Some((address, prefix)) => (address.trim(), Some(prefix.trim())),
            None => (text, None),
        };
        let network = canonical_ip(address_text.parse::<IpAddr>().ok()?);
        let max_prefix: u8 = if network.is_ipv4() { 32 } else { 128 };
        let prefix = match prefix_text {
            Some(raw) => {
                if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
                    return None;
                }
                let parsed: u16 = raw.parse().ok()?;
                if parsed > u16::from(max_prefix) {
                    return None;
                }
                parsed as u8
            }
            None => max_prefix,
        };
        Some(Self { network, prefix })
    }

    /// 判断地址是否落在该规则内（IPv4-mapped IPv6 先规范化）。
    pub fn matches(&self, ip: IpAddr) -> bool {
        match (self.network, canonical_ip(ip)) {
            (IpAddr::V4(network), IpAddr::V4(address)) => {
                let mask = ipv4_mask(self.prefix);
                (u32::from(network) & mask) == (u32::from(address) & mask)
            }
            (IpAddr::V6(network), IpAddr::V6(address)) => {
                let mask = ipv6_mask(self.prefix);
                (u128::from(network) & mask) == (u128::from(address) & mask)
            }
            _ => false,
        }
    }
}

/// 规则列表中是否存在匹配项。
pub fn matches_any(rules: &[IpCidr], ip: IpAddr) -> bool {
    rules.iter().any(|rule| rule.matches(ip))
}

/// 解析规则列表并丢弃空项/非法项（调用方需自行记录是否保留了原列表）。
pub fn parse_rules<S: AsRef<str>>(values: &[S]) -> Vec<IpCidr> {
    values
        .iter()
        .filter_map(|value| IpCidr::parse(value.as_ref()))
        .collect()
}

fn ipv4_mask(prefix: u8) -> u32 {
    if prefix == 0 {
        0
    } else if prefix >= 32 {
        u32::MAX
    } else {
        u32::MAX << (32 - u32::from(prefix))
    }
}

fn ipv6_mask(prefix: u8) -> u128 {
    if prefix == 0 {
        0
    } else if prefix >= 128 {
        u128::MAX
    } else {
        u128::MAX << (128 - u32::from(prefix))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn parses_single_ip_and_cidr() {
        let single = IpCidr::parse(" 10.118.0.5 ").unwrap();
        assert!(single.matches(ip("10.118.0.5")));
        assert!(!single.matches(ip("10.118.0.6")));

        let cidr = IpCidr::parse("10.118.0.0/16").unwrap();
        assert!(cidr.matches(ip("10.118.0.1")));
        assert!(cidr.matches(ip("10.118.255.254")));
        assert!(!cidr.matches(ip("10.119.0.1")));

        let v6 = IpCidr::parse("2001:db8::/32").unwrap();
        assert!(v6.matches(ip("2001:db8:ffff::1")));
        assert!(!v6.matches(ip("2001:db9::1")));
    }

    #[test]
    fn ipv4_mapped_peers_match_ipv4_rules() {
        let rule = IpCidr::parse("10.118.0.0/16").unwrap();
        let mapped: IpAddr = "::ffff:10.118.3.4".parse().unwrap();
        assert!(rule.matches(mapped));

        let mapped_rule = IpCidr::parse("::ffff:10.118.3.4").unwrap();
        assert!(mapped_rule.matches(ip("10.118.3.4")));
        assert!(!mapped_rule.matches(ip("10.118.3.5")));
    }

    #[test]
    fn zero_prefix_matches_whole_family_only() {
        let v4 = IpCidr::parse("0.0.0.0/0").unwrap();
        assert!(v4.matches(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8))));
        assert!(!v4.matches(IpAddr::V6(Ipv6Addr::LOCALHOST)));

        let v6 = IpCidr::parse("::/0").unwrap();
        assert!(v6.matches(ip("2001:db8::1")));
        assert!(!v6.matches(ip("127.0.0.1")));
    }

    #[test]
    fn rejects_invalid_inputs() {
        for bad in [
            "",
            " ",
            "example.com",
            "10.0.0.1/",
            "10.0.0.1/33",
            "10.0.0.1/-1",
            "10.0.0.1/+8",
            "10.0.0.1/abc",
            "10.0.0.1/24/1",
            "2001:db8::/129",
            "[::1]",
        ] {
            assert!(IpCidr::parse(bad).is_none(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn matches_any_checks_rules_in_order() {
        let rules = parse_rules(&["192.168.1.0/24", "10.0.0.0/8"]);
        assert!(matches_any(&rules, ip("10.20.30.40")));
        assert!(!matches_any(&rules, ip("172.16.0.1")));
        assert!(!matches_any(&[], ip("127.0.0.1")));
    }
}
