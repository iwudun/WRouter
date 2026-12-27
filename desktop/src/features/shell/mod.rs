//! 应用壳（方案 §7.1）：路由、自绘标题栏、侧栏、全局横幅与占位页。

pub mod banners;
pub mod manage_panel;
pub mod model_management;
pub mod route;
pub mod sidebar;
pub mod state;
pub mod title_bar;
pub mod view;

pub use route::{NavId, Route, SettingsPage};
pub use state::{ModelManagementTab, UiState};
pub use view::{ShellActions, view};
