//! 管理面 DTO（方案 §3.5 / §6.1）：按后端实际产出的形状建模（camelCase），
//! 每个结构用 `#[serde(flatten)]` 保留未建模字段，保证无损往返。

pub mod config;
pub mod logs;
pub mod providers;
pub mod status;
pub mod usage;

pub use config::*;
pub use logs::*;
pub use providers::*;
pub use status::*;
pub use usage::*;

use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// 显式 `null` → `Some(Value::Null)`，缺键（由 `#[serde(default)]` 处理）→ `None`。
/// 用于需要区分「键缺失」与「显式 null」的字段（如 `api_key: null` 清除标记）。
pub fn deserialize_explicit_null<'de, D>(deserializer: D) -> Result<Option<Value>, D::Error>
where
    D: Deserializer<'de>,
{
    Option::<Value>::deserialize(deserializer).map(|value| Some(value.unwrap_or(Value::Null)))
}

/// `Option<Option<T>>` 语义：外层 `None` = 键缺失（由 `default` 给出），
/// `Some(None)` = 显式 `null`，`Some(Some(v))` = 有值。
pub fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}
