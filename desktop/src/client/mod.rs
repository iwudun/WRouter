//! 管理面客户端（方案 §3.4）：同步 HTTP RPC + SSE 事件流。
//!
//! - [`management`]：23 个方法的 trait、HTTP 实现与参数/结果形状；
//! - [`events`]：SSE 帧解析、事件→失效域表、重连状态机与连接循环；
//! - [`error`]：超时、信封解析、被拒原因的错误模型。

pub mod error;
pub mod events;
pub mod management;
