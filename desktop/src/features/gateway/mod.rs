//! 网关域公共内核（方案 §8.1 / §8.3）：运行控制状态、纯函数与全屏停机 / 失联态。

pub mod control;
pub mod external;
pub mod screens;

pub use control::{
    GatewayControl, address_source_label, config_host_port, effective_bound_host, external_enabled,
    firewall_command, gateway_state_label, parse_port, platform_is_windows, valid_host,
};
pub use external::{
    missing_external_preference, preferred_external_endpoint, recommended_external_endpoint,
    selected_external_endpoint,
};
pub use screens::{UnreachableOutcome, draining_screen, unreachable_screen};
