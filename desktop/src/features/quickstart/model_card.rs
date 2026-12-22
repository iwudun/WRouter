//! 模型卡片（对齐现版 `ProviderModelCardMetadata` / `model-modality` /
//! `model-token-limits`）：名称复制 + 共用元信息行（模态图标、Token 限制、
//! 协议 / 决策徽标与价格明细）。

use cpui::{Style, Ui};
use wr_viewmodel::dto::providers::GatewayProviderConfig;
use wr_viewmodel::format::NumberUnitLocale;

use crate::features::quickstart::copy::{copy_button, is_copied};
use crate::features::quickstart::state::QuickstartUiState;
use crate::ui::i18n::{Lang, TextKey, t};

/// 模型卡片：完整模型名 + 复制按钮 + 元信息行。返回是否点击了复制。
pub fn render(
    ui: &mut Ui<'_>,
    lang: Lang,
    locale: NumberUnitLocale,
    state: &QuickstartUiState,
    provider: &GatewayProviderConfig,
    model: &str,
    full_name: &str,
) -> bool {
    let theme = ui.theme();
    let copied_key = format!("model:{full_name}");
    let copied = is_copied(state, &copied_key);
    let mut copy_clicked = false;
    ui.container(
        Style::column()
            .w_fill()
            .min_h(76.0)
            .gap(8.0)
            .px(12.0)
            .py(8.0)
            .rounded(theme.radius)
            .border(1.0, theme.border.alpha(0.6))
            .justify_center()
            .bg(theme.background),
    )
    .children(|ui| {
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(4.0)
            .children(|ui| {
                ui.text(full_name)
                    .text_size(12.5)
                    .font_medium()
                    .truncate()
                    .w_fill()
                    .tooltip(full_name);
                let aria = format!("{} {}", t(lang, TextKey::Copy), full_name);
                if copy_button(ui, lang, copied, false, aria, t(lang, TextKey::Copy)) {
                    copy_clicked = true;
                }
            });
        crate::widgets::model_meta::model_metadata_row(ui, lang, locale, provider, model, true);
    });
    copy_clicked
}
