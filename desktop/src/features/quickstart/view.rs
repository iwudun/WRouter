//! 快速开始页视图（方案 §7.1，对齐现版 `quickstart.tsx`）：顶部三步卡片 + 网关
//! 地址 / 路由密钥 / 模型三段面板 + 调用日志引导条。

use cpui::{Style, Ui, accesskit::Role};
use wr_viewmodel::api_keys::{
    ApiKeyExpirationStatus, api_key_expiration_status, create_api_key_list,
};
use wr_viewmodel::common::normalize_display_endpoint;
use wr_viewmodel::dto::{AppConfig, GatewayNetworkEndpoint, GatewayProviderConfig};
use wr_viewmodel::format::NumberUnitLocale;

use crate::features::config::ConfigPhase;
use crate::features::quickstart::copy::{copy_button, copy_value, is_copied, tick_feedback};
use crate::features::quickstart::model_card;
use crate::features::quickstart::state::{QuickstartTab, QuickstartUiState};
use crate::features::shell::Route;
use crate::ui::ClipboardFn;
use crate::ui::components::surface;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

/// 快速开始页的数据输入（只读快照）。
pub struct QuickstartInput<'a> {
    pub lang: Lang,
    pub compact: bool,
    pub number_locale: NumberUnitLocale,
    pub config: Option<&'a AppConfig>,
    pub config_phase: &'a ConfigPhase,
    pub endpoint: &'a str,
    pub network_endpoints: &'a [GatewayNetworkEndpoint],
    pub running: bool,
}

/// 快速开始页产出的意图。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct QuickstartOutcome {
    pub navigate: Option<Route>,
}

struct StepDef {
    tab: QuickstartTab,
    step: u8,
    icon: &'static str,
    title: TextKey,
    description: TextKey,
    action: TextKey,
    route: StepRoute,
}

enum StepRoute {
    SettingsGateway,
    ApiKeys,
    Providers,
}

const STEPS: [StepDef; 3] = [
    StepDef {
        tab: QuickstartTab::Endpoint,
        step: 1,
        icon: "Globe",
        title: TextKey::GetGatewayAddress,
        description: TextKey::CopyTheGatewayAddressAndProtocolEndpointsIntoYourClient,
        action: TextKey::ManageAddress,
        route: StepRoute::SettingsGateway,
    },
    StepDef {
        tab: QuickstartTab::Keys,
        step: 2,
        icon: "KeyRound",
        title: TextKey::GetRoutingKey,
        description: TextKey::CopyARoutingKeyBelowAndUseItAsTheClientAPIKey,
        action: TextKey::ManageKeys,
        route: StepRoute::ApiKeys,
    },
    StepDef {
        tab: QuickstartTab::Models,
        step: 3,
        icon: "Layers3",
        title: TextKey::GetModels,
        description: TextKey::CopyAProviderModelNameBelowIntoTheClientModelField,
        action: TextKey::ManageModels,
        route: StepRoute::Providers,
    },
];

/// 渲染快速开始页（主内容滚动区内）。
pub fn view(
    ui: &mut Ui<'_>,
    state: &mut QuickstartUiState,
    input: &QuickstartInput<'_>,
    clipboard: &mut ClipboardFn,
) -> QuickstartOutcome {
    let lang = input.lang;
    let theme = ui.theme();
    let mut outcome = QuickstartOutcome::default();
    tick_feedback(ui, state);

    ui.column().w_fill().gap(16.0).children(|ui| {
        ui.text(t(lang, TextKey::Quickstart))
            .text_size(13.5)
            .font_semibold();

        // 顶部三段卡片式页签。
        ui.container(
            Style::column()
                .w_fill()
                .rounded(theme.radius_lg)
                .border(1.0, theme.border)
                .bg(theme.surface),
        )
        .children(|ui| {
            step_cards(ui, state, input, &mut outcome);
        });

        // 面板：配置未加载时只读（骨架 / 错误 + 重试）；加载后按页签渲染。
        ui.container(
            Style::column()
                .w_fill()
                .p(16.0)
                .gap(8.0)
                .rounded(theme.radius)
                .border(1.0, theme.border)
                .bg(theme.surface),
        )
        .children(|ui| match input.config {
            None => config_unavailable(ui, input, &mut outcome),
            Some(config) => match state.tab {
                QuickstartTab::Endpoint => endpoint_panel(ui, state, input, clipboard, config),
                QuickstartTab::Keys => {
                    keys_panel(ui, state, input, clipboard, config, &mut outcome)
                }
                QuickstartTab::Models => {
                    models_panel(ui, state, input, clipboard, config, &mut outcome)
                }
            },
        });

        // 底部调用日志引导条。
        ui.container(
            Style::row()
                .w_fill()
                .min_w(0.0)
                .items_center()
                .gap(10.0)
                .px(12.0)
                .py(10.0)
                .rounded(theme.radius)
                .border(1.0, theme.border)
                .bg(theme.muted.alpha(0.3)),
        )
        .children(|ui| {
            icons::draw(ui, "ScrollText", 16.0, theme.muted_foreground);
            ui.text(t(
                lang,
                TextKey::OnceRequestsAreFlowingWatchThemLandInCallLogsAndUsageStats,
            ))
            .text_size(11.0)
            .line_height(16.0)
            .text_color(theme.muted_foreground)
            .w_fill();
            if ui
                .button(t(lang, TextKey::OpenCallLogs))
                .outline()
                .small()
                .icon_end(icons::icon_source("ArrowRight", theme.foreground))
                .clicked()
            {
                outcome.navigate = Some(Route::CallLogs);
            }
        });
    });

    outcome
}

fn step_cards(
    ui: &mut Ui<'_>,
    state: &mut QuickstartUiState,
    input: &QuickstartInput<'_>,
    outcome: &mut QuickstartOutcome,
) {
    let lang = input.lang;
    let theme = ui.theme();
    let columns = if input.compact { 1 } else { 3 };
    ui.grid_cols(columns).w_fill().children(|ui| {
        for def in &STEPS {
            let active = state.tab == def.tab;
            let icon_color = if active {
                theme.accent
            } else {
                theme.muted_foreground
            };
            let mut cell = ui.container(
                Style::column()
                    .w_fill()
                    .items_start()
                    .gap(6.0)
                    .p(16.0)
                    .bg(theme.surface),
            );
            if active {
                cell = cell.bg(theme.accent.alpha(0.05));
            } else {
                cell = cell.hover(|style| style.bg(theme.muted.alpha(0.4)));
            }
            let ((), response) = cell.children_with_response(|ui| {
                let title = format!("{}、{}", def.step, t(lang, def.title));
                if ui
                    .button(title)
                    .icon(icons::icon_source(def.icon, icon_color))
                    .ghost()
                    .aria_role(Role::Tab)
                    .clicked()
                {
                    state.tab = def.tab;
                }
                ui.text(t(lang, def.description))
                    .text_size(11.0)
                    .line_height(16.0)
                    .text_color(theme.muted_foreground);
                let mut action = ui.button(t(lang, def.action)).small();
                if active {
                    action = action
                        .primary()
                        .icon_end(icons::icon_source("ArrowRight", theme.accent_foreground));
                } else {
                    action = action
                        .outline()
                        .icon_end(icons::icon_source("ArrowRight", theme.foreground));
                }
                if action.clicked() {
                    outcome.navigate = Some(match def.route {
                        StepRoute::SettingsGateway => {
                            Route::Settings(crate::features::shell::SettingsPage::Gateway)
                        }
                        StepRoute::ApiKeys => Route::ApiKeys,
                        StepRoute::Providers => Route::Providers,
                    });
                }
            });
            // 整张卡片（标题、说明与留白）都是切页签的有效区域；操作按钮导航时不切页签。
            if response.clicked() {
                state.tab = def.tab;
            }
        }
    });
}

fn config_unavailable(
    ui: &mut Ui<'_>,
    input: &QuickstartInput<'_>,
    _outcome: &mut QuickstartOutcome,
) {
    let lang = input.lang;
    let theme = ui.theme();
    match input.config_phase {
        ConfigPhase::Loading => {
            ui.column().gap(8.0).children(|ui| {
                ui.skeleton().w_fill().h(16.0);
                ui.skeleton().w(260.0).h(16.0);
                ui.skeleton().w_fill().h(16.0);
            });
        }
        ConfigPhase::Failed(_) => {
            // 错误原因与重试按钮由外壳的全局横幅给出，这里只提示不可用（S3 只读）。
            ui.text(t(lang, TextKey::ConfigLoadFailed))
                .text_color(theme.muted_foreground);
        }
        ConfigPhase::Ready => {
            ui.text(t(lang, TextKey::NotConfigured))
                .muted()
                .text_color(theme.muted_foreground);
        }
    }
}

fn panel_label(ui: &mut Ui<'_>, text: impl Into<String>) {
    let theme = ui.theme();
    ui.text(text.into())
        .text_size(11.0)
        .font_medium()
        .text_color(theme.muted_foreground);
}

fn endpoint_panel(
    ui: &mut Ui<'_>,
    state: &mut QuickstartUiState,
    input: &QuickstartInput<'_>,
    clipboard: &mut ClipboardFn,
    _config: &AppConfig,
) {
    let lang = input.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let base_url = normalize_display_endpoint(input.endpoint.trim())
        .trim_end_matches('/')
        .to_owned();

    // 网关地址行：状态点 + 标签 + 展示地址（0.0.0.0 / :: 回落 127.0.0.1）+ 复制。
    surface::inset_row(ui).w_fill().children(|ui| {
        let dot = if input.running {
            theme.success
        } else {
            muted.alpha(0.45)
        };
        ui.container(Style::row().w(8.0).h(8.0).rounded(4.0).bg(dot));
        ui.text(t(lang, TextKey::GatewayEndpoint))
            .text_size(12.5)
            .font_medium();
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(4.0)
            .children(|ui| {
                let display = if base_url.is_empty() {
                    t(lang, TextKey::NotConfigured).to_owned()
                } else {
                    base_url.clone()
                };
                ui.text(display)
                    .mono()
                    .text_size(11.0)
                    .truncate()
                    .w_fill()
                    .tooltip(base_url.clone());
                let copied = is_copied(state, "gateway");
                if copy_button(
                    ui,
                    lang,
                    copied,
                    base_url.is_empty(),
                    t(lang, TextKey::CopyEndpoint),
                    t(lang, TextKey::CopyEndpoint),
                ) {
                    copy_value(ui, state, clipboard, lang, "gateway", &base_url);
                }
            });
    });

    // 局域网地址列表。
    if !input.network_endpoints.is_empty() {
        ui.column().w_fill().gap(6.0).children(|ui| {
            panel_label(ui, t(lang, TextKey::LANAddresses));
            for item in input.network_endpoints {
                surface::inset_row(ui).w_fill().children(|ui| {
                    ui.text(item.endpoint.clone())
                        .mono()
                        .text_size(11.0)
                        .truncate()
                        .w_fill()
                        .tooltip(item.endpoint.clone());
                    if !item.interface_name.is_empty() {
                        ui.text(item.interface_name.clone())
                            .text_size(11.0)
                            .text_color(muted);
                    }
                    let key = format!("lan:{}", item.endpoint);
                    let copied = is_copied(state, &key);
                    let aria = format!("{} {}", t(lang, TextKey::CopyEndpoint), item.endpoint);
                    if copy_button(
                        ui,
                        lang,
                        copied,
                        false,
                        aria,
                        t(lang, TextKey::CopyEndpoint),
                    ) {
                        copy_value(ui, state, clipboard, lang, &key, &item.endpoint);
                    }
                });
            }
            ui.text(t(
                lang,
                TextKey::OtherComputersUseALANAddressAboveWithARoutingKey,
            ))
            .text_size(11.0)
            .line_height(16.0)
            .text_color(muted);
        });
    }

    // 四种协议端点（复制的是可直接粘贴的完整 URL）。
    if !base_url.is_empty() {
        const PROTOCOLS: [(&str, TextKey, &str); 4] = [
            ("openai", TextKey::OpenAICompatible, "/v1/chat/completions"),
            ("anthropic", TextKey::AnthropicCompatible, "/v1/messages"),
            ("responses", TextKey::Responses, "/v1/responses"),
            (
                "gemini",
                TextKey::Gemini,
                "/v1beta/models/...:generateContent",
            ),
        ];
        ui.column().w_fill().gap(6.0).children(|ui| {
            for (id, label_key, suffix) in PROTOCOLS {
                let label = t(lang, label_key);
                let url = format!("{base_url}{suffix}");
                let path = format!("POST {url}");
                ui.container(
                    Style::row()
                        .w_fill()
                        .min_w(0.0)
                        .items_center()
                        .gap(8.0)
                        .px(10.0)
                        .py(6.0)
                        .rounded(theme.radius)
                        .bg(theme.muted.alpha(0.3)),
                )
                .children(|ui| {
                    ui.text(label).text_size(11.0).font_medium();
                    ui.row()
                        .w_fill()
                        .min_w(0.0)
                        .items_center()
                        .gap(4.0)
                        .children(|ui| {
                            ui.text(path.clone())
                                .mono()
                                .text_size(11.0)
                                .text_color(muted)
                                .truncate()
                                .w_fill()
                                .tooltip(path.clone());
                            let copied = is_copied(state, id);
                            let aria = format!("{} {label}", t(lang, TextKey::Copy));
                            if copy_button(
                                ui,
                                lang,
                                copied,
                                false,
                                aria,
                                t(lang, TextKey::CopyEndpoint),
                            ) {
                                copy_value(ui, state, clipboard, lang, id, &url);
                            }
                        });
                });
            }
        });
    }
}

fn keys_panel(
    ui: &mut Ui<'_>,
    state: &mut QuickstartUiState,
    input: &QuickstartInput<'_>,
    clipboard: &mut ClipboardFn,
    config: &AppConfig,
    outcome: &mut QuickstartOutcome,
) {
    let lang = input.lang;
    let theme = ui.theme();
    let keys = create_api_key_list(config);
    ui.text(format!(
        "{} · {}",
        t(lang, TextKey::RoutingKeys),
        keys.len()
    ))
    .text_size(11.0)
    .font_medium();
    if keys.is_empty() {
        surface::dashed_box(ui).children(|ui| {
            ui.text(t(lang, TextKey::NoRoutingKeysConfigured))
                .text_color(theme.muted_foreground);
            if ui
                .button(t(lang, TextKey::CreateARoutingKey))
                .outline()
                .small()
                .clicked()
            {
                outcome.navigate = Some(Route::ApiKeys);
            }
        });
        return;
    }
    ui.container(
        Style::column()
            .w_fill()
            .rounded(theme.radius)
            .border(1.0, theme.border.alpha(0.6)),
    )
    .children(|ui| {
        for (index, item) in keys.iter().enumerate() {
            if index > 0 {
                ui.separator();
            }
            let expired = api_key_expiration_status(item.expires_at.as_deref(), None)
                == ApiKeyExpirationStatus::Expired;
            let key_id = item
                .key
                .id
                .clone()
                .filter(|id| !id.trim().is_empty())
                .unwrap_or_else(|| item.index.to_string());
            let copied_key = format!("key:{key_id}");
            ui.grid_cols(3)
                .col_weights(&[1.0, 2.0, 1.0])
                .w_fill()
                .gap(8.0)
                .px(12.0)
                .py(8.0)
                .children(|ui| {
                    ui.text(item.name.clone())
                        .text_size(12.5)
                        .font_medium()
                        .truncate()
                        .self_center()
                        .tooltip(item.name.clone());
                    ui.row()
                        .w_fill()
                        .self_center()
                        .justify_center()
                        .items_center()
                        .gap(4.0)
                        .children(|ui| {
                            ui.text(item.masked.clone())
                                .mono()
                                .text_size(12.5)
                                .truncate()
                                .tooltip(item.masked.clone());
                            let aria =
                                format!("{} {}", t(lang, TextKey::CopyRoutingKey), item.name);
                            if copy_button(
                                ui,
                                lang,
                                is_copied(state, &copied_key),
                                false,
                                aria,
                                t(lang, TextKey::Copy),
                            ) {
                                copy_value(
                                    ui,
                                    state,
                                    clipboard,
                                    lang,
                                    &copied_key,
                                    &item.key_value,
                                );
                            }
                        });
                    ui.row().self_center().justify_self_end().children(|ui| {
                        if !item.enabled {
                            ui.badge(t(lang, TextKey::Disabled));
                        } else if expired {
                            ui.badge(t(lang, TextKey::Expired)).danger();
                        } else {
                            ui.badge(t(lang, TextKey::Enabled)).success();
                        }
                    });
                });
        }
    });
}

fn provider_key(provider: &GatewayProviderConfig) -> String {
    let name = provider.name_str().trim();
    if name.is_empty() {
        provider.id.clone().unwrap_or_default()
    } else {
        name.to_owned()
    }
}

fn models_panel(
    ui: &mut Ui<'_>,
    state: &mut QuickstartUiState,
    input: &QuickstartInput<'_>,
    clipboard: &mut ClipboardFn,
    config: &AppConfig,
    outcome: &mut QuickstartOutcome,
) {
    let lang = input.lang;
    let theme = ui.theme();
    let mut model_count = 0usize;
    let mut seen: Vec<String> = Vec::new();
    for provider in &config.providers {
        for model in provider.models_slice() {
            let full = format!("{}/{}", provider.name_str(), model);
            if !seen.contains(&full) {
                seen.push(full);
                model_count += 1;
            }
        }
    }
    ui.text(format!("{} · {model_count}", t(lang, TextKey::Models)))
        .text_size(11.0)
        .font_medium();

    let providers_with_models: Vec<&GatewayProviderConfig> = config
        .providers
        .iter()
        .filter(|provider| !provider.models_slice().is_empty())
        .collect();
    if providers_with_models.is_empty() {
        surface::dashed_box(ui).children(|ui| {
            ui.text(t(lang, TextKey::NoModelsConfigured))
                .text_color(theme.muted_foreground);
            if ui
                .button(t(lang, TextKey::AddModelProviders))
                .outline()
                .small()
                .clicked()
            {
                outcome.navigate = Some(Route::Providers);
            }
        });
        return;
    }

    let selected_key = providers_with_models
        .iter()
        .find(|provider| provider_key(provider) == state.selected_provider)
        .map(|provider| provider_key(provider))
        .unwrap_or_else(|| provider_key(providers_with_models[0]));
    let selected_provider = providers_with_models
        .iter()
        .find(|provider| provider_key(provider) == selected_key)
        .copied()
        .expect("selected key came from the list");
    let mut active_key = selected_key.clone();

    let render_models =
        |ui: &mut Ui<'_>, state: &mut QuickstartUiState, clipboard: &mut ClipboardFn| {
            let inner_w = ui.available_width();
            let columns = if inner_w >= 520.0 { 2 } else { 1 };
            ui.grid_cols(columns).w_fill().gap(8.0).children(|ui| {
                for model in selected_provider.models_slice() {
                    let full_name = format!("{}/{}", selected_provider.name_str(), model);
                    if model_card::render(
                        ui,
                        lang,
                        input.number_locale,
                        state,
                        selected_provider,
                        model,
                        &full_name,
                    ) {
                        let key = format!("model:{full_name}");
                        copy_value(ui, state, clipboard, lang, &key, &full_name);
                    }
                }
            });
        };

    let render_providers = |ui: &mut Ui<'_>, active_key: &mut String| {
        for provider in &providers_with_models {
            let key = provider_key(provider);
            ui.sidebar_item(active_key, key, provider.name_str())
                .icon(icons::icon_source("Box", theme.muted_foreground))
                .badge(provider.models_slice().len());
        }
    };

    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .min_h(220.0)
            .rounded(theme.radius)
            .border(1.0, theme.border.alpha(0.6)),
    )
    .children(|ui| {
        if input.compact {
            ui.column()
                .w_fill()
                .p(8.0)
                .gap(4.0)
                .bg(theme.muted.alpha(0.45))
                .children(|ui| render_providers(ui, &mut active_key));
            ui.separator();
            ui.column()
                .w_fill()
                .min_w(0.0)
                .p(12.0)
                .children(|ui| render_models(ui, state, clipboard));
        } else {
            ui.row().w_fill().min_w(0.0).items_stretch().children(|ui| {
                ui.column()
                    .w(240.0)
                    .p(8.0)
                    .gap(4.0)
                    .bg(theme.muted.alpha(0.45))
                    .children(|ui| render_providers(ui, &mut active_key));
                ui.container(Style::column().w(1.0).h_fill().bg(theme.border.alpha(0.6)));
                ui.column()
                    .w_fill()
                    .min_w(0.0)
                    .p(12.0)
                    .children(|ui| render_models(ui, state, clipboard));
            });
        }
    });
    if active_key != selected_key {
        state.selected_provider = active_key;
    }
}
