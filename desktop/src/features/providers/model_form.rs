//! 模型新增 / 编辑弹窗（P7 方案 §11）：名称、协议绑定（聊天 / 决策）、
//! 上下文窗口与最大输出、输入 / 输出类型、模型能力、定价与长上下文分档。
//!
//! 重名 / 空名 / 输出类型为空 / 价格非法时就地提示并禁用确认；保存成功后等
//! `saveConfig` 回包再关弹窗，失败保留现场（S5）。

use crate::ui::components::select::UiSelectExt;
use cpui::{Side, Style, Ui};
use wr_viewmodel::dto::config::AppConfig;
use wr_viewmodel::dto::providers::{GatewayProviderConfig, ProviderEndpointProtocol as Wire};

use crate::features::config::ConfigKernel;
use crate::features::providers::ProvidersContext;
use crate::features::providers::detail::{
    BindingTab, ModelFormState, ModelFormValidation, PriceCurrency, ProviderDetailState,
};
use crate::features::providers::endpoints::wire_label;
use crate::ui::components::dialog::close_dialog_button;
use crate::ui::components::field::field_label_hint;
use crate::ui::components::surface;
use crate::ui::feedback;
use crate::ui::i18n::{Lang, TextKey, t};

pub const MODEL_FORM_DIALOG_KEY: &str = "provider-model-form";

fn model_form_basics(
    ui: &mut Ui<'_>,
    form: &mut ModelFormState,
    validation: &ModelFormValidation,
    editable: bool,
    lang: Lang,
) {
    // 模型名称。
    let name_label = t(lang, TextKey::ModelName).to_owned();
    let name_error = validation
        .duplicate_name
        .then(|| t(lang, TextKey::ModelNameAlreadyExists).to_owned());
    ui.field(name_label.clone())
        .when_some(name_error, |field, error| field.error(error))
        .children(|ui| {
            ui.row()
                .w_fill()
                .items_center()
                .gap(8.0)
                .pr(8.0)
                .children(|ui| {
                    ui.container(Style::row().w_fill().min_w(0.0))
                        .children(|ui| {
                            let response = {
                                let widget = ui
                                    .text_input(&mut form.name)
                                    .w_fill()
                                    .disabled(!editable)
                                    .aria_label(name_label.clone())
                                    .placeholder(name_label);
                                widget.response()
                            };
                            if response.changed() {
                                form.sync_name_match();
                            }
                        });
                    if form.smart_matched {
                        ui.badge(t(lang, TextKey::SmartConfigMatched));
                    }
                });
        });

    // 协议绑定（单端点供应商也显示）。
    if !form.chat_wires.is_empty() || !form.decision_wires.is_empty() {
        binding_section(ui, form, editable, lang);
    }

    // 上下文窗口 / 最大输出。
    let context_label = t(lang, TextKey::ContextWindow).to_owned();
    ui.field(context_label.clone()).children(|ui| {
        let response = {
            let widget = ui
                .text_input(&mut form.context_window)
                .w_fill()
                .disabled(!editable)
                .aria_label(context_label)
                .placeholder("1000000");
            widget.response()
        };
        if response.changed() {
            form.smart_edits.context_window = true;
        }
    });
    let max_label = t(lang, TextKey::MaxOutputTokens).to_owned();
    ui.field(max_label.clone()).children(|ui| {
        let response = {
            let widget = ui
                .text_input(&mut form.max_output_tokens)
                .w_fill()
                .disabled(!editable)
                .aria_label(max_label)
                .placeholder("128000");
            widget.response()
        };
        if response.changed() {
            form.smart_edits.max_output_tokens = true;
        }
    });
}

/// 带边框的复选芯片：视觉对齐旧版大号可点选项，内部仍是可访问 checkbox。
fn check_chip(ui: &mut Ui<'_>, checked: &mut bool, label: String, editable: bool) -> bool {
    let theme = ui.theme();
    let active = *checked;
    let mut container = ui.container(
        Style::row()
            .items_center()
            .px(9.0)
            .py(4.0)
            .rounded(theme.radius)
            .border(
                1.0,
                if active {
                    theme.accent.alpha(0.5)
                } else {
                    theme.border.alpha(0.8)
                },
            )
            .bg(if active {
                theme.accent.alpha(0.12)
            } else {
                theme.muted.alpha(0.15)
            }),
    );
    if editable {
        container = container.hover(move |style| style.bg(theme.muted.alpha(0.35)));
    }
    let mut next = *checked;
    let (inner_changed, response) = container
        .children_with_response(|ui| ui.checkbox(&mut next, label).disabled(!editable).changed());
    let mut changed = inner_changed;
    if !changed && editable && response.clicked() {
        next = !next;
        changed = true;
    }
    if changed {
        *checked = next;
    }
    changed
}

fn model_form_types(
    ui: &mut Ui<'_>,
    form: &mut ModelFormState,
    validation: &ModelFormValidation,
    editable: bool,
    lang: Lang,
) {
    let theme = ui.theme();
    // 输入类型（文本恒选锁定）。
    section_header(ui, t(lang, TextKey::InputTypes), None, lang);
    ui.row().w_fill().flex_wrap().gap(8.0).children(|ui| {
        let mut text_checked = true;
        let _ = check_chip(
            ui,
            &mut text_checked,
            t(lang, TextKey::Text).to_owned(),
            false,
        );
        for (value, label_key) in [("image", TextKey::Image), ("video", TextKey::Video)] {
            let mut checked = form.input_types.iter().any(|item| item == value);
            if check_chip(ui, &mut checked, t(lang, label_key).to_owned(), editable) {
                form.toggle_input_type(value, checked);
            }
        }
    });

    // 输出类型（至少选一项）。
    section_header(
        ui,
        t(lang, TextKey::OutputTypes),
        Some(t(
            lang,
            TextKey::DescribesModelOutputsItDoesNotDetermineTheAPIOperationOrRoute,
        )),
        lang,
    );
    if validation.output_types_empty {
        ui.text(t(lang, TextKey::SelectAtLeastOneOutputType).to_owned())
            .text_size(10.5)
            .text_color(theme.danger);
    }
    ui.row().w_fill().flex_wrap().gap(8.0).children(|ui| {
        for (value, label_key) in [
            ("text", TextKey::Text),
            ("image", TextKey::Image),
            ("video", TextKey::Video),
            ("audio", TextKey::Audio),
            ("vector", TextKey::Vector),
        ] {
            let mut checked = form.output_types.iter().any(|item| item == value);
            if check_chip(ui, &mut checked, t(lang, label_key).to_owned(), editable) {
                form.toggle_output_type(value, checked);
            }
        }
    });

    // 模型能力。
    section_header(
        ui,
        t(lang, TextKey::ModelCapabilities),
        Some(t(
            lang,
            TextKey::DeclarativeOnlyVisionIsDerivedFromTheImageInputType,
        )),
        lang,
    );
    ui.row().w_fill().flex_wrap().gap(8.0).children(|ui| {
        for (value, label_key) in [
            ("toolCall", TextKey::ToolCalling),
            ("reasoning", TextKey::Reasoning),
            ("structuredOutput", TextKey::StructuredOutput),
            ("streaming", TextKey::StreamingOutput),
        ] {
            let mut checked = form.capabilities.iter().any(|item| item == value);
            if check_chip(ui, &mut checked, t(lang, label_key).to_owned(), editable) {
                form.toggle_capability(value, checked);
            }
        }
    });
}

fn model_form_footer(
    ui: &mut Ui<'_>,
    form: &ModelFormState,
    validation: &ModelFormValidation,
    editable: bool,
    is_edit: bool,
    lang: Lang,
) -> (bool, bool, bool) {
    let mut close = false;
    let mut confirm = false;
    let mut smart_config = false;
    let smart_enabled = form.can_apply_smart_config() && editable;
    ui.row()
        .w_fill()
        .items_center()
        .justify_between()
        .gap(8.0)
        .children(|ui| {
            // 禁用按钮的 response.hovered 恒为 false 且被标为 passive 不进 hits，
            // 直接用按钮 .tooltip() 鼠标悬停不弹；改由非禁用外层容器锚定，并用 focus_trigger
            // 兼顾键盘聚焦（只挂这一处浮窗，避免双层 tooltip）。
            let (button_response, anchor) = ui
                .container(Style::row().items_center())
                .children_with_response(|ui| {
                    ui.button(t(lang, TextKey::SmartConfig))
                        .outline()
                        .small()
                        .disabled(!smart_enabled)
                        .focusable_when_disabled(true)
                        .response()
                });
            if button_response.clicked() {
                smart_config = true;
            }
            ui.tooltip_with(&anchor, t(lang, TextKey::SmartConfigHint))
                .side(Side::Top)
                .focus_trigger(&button_response);
            ui.row().items_center().gap(8.0).children(|ui| {
                if ui.button(t(lang, TextKey::Cancel)).outline().clicked() {
                    close = true;
                }
                let confirm_label = if is_edit {
                    t(lang, TextKey::Save)
                } else {
                    t(lang, TextKey::Add)
                };
                if ui
                    .button(confirm_label)
                    .primary()
                    .disabled(!validation.can_confirm || !editable)
                    .clicked()
                {
                    confirm = true;
                }
            });
        });
    (close, confirm, smart_config)
}

#[allow(clippy::too_many_arguments)]
pub fn view(
    ui: &mut Ui<'_>,
    state: &mut ProviderDetailState,
    kernel: &mut ConfigKernel,
    config: &AppConfig,
    provider: &GatewayProviderConfig,
    editable: bool,
    ctx: &ProvidersContext,
) {
    if state.model_form.is_none() {
        if ui.is_dialog_open(MODEL_FORM_DIALOG_KEY) {
            ui.close_dialog(MODEL_FORM_DIALOG_KEY);
        }
        return;
    }
    let lang = ctx.lang;
    let Some(validation) = state.model_form_validation(provider) else {
        return;
    };
    let is_edit = state.model_form.as_ref().is_some_and(|form| form.is_edit());
    let mut close = false;
    let mut confirm = false;
    let mut smart_config = false;
    let rate = config.cost.usd_cny_rate;

    ui.open_dialog(MODEL_FORM_DIALOG_KEY);
    let _ = ui
        .dialog(MODEL_FORM_DIALOG_KEY)
        .title(
            t(
                lang,
                if is_edit {
                    TextKey::EditModel
                } else {
                    TextKey::AddModel
                },
            )
            .to_owned(),
        )
        .children(|ui| {
            close |= close_dialog_button(ui, lang);
            let Some(form) = state.model_form.as_mut() else {
                return;
            };
            ui.scroll().w_fill().max_h(560.0).children(|ui| {
                ui.column().w_fill().min_w(0.0).gap(10.0).children(|ui| {
                    model_form_basics(ui, form, &validation, editable, lang);
                    model_form_types(ui, form, &validation, editable, lang);
                    // 定价（币种分段 + 四项单价 + 分档）。
                    pricing_section(ui, form, validation.price_invalid, editable, lang, rate);
                });
            });

            let (footer_close, footer_confirm, footer_smart) =
                model_form_footer(ui, form, &validation, editable, is_edit, lang);
            close |= footer_close;
            confirm |= footer_confirm;
            smart_config |= footer_smart;
        });
    if ui.dialog_dismissed(MODEL_FORM_DIALOG_KEY) {
        close = true;
    }
    if close {
        state.close_model_form();
        ui.close_dialog(MODEL_FORM_DIALOG_KEY);
    } else {
        if smart_config && let Some(form) = state.model_form.as_mut() {
            form.apply_smart_config();
        }
        if confirm && let Some(key) = state.confirm_model_form(kernel, lang) {
            ui.toast(t(lang, key))
                .danger()
                .duration(feedback::TOAST_DURATION);
        }
    }
}

fn section_header(ui: &mut Ui<'_>, title: &str, hint: Option<&str>, _lang: Lang) {
    ui.row().items_center().gap(4.0).children(|ui| {
        ui.text(title.to_owned()).text_size(12.0).font_medium();
        if let Some(hint) = hint {
            field_label_hint(ui, hint);
        }
    });
}

fn binding_section(ui: &mut Ui<'_>, form: &mut ModelFormState, editable: bool, lang: Lang) {
    ui.column().w_fill().min_w(0.0).gap(6.0).children(|ui| {
        ui.row()
            .w_fill()
            .items_center()
            .justify_between()
            .gap(8.0)
            .children(|ui| {
                ui.row().items_center().gap(4.0).children(|ui| {
                    ui.text(t(lang, TextKey::ProtocolBinding).to_owned())
                        .text_size(12.0)
                        .font_medium();
                    let hint = if form.binding_tab == BindingTab::Chat {
                        t(
                            lang,
                            TextKey::AutoMatchTheClientProtocolASelectedProtocolTakesPriorityAndUsesI,
                        )
                    } else {
                        t(
                            lang,
                            TextKey::AutoPreferTheDecisionEndpointMatchingTheClientShapeThenTryTheSib,
                        )
                    };
                    field_label_hint(ui, hint);
                });
                let mut tab = form.binding_tab;
                let tab_aria = t(lang, TextKey::ProtocolBinding).to_owned();
                if ui.with_theme(
                    crate::ui::theme::segmented_theme(&ui.theme()),
                    |ui| {
                        ui.segmented(&mut tab)
                            .small()
                            .aria_label(tab_aria)
                            .children(|group| {
                                group.item(BindingTab::Chat, t(lang, TextKey::Chat));
                                group.item(BindingTab::Decision, t(lang, TextKey::Decision));
                            })
                    },
                ) {
                    form.binding_tab = tab;
                }
            });
        match form.binding_tab {
            BindingTab::Chat => {
                let mut value = form
                    .api_format
                    .map(|wire| wire.as_str().to_owned())
                    .unwrap_or_default();
                let mut options = vec![("".to_owned(), t(lang, TextKey::Auto).to_owned())];
                for wire in &form.chat_wires {
                    options.push((wire.as_str().to_owned(), wire_label(lang, *wire)));
                }
                let select_label = t(lang, TextKey::ProtocolBinding).to_owned();
                if ui
                    .select_adaptive(&mut value, &options)
                    .w_fill()
                    .disabled(!editable)
                    .aria_label(select_label)
                    .changed()
                {
                    form.api_format = Wire::parse(&value);
                }
            }
            BindingTab::Decision => {
                let mut value = form
                    .decision_api_format
                    .map(|wire| wire.as_str().to_owned())
                    .unwrap_or_default();
                let mut options = vec![("".to_owned(), t(lang, TextKey::Auto).to_owned())];
                for wire in &form.decision_wires {
                    options.push((wire.as_str().to_owned(), wire_label(lang, *wire)));
                }
                let select_label = t(lang, TextKey::DecisionProtocolBinding).to_owned();
                if ui
                    .select_adaptive(&mut value, &options)
                    .w_fill()
                    .disabled(!editable)
                    .aria_label(select_label)
                    .changed()
                {
                    form.decision_api_format = Wire::parse(&value);
                }
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn price_pair_row(
    ui: &mut Ui<'_>,
    lang: Lang,
    unit: &str,
    editable: bool,
    left_label: TextKey,
    left_value: &mut String,
    left_placeholder: &str,
    right_label: TextKey,
    right_value: &mut String,
    right_placeholder: &str,
) {
    let muted = ui.theme().muted_foreground;
    ui.row().w_fill().min_w(0.0).gap(8.0).children(|ui| {
        price_input_cell(
            ui,
            lang,
            left_label,
            unit,
            left_value,
            left_placeholder,
            editable,
            muted,
        );
        price_input_cell(
            ui,
            lang,
            right_label,
            unit,
            right_value,
            right_placeholder,
            editable,
            muted,
        );
    });
}

fn pricing_header(ui: &mut Ui<'_>, form: &mut ModelFormState, lang: Lang, rate: f64) {
    ui.row()
        .w_fill()
        .items_center()
        .justify_between()
        .gap(8.0)
        .children(|ui| {
            ui.text(t(lang, TextKey::Pricing).to_owned())
                .text_size(12.0)
                .font_medium();
            let mut currency = form.price_currency;
            let aria = t(lang, TextKey::Pricing).to_owned();
            if ui.with_theme(crate::ui::theme::segmented_theme(&ui.theme()), |ui| {
                ui.segmented(&mut currency)
                    .small()
                    .aria_label(aria)
                    .children(|group| {
                        group.item(PriceCurrency::Cny, t(lang, TextKey::CNY));
                        group.item(PriceCurrency::Usd, t(lang, TextKey::USD));
                    })
            }) {
                form.switch_currency(currency, rate);
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn pricing_tier_card(
    ui: &mut Ui<'_>,
    tier: &mut crate::features::providers::detail::PriceTierDraft,
    index: usize,
    unit: &str,
    equals_placeholder: &str,
    editable: bool,
    lang: Lang,
    remove_index: &mut Option<usize>,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    // 阶梯卡叠在同为展示框底色的分组框里，再深一级取 `muted`，否则两层同色。
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .gap(6.0)
            .p(8.0)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(theme.muted),
    )
    .children(|ui| {
        ui.row().w_fill().items_center().gap(6.0).children(|ui| {
            ui.text(t(lang, TextKey::AboveTokens).to_owned())
                .text_size(10.5)
                .text_color(muted);
            let above_label = t(lang, TextKey::AboveTokens).to_owned();
            ui.text_input(&mut tier.above_tokens)
                .w(140.0)
                .disabled(!editable)
                .aria_label(above_label)
                .placeholder("200000")
                .response();
            let remove_label = t(lang, TextKey::RemoveTier).to_owned();
            if ui
                .button("")
                .icon(crate::ui::icons::icon_source("Trash2", muted))
                .icon_only()
                .ghost()
                .small()
                .disabled(!editable)
                .tooltip(remove_label.clone())
                .aria_label(remove_label)
                .clicked()
            {
                *remove_index = Some(index);
            }
        });
        price_pair_row(
            ui,
            lang,
            unit,
            editable,
            TextKey::InputPrice,
            &mut tier.input,
            "0",
            TextKey::OutputPrice,
            &mut tier.output,
            "0",
        );
        price_pair_row(
            ui,
            lang,
            unit,
            editable,
            TextKey::CacheReadPrice,
            &mut tier.cache_read,
            equals_placeholder,
            TextKey::CacheWritePrice,
            &mut tier.cache_write,
            equals_placeholder,
        );
    });
}

fn pricing_tiers(
    ui: &mut Ui<'_>,
    form: &mut ModelFormState,
    unit: &str,
    equals_placeholder: &str,
    editable: bool,
    lang: Lang,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    surface::inset_box(ui, Style::column().w_fill().min_w(0.0)).children(|ui| {
        let tiers_label = t(lang, TextKey::LongContextTiers).to_owned();
        if ui
            .button(tiers_label)
            .ghost()
            .small()
            .icon(crate::ui::icons::icon_source(
                if form.price_tiers_open {
                    "ChevronDown"
                } else {
                    "ChevronRight"
                },
                muted,
            ))
            .clicked()
        {
            form.price_tiers_open = !form.price_tiers_open;
        }
        if form.price_tiers_open {
            ui.separator();
            ui.column()
                .w_fill()
                .min_w(0.0)
                .gap(8.0)
                .p(8.0)
                .children(|ui| {
                    let mut remove_index: Option<usize> = None;
                    for (index, tier) in form.price_tiers.iter_mut().enumerate() {
                        pricing_tier_card(
                            ui,
                            tier,
                            index,
                            unit,
                            equals_placeholder,
                            editable,
                            lang,
                            &mut remove_index,
                        );
                    }
                    if let Some(index) = remove_index {
                        form.price_tiers.remove(index);
                    }
                    if form.price_tiers.len() < 4 {
                        let add_label = t(lang, TextKey::AddTier).to_owned();
                        if ui
                            .button(add_label)
                            .outline()
                            .small()
                            .disabled(!editable)
                            .clicked()
                        {
                            form.price_tiers
                                .push(crate::features::providers::detail::empty_price_tier());
                        }
                    }
                });
        }
    });
}

fn pricing_section(
    ui: &mut Ui<'_>,
    form: &mut ModelFormState,
    price_invalid: bool,
    editable: bool,
    lang: Lang,
    rate: f64,
) {
    let theme = ui.theme();
    pricing_header(ui, form, lang, rate);
    let unit = match form.price_currency {
        PriceCurrency::Cny => t(lang, TextKey::CNY1M).to_owned(),
        PriceCurrency::Usd => t(lang, TextKey::K1M).to_owned(),
    };
    price_pair_row(
        ui,
        lang,
        &unit,
        editable,
        TextKey::InputPrice,
        &mut form.price_input,
        "0",
        TextKey::OutputPrice,
        &mut form.price_output,
        "0",
    );
    let equals_placeholder = t(lang, TextKey::InputPricePlaceholder).to_owned();
    price_pair_row(
        ui,
        lang,
        &unit,
        editable,
        TextKey::CacheReadPrice,
        &mut form.price_cache_read,
        &equals_placeholder,
        TextKey::CacheWritePrice,
        &mut form.price_cache_write,
        &equals_placeholder,
    );
    if price_invalid {
        ui.text(t(lang, TextKey::CheckPricingFields).to_owned())
            .text_size(10.5)
            .text_color(theme.danger);
    }
    pricing_tiers(ui, form, &unit, &equals_placeholder, editable, lang);
}

#[allow(clippy::too_many_arguments)]
fn price_input_cell(
    ui: &mut Ui<'_>,
    lang: Lang,
    label: TextKey,
    unit: &str,
    value: &mut String,
    placeholder: &str,
    editable: bool,
    muted: cpui::Color,
) {
    let label_text = t(lang, label).to_owned();
    ui.column().w_fill().min_w(0.0).gap(2.0).children(|ui| {
        ui.text(label_text.clone())
            .text_size(10.5)
            .text_color(muted);
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(4.0)
            .children(|ui| {
                ui.text_input(value)
                    .w_fill()
                    .disabled(!editable)
                    .aria_label(label_text)
                    .placeholder(placeholder.to_owned())
                    .response();
                ui.text(unit.to_owned()).text_size(10.0).text_color(muted);
            });
    });
}
