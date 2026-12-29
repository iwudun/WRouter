//! 应用更新检查的纯逻辑：解析 GitHub Release 响应、比较版本号、校验发布页链接。
//!
//! 网络请求由桌面壳完成（`desktop/src/runtime/update.rs`）；本模块不做 I/O，
//! 只把响应体变成可判定的更新结论。

use serde_json::Value;

/// 发布仓库（GitHub Releases 是唯一更新通道）。
pub const REPOSITORY: &str = "iwudun/WRouter";
/// 查询最新发布的 GitHub REST 端点（未认证调用，限额 60 次/小时/IP）。
pub const LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/iwudun/WRouter/releases/latest";
/// Release 页面前缀：只接受该前缀下的 `html_url`，防止响应体把外链带偏。
pub const RELEASE_PAGE_PREFIX: &str = "https://github.com/iwudun/WRouter/releases/";
/// GitHub API 要求的非空 User-Agent。
pub const REQUEST_USER_AGENT: &str = "WRouter-Desktop";

/// 一次发布的最小信息（来自 `/releases/latest` 响应）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseSummary {
    /// 归一后的展示标签（始终以 `v` 开头，如 `v0.3.5`）。
    pub tag: String,
    /// 语义化版本三元组（预发布 / 构建后缀不参与比较）。
    pub version: (u64, u64, u64),
    /// 发布页地址（已校验属于本仓库）。
    pub html_url: String,
}

/// 与当前版本比较后的结论。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateVerdict {
    /// 当前已是最新（或比最新发布更新）。
    UpToDate { latest: String },
    /// 存在更新的发布版本（`url` 为发布页）。
    Available { latest: String, url: String },
}

/// 解析版本号核心三元组：容忍前缀 `v`/`V` 与 `-预发布`/`+构建` 后缀。
pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let trimmed = text.trim();
    let trimmed = trimmed
        .strip_prefix(|ch: char| ch == 'v' || ch == 'V')
        .unwrap_or(trimmed);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// 标签归一：始终以 `v` 开头（`0.3.5` / `v0.3.5` → `v0.3.5`）。
fn normalize_tag(raw: &str) -> String {
    let trimmed = raw.trim();
    match trimmed.strip_prefix(|ch: char| ch == 'v' || ch == 'V') {
        Some(rest) => format!("v{rest}"),
        None => format!("v{trimmed}"),
    }
}

/// 只信任本仓库 Releases 下的链接（且不能夹带空白）。
fn is_release_page_url(url: &str) -> bool {
    !url.chars().any(char::is_whitespace)
        && url
            .to_ascii_lowercase()
            .starts_with(&RELEASE_PAGE_PREFIX.to_ascii_lowercase())
}

/// 解析 `/releases/latest` 响应体；草稿、预发布与来源不明的链接一律拒绝。
pub fn parse_latest_release(body: &str) -> Result<ReleaseSummary, String> {
    let value: Value =
        serde_json::from_str(body).map_err(|error| format!("解析发布信息失败: {error}"))?;
    let object = value
        .as_object()
        .ok_or_else(|| "发布信息不是 JSON 对象".to_owned())?;
    if object
        .get("draft")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return Err("最新发布为草稿".to_owned());
    }
    if object
        .get("prerelease")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return Err("最新发布为预发布版本".to_owned());
    }
    let raw_tag = object
        .get("tag_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if raw_tag.is_empty() {
        return Err("发布信息缺少 tag_name".to_owned());
    }
    let version = parse_version(raw_tag).ok_or_else(|| format!("无法解析发布版本号: {raw_tag}"))?;
    let html_url = object
        .get("html_url")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if !is_release_page_url(html_url) {
        return Err(format!("发布页链接无效: {html_url}"));
    }
    Ok(ReleaseSummary {
        tag: normalize_tag(raw_tag),
        version,
        html_url: html_url.to_owned(),
    })
}

/// 比较当前版本与最新发布：只有最新发布号更大才提示有新版本。
pub fn evaluate_release(
    current_version: &str,
    release: &ReleaseSummary,
) -> Result<UpdateVerdict, String> {
    let current = parse_version(current_version)
        .ok_or_else(|| format!("无法解析当前版本号: {current_version}"))?;
    if release.version > current {
        Ok(UpdateVerdict::Available {
            latest: release.tag.clone(),
            url: release.html_url.clone(),
        })
    } else {
        Ok(UpdateVerdict::UpToDate {
            latest: release.tag.clone(),
        })
    }
}

/// 当前版本号是否可参与检查（空值、`0.0.0` 开发态与无法解析的版本不检查）。
pub fn is_checkable_version(current_version: &str) -> bool {
    let trimmed = current_version.trim();
    if trimmed.is_empty() || trimmed.starts_with("0.0.0") {
        return false;
    }
    parse_version(trimmed).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release_body(tag: &str, url: &str, extra: &str) -> String {
        format!(
            r#"{{"tag_name":"{tag}","html_url":"{url}","draft":false,"prerelease":false{extra}}}"#
        )
    }

    #[test]
    fn parse_version_accepts_prefix_and_suffix() {
        assert_eq!(parse_version("0.3.4"), Some((0, 3, 4)));
        assert_eq!(parse_version("v0.3.4"), Some((0, 3, 4)));
        assert_eq!(parse_version("V1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("0.4.0-beta.1"), Some((0, 4, 0)));
        assert_eq!(parse_version("1.0.0+build7"), Some((1, 0, 0)));
        assert_eq!(parse_version(""), None);
        assert_eq!(parse_version("0.3"), None);
        assert_eq!(parse_version("0.3.4.5"), None);
        assert_eq!(parse_version("dev"), None);
    }

    #[test]
    fn parses_valid_latest_release() {
        let body = release_body(
            "v0.3.5",
            "https://github.com/iwudun/WRouter/releases/tag/v0.3.5",
            "",
        );
        let release = parse_latest_release(&body).unwrap();
        assert_eq!(release.tag, "v0.3.5");
        assert_eq!(release.version, (0, 3, 5));
        assert_eq!(
            release.html_url,
            "https://github.com/iwudun/WRouter/releases/tag/v0.3.5"
        );
    }

    #[test]
    fn tag_without_v_prefix_is_normalized() {
        let body = release_body(
            "0.4.0",
            "https://github.com/iwudun/WRouter/releases/tag/0.4.0",
            "",
        );
        let release = parse_latest_release(&body).unwrap();
        assert_eq!(release.tag, "v0.4.0");
        assert_eq!(release.version, (0, 4, 0));
    }

    #[test]
    fn rejects_draft_prerelease_and_untrusted_url() {
        let draft = r#"{"tag_name":"v0.3.5","html_url":"https://github.com/iwudun/WRouter/releases/tag/v0.3.5","draft":true,"prerelease":false}"#;
        assert!(parse_latest_release(draft).is_err());
        let prerelease = r#"{"tag_name":"v0.3.5","html_url":"https://github.com/iwudun/WRouter/releases/tag/v0.3.5","draft":false,"prerelease":true}"#;
        assert!(parse_latest_release(prerelease).is_err());
        for url in [
            "http://github.com/iwudun/WRouter/releases/tag/v0.3.5",
            "https://example.com/iwudun/WRouter/releases/tag/v0.3.5",
            "https://github.com/iwudun/WRouter/releases/tag/v0.3.5 joiner",
            "",
        ] {
            let body = release_body("v0.3.5", url, "");
            assert!(parse_latest_release(&body).is_err(), "url={url}");
        }
        assert!(parse_latest_release("not json").is_err());
        assert!(parse_latest_release("[]").is_err());
    }

    #[test]
    fn rejects_missing_or_unparsable_tag() {
        let missing = r#"{"html_url":"https://github.com/iwudun/WRouter/releases/tag/v0.3.5","draft":false,"prerelease":false}"#;
        assert!(parse_latest_release(missing).is_err());
        let bad = release_body(
            "release-1",
            "https://github.com/iwudun/WRouter/releases/tag/v0.3.5",
            "",
        );
        assert!(parse_latest_release(&bad).is_err());
    }

    #[test]
    fn evaluate_release_compares_numeric_versions() {
        let release = parse_latest_release(&release_body(
            "v0.3.5",
            "https://github.com/iwudun/WRouter/releases/tag/v0.3.5",
            "",
        ))
        .unwrap();
        assert_eq!(
            evaluate_release("0.3.4", &release).unwrap(),
            UpdateVerdict::Available {
                latest: "v0.3.5".to_owned(),
                url: "https://github.com/iwudun/WRouter/releases/tag/v0.3.5".to_owned(),
            }
        );
        assert_eq!(
            evaluate_release("0.3.5", &release).unwrap(),
            UpdateVerdict::UpToDate {
                latest: "v0.3.5".to_owned(),
            }
        );
        assert_eq!(
            evaluate_release("0.4.0", &release).unwrap(),
            UpdateVerdict::UpToDate {
                latest: "v0.3.5".to_owned(),
            }
        );
        assert_eq!(
            evaluate_release("0.0.0-dev", &release).unwrap(),
            UpdateVerdict::Available {
                latest: "v0.3.5".to_owned(),
                url: "https://github.com/iwudun/WRouter/releases/tag/v0.3.5".to_owned(),
            }
        );
        assert!(evaluate_release("dev", &release).is_err());
    }

    #[test]
    fn checkable_version_skips_dev_and_unknown() {
        assert!(is_checkable_version("0.3.4"));
        assert!(is_checkable_version("v0.3.4"));
        assert!(!is_checkable_version("0.0.0-dev"));
        assert!(!is_checkable_version(""));
        assert!(!is_checkable_version("-"));
        assert!(!is_checkable_version("dev"));
    }
}
