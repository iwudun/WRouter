use super::*;

// ---------------------------------------------------------------------------
// 密钥池
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InlineKeyField {
    Label,
    ApiKey,
    Weight,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InlineKeyEdit {
    pub account_id: String,
    pub field: InlineKeyField,
    pub draft: String,
    pub revealed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AddKeyState {
    pub provider_id: String,
    pub label: String,
    pub api_key: String,
    pub weight: String,
    pub revealed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddKeyValidation {
    pub duplicate_label: bool,
    pub missing_key: bool,
    pub weight_invalid: bool,
    pub can_save: bool,
}

impl ProviderDetailState {
    // -----------------------------------------------------------------------
    // 密钥池
    // -----------------------------------------------------------------------

    pub(super) fn ensure_stats(
        &mut self,
        provider_id: &str,
        account_count: usize,
    ) -> Option<ProvidersAction> {
        if account_count == 0 {
            self.stats_provider_id = None;
            self.stats_account_count = 0;
            self.stats.clear();
            self.stats_loading = false;
            self.stats_error = None;
            self.stats_force_refresh = false;
            return None;
        }
        let provider_changed = self.stats_provider_id.as_deref() != Some(provider_id);
        if !provider_changed
            && self.stats_account_count == account_count
            && !self.stats_force_refresh
        {
            return None;
        }
        if provider_changed {
            self.stats.clear();
            self.stats_error = None;
        }
        self.stats_provider_id = Some(provider_id.to_owned());
        self.stats_account_count = account_count;
        self.stats_force_refresh = false;
        self.stats_loading = true;
        self.stats_seq = self.stats_seq.wrapping_add(1);
        Some(ProvidersAction::FetchCredentialStats {
            provider_id: provider_id.to_owned(),
            seq: self.stats_seq,
        })
    }

    /// 手动刷新凭据统计（按钮点击）。
    pub fn refresh_stats(&mut self, provider_id: &str) -> Option<ProvidersAction> {
        if self.stats_provider_id.as_deref() != Some(provider_id) {
            self.stats_provider_id = Some(provider_id.to_owned());
        }
        self.stats_error = None;
        self.stats_loading = true;
        self.stats_seq = self.stats_seq.wrapping_add(1);
        Some(ProvidersAction::FetchCredentialStats {
            provider_id: provider_id.to_owned(),
            seq: self.stats_seq,
        })
    }

    /// 落地凭据统计回包：过期丢弃；失败保留旧值并记录原因。
    pub fn apply_stats_result(
        &mut self,
        provider_id: &str,
        seq: u64,
        result: Result<ProviderCredentialStats, String>,
    ) {
        if seq != self.stats_seq || self.stats_provider_id.as_deref() != Some(provider_id) {
            return;
        }
        self.stats_loading = false;
        match result {
            Ok(stats) => {
                let mut next = HashMap::new();
                if let Some(entry) = stats
                    .providers
                    .iter()
                    .find(|entry| entry.provider_id == provider_id)
                {
                    for account in &entry.accounts {
                        next.insert(account.account_id.clone(), account.clone());
                    }
                }
                self.stats = next;
                self.stats_fetched_at_ms = crate::runtime::now_ms() as f64;
                self.stats_error = None;
            }
            Err(message) => {
                self.stats_error = Some(message);
            }
        }
    }

    pub fn set_credential_mode(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        mode: ProviderKeyMode,
    ) -> bool {
        let mut changed = false;
        kernel.edit_action(|config| {
            changed = credential_ops::set_provider_credential_mode(config, provider_id, mode);
        });
        changed
    }

    pub fn pick_fixed_key(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        account_id: &str,
    ) -> bool {
        let mut changed = false;
        kernel.edit_action(|config| {
            changed = credential_ops::set_provider_fixed_key(config, provider_id, account_id);
        });
        changed
    }

    /// 行内开关：固定模式开启走单次固定键切换；其余直接改该行 enabled。
    pub fn toggle_account_enabled(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        fixed_mode: bool,
        accounts: &[ProviderCredentialConfig],
        account_id: &str,
        enabled: bool,
    ) -> bool {
        if fixed_mode && enabled {
            return self.pick_fixed_key(kernel, provider_id, account_id);
        }
        let mut next = accounts.to_vec();
        let Some(account) = next
            .iter_mut()
            .find(|account| account.id.as_deref() == Some(account_id))
        else {
            return false;
        };
        if account.enabled == Some(enabled) {
            return false;
        }
        account.enabled = Some(enabled);
        let mut changed = false;
        kernel.edit_action(|config| {
            changed = credential_ops::set_provider_accounts(config, provider_id, next.clone());
        });
        changed
    }

    pub fn start_inline_key_edit(
        &mut self,
        accounts: &[ProviderCredentialConfig],
        account_id: &str,
        field: InlineKeyField,
    ) {
        let Some(account) = accounts
            .iter()
            .find(|account| account.id.as_deref() == Some(account_id))
        else {
            return;
        };
        let draft = match field {
            InlineKeyField::Label => account.label.clone().unwrap_or_default(),
            InlineKeyField::ApiKey => account.api_key.clone().unwrap_or_default(),
            InlineKeyField::Weight => number_text(account.weight.unwrap_or(1.0)),
        };
        self.inline_key_edit = Some(InlineKeyEdit {
            account_id: account_id.to_owned(),
            field,
            draft,
            revealed: false,
        });
        self.inline_key_pending_blur = false;
    }

    pub fn cancel_inline_key_edit(&mut self) {
        self.inline_key_edit = None;
        self.inline_key_pending_blur = false;
    }

    pub fn toggle_inline_reveal(&mut self) {
        if let Some(edit) = self.inline_key_edit.as_mut() {
            edit.revealed = !edit.revealed;
        }
    }

    pub fn inline_edit_duplicate_label(&self, accounts: &[ProviderCredentialConfig]) -> bool {
        let Some(edit) = self.inline_key_edit.as_ref() else {
            return false;
        };
        if edit.field != InlineKeyField::Label {
            return false;
        }
        let trimmed = edit.draft.trim();
        !trimmed.is_empty()
            && accounts.iter().any(|account| {
                account.id.as_deref() != Some(edit.account_id.as_str())
                    && account.label.as_deref().unwrap_or("").trim() == trimmed
            })
    }

    pub fn inline_edit_weight_valid(&self) -> bool {
        let Some(edit) = self.inline_key_edit.as_ref() else {
            return true;
        };
        edit.field != InlineKeyField::Weight || credential_ops::parse_weight(&edit.draft).is_some()
    }

    pub fn inline_edit_can_save(&self, accounts: &[ProviderCredentialConfig]) -> bool {
        !self.inline_edit_duplicate_label(accounts) && self.inline_edit_weight_valid()
    }

    /// 行内编辑提交（失焦 / 回车 / 保存按钮）：校验不过返回 `false` 并保持编辑态。
    pub fn commit_inline_key_edit(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        accounts: &[ProviderCredentialConfig],
    ) -> bool {
        self.inline_key_pending_blur = false;
        let Some(edit) = self.inline_key_edit.clone() else {
            return false;
        };
        if !self.inline_edit_can_save(accounts) {
            return false;
        }
        let Some(index) = accounts
            .iter()
            .position(|account| account.id.as_deref() == Some(edit.account_id.as_str()))
        else {
            self.cancel_inline_key_edit();
            return false;
        };
        let mut next = accounts.to_vec();
        let account = &mut next[index];
        let changed = match edit.field {
            InlineKeyField::Label => {
                let trimmed = edit.draft.trim();
                let next_label = (!trimmed.is_empty()).then(|| trimmed.to_owned());
                if next_label == account.label {
                    false
                } else {
                    account.label = next_label;
                    true
                }
            }
            InlineKeyField::ApiKey => {
                let trimmed = edit.draft.trim();
                // 空值保留原密钥（旧语义：不更新）。
                if trimmed.is_empty() || account.api_key.as_deref() == Some(trimmed) {
                    false
                } else {
                    account.api_key = Some(trimmed.to_owned());
                    true
                }
            }
            InlineKeyField::Weight => match credential_ops::parse_weight(&edit.draft) {
                Some(value) if account.weight != Some(value) => {
                    account.weight = Some(value);
                    true
                }
                _ => false,
            },
        };
        self.cancel_inline_key_edit();
        if !changed {
            return false;
        }
        let mut applied = false;
        kernel.edit_action(|config| {
            applied = credential_ops::set_provider_accounts(config, provider_id, next.clone());
        });
        applied
    }

    pub fn open_add_key_dialog(
        &mut self,
        provider_id: &str,
        accounts: &[ProviderCredentialConfig],
        lang: Lang,
    ) {
        self.add_key_dialog = Some(AddKeyState {
            provider_id: provider_id.to_owned(),
            label: next_provider_account_label(accounts, t(lang, TextKey::Key)),
            api_key: String::new(),
            weight: "1".to_owned(),
            revealed: false,
        });
    }

    pub fn close_add_key_dialog(&mut self) {
        self.add_key_dialog = None;
    }

    pub fn add_key_validation(
        &self,
        accounts: &[ProviderCredentialConfig],
        fixed_mode: bool,
    ) -> Option<AddKeyValidation> {
        let dialog = self.add_key_dialog.as_ref()?;
        let label = dialog.label.trim();
        let duplicate_label = !label.is_empty()
            && accounts
                .iter()
                .any(|account| account.label.as_deref().unwrap_or("").trim() == label);
        let missing_key = dialog.api_key.trim().is_empty();
        let weight_invalid = !fixed_mode && credential_ops::parse_weight(&dialog.weight).is_none();
        Some(AddKeyValidation {
            duplicate_label,
            missing_key,
            weight_invalid,
            can_save: !duplicate_label && !missing_key && !weight_invalid,
        })
    }

    /// 确认添加密钥：写完整账号行；成功提示与关弹窗等保存回包（S5）。
    pub fn confirm_add_key(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        accounts: &[ProviderCredentialConfig],
        fixed_mode: bool,
        lang: Lang,
    ) -> bool {
        let Some(dialog) = self.add_key_dialog.clone() else {
            return false;
        };
        if dialog.provider_id != provider_id {
            return false;
        }
        let Some(validation) = self.add_key_validation(accounts, fixed_mode) else {
            return false;
        };
        if !validation.can_save {
            return false;
        }
        let label = match dialog.label.trim() {
            "" => next_provider_account_label(accounts, t(lang, TextKey::Key)),
            trimmed => trimmed.to_owned(),
        };
        let weight = if fixed_mode {
            None
        } else {
            credential_ops::parse_weight(&dialog.weight)
        };
        let account = credential_ops::build_new_account(
            accounts,
            label.clone(),
            dialog.api_key.trim().to_owned(),
            weight,
            fixed_mode,
        );
        let mut next = accounts.to_vec();
        next.push(account);
        let mut applied = false;
        kernel.edit_action(|config| {
            applied = credential_ops::set_provider_accounts(config, provider_id, next.clone());
        });
        if applied {
            self.pending_close = Some(PendingClose::AddKey);
            self.pending_success_toast = Some(ToastMessage::Text(format!(
                "{} {label}",
                t(lang, TextKey::Added)
            )));
        }
        applied
    }

    pub fn request_delete_key(&mut self, account_id: &str) {
        self.delete_key_id = Some(account_id.to_owned());
    }

    pub fn cancel_delete_key(&mut self) {
        self.delete_key_id = None;
    }

    pub fn confirm_delete_key(
        &mut self,
        kernel: &mut ConfigKernel,
        provider_id: &str,
        accounts: &[ProviderCredentialConfig],
        lang: Lang,
    ) -> bool {
        let Some(account_id) = self.delete_key_id.clone() else {
            return false;
        };
        let Some(account) = accounts
            .iter()
            .find(|account| account.id.as_deref() == Some(account_id.as_str()))
        else {
            self.delete_key_id = None;
            return false;
        };
        let label = account
            .label
            .clone()
            .filter(|label| !label.trim().is_empty())
            .unwrap_or_else(|| account_id.clone());
        let next: Vec<ProviderCredentialConfig> = accounts
            .iter()
            .filter(|account| account.id.as_deref() != Some(account_id.as_str()))
            .cloned()
            .collect();
        let mut applied = false;
        kernel.edit_action(|config| {
            applied = credential_ops::set_provider_accounts(config, provider_id, next.clone());
        });
        self.delete_key_id = None;
        if applied {
            self.pending_success_toast = Some(ToastMessage::Text(format!(
                "{} {label}",
                t(lang, TextKey::Removed)
            )));
        }
        applied
    }

    /// 清除冷却：一次只处理一个账号；失败就地提示并检查回执 `cleared`（U4）。
    pub fn start_clear_cooldown(
        &mut self,
        provider_id: &str,
        account_id: &str,
    ) -> Option<ProvidersAction> {
        if self.clearing_account.is_some() {
            return None;
        }
        self.clear_cooldown_error = None;
        self.clearing_account = Some(account_id.to_owned());
        self.clear_seq = self.clear_seq.wrapping_add(1);
        Some(ProvidersAction::ClearCredentialCooldown {
            provider_id: provider_id.to_owned(),
            account_id: account_id.to_owned(),
            seq: self.clear_seq,
        })
    }

    pub fn apply_clear_cooldown_result(
        &mut self,
        provider_id: &str,
        account_id: &str,
        seq: u64,
        result: Result<ClearCredentialCooldownResult, String>,
        lang: Lang,
    ) {
        if seq != self.clear_seq {
            return;
        }
        self.clearing_account = None;
        match result {
            Ok(receipt)
                if credential_ops::cooldown_cleared(&receipt, account_id)
                    && receipt.provider_id == provider_id =>
            {
                self.clear_cooldown_error = None;
                self.success_toast = Some(ToastMessage::Key(TextKey::CooldownCleared));
                self.stats_force_refresh = true;
            }
            Ok(_) => {
                self.clear_cooldown_error = Some((
                    account_id.to_owned(),
                    t(lang, TextKey::FailedToClearCooldown).to_owned(),
                ));
            }
            Err(message) => {
                self.clear_cooldown_error = Some((account_id.to_owned(), message));
            }
        }
    }
}
