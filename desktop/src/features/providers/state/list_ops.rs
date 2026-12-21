use super::*;

impl ProvidersUiState {
    pub fn rows(&self) -> &[ProviderListEntry] {
        &self.cache_rows
    }

    pub fn select(&mut self, key: &str) {
        if self.selected_id.as_deref() != Some(key) {
            self.selected_id = Some(key.to_owned());
            self.reset_provider_scoped();
        }
    }

    pub fn selected_provider<'a>(
        &self,
        config: &'a AppConfig,
    ) -> Option<&'a GatewayProviderConfig> {
        find_provider(config, self.selected_id.as_deref()?)
    }

    // -----------------------------------------------------------------------
    // 列表：添加 / 排序 / 启停 / 删除
    // -----------------------------------------------------------------------

    /// 点击添加：立即写入草稿并排保存；保存回包成功后才选中新条目（S5）。
    /// 保存返回前不再受理第二次点击（重入保护）。
    pub fn add_provider(&mut self, kernel: &mut ConfigKernel, lang: Lang) -> bool {
        if self.pending_created_id.is_some() || !kernel.can_edit() {
            return false;
        }
        let base = t(lang, TextKey::NewProvider);
        let mut created = String::new();
        let applied = kernel.edit_action(|config| {
            created = model::add_provider(config, base);
        });
        if !applied {
            return false;
        }
        self.query.clear();
        self.pending_created_id = Some(created);
        true
    }

    /// `saveConfig` 成功：选中刚创建的供应商并取走挂起的成功提示；P7 的
    /// 弹窗关闭与成功提示同样等回包后再落地（S5）。
    pub fn on_save_success(&mut self, config: Option<&AppConfig>) -> Option<TextKey> {
        if let Some(id) = self.pending_created_id.take()
            && config.is_some_and(|config| find_provider(config, &id).is_some())
        {
            self.selected_id = Some(id);
            self.reset_provider_scoped();
        }
        self.detail.on_save_success();
        if let Some(toast) = self.detail.success_toast.take() {
            self.success_toast = Some(toast);
        }
        self.pending_toast.take()
    }

    /// `saveConfig` 失败：清掉等待中的新增选中与成功提示（内核已回滚并报错）。
    pub fn on_save_failure(&mut self) {
        self.pending_created_id = None;
        self.pending_toast = None;
        self.detail.on_save_failure();
    }

    pub fn reorder_providers(
        &mut self,
        kernel: &mut ConfigKernel,
        ordered_keys: &[String],
    ) -> bool {
        edit_checked(kernel, |config| {
            Ok(model::reorder_providers(config, ordered_keys))
        })
        .unwrap_or(false)
    }

    pub fn set_enabled(&mut self, kernel: &mut ConfigKernel, key: &str, enabled: bool) -> bool {
        edit_checked(kernel, |config| {
            Ok(model::set_provider_enabled(config, key, enabled))
        })
        .unwrap_or(false)
    }

    pub fn request_delete(&mut self, key: &str) {
        self.delete_provider_id = Some(key.to_owned());
    }

    pub fn cancel_delete(&mut self) {
        self.delete_provider_id = None;
    }

    /// 确认删除（按 id）；返回是否已删除。
    pub fn confirm_delete(&mut self, kernel: &mut ConfigKernel) -> bool {
        let Some(key) = self.delete_provider_id.take() else {
            return false;
        };
        if !kernel.can_edit() {
            return false;
        }
        let mut removed = false;
        kernel.edit_action(|config| {
            removed = model::remove_provider(config, &key);
        });
        if removed && self.selected_id.as_deref() == Some(key.as_str()) {
            self.selected_id = None;
            self.reset_provider_scoped();
        }
        removed
    }

    // -----------------------------------------------------------------------
    // 详情：供应商名称（S2 本地缓冲）
    // -----------------------------------------------------------------------

    pub fn cancel_name(&mut self, config: &AppConfig) {
        let Some(selected) = self.selected_id.as_deref() else {
            return;
        };
        self.name_draft = find_provider(config, selected)
            .and_then(|provider| provider.name.clone())
            .unwrap_or_default();
    }

    /// 提交名称（失焦 / 回车）：空、重复、保留名都恢复原值并返回提示键。
    pub fn commit_name(&mut self, kernel: &mut ConfigKernel) -> Option<TextKey> {
        let selected = self.selected_id.clone()?;
        let trimmed = self.name_draft.trim().to_owned();
        let outcome = {
            let config = kernel.draft()?;
            let provider = find_provider(config, &selected)?;
            let current = provider.name.clone().unwrap_or_default();
            if trimmed.is_empty() || trimmed == current {
                Err(None)
            } else {
                match model::validate_provider_name(&config.providers, &selected, &trimmed) {
                    Ok(name) => Ok(name),
                    Err(key) => Err(Some(key)),
                }
            }
        };
        match outcome {
            Ok(name) => {
                kernel.edit_action(|config| {
                    model::set_provider_name(config, &selected, &name);
                });
                self.name_draft = name;
                None
            }
            Err(toast) => {
                if let Some(config) = kernel.draft() {
                    self.cancel_name(config);
                }
                toast
            }
        }
    }
}
