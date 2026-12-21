use super::*;

/// 测速总超时（秒）；与后端 `speedtest.rs` 默认值一致。
pub const SPEED_TEST_TIMEOUT_SECS: u32 = 10;

// ---------------------------------------------------------------------------
// 测速
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct SpeedEntry {
    pub id: u64,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpeedTestState {
    pub provider_id: String,
    pub entries: Vec<SpeedEntry>,
    pub custom_url: String,
    pub add_error: Option<TextKey>,
    pub results: HashMap<String, GatewayEndpointSpeedTestResult>,
    pub selected: String,
    pub testing: bool,
    pub last_error: Option<String>,
    pub auto_select: bool,
}

pub(super) fn normalize_speed_url(url: &str) -> String {
    url.trim().trim_end_matches('/').to_owned()
}

/// 测速地址校验结论（旧 `handleAdd` 三条错误）。
pub(super) fn validate_speed_url(
    candidate: &str,
    entries: &[SpeedEntry],
) -> Result<String, TextKey> {
    let trimmed = candidate.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return Err(TextKey::EnterAValidAddress);
    }
    let lower = trimmed.to_ascii_lowercase();
    let rest = if let Some(rest) = lower.strip_prefix("http://") {
        rest
    } else if let Some(rest) = lower.strip_prefix("https://") {
        rest
    } else if trimmed.contains("://") {
        return Err(TextKey::OnlyHttpAndHttpsURLsAreSupported);
    } else {
        return Err(TextKey::EnterAValidAddress);
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() {
        return Err(TextKey::EnterAValidAddress);
    }
    let sanitized = normalize_speed_url(trimmed);
    if entries.iter().any(|entry| entry.url == sanitized) {
        return Err(TextKey::URLAlreadyAdded);
    }
    Ok(sanitized)
}

// ---------------------------------------------------------------------------
// 高级设置行
// ---------------------------------------------------------------------------

pub(super) fn headers_signature(headers: Option<&Value>) -> String {
    let mut rows = advanced_ops::headers_rows(headers);
    rows.sort_by(|left, right| {
        left.0
            .to_ascii_lowercase()
            .cmp(&right.0.to_ascii_lowercase())
    });
    serde_json::to_string(&rows).unwrap_or_default()
}

impl ProviderDetailState {
    // -----------------------------------------------------------------------
    // 测速弹窗
    // -----------------------------------------------------------------------

    pub fn open_speed_test(&mut self, provider_id: &str, provider: &GatewayProviderConfig) {
        let seed = normalize_speed_url(provider.api_base_url.as_deref().unwrap_or(""));
        self.speed_entry_seq = self.speed_entry_seq.wrapping_add(1);
        let entries = if seed.is_empty() {
            Vec::new()
        } else {
            vec![SpeedEntry {
                id: self.speed_entry_seq,
                url: seed.clone(),
            }]
        };
        self.speed_test = Some(SpeedTestState {
            provider_id: provider_id.to_owned(),
            entries,
            custom_url: String::new(),
            add_error: None,
            results: HashMap::new(),
            selected: seed,
            testing: false,
            last_error: None,
            auto_select: false,
        });
    }

    pub fn close_speed_test(&mut self) {
        self.speed_test = None;
        self.speed_seq = self.speed_seq.wrapping_add(1);
    }

    pub fn add_speed_entry(&mut self) -> bool {
        let Some(dialog) = self.speed_test.as_mut() else {
            return false;
        };
        match validate_speed_url(&dialog.custom_url, &dialog.entries) {
            Ok(url) => {
                self.speed_entry_seq = self.speed_entry_seq.wrapping_add(1);
                dialog.entries.push(SpeedEntry {
                    id: self.speed_entry_seq,
                    url,
                });
                dialog.custom_url.clear();
                dialog.add_error = None;
                dialog.last_error = None;
                true
            }
            Err(key) => {
                dialog.add_error = Some(key);
                false
            }
        }
    }

    pub fn remove_speed_entry(&mut self, id: u64) {
        let Some(dialog) = self.speed_test.as_mut() else {
            return;
        };
        let Some(position) = dialog.entries.iter().position(|entry| entry.id == id) else {
            return;
        };
        let removed = dialog.entries.remove(position);
        dialog.results.remove(&removed.url);
        if dialog.selected == removed.url {
            dialog.selected.clear();
        }
        dialog.last_error = None;
    }

    /// 按延迟升序（已测），未测/失败排最后；同值按 URL 排序。
    pub fn speed_entries_sorted(&self) -> Vec<SpeedEntry> {
        let Some(dialog) = self.speed_test.as_ref() else {
            return Vec::new();
        };
        let mut entries = dialog.entries.clone();
        entries.sort_by(|left, right| {
            let latency = |entry: &SpeedEntry| {
                dialog
                    .results
                    .get(&entry.url)
                    .and_then(|result| result.latency)
                    .unwrap_or(f64::INFINITY)
            };
            latency(left)
                .partial_cmp(&latency(right))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| left.url.cmp(&right.url))
        });
        entries
    }

    pub fn speed_fastest_url(&self) -> Option<String> {
        let dialog = self.speed_test.as_ref()?;
        let mut best: Option<(f64, String)> = None;
        for entry in &dialog.entries {
            let Some(latency) = dialog
                .results
                .get(&entry.url)
                .and_then(|result| result.latency)
            else {
                continue;
            };
            if best.as_ref().is_none_or(|(current, _)| latency < *current) {
                best = Some((latency, entry.url.clone()));
            }
        }
        best.map(|(_, url)| url)
    }

    /// 发起测速：空列表就地报错；载荷显式携带该供应商的代理覆盖。
    pub fn run_speed_test(
        &mut self,
        provider_id: &str,
        provider: &GatewayProviderConfig,
        presets: &[ProxyPreset],
        lang: Lang,
    ) -> Option<ProvidersAction> {
        let dialog = self.speed_test.as_mut()?;
        if dialog.testing || dialog.provider_id != provider_id {
            return None;
        }
        let urls: Vec<String> = dialog
            .entries
            .iter()
            .map(|entry| entry.url.clone())
            .collect();
        if urls.is_empty() {
            dialog.last_error = Some(t(lang, TextKey::NoEndpointsYet).to_owned());
            return None;
        }
        dialog.testing = true;
        dialog.last_error = None;
        dialog.results.clear();
        self.speed_seq = self.speed_seq.wrapping_add(1);
        let mut payload = serde_json::Map::new();
        payload.insert("urls".to_owned(), serde_json::json!(urls));
        payload.insert(
            "timeoutSecs".to_owned(),
            serde_json::json!(SPEED_TEST_TIMEOUT_SECS),
        );
        let override_ = provider_proxy_override(Some(provider), presets);
        if let Some(proxy) = probe_proxy_payload(override_.as_ref())
            && let Ok(value) = serde_json::to_value(&proxy)
        {
            payload.insert("proxy".to_owned(), value);
        }
        Some(ProvidersAction::SpeedTest {
            provider_id: provider_id.to_owned(),
            seq: self.speed_seq,
            payload: Value::Object(payload),
        })
    }

    /// 落地测速回包：过期（seq / 供应商不匹配）丢弃（S6）。
    pub fn apply_speed_result(
        &mut self,
        provider_id: &str,
        seq: u64,
        result: Result<Vec<GatewayEndpointSpeedTestResult>, String>,
    ) {
        if seq != self.speed_seq {
            return;
        }
        let Some(dialog) = self.speed_test.as_mut() else {
            return;
        };
        if dialog.provider_id != provider_id {
            return;
        }
        dialog.testing = false;
        match result {
            Ok(list) => {
                let mut map = HashMap::new();
                for item in &list {
                    map.insert(normalize_speed_url(&item.url), item.clone());
                }
                dialog.results = map;
                if dialog.auto_select {
                    let fastest = list
                        .iter()
                        .filter_map(|item| item.latency.map(|latency| (latency, &item.url)))
                        .min_by(|left, right| {
                            left.0
                                .partial_cmp(&right.0)
                                .unwrap_or(std::cmp::Ordering::Equal)
                        });
                    if let Some((_, url)) = fastest {
                        dialog.selected = normalize_speed_url(url);
                    }
                }
            }
            Err(message) => {
                dialog.last_error = Some(message);
            }
        }
    }

    /// 应用选中地址为主端点地址并关闭弹窗。
    pub fn apply_speed_test(&mut self, kernel: &mut ConfigKernel) -> Option<TextKey> {
        let dialog = self.speed_test.clone()?;
        if dialog.selected.is_empty() {
            return None;
        }
        let mut probe = kernel.draft().cloned()?;
        match model::set_provider_base_url(&mut probe, &dialog.provider_id, &dialog.selected) {
            Err(key) => return Some(key),
            Ok(false) => return None,
            Ok(true) => {}
        }
        kernel.edit_action(|config| {
            let _ = model::set_provider_base_url(config, &dialog.provider_id, &dialog.selected);
        });
        self.speed_test = None;
        None
    }
}
