//! 界面基础层（方案 §3.4）：主题 token、字体装配、i18n 与图标映射。
//! 这里不认识业务类型（P3 起各域的视图在 `features/`）。

pub mod components;
pub mod feedback;
pub mod fonts;
pub mod format;
pub mod i18n;
pub mod icons;
pub mod layout;
pub mod theme;
pub mod tokens;

/// 剪贴板写入（返回是否成功）。生产实现是系统剪贴板写入 + 回读校验；测试可注入
/// 记录 / 失败替身（修 U1 的可测试性）。
pub type ClipboardFn = Box<dyn FnMut(&str) -> bool>;
