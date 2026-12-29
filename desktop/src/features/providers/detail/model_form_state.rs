use super::*;

// ---------------------------------------------------------------------------
// 模型表单
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingTab {
    Chat,
    Decision,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PriceCurrency {
    Cny,
    Usd,
}

impl PriceCurrency {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cny => "CNY",
            Self::Usd => "USD",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PriceTierDraft {
    pub above_tokens: String,
    pub input: String,
    pub output: String,
    pub cache_read: String,
    pub cache_write: String,
}

impl PriceTierDraft {
    fn empty() -> Self {
        Self {
            above_tokens: String::new(),
            input: String::new(),
            output: String::new(),
            cache_read: String::new(),
            cache_write: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModelFormMode {
    Add,
    Edit { original: String },
}

/// 新建一个空的分档草稿（`model_form` 视图的「添加分档」按钮用）。
pub fn empty_price_tier() -> PriceTierDraft {
    PriceTierDraft::empty()
}

/// 智能配置五组字段的「用户已手改」标记；自动匹配只写未手改字段。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SmartFieldEdits {
    pub context_window: bool,
    pub max_output_tokens: bool,
    pub input_types: bool,
    pub output_types: bool,
    pub capabilities: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelFormState {
    pub provider_id: String,
    pub mode: ModelFormMode,
    pub name: String,
    pub smart_edits: SmartFieldEdits,
    pub smart_matched: bool,
    pub context_window: String,
    pub max_output_tokens: String,
    pub input_types: Vec<String>,
    pub output_types: Vec<String>,
    pub capabilities: Vec<String>,
    pub api_format: Option<Wire>,
    pub decision_api_format: Option<Wire>,
    pub binding_tab: BindingTab,
    pub chat_wires: Vec<Wire>,
    pub decision_wires: Vec<Wire>,
    pub touch_chat_binding: bool,
    pub touch_decision_binding: bool,
    pub price_currency: PriceCurrency,
    pub price_input: String,
    pub price_output: String,
    pub price_cache_read: String,
    pub price_cache_write: String,
    pub price_tiers: Vec<PriceTierDraft>,
    pub price_tiers_open: bool,
}

/// 模型表单即时校验结果（按钮禁用与就地提示共用）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelFormValidation {
    pub duplicate_name: bool,
    pub output_types_empty: bool,
    pub price_invalid: bool,
    pub can_confirm: bool,
}

impl ModelFormState {
    pub fn original(&self) -> Option<&str> {
        match &self.mode {
            ModelFormMode::Add => None,
            ModelFormMode::Edit { original } => Some(original.as_str()),
        }
    }

    pub fn is_edit(&self) -> bool {
        matches!(self.mode, ModelFormMode::Edit { .. })
    }

    /// 视图里 `text_input` 原地修改 `name` 后调用；也可由测试经 `set_name` 驱动。
    pub fn set_name(&mut self, name: impl Into<String>) {
        self.name = name.into();
        self.sync_name_match();
    }

    /// 模型名称变化后的同步规则：添加态自动匹配未手改字段、未命中复位未手改字段；
    /// 编辑态改名称只刷新按钮可用性并收起旧徽标，不自动改任何字段。
    pub fn sync_name_match(&mut self) {
        if self.is_edit() {
            self.smart_matched = false;
            return;
        }
        match model_catalog::resolve_model_catalog(&self.name) {
            Some(entry) => {
                if !self.smart_edits.context_window {
                    self.context_window = entry.context_window.to_string();
                }
                if !self.smart_edits.max_output_tokens {
                    self.max_output_tokens = entry.max_output_tokens.to_string();
                }
                if !self.smart_edits.input_types {
                    self.input_types = entry.input_types.clone();
                }
                if !self.smart_edits.output_types {
                    self.output_types = entry.output_types.clone();
                }
                if !self.smart_edits.capabilities {
                    self.capabilities = entry.capabilities.clone();
                }
                self.smart_matched = true;
            }
            None => {
                if !self.smart_edits.context_window {
                    self.context_window.clear();
                }
                if !self.smart_edits.max_output_tokens {
                    self.max_output_tokens.clear();
                }
                if !self.smart_edits.input_types {
                    self.input_types = vec!["text".to_owned()];
                }
                if !self.smart_edits.output_types {
                    self.output_types = vec!["text".to_owned()];
                }
                if !self.smart_edits.capabilities {
                    self.capabilities.clear();
                }
                self.smart_matched = false;
            }
        }
    }

    pub fn can_apply_smart_config(&self) -> bool {
        model_catalog::resolve_model_catalog(&self.name).is_some()
    }

    /// 显式「智能配置」：覆盖全部五组智能字段并清空手改标记；未命中不改草稿。
    pub fn apply_smart_config(&mut self) -> bool {
        let Some(entry) = model_catalog::resolve_model_catalog(&self.name) else {
            return false;
        };
        self.context_window = entry.context_window.to_string();
        self.max_output_tokens = entry.max_output_tokens.to_string();
        self.input_types = entry.input_types.clone();
        self.output_types = entry.output_types.clone();
        self.capabilities = entry.capabilities.clone();
        self.smart_edits = SmartFieldEdits::default();
        self.smart_matched = true;
        true
    }

    fn parse_price(&self) -> (Option<Value>, bool, bool) {
        let parse = model_ops::parse_price_field;
        let input = parse(&self.price_input);
        let output = parse(&self.price_output);
        let cache_read = parse(&self.price_cache_read);
        let cache_write = parse(&self.price_cache_write);
        let fields_invalid = [input, output, cache_read, cache_write]
            .iter()
            .any(|field| matches!(field, PriceField::Invalid));
        let mut previous = 0.0_f64;
        let mut tiers_valid = true;
        let mut tiers_out: Vec<Value> = Vec::new();
        for tier in &self.price_tiers {
            let above = parse(&tier.above_tokens);
            let t_input = parse(&tier.input);
            let t_output = parse(&tier.output);
            let t_cache_read = parse(&tier.cache_read);
            let t_cache_write = parse(&tier.cache_write);
            let threshold = match above {
                PriceField::Valid(value) if value > 0.0 && value > previous => Some(value),
                _ => None,
            };
            let covers_any = [t_input, t_output, t_cache_read, t_cache_write]
                .iter()
                .any(|field| !matches!(field, PriceField::Empty));
            let tier_fields_valid = [t_input, t_output, t_cache_read, t_cache_write]
                .iter()
                .all(|field| !matches!(field, PriceField::Invalid));
            let Some(threshold) = threshold else {
                tiers_valid = false;
                continue;
            };
            if !covers_any || !tier_fields_valid {
                tiers_valid = false;
                continue;
            }
            previous = threshold;
            let mut object = serde_json::Map::new();
            object.insert("aboveTokens".to_owned(), model_ops::json_number(threshold));
            if let PriceField::Valid(value) = t_input {
                object.insert("inputPerMillion".to_owned(), model_ops::json_number(value));
            }
            if let PriceField::Valid(value) = t_output {
                object.insert("outputPerMillion".to_owned(), model_ops::json_number(value));
            }
            if let PriceField::Valid(value) = t_cache_read {
                object.insert(
                    "cacheReadPerMillion".to_owned(),
                    model_ops::json_number(value),
                );
            }
            if let PriceField::Valid(value) = t_cache_write {
                object.insert(
                    "cacheWritePerMillion".to_owned(),
                    model_ops::json_number(value),
                );
            }
            tiers_out.push(Value::Object(object));
        }
        let price_complete =
            matches!(input, PriceField::Valid(_)) && matches!(output, PriceField::Valid(_));
        let price_valid = !fields_invalid && tiers_valid;
        let price_dirty = !self.price_input.trim().is_empty()
            || !self.price_output.trim().is_empty()
            || self.price_tiers.iter().any(|tier| {
                [
                    &tier.above_tokens,
                    &tier.input,
                    &tier.output,
                    &tier.cache_read,
                    &tier.cache_write,
                ]
                .iter()
                .any(|field| !field.trim().is_empty())
            });
        let price_invalid = price_dirty && (!price_valid || !price_complete);
        let price = if price_valid && price_complete {
            let mut object = serde_json::Map::new();
            object.insert(
                "currency".to_owned(),
                Value::String(self.price_currency.as_str().to_owned()),
            );
            if let PriceField::Valid(value) = input {
                object.insert("inputPerMillion".to_owned(), model_ops::json_number(value));
            }
            if let PriceField::Valid(value) = output {
                object.insert("outputPerMillion".to_owned(), model_ops::json_number(value));
            }
            if let PriceField::Valid(value) = cache_read {
                object.insert(
                    "cacheReadPerMillion".to_owned(),
                    model_ops::json_number(value),
                );
            }
            if let PriceField::Valid(value) = cache_write {
                object.insert(
                    "cacheWritePerMillion".to_owned(),
                    model_ops::json_number(value),
                );
            }
            if !tiers_out.is_empty() {
                object.insert("tiers".to_owned(), Value::Array(tiers_out.clone()));
            }
            Some(Value::Object(object))
        } else {
            None
        };
        (price, price_invalid, price_dirty)
    }

    pub fn validate(&self, provider: &GatewayProviderConfig) -> ModelFormValidation {
        let trimmed = self.name.trim();
        let duplicate_name = !trimmed.is_empty()
            && model_ops::model_name_taken(provider.models_slice(), trimmed, self.original());
        let output_types_empty = self.output_types.is_empty();
        let (_, price_invalid, _) = self.parse_price();
        let can_confirm =
            !price_invalid && !output_types_empty && !trimmed.is_empty() && !duplicate_name;
        ModelFormValidation {
            duplicate_name,
            output_types_empty,
            price_invalid,
            can_confirm,
        }
    }

    pub fn fields(&self) -> ModelFields {
        let (price, _, _) = self.parse_price();
        let context_window = self
            .context_window
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite() && *value > 0.0);
        let max_output_tokens = self
            .max_output_tokens
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite() && *value > 0.0);
        ModelFields {
            name: self.name.trim().to_owned(),
            context_window,
            max_output_tokens,
            input_types: self.input_types.clone(),
            output_types: self.output_types.clone(),
            capabilities: self.capabilities.clone(),
            api_format: self.api_format,
            decision_api_format: self.decision_api_format,
            touch_chat_binding: self.touch_chat_binding,
            touch_decision_binding: self.touch_decision_binding,
            price,
        }
    }

    pub fn toggle_input_type(&mut self, value: &str, checked: bool) {
        if value == "text" {
            if !self.input_types.iter().any(|item| item == "text") {
                self.input_types.insert(0, "text".to_owned());
            }
            return;
        }
        self.smart_edits.input_types = true;
        if checked {
            if !self.input_types.iter().any(|item| item == value) {
                self.input_types.push(value.to_owned());
            }
        } else {
            self.input_types.retain(|item| item != value);
        }
        // 文本恒选（锁定项）。
        if !self.input_types.iter().any(|item| item == "text") {
            self.input_types.insert(0, "text".to_owned());
        }
    }

    pub fn toggle_output_type(&mut self, value: &str, checked: bool) {
        self.smart_edits.output_types = true;
        if checked {
            if !self.output_types.iter().any(|item| item == value) {
                self.output_types.push(value.to_owned());
            }
        } else {
            self.output_types.retain(|item| item != value);
        }
    }

    pub fn toggle_capability(&mut self, value: &str, checked: bool) {
        self.smart_edits.capabilities = true;
        if checked {
            if !self.capabilities.iter().any(|item| item == value) {
                self.capabilities.push(value.to_owned());
            }
        } else {
            self.capabilities.retain(|item| item != value);
        }
    }

    /// 切币种即换数值（避免「9 元」误存成 9 美元）。
    pub fn switch_currency(&mut self, next: PriceCurrency, rate: f64) {
        if next == self.price_currency {
            return;
        }
        let from = self.price_currency.as_str();
        let to = next.as_str();
        self.price_currency = next;
        self.price_input = model_ops::convert_price_text(&self.price_input, from, to, rate);
        self.price_output = model_ops::convert_price_text(&self.price_output, from, to, rate);
        self.price_cache_read =
            model_ops::convert_price_text(&self.price_cache_read, from, to, rate);
        self.price_cache_write =
            model_ops::convert_price_text(&self.price_cache_write, from, to, rate);
        for tier in &mut self.price_tiers {
            tier.input = model_ops::convert_price_text(&tier.input, from, to, rate);
            tier.output = model_ops::convert_price_text(&tier.output, from, to, rate);
            tier.cache_read = model_ops::convert_price_text(&tier.cache_read, from, to, rate);
            tier.cache_write = model_ops::convert_price_text(&tier.cache_write, from, to, rate);
        }
    }

    pub fn add_tier(&mut self) {
        if self.price_tiers.len() < 4 {
            self.price_tiers.push(PriceTierDraft::empty());
        }
    }

    pub fn remove_tier(&mut self, index: usize) {
        if index < self.price_tiers.len() {
            self.price_tiers.remove(index);
        }
    }
}

impl ProviderDetailState {
    // -----------------------------------------------------------------------
    // 模型表单
    // -----------------------------------------------------------------------

    pub fn open_add_model(&mut self, provider_id: &str, provider: &GatewayProviderConfig) {
        let (chat_wires, decision_wires) = model_ops::binding_wire_options(provider);
        self.model_form = Some(ModelFormState {
            provider_id: provider_id.to_owned(),
            mode: ModelFormMode::Add,
            name: String::new(),
            smart_edits: SmartFieldEdits::default(),
            smart_matched: false,
            context_window: String::new(),
            max_output_tokens: String::new(),
            input_types: vec!["text".to_owned()],
            output_types: vec!["text".to_owned()],
            capabilities: Vec::new(),
            api_format: None,
            decision_api_format: None,
            binding_tab: BindingTab::Chat,
            touch_chat_binding: !chat_wires.is_empty(),
            touch_decision_binding: !decision_wires.is_empty(),
            chat_wires,
            decision_wires,
            price_currency: PriceCurrency::Cny,
            price_input: String::new(),
            price_output: String::new(),
            price_cache_read: String::new(),
            price_cache_write: String::new(),
            price_tiers: Vec::new(),
            price_tiers_open: false,
        });
    }

    pub fn open_edit_model(
        &mut self,
        provider_id: &str,
        provider: &GatewayProviderConfig,
        model: &str,
    ) {
        let (chat_wires, decision_wires) = model_ops::binding_wire_options(provider);
        let (api_format, decision_api_format) = model_ops::model_initial_bindings(provider, model);
        let price = model_ops::model_initial_price(provider, model);
        let price_map = price.as_ref().and_then(Value::as_object);
        let currency = match price_map
            .and_then(|map| map.get("currency"))
            .and_then(Value::as_str)
        {
            Some("USD") => PriceCurrency::Usd,
            _ => PriceCurrency::Cny,
        };
        let tiers: Vec<PriceTierDraft> = price_map
            .and_then(|map| map.get("tiers"))
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_object)
                    .map(|tier| PriceTierDraft {
                        above_tokens: value_number_text(tier.get("aboveTokens")),
                        input: value_number_text(tier.get("inputPerMillion")),
                        output: value_number_text(tier.get("outputPerMillion")),
                        cache_read: value_number_text(tier.get("cacheReadPerMillion")),
                        cache_write: value_number_text(tier.get("cacheWritePerMillion")),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let context_window = provider
            .model_context_window
            .as_ref()
            .and_then(|value| value.get(model))
            .map(|value| value_number_text(Some(value)))
            .unwrap_or_default();
        let max_output_tokens = provider
            .model_max_output_tokens
            .as_ref()
            .and_then(|value| value.get(model))
            .map(|value| value_number_text(Some(value)))
            .unwrap_or_default();
        self.model_form = Some(ModelFormState {
            provider_id: provider_id.to_owned(),
            mode: ModelFormMode::Edit {
                original: model.to_owned(),
            },
            name: model.to_owned(),
            smart_edits: SmartFieldEdits::default(),
            smart_matched: false,
            context_window,
            max_output_tokens,
            input_types: model_ops::model_initial_input_types(provider, model),
            output_types: model_ops::model_initial_output_types(provider, model),
            capabilities: model_ops::model_initial_capabilities(provider, model),
            api_format,
            decision_api_format,
            binding_tab: BindingTab::Chat,
            touch_chat_binding: !chat_wires.is_empty() || api_format.is_some(),
            touch_decision_binding: !decision_wires.is_empty() || decision_api_format.is_some(),
            chat_wires,
            decision_wires,
            price_currency: currency,
            price_input: value_number_text(price_map.and_then(|map| map.get("inputPerMillion"))),
            price_output: value_number_text(price_map.and_then(|map| map.get("outputPerMillion"))),
            price_cache_read: value_number_text(
                price_map.and_then(|map| map.get("cacheReadPerMillion")),
            ),
            price_cache_write: value_number_text(
                price_map.and_then(|map| map.get("cacheWritePerMillion")),
            ),
            price_tiers_open: !tiers.is_empty(),
            price_tiers: tiers,
        });
    }

    pub fn close_model_form(&mut self) {
        self.model_form = None;
    }

    pub fn model_form_validation(
        &self,
        provider: &GatewayProviderConfig,
    ) -> Option<ModelFormValidation> {
        self.model_form.as_ref().map(|form| form.validate(provider))
    }

    /// 提交模型表单：成功时等保存回包再关弹窗（S5）；校验失败返回错误文案键。
    pub fn confirm_model_form(&mut self, kernel: &mut ConfigKernel, lang: Lang) -> Option<TextKey> {
        let form = self.model_form.clone()?;
        let validation = {
            let config = kernel.draft()?;
            let provider = find_provider(config, &form.provider_id)?;
            form.validate(provider)
        };
        if !validation.can_confirm {
            return validation
                .duplicate_name
                .then_some(TextKey::ModelNameAlreadyExists);
        }
        let fields = form.fields();
        let mut changed = false;
        kernel.edit_action(|config| {
            changed = match &form.mode {
                ModelFormMode::Add => model_ops::add_model(config, &form.provider_id, &fields),
                ModelFormMode::Edit { original } => {
                    model_ops::update_model(config, &form.provider_id, original, &fields)
                }
            };
        });
        if !changed {
            return Some(TextKey::ModelNameAlreadyExists);
        }
        self.pending_close = Some(PendingClose::ModelForm);
        if matches!(form.mode, ModelFormMode::Add) {
            self.pending_success_toast = Some(ToastMessage::Text(format!(
                "{} {}",
                t(lang, TextKey::Added),
                fields.name
            )));
        }
        None
    }

    /// 删除模型（直接保存，无确认）；成功提示挂在保存回包之后（S5）。
    pub fn remove_model(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        provider_name: Option<&str>,
        model: &str,
        lang: Lang,
    ) -> bool {
        let Some(mut probe) = kernel.draft().cloned() else {
            return false;
        };
        if !model_ops::remove_model(&mut probe, provider_id, model) {
            return false;
        }
        kernel.edit_action(|config| {
            model_ops::remove_model(config, provider_id, model);
        });
        let full = match provider_name.filter(|name| !name.trim().is_empty()) {
            Some(name) => format!("{name}/{model}"),
            None => model.to_owned(),
        };
        self.pending_success_toast = Some(ToastMessage::Text(format!(
            "{} {full}",
            t(lang, TextKey::Removed)
        )));
        true
    }
}
