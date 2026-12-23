//! 网关域公共内核（方案 §8.1 / §8.3）：运行控制状态、纯函数与全屏停机 / 失联态。

pub mod control;
pub mod lan;
pub mod screens;

pub use control::{
    GatewayControl, address_source_label, config_host_port, effective_bound_host, firewall_command,
    gateway_state_label, lan_enabled, parse_port, platform_is_windows, valid_host,
};
pub use lan::{
    missing_lan_preference, preferred_lan_endpoint, recommended_lan_endpoint, selected_lan_endpoint,
};
pub use screens::{UnreachableOutcome, draining_screen, unreachable_screen};
