use super::*;

/// 供应商列表行 memo 比较入参（`ProviderListRowProps` 的数据字段面）。
#[derive(Clone, Debug)]
pub struct ProviderListRow {
    pub dragging: bool,
    pub index: usize,
    pub model_count: usize,
    pub provider: GatewayProviderConfig,
    pub proxy_label: String,
    pub proxy_override: Option<String>,
    pub reorder_value: String,
    pub selected: bool,
    pub show_drag_handle: bool,
}

/// 供应商详情面板模型行 memo 比较入参（`ProviderModelRowProps` 的数据字段面）。
#[derive(Clone, Debug)]
pub struct ProviderModelRow {
    pub check_mode: bool,
    pub checked: bool,
    pub check_record: Option<Value>,
    pub index: usize,
    pub model: String,
    pub provider: GatewayProviderConfig,
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn provider_base_url(provider: &GatewayProviderConfig) -> String {
    provider.api_base_url.clone().unwrap_or_default()
}

/// 读供应商级单密钥：只认最新配置键 `api_key`。
pub fn provider_api_key(provider: Option<&GatewayProviderConfig>) -> String {
    provider
        .and_then(|provider| provider.api_key.as_ref())
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

// ---------------------------------------------------------------------------
// 凭据池账号辅助（K6/K7）
// ---------------------------------------------------------------------------

/// 读供应商凭据池账号：只认最新配置键 `accounts`。
pub fn provider_credential_accounts(
    provider: Option<&GatewayProviderConfig>,
) -> Vec<ProviderCredentialConfig> {
    let Some(Value::Array(items)) = provider.and_then(|provider| provider.accounts.as_ref()) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            item.as_object()?;
            serde_json::from_value::<ProviderCredentialConfig>(item.clone()).ok()
        })
        .collect()
}

/// 后端 `ProviderAccount.id` 缺失时的兜底 slug 镜像；前端始终自行生成 id。
pub fn create_provider_account_id<I, S>(used_ids: I) -> String
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let used: HashSet<String> = used_ids
        .into_iter()
        .map(|id| id.as_ref().to_owned())
        .collect();
    loop {
        let candidate = format!(
            "cred-{}-{}",
            base36(now_ms().max(0) as u64),
            random_base36(6)
        );
        if !used.contains(&candidate) {
            return candidate;
        }
    }
}

/// 新账号行默认值：enabled=true、priority=0、weight=1。
pub fn create_provider_account<I, S>(used_ids: I) -> ProviderCredentialConfig
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    ProviderCredentialConfig {
        id: Some(create_provider_account_id(used_ids)),
        enabled: Some(true),
        priority: Some(0),
        weight: Some(1.0),
        ..Default::default()
    }
}

/// 配置策略 → UI 两模式映射：固定密钥 = first（缺省）/ pinned；负载均衡 =
/// balanced 与旧 weighted / sticky。
pub fn provider_key_mode(strategy: Option<&str>) -> ProviderKeyMode {
    match strategy {
        Some("weighted") | Some("sticky") | Some("balanced") => ProviderKeyMode::Balanced,
        _ => ProviderKeyMode::Fixed,
    }
}

/// 固定密钥模式的单启用约束：只保留 `keep_id` 启用，其余一律停用。
pub fn enforce_single_enabled_key(
    accounts: &[ProviderCredentialConfig],
    keep_id: &str,
) -> Vec<ProviderCredentialConfig> {
    accounts
        .iter()
        .map(|account| {
            let mut next = account.clone();
            next.enabled = Some(account.id.as_deref() == Some(keep_id));
            next
        })
        .collect()
}

/// 新密钥的默认名称：`{base} N`，N 从 `密钥数 + 1` 起找第一个未占用的号。
pub fn next_provider_account_label(accounts: &[ProviderCredentialConfig], base: &str) -> String {
    let used: HashSet<String> = accounts
        .iter()
        .filter_map(|account| {
            let label = account.label.as_deref().unwrap_or("").trim();
            (!label.is_empty()).then(|| label.to_owned())
        })
        .collect();
    let mut n = accounts.len() + 1;
    while used.contains(&format!("{base} {n}")) {
        n += 1;
    }
    format!("{base} {n}")
}

/// 当前启用密钥的 id 集合。
pub fn enabled_account_ids(accounts: &[ProviderCredentialConfig]) -> Vec<String> {
    accounts
        .iter()
        .filter(|account| account.enabled != Some(false))
        .filter_map(|account| account.id.clone())
        .filter(|id| !id.is_empty())
        .collect()
}

/// 把记忆的启用 id 集合恢复到密钥数组（id 不在集合中的一律停用）。
pub fn apply_enabled_ids(
    accounts: &[ProviderCredentialConfig],
    ids: &[String],
) -> Vec<ProviderCredentialConfig> {
    let keep: HashSet<&str> = ids.iter().map(String::as_str).collect();
    accounts
        .iter()
        .map(|account| {
            let mut next = account.clone();
            let id = account.id.as_deref().unwrap_or("");
            next.enabled = Some(keep.contains(id));
            next
        })
        .collect()
}

/// 为无名称的存量密钥补默认名「{base} N」；N 以该行位置（1 起）为起点顺延。
pub fn fill_default_account_labels(
    accounts: &[ProviderCredentialConfig],
    base: &str,
) -> (Vec<ProviderCredentialConfig>, bool) {
    let mut used: HashSet<String> = accounts
        .iter()
        .filter_map(|account| {
            let label = account.label.as_deref().unwrap_or("").trim();
            (!label.is_empty()).then(|| label.to_owned())
        })
        .collect();
    let mut changed = false;
    let next: Vec<ProviderCredentialConfig> = accounts
        .iter()
        .enumerate()
        .map(|(index, account)| {
            if !account.label.as_deref().unwrap_or("").trim().is_empty() {
                return account.clone();
            }
            let mut n = index + 1;
            while used.contains(&format!("{base} {n}")) {
                n += 1;
            }
            let label = format!("{base} {n}");
            used.insert(label.clone());
            changed = true;
            let mut next = account.clone();
            next.label = Some(label);
            next
        })
        .collect();
    if changed {
        (next, true)
    } else {
        (accounts.to_vec(), false)
    }
}

/// 冷却剩余时长展示（mm:ss / h:mm:ss）。
pub fn format_cooldown_remaining(ms: f64) -> String {
    if !ms.is_finite() || ms <= 0.0 {
        return "0:00".to_owned();
    }
    let total_seconds = (ms / 1000.0).ceil() as i64;
    let hours = total_seconds / 3600;
    let minutes = (total_seconds % 3600) / 60;
    let seconds = total_seconds % 60;
    let mm = if hours > 0 {
        format!("{minutes:02}")
    } else {
        format!("{minutes}")
    };
    let ss = format!("{seconds:02}");
    if hours > 0 {
        format!("{hours}:{mm}:{ss}")
    } else {
        format!("{mm}:{ss}")
    }
}

// ---------------------------------------------------------------------------
// 可用密钥清理 / 列表与命名
// ---------------------------------------------------------------------------

fn provider_identity_key(provider: &GatewayProviderConfig) -> Option<&str> {
    provider
        .id
        .as_deref()
        .filter(|id| !id.is_empty())
        .or_else(|| provider.name.as_deref().filter(|name| !name.is_empty()))
}

/// 保存前把用户清空的密钥转成显式 `null` 清除标记；其余原样透传。
pub fn mark_cleared_provider_api_keys(config: &AppConfig, saved: &AppConfig) -> AppConfig {
    let mut saved_key_by_id: HashMap<String, String> = HashMap::new();
    for provider in &saved.providers {
        if let Some(key) = provider_identity_key(provider) {
            saved_key_by_id.insert(key.to_owned(), provider_api_key(Some(provider)));
        }
    }
    let mut changed = false;
    let providers: Vec<GatewayProviderConfig> = config
        .providers
        .iter()
        .map(|provider| {
            let saved_key = provider_identity_key(provider)
                .and_then(|key| saved_key_by_id.get(key))
                .map(String::as_str)
                .unwrap_or("");
            // 仅当已保存配置持有非空密钥且草稿清空时转换；其余原样透传。
            if saved_key.is_empty()
                || !provider_api_key(Some(provider)).is_empty()
                || provider.api_key == Some(Value::Null)
            {
                return provider.clone();
            }
            changed = true;
            let mut next = provider.clone();
            next.api_key = Some(Value::Null);
            next
        })
        .collect();
    let mut next = config.clone();
    if changed {
        next.providers = providers;
    }
    next
}

pub fn provider_is_enabled(provider: &GatewayProviderConfig) -> bool {
    provider.enabled != Some(false)
}

pub fn provider_capabilities_summary(
    provider: &GatewayProviderConfig,
    translate: &dyn Fn(&str) -> String,
) -> String {
    let capabilities: &[Value] = provider
        .capabilities
        .as_ref()
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    if capabilities.is_empty() {
        let protocol = to_provider_protocol(provider.type_str())
            .or_else(|| to_provider_protocol(provider.provider.as_deref()))
            .unwrap_or(ProviderEndpointProtocol::OpenAiChatCompletions);
        return translated_provider_protocol_label(protocol.as_str(), translate);
    }
    capabilities
        .iter()
        .map(|capability| {
            let protocol = capability.get("type").and_then(Value::as_str).unwrap_or("");
            translated_provider_protocol_label(protocol, translate)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn provider_list_item_key(provider: &GatewayProviderConfig, index: usize) -> String {
    if let Some(id) = provider.id.as_deref().filter(|id| !id.is_empty()) {
        return id.to_owned();
    }
    let name = provider
        .name
        .as_deref()
        .filter(|name| !name.is_empty())
        .unwrap_or("provider");
    format!("{index}:{name}")
}

fn base36_u32(mut value: u32) -> String {
    if value == 0 {
        return "0".to_owned();
    }
    let mut digits = Vec::new();
    while value > 0 {
        digits.push(BASE36_ALPHABET[(value % 36) as usize] as char);
        value /= 36;
    }
    digits.iter().rev().collect()
}

/// 供应商名 → 稳定 ASCII slug（作为供应商 id）；纯非 ASCII 名称按 Unicode 码点
/// 转 36 进制生成稳定唯一 id（`provider-<encoded>`）。
pub fn provider_name_slug(value: &str) -> String {
    let trimmed = value.trim();
    let lowered = trimmed.to_lowercase();
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in lowered.chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '_' | '.' | '-') {
            slug.push(ch);
            last_dash = ch == '-';
        } else if !last_dash {
            slug.push('-');
            last_dash = true;
        }
    }
    let slug = slug.trim_matches('-').to_owned();
    if !slug.is_empty() {
        return slug;
    }
    let encoded: String = trimmed.chars().map(|ch| base36_u32(ch as u32)).collect();
    if encoded.is_empty() {
        "provider".to_owned()
    } else {
        format!("provider-{encoded}")
    }
}

/// 供应商名预留检查：`wrouter` 是聚合模型专属命名空间。
pub fn is_reserved_provider_name(name: &str) -> bool {
    name.trim().to_lowercase() == RESERVED_PROVIDER_SLUG
        || provider_name_slug(name) == RESERVED_PROVIDER_SLUG
}

/// 取一个未被其他供应商占用的 id（后缀 -2, -3 …）。
pub fn unique_provider_id<I, S>(base_id: &str, used_ids: I) -> String
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let used: HashSet<String> = used_ids
        .into_iter()
        .map(|id| id.as_ref().to_owned())
        .collect();
    let mut candidate = base_id.to_owned();
    let mut suffix = 2;
    while used.contains(&candidate) {
        candidate = format!("{base_id}-{suffix}");
        suffix += 1;
    }
    candidate
}

pub fn provider_matches_query(provider: &GatewayProviderConfig, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let identity = |value: &str| value.to_owned();
    let mut values: Vec<String> = Vec::new();
    if let Some(name) = provider.name.as_deref().filter(|name| !name.is_empty()) {
        values.push(name.to_owned());
    }
    let base_url = provider_base_url(provider);
    if !base_url.is_empty() {
        values.push(base_url);
    }
    let summary = provider_capabilities_summary(provider, &identity);
    if !summary.is_empty() {
        values.push(summary);
    }
    if let Some(capabilities) = provider.capabilities.as_ref().and_then(Value::as_array) {
        for capability in capabilities {
            if let Some(url) = capability
                .get("baseUrl")
                .and_then(Value::as_str)
                .filter(|url| !url.is_empty())
            {
                values.push(url.to_owned());
            }
        }
    }
    for model in provider.models_slice() {
        if !model.is_empty() {
            values.push(model.clone());
        }
    }
    for model in provider.models_slice() {
        let display_name = provider_model_display_name(provider, model);
        if !display_name.is_empty() {
            values.push(display_name);
        }
    }
    if let Some(descriptions) = provider
        .model_descriptions
        .as_ref()
        .and_then(Value::as_object)
    {
        for description in descriptions.values() {
            if let Some(text) = description.as_str().filter(|text| !text.is_empty()) {
                values.push(text.to_owned());
            }
        }
    }
    values
        .iter()
        .any(|value| value.to_lowercase().contains(query))
}

pub fn view_uses_internal_scroll(view: &str) -> bool {
    matches!(
        view,
        "api-keys" | "call-log-detail" | "providers" | "settings" | "quickstart"
    )
}

pub fn unique_provider_name(
    providers: &[GatewayProviderConfig],
    base_name: Option<&str>,
) -> String {
    let trimmed_base_name = base_name.unwrap_or("provider").trim();
    if !trimmed_base_name.is_empty() && trimmed_base_name != "provider" {
        let mut candidate = trimmed_base_name.to_owned();
        let mut index = 2;
        while providers.iter().any(|provider| {
            provider_name_equals(provider.name.as_deref().unwrap_or(""), &candidate)
        }) {
            candidate = format!("{trimmed_base_name} {index}");
            index += 1;
        }
        return candidate;
    }
    let mut index = providers.len() + 1;
    while providers.iter().any(|provider| {
        provider_name_equals(
            provider.name.as_deref().unwrap_or(""),
            &format!("provider-{index}"),
        )
    }) {
        index += 1;
    }
    format!("provider-{index}")
}

pub fn is_provider_name_duplicate(
    providers: &[GatewayProviderConfig],
    name: &str,
    ignore_index: Option<usize>,
) -> bool {
    providers.iter().enumerate().any(|(index, provider)| {
        Some(index) != ignore_index
            && provider_name_equals(provider.name.as_deref().unwrap_or(""), name)
    })
}

pub fn provider_name_equals(left: &str, right: &str) -> bool {
    left.trim().to_lowercase() == right.trim().to_lowercase()
}

pub fn provider_protocol_label(protocol: &str) -> String {
    if let Some(descriptor) = find_provider_endpoint_descriptor(protocol) {
        return descriptor.label.to_owned();
    }
    provider_protocol_options()
        .into_iter()
        .find(|option| option.value == protocol)
        .map(|option| option.label)
        .unwrap_or_else(|| protocol.to_owned())
}

/// 紧凑场景使用的协议短名；路径后缀由 [`provider_protocol_path_suffix`] 单独提供。
pub fn provider_protocol_short_label(protocol: &str) -> String {
    if let Some(descriptor) = find_provider_endpoint_descriptor(protocol) {
        return descriptor.label.to_owned();
    }
    protocol.to_owned()
}

pub fn provider_protocol_path_suffix(protocol: &str) -> Option<&'static str> {
    find_provider_endpoint_descriptor(protocol).map(|descriptor| descriptor.path_hint)
}

pub fn translated_provider_protocol_label(
    protocol: &str,
    translate: &dyn Fn(&str) -> String,
) -> String {
    translate(&provider_protocol_label(protocol))
}

fn is_probe_authorization_missing_message(message: &str) -> bool {
    let normalized = message
        .trim()
        .trim_end_matches(|ch: char| ch == '。' || ch == '.' || ch.is_whitespace())
        .to_lowercase();
    let Ok(regex) = Regex::new(r"(?i)^http\s+401\s*:\s*(.*)$") else {
        return false;
    };
    let detail = regex
        .captures(&normalized)
        .and_then(|captures| captures.get(1))
        .map(|matched| matched.as_str().to_owned())
        .unwrap_or_else(|| normalized.clone());
    detail.contains("header中未收到authorization参数") && detail.contains("无法进行身份验证")
}

pub fn translate_probe_protocol_message(
    message: Option<&str>,
    translate: &dyn Fn(&str) -> String,
) -> String {
    let trimmed = message.unwrap_or("").trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if is_probe_authorization_missing_message(trimmed) {
        return String::new();
    }
    let Ok(http_regex) = Regex::new(r"(?i)^HTTP\s+(\d{3})(?::\s*(.*))?$") else {
        return translate(trimmed);
    };
    let Some(captures) = http_regex.captures(trimmed) else {
        return translate(trimmed);
    };
    let status = captures
        .get(1)
        .map(|matched| matched.as_str())
        .unwrap_or("");
    let detail = captures
        .get(2)
        .map(|matched| matched.as_str().trim())
        .unwrap_or("");
    if detail.is_empty() {
        format!("HTTP {status}")
    } else {
        format!("HTTP {status}: {}", translate(detail))
    }
}

/// 探测警告文案的翻译：后端警告是「模型名回显不一致」带占位值的句子。
pub fn translate_probe_warning(
    warning: Option<&str>,
    translate: &dyn Fn(&str) -> String,
) -> String {
    let trimmed = warning.unwrap_or("").trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Ok(regex) =
        Regex::new(r"^Upstream echoed model '([^']*)' instead of requested '([^']*)'\.$")
        && let Some(captures) = regex.captures(trimmed)
    {
        let echoed = captures
            .get(1)
            .map(|matched| matched.as_str())
            .unwrap_or("");
        let requested = captures
            .get(2)
            .map(|matched| matched.as_str())
            .unwrap_or("");
        return format!(
            "{} {} {} {}",
            translate("Upstream echoed model"),
            echoed,
            translate("instead of requested"),
            requested
        );
    }
    translate(trimmed)
}

/// 上下文窗口紧凑标签（按单位 locale 格式化）。
pub fn format_context_window(tokens: f64, locale: NumberUnitLocale) -> String {
    if !tokens.is_finite() || tokens <= 0.0 {
        return String::new();
    }
    format_compact_number(tokens, locale)
}

pub fn provider_model_display_name(provider: &GatewayProviderConfig, model: &str) -> String {
    let display_name = provider
        .model_display_names
        .as_ref()
        .and_then(|value| value.get(model))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if display_name.is_empty() {
        model.to_owned()
    } else {
        display_name.to_owned()
    }
}

pub fn provider_model_display_title(provider: &GatewayProviderConfig, model: &str) -> String {
    provider_model_display_name(provider, model)
}

pub fn merge_provider_model_lists(groups: &[&[String]]) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut models = Vec::new();
    for group in groups {
        for model in *group {
            let trimmed = model.trim();
            if trimmed.is_empty() || !seen.insert(trimmed.to_owned()) {
                continue;
            }
            models.push(trimmed.to_owned());
        }
    }
    models
}

pub fn number_value(value: &str) -> i64 {
    let parsed = js_number_str(value);
    if parsed.is_finite() {
        parsed.trunc() as i64
    } else {
        0
    }
}

pub fn split_lines(value: &str) -> Vec<String> {
    value
        .split('\n')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

// ---------------------------------------------------------------------------
// 行级 memo 比较（providerRows.test.ts）
// ---------------------------------------------------------------------------

/// 供应商侧栏行 memo 比较：展示面（名称/图标/启停）、排序身份、代理摘要、
/// 模型数、索引与拖拽/选中态都在比较面。
pub fn provider_list_row_equal(a: &ProviderListRow, b: &ProviderListRow) -> bool {
    if a.selected != b.selected || a.index != b.index || a.dragging != b.dragging {
        return false;
    }
    if a.show_drag_handle != b.show_drag_handle {
        return false;
    }
    if a.reorder_value != b.reorder_value {
        return false;
    }
    if a.proxy_label != b.proxy_label || a.proxy_override != b.proxy_override {
        return false;
    }
    if a.model_count != b.model_count {
        return false;
    }
    if a.provider == b.provider {
        return true;
    }
    a.provider.name == b.provider.name
        && provider_display_icon(&a.provider) == provider_display_icon(&b.provider)
        && provider_is_enabled(&a.provider) == provider_is_enabled(&b.provider)
}

/// 详情面板模型行 memo 比较：模型名、provider 展示字段集合、检测态都在比较面。
pub fn provider_model_row_equal(a: &ProviderModelRow, b: &ProviderModelRow) -> bool {
    a.model == b.model
        && a.provider.name == b.provider.name
        && a.provider.model_input_types == b.provider.model_input_types
        && a.provider.model_metadata == b.provider.model_metadata
        && a.provider.model_context_window == b.provider.model_context_window
        && a.provider.model_max_output_tokens == b.provider.model_max_output_tokens
        && a.provider.model_prices == b.provider.model_prices
        && a.provider.models == b.provider.models
        && a.provider.model_wires == b.provider.model_wires
        && a.provider.decision_model_wires == b.provider.decision_model_wires
        && a.provider.endpoints == b.provider.endpoints
        && a.provider.provider_type == b.provider.provider_type
        && a.check_mode == b.check_mode
        && a.checked == b.checked
        && a.check_record == b.check_record
}
