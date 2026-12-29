//! 基础视控件封装（方案 §7.1）：只用 CPUI 内建加主题 token，不另造样式体系。
//!
//! - [`surface`]：Card / 浅色描边行 / 虚线空态框等容器样式；
//! - [`enabled_toggle`]：启用 / 已禁用双按钮开关；
//! - [`field`]：字段标签旁的问号提示（`hover_card`）；
//! - [`refresh_button`]：刷新按钮（最短旋转 + 绿色对勾反馈）；
//! - [`gallery`]：全部基础控件的预览页（人工对照用）。

pub mod dialog;
pub mod enabled_toggle;
pub mod field;
pub mod gallery;
pub mod headers_editor;
pub mod password_field;
pub mod refresh_button;
pub mod select;
pub mod surface;
