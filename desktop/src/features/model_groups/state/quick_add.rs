use super::*;

impl ModelGroupsUiState {
    // ---- 快捷添加弹窗 ----

    pub fn open_quick_add(&mut self) {
        self.quick_add_open = true;
        self.quick_model.clear();
        self.quick_selected.clear();
    }

    pub fn close_quick_add(&mut self) {
        self.quick_add_open = false;
        self.quick_model.clear();
        self.quick_selected.clear();
    }

    pub fn pick_quick_model(&mut self, providers: &[GatewayProviderConfig], model_name: &str) {
        self.quick_model = model_name.to_owned();
        self.quick_selected = providers_serving_model(providers, model_name)
            .into_iter()
            .map(provider_key)
            .collect();
    }

    pub fn toggle_quick_provider(&mut self, key: &str, checked: bool) {
        self.quick_selected.retain(|item| item != key);
        if checked {
            self.quick_selected.push(key.to_owned());
        }
    }

    pub fn quick_provider_keys(&self, providers: &[GatewayProviderConfig]) -> Vec<String> {
        providers_serving_model(providers, &self.quick_model)
            .into_iter()
            .map(provider_key)
            .collect()
    }

    /// 应用快捷添加：按勾选的供应商各加一条同名模型目标。
    pub fn confirm_quick_add(
        &mut self,
        kernel: &mut ConfigKernel,
        providers: &[GatewayProviderConfig],
    ) -> bool {
        let model_name = self.quick_model.trim().to_owned();
        let pairs: Vec<(String, String)> = providers_serving_model(providers, &model_name)
            .into_iter()
            .filter(|provider| self.quick_selected.contains(&provider_key(provider)))
            .map(|provider| {
                let model = provider
                    .models_slice()
                    .iter()
                    .find(|candidate| candidate.trim().to_lowercase() == model_name.to_lowercase())
                    .cloned()
                    .unwrap_or_else(|| model_name.clone());
                (provider_key(provider), model)
            })
            .collect();
        let committed = self.add_targets_for_pairs(kernel, &pairs);
        self.close_quick_add();
        committed
    }
}
