//! 设置 · 费用展示子页：展示币种与美元兑人民币汇率。

use crate::ui::components::select::UiSelectExt;
use cpui::Ui;
use wr_viewmodel::format::DisplayCurrency;

use crate::features::config::ConfigKernel;
use crate::features::settings::model::{format_number, parse_positive_number, update_cost};
use crate::features::settings::options;
use crate::features::settings::state::SettingsUiState;
use crate::features::settings::widgets;
use crate::features::settings::{SettingsContext, SettingsOutcome};
use crate::ui::components::surface;
use crate::ui::i18n::{TextKey, t};

pub fn view(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    kernel: &mut ConfigKernel,
    ctx: &SettingsContext<'_>,
    _outcome: &mut SettingsOutcome,
) {
    let lang = ctx.lang;
    widgets::section_header(ui, t(lang, TextKey::CostDisplay), None);
    let editable = kernel.can_edit();
    let Some(config) = kernel.draft().cloned() else {
        surface::card(ui)
            .w_fill()
            .min_w(0.0)
            .p(12.0)
            .children(|ui| widgets::config_missing(ui, lang, kernel.phase()));
        return;
    };
    let cost = config.cost;
    state.rate_text.sync(format_number(cost.usd_cny_rate));
    let now = ui.elapsed();
    surface::card(ui)
        .w_fill()
        .min_w(0.0)
        .p(12.0)
        .children(|ui| {
            ui.grid_cols(if ctx.compact { 1 } else { 2 })
                .w_fill()
                .gap(12.0)
                .children(|ui| {
                    let options = options::currency_options(lang);
                    let mut selected = cost.display_currency.as_str();
                    let changed = ui
                        .field(t(lang, TextKey::DisplayCurrency).to_owned())
                        .children(|ui| {
                            ui.select_adaptive(&mut selected, &options)
                                .disabled(!editable)
                                .aria_label(t(lang, TextKey::DisplayCurrency).to_owned())
                                .changed()
                        });
                    if changed && editable {
                        let currency = if selected == "USD" {
                            DisplayCurrency::Usd
                        } else {
                            DisplayCurrency::Cny
                        };
                        kernel.edit_action(|config| {
                            update_cost(config, |cost| {
                                cost.display_currency = currency;
                            });
                        });
                    }
                    if cost.display_currency == DisplayCurrency::Cny {
                        ui.column().w(220.0).max_w(220.0).gap(4.0).children(|ui| {
                            if let Some(value) = widgets::numeric_field(
                                ui,
                                lang,
                                t(lang, TextKey::USDToCNYRate),
                                &mut state.rate_text,
                                !editable,
                                parse_positive_number,
                            ) {
                                kernel.edit_input(now, |config| {
                                    update_cost(config, |cost| {
                                        cost.usd_cny_rate = value;
                                    });
                                });
                            }
                        });
                    }
                });
        });
}
