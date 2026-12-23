//! 局域网地址选择（快速开始页只展示选中的地址；设置页可选自动或指定地址）。

use wr_viewmodel::dto::GatewayNetworkEndpoint;

/// 后端标记的推荐地址；旧回包没有标记时回落列表首项。
pub fn recommended_lan_endpoint(
    endpoints: &[GatewayNetworkEndpoint],
) -> Option<&GatewayNetworkEndpoint> {
    endpoints
        .iter()
        .find(|endpoint| endpoint.recommended)
        .or_else(|| endpoints.first())
}

/// 偏好命中的当前可用地址（仅地址或端点 URL 精确匹配）。
pub fn preferred_lan_endpoint<'a>(
    endpoints: &'a [GatewayNetworkEndpoint],
    preferred: Option<&str>,
) -> Option<&'a GatewayNetworkEndpoint> {
    let preferred = preferred.map(str::trim).filter(|value| !value.is_empty())?;
    endpoints
        .iter()
        .find(|endpoint| endpoint.address == preferred || endpoint.endpoint == preferred)
}

/// 实际用于展示的地址：用户选择命中则用之，否则回退到推荐地址。
pub fn selected_lan_endpoint<'a>(
    endpoints: &'a [GatewayNetworkEndpoint],
    preferred: Option<&str>,
) -> Option<&'a GatewayNetworkEndpoint> {
    preferred_lan_endpoint(endpoints, preferred).or_else(|| recommended_lan_endpoint(endpoints))
}

/// 已保存的偏好当前不可用时的原值（用于设置页提示）。
pub fn missing_lan_preference<'a>(
    endpoints: &[GatewayNetworkEndpoint],
    preferred: Option<&'a str>,
) -> Option<&'a str> {
    let preferred = preferred.map(str::trim).filter(|value| !value.is_empty())?;
    preferred_lan_endpoint(endpoints, Some(preferred))
        .is_none()
        .then_some(preferred)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint(
        address: &str,
        interface: &str,
        recommended: bool,
        virtual_adapter: bool,
    ) -> GatewayNetworkEndpoint {
        GatewayNetworkEndpoint {
            address: address.to_owned(),
            interface_name: interface.to_owned(),
            endpoint: format!("http://{address}:3460"),
            recommended,
            virtual_adapter,
            ..Default::default()
        }
    }

    #[test]
    fn recommended_and_selected_fall_back_in_order() {
        let endpoints = vec![
            endpoint("192.168.1.4", "以太网 2", true, false),
            endpoint("172.22.64.1", "vEthernet (Default Switch)", false, true),
        ];
        assert_eq!(
            recommended_lan_endpoint(&endpoints).map(|e| e.address.as_str()),
            Some("192.168.1.4")
        );
        assert_eq!(
            selected_lan_endpoint(&endpoints, None).map(|e| e.address.as_str()),
            Some("192.168.1.4")
        );
        assert_eq!(
            selected_lan_endpoint(&endpoints, Some("172.22.64.1")).map(|e| e.address.as_str()),
            Some("172.22.64.1")
        );
        // 失效偏好回退推荐地址，并保留原值供设置页提示。
        assert_eq!(
            selected_lan_endpoint(&endpoints, Some("10.0.0.9")).map(|e| e.address.as_str()),
            Some("192.168.1.4")
        );
        assert_eq!(
            missing_lan_preference(&endpoints, Some("10.0.0.9")),
            Some("10.0.0.9")
        );
        assert_eq!(
            missing_lan_preference(&endpoints, Some("192.168.1.4")),
            None
        );
        assert_eq!(missing_lan_preference(&endpoints, Some("  ")), None);
    }

    #[test]
    fn legacy_endpoints_without_recommended_flag_use_first_entry() {
        let endpoints = vec![
            endpoint("192.168.1.4", "以太网 2", false, false),
            endpoint("192.168.1.5", "WLAN", false, false),
        ];
        assert_eq!(
            recommended_lan_endpoint(&endpoints).map(|e| e.address.as_str()),
            Some("192.168.1.4")
        );
        assert!(selected_lan_endpoint(&[], None).is_none());
    }

    #[test]
    fn preference_can_match_full_endpoint_url_for_forward_compatibility() {
        let endpoints = vec![endpoint("192.168.1.4", "以太网 2", true, false)];
        assert_eq!(
            preferred_lan_endpoint(&endpoints, Some("http://192.168.1.4:3460"))
                .map(|e| e.address.as_str()),
            Some("192.168.1.4")
        );
    }
}
