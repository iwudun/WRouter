//! 内置模型信息目录（方案 `20261229_01` §5～§6）。
//!
//! - 数据编译期经 `include_str!` 内嵌，首次访问时解析并常驻内存（无磁盘读取、无网络）；
//! - 只按模型名称匹配：trim、ASCII 小写、`.` / `_` 归一为 `-`，再做分隔符边界包含匹配，
//!   多个目录名命中时取归一后最长者；不做模糊 / 编辑距离 / 线路匹配，不改写保存的模型名；
//! - 目录只提供「智能配置」的草稿 / 初始写入值，运行时仍只读已保存配置。

use std::collections::HashSet;
use std::sync::OnceLock;

use serde::Deserialize;

pub const SCHEMA_VERSION: u32 = 1;

const INPUT_TYPE_VALUES: [&str; 3] = ["text", "image", "video"];
const OUTPUT_TYPE_VALUES: [&str; 5] = ["text", "image", "video", "audio", "vector"];
const CAPABILITY_VALUES: [&str; 4] = ["toolCall", "reasoning", "structuredOutput", "streaming"];

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CatalogModel {
    pub id: String,
    pub context_window: u64,
    pub max_output_tokens: u64,
    pub input_types: Vec<String>,
    pub output_types: Vec<String>,
    pub capabilities: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CatalogVendor {
    pub id: String,
    pub name: String,
    pub models: Vec<CatalogModel>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelCatalog {
    pub schema_version: u32,
    pub revision: u64,
    pub updated: String,
    pub vendors: Vec<CatalogVendor>,
}

struct IndexedEntry {
    normalized_id: String,
    vendor_index: usize,
    model_index: usize,
}

/// 校验通过并建立预归一索引的目录。
pub struct CatalogStore {
    pub catalog: ModelCatalog,
    index: Vec<IndexedEntry>,
}

impl CatalogStore {
    pub fn from_json(json: &str) -> Result<Self, String> {
        let catalog: ModelCatalog = serde_json::from_str(json)
            .map_err(|error| format!("模型目录 JSON 解析失败: {error}"))?;
        Self::from_catalog(catalog)
    }

    pub fn from_catalog(catalog: ModelCatalog) -> Result<Self, String> {
        validate_catalog(&catalog)?;
        let mut index = Vec::new();
        for (vendor_index, vendor) in catalog.vendors.iter().enumerate() {
            for (model_index, model) in vendor.models.iter().enumerate() {
                index.push(IndexedEntry {
                    normalized_id: normalize_model_name(&model.id),
                    vendor_index,
                    model_index,
                });
            }
        }
        Ok(Self { catalog, index })
    }

    pub fn resolve(&self, input: &str) -> Option<&CatalogModel> {
        let normalized_input = normalize_model_name(input);
        if normalized_input.is_empty() {
            return None;
        }
        let mut best: Option<&IndexedEntry> = None;
        for entry in &self.index {
            if !has_boundary_match(&normalized_input, &entry.normalized_id) {
                continue;
            }
            let is_longer = best
                .as_ref()
                .is_none_or(|current| entry.normalized_id.len() > current.normalized_id.len());
            if is_longer {
                best = Some(entry);
            }
        }
        let entry = best?;
        let vendor = self.catalog.vendors.get(entry.vendor_index)?;
        vendor.models.get(entry.model_index)
    }
}

fn store() -> &'static CatalogStore {
    static STORE: OnceLock<CatalogStore> = OnceLock::new();
    STORE.get_or_init(|| {
        CatalogStore::from_json(include_str!("catalog.json"))
            .expect("内置模型目录 catalog.json 必须通过完整性与枚举校验")
    })
}

/// 内置模型目录（只读）。
pub fn model_catalog() -> &'static ModelCatalog {
    &store().catalog
}

/// 按模型名称查内置目录；命中返回完整事实条目，未命中返回 `None`。
pub fn resolve_model_catalog(input: &str) -> Option<&'static CatalogModel> {
    store().resolve(input)
}

/// 查找归一：trim、ASCII 小写、`.` 与 `_` 统一为 `-`。仅用于查目录，不改写保存值。
pub fn normalize_model_name(input: &str) -> String {
    input.trim().to_ascii_lowercase().replace(['.', '_'], "-")
}

/// 边界包含：目录名前后相邻字节（若存在）不得为 ASCII 字母或数字；支持自重叠候选。
fn has_boundary_match(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    let bytes = haystack.as_bytes();
    let needle_len = needle.len();
    let mut from = 0;
    while from + needle_len <= bytes.len() {
        let Some(relative) = haystack[from..].find(needle) else {
            break;
        };
        let start = from + relative;
        let end = start + needle_len;
        let before_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        let after_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
        let step = haystack[start..]
            .chars()
            .next()
            .map(char::len_utf8)
            .unwrap_or(1);
        from = start + step;
    }
    false
}

fn validate_catalog(catalog: &ModelCatalog) -> Result<(), String> {
    if catalog.schema_version != SCHEMA_VERSION {
        return Err(format!(
            "不支持的模型目录 schemaVersion: {}",
            catalog.schema_version
        ));
    }
    if catalog.revision == 0 {
        return Err("模型目录 revision 必须为正整数".to_owned());
    }
    if catalog.updated.trim().is_empty() {
        return Err("模型目录 updated 不能为空".to_owned());
    }
    if catalog.vendors.is_empty() {
        return Err("模型目录 vendors 不能为空".to_owned());
    }
    let mut vendor_ids = HashSet::new();
    let mut model_keys = HashSet::new();
    for vendor in &catalog.vendors {
        if vendor.id.trim().is_empty() || vendor.name.trim().is_empty() || vendor.models.is_empty()
        {
            return Err(format!(
                "厂商分组 {} 的 id/name/models 均不能为空",
                vendor.id
            ));
        }
        if !vendor_ids.insert(vendor.id.as_str()) {
            return Err(format!("厂商 id 重复: {}", vendor.id));
        }
        for model in &vendor.models {
            validate_model(model, &mut model_keys)?;
        }
    }
    Ok(())
}

fn validate_model(model: &CatalogModel, model_keys: &mut HashSet<String>) -> Result<(), String> {
    if model.id.is_empty()
        || model.id.contains('/')
        || model.id.chars().any(char::is_whitespace)
        || model.id != model.id.trim()
    {
        return Err(format!("非法模型名（须非空且不含 / 或空白）: {}", model.id));
    }
    let normalized = normalize_model_name(&model.id);
    if !model_keys.insert(normalized) {
        return Err(format!("模型 id 归一后重复: {}", model.id));
    }
    if model.context_window == 0 || model.max_output_tokens == 0 {
        return Err(format!("模型 {} 的上下文 / 最大输出必须为正整数", model.id));
    }
    if model.max_output_tokens > model.context_window {
        return Err(format!(
            "模型 {} 的 maxOutputTokens 不能大于 contextWindow",
            model.id
        ));
    }
    validate_string_list(
        &model.input_types,
        &INPUT_TYPE_VALUES,
        "inputTypes",
        &model.id,
        false,
    )?;
    if !model.input_types.iter().any(|item| item == "text") {
        return Err(format!("模型 {} 的 inputTypes 必须包含 text", model.id));
    }
    validate_string_list(
        &model.output_types,
        &OUTPUT_TYPE_VALUES,
        "outputTypes",
        &model.id,
        true,
    )?;
    validate_string_list(
        &model.capabilities,
        &CAPABILITY_VALUES,
        "capabilities",
        &model.id,
        false,
    )?;
    Ok(())
}

fn validate_string_list(
    values: &[String],
    allowed: &[&str],
    field: &str,
    model_id: &str,
    non_empty: bool,
) -> Result<(), String> {
    if non_empty && values.is_empty() {
        return Err(format!("模型 {model_id} 的 {field} 不能为空"));
    }
    let mut seen = HashSet::new();
    for value in values {
        if !allowed.contains(&value.as_str()) {
            return Err(format!("模型 {model_id} 的 {field} 含非法取值: {value}"));
        }
        if !seen.insert(value.as_str()) {
            return Err(format!("模型 {model_id} 的 {field} 含重复取值: {value}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
