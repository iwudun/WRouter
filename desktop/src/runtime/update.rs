//! 应用更新检查工作线程（A 档：查询 GitHub 最新 Release 并比较版本，不下载安装）。
//!
//! 网络请求跑在独立线程（不在 RPC 工作池里占位、不阻塞界面），结果经 [`Post`]
//! 以 [`Update::UpdateCheckDone`] 送回主线程；任何失败都收敛为一条错误结果，
//! 不让界面停在「检查中」。

use std::time::Duration;

use wr_viewmodel::update_check::{
    LATEST_RELEASE_API_URL, REQUEST_USER_AGENT, UpdateVerdict, evaluate_release,
    parse_latest_release,
};

use crate::runtime::channel::{Post, Update};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// 发起一次更新检查；`proxy_url` 来自全局默认代理（`None` = 显式直连）。
pub fn spawn(seq: u64, post: Post, proxy_url: Option<String>, current_version: String) {
    let fallback = post.clone();
    let spawned = std::thread::Builder::new()
        .name("wrouter-update-check".to_owned())
        .spawn(move || {
            let result = check_latest_release(proxy_url.as_deref(), &current_version);
            post.send(Update::UpdateCheckDone { seq, result });
        });
    if let Err(error) = spawned {
        fallback.send(Update::UpdateCheckDone {
            seq,
            result: Err(format!("无法启动更新检查线程: {error}")),
        });
    }
}

/// 同步查询并比较版本（供工作线程调用）。
fn check_latest_release(
    proxy_url: Option<&str>,
    current_version: &str,
) -> Result<UpdateVerdict, String> {
    let mut builder = reqwest::blocking::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .user_agent(REQUEST_USER_AGENT);
    builder = match proxy_url {
        Some(url) => match reqwest::Proxy::all(url) {
            Ok(proxy) => builder.proxy(proxy),
            Err(_) => builder.no_proxy(),
        },
        None => builder.no_proxy(),
    };
    let client = builder
        .build()
        .map_err(|error| format!("初始化网络客户端失败: {error}"))?;
    let response = client
        .get(LATEST_RELEASE_API_URL)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .map_err(describe_transport_error)?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("GitHub API 返回 HTTP {}", status.as_u16()));
    }
    let body = response
        .text()
        .map_err(|error| format!("读取响应失败: {error}"))?;
    let release = parse_latest_release(&body)?;
    evaluate_release(current_version, &release)
}

fn describe_transport_error(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "请求超时".to_owned()
    } else if error.is_connect() {
        format!("连接失败: {error}")
    } else {
        format!("请求失败: {error}")
    }
}
