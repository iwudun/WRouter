//! 路由密钥列表页（方案 §9.1）：工具行（搜索 / 状态筛选 / 刷新用量 / 添加）、
//! 9 列密钥列表卡（宽版）/ 卡片式行（紧凑布局）、空态与筛选无结果态。

use cpui::{Style, Ui};
use wr_viewmodel::api_keys::{
    ApiKeyEffectiveStatus, ApiKeyExpirationStatus, ApiKeyListItem, ApiKeyQuotaMetric,
    ApiKeyQuotaUsageEntry, api_key_cost_currency, api_key_effective_status,
    api_key_expiration_status, api_key_matches_query, api_key_quota_meter, create_api_key_list,
};
use wr_viewmodel::datetime::{
    format_date_with_optional_year, format_datetime_full, format_timestamp_parts,
};
use wr_viewmodel::dto::AppConfig;
use wr_viewmodel::dto::usage::ApiKeyQuotaUsageEntry as QuotaUsageDto;
use wr_viewmodel::format::{DisplayCurrency, NumberUnitLocale, format_compact_number, format_cost};

use crate::features::api_keys::dialogs;
use crate::features::api_keys::state::{
    ApiKeySaveRequest, ApiKeyStatusFilter, ApiKeysUiState, key_id_of,
};
use crate::features::config::ConfigKernel;
use crate::features::settings::widgets;
use crate::ui::ClipboardFn;
use crate::ui::components::surface;
use crate::ui::feedback;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

/// 桌面界面语言 → 视图模型语言（日期时间格式化用）。
fn vm_lang(lang: Lang) -> wr_viewmodel::Lang {
    if lang.is_zh() {
        wr_viewmodel::Lang::Zh
    } else {
        wr_viewmodel::Lang::En
    }
}

/// 交给应用执行的意图。
#[derive(Clone, Debug, PartialEq)]
pub enum ApiKeysAction {
    FetchUsage { manual: bool },
    SaveKeys(Box<ApiKeySaveRequest>),
}

/// 列表页只读输入（从应用状态借出的快照）。
#[derive(Clone, Copy)]
pub struct ApiKeysContext {
    pub lang: Lang,
    pub compact: bool,
    pub number_locale: NumberUnitLocale,
}

/// 列表页交给应用的意图集合。
#[derive(Debug, Default, PartialEq)]
pub struct ApiKeysOutcome {
    pub actions: Vec<ApiKeysAction>,
}

fn push_save(outcome: &mut ApiKeysOutcome, request: Option<ApiKeySaveRequest>) {
    if let Some(request) = request {
        outcome
            .actions
            .push(ApiKeysAction::SaveKeys(Box::new(request)));
    }
}

/// 默认汇率回退（与后端 `pricing::DEFAULT_USD_CNY_RATE` 同口径）。
const DEFAULT_USD_CNY_RATE: f64 = 7.2;

fn safe_rate(rate: f64) -> f64 {
    if rate.is_finite() && rate > 0.0 {
        rate
    } else {
        DEFAULT_USD_CNY_RATE
    }
}

/// 渲染路由密钥页（主内容滚动区内）。
pub fn view(
    ui: &mut Ui<'_>,
    state: &mut ApiKeysUiState,
    clipboard: &mut ClipboardFn,
    kernel: &mut ConfigKernel,
    ctx: &ApiKeysContext,
) -> ApiKeysOutcome {
    let mut outcome = ApiKeysOutcome::default();
    feedback::tick(ui, &mut state.copied);
    let editable = kernel.can_edit();
    let Some(config) = kernel.draft().cloned() else {
        ui.column().w_fill().gap(12.0).children(|ui| {
            widgets::config_missing(ui, ctx.lang, kernel.phase());
        });
        return outcome;
    };
    let items = create_api_key_list(&config);
    let counts = status_counts(state, &items, config.cost.usd_cny_rate);

    ui.column().w_fill().min_w(0.0).gap(12.0).children(|ui| {
        toolbar(ui, state, &counts, editable, ctx, &mut outcome);
        list_card(
            ui,
            state,
            &config,
            &items,
            editable,
            clipboard,
            kernel,
            ctx,
            &mut outcome,
        );
    });
    dialogs::view(ui, state, clipboard, kernel, ctx, &mut outcome);
    outcome
}

#[derive(Default, Clone, Copy)]
struct StatusCounts {
    all: usize,
    enabled: usize,
    disabled: usize,
    expired: usize,
    exhausted: usize,
}

impl StatusCounts {
    fn of(self, filter: ApiKeyStatusFilter) -> usize {
        match filter {
            ApiKeyStatusFilter::All => self.all,
            ApiKeyStatusFilter::Enabled => self.enabled,
            ApiKeyStatusFilter::Disabled => self.disabled,
            ApiKeyStatusFilter::Expired => self.expired,
            ApiKeyStatusFilter::Exhausted => self.exhausted,
        }
    }
}

fn effective_status(
    item: &ApiKeyListItem,
    usage: Option<&QuotaUsageDto>,
    usd_cny_rate: f64,
) -> ApiKeyEffectiveStatus {
    let lite = usage.map(ApiKeyQuotaUsageEntry::from);
    api_key_effective_status(
        item.enabled,
        item.expires_at.as_deref(),
        item.limits.as_ref(),
        lite.as_ref(),
        usd_cny_rate,
    )
}

/// 各筛选片计数：跟随搜索词（计数始终描述搜到的密钥集合），互斥状态相加等于总数。
fn status_counts(
    state: &ApiKeysUiState,
    items: &[ApiKeyListItem],
    usd_cny_rate: f64,
) -> StatusCounts {
    let query = state.query.trim().to_lowercase();
    let mut counts = StatusCounts::default();
    for item in items {
        if !api_key_matches_query(item, &query) {
            continue;
        }
        counts.all += 1;
        let id = key_id_of(item);
        match effective_status(item, state.usage.get(&id), usd_cny_rate) {
            ApiKeyEffectiveStatus::Enabled => counts.enabled += 1,
            ApiKeyEffectiveStatus::Disabled => counts.disabled += 1,
            ApiKeyEffectiveStatus::Expired => counts.expired += 1,
            ApiKeyEffectiveStatus::Exhausted => counts.exhausted += 1,
        }
    }
    counts
}

fn toolbar(
    ui: &mut Ui<'_>,
    state: &mut ApiKeysUiState,
    counts: &StatusCounts,
    editable: bool,
    ctx: &ApiKeysContext,
    outcome: &mut ApiKeysOutcome,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let query_note = t(lang, TextKey::SearchRoutingKeys).to_owned();

    ui.row()
        .w_fill()
        .min_w(0.0)
        .flex_wrap()
        .items_center()
        .gap(8.0)
        .children(|ui| {
            ui.container(Style::row().w_fill().min_w(180.0))
                .children(|ui| {
                    ui.text_input(&mut state.query)
                        .icon(icons::icon_source("Search", muted))
                        .placeholder(query_note.clone())
                        .aria_label(query_note.clone());
                });

            let mut filter = state.status_filter;
            let changed = ui
                .segmented(&mut filter)
                .aria_label(t(lang, TextKey::Status))
                .children(|group| {
                    for value in ApiKeyStatusFilter::ALL {
                        group
                            .item(value, t(lang, value.label_key()))
                            .badge(counts.of(value));
                    }
                });
            if changed {
                state.status_filter = filter;
            }

            let refresh_aria = t(lang, TextKey::RefreshUsage).to_owned();
            if ui
                .button("")
                .icon(icons::icon_source("RefreshCw", muted))
                .icon_only()
                .outline()
                .small()
                .loading(state.usage_loading)
                .tooltip(refresh_aria.clone())
                .aria_label(refresh_aria)
                .clicked()
            {
                outcome
                    .actions
                    .push(ApiKeysAction::FetchUsage { manual: true });
            }

            if ui
                .button(t(lang, TextKey::Add))
                .primary()
                .small()
                .icon(icons::icon_source("Plus", theme.accent_foreground))
                .disabled(!editable || state.saving)
                .clicked()
            {
                state.open_add_dialog();
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn list_card(
    ui: &mut Ui<'_>,
    state: &mut ApiKeysUiState,
    config: &AppConfig,
    items: &[ApiKeyListItem],
    editable: bool,
    clipboard: &mut ClipboardFn,
    kernel: &mut ConfigKernel,
    ctx: &ApiKeysContext,
    outcome: &mut ApiKeysOutcome,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let usd_rate = config.cost.usd_cny_rate;
    let display_currency = config.cost.display_currency;

    let normalized_query = state.query.trim().to_lowercase();
    let searched: Vec<&ApiKeyListItem> = items
        .iter()
        .filter(|item| api_key_matches_query(item, &normalized_query))
        .collect();
    let visible: Vec<&ApiKeyListItem> = searched
        .iter()
        .copied()
        .filter(|item| {
            let id = key_id_of(item);
            state
                .status_filter
                .matches(effective_status(item, state.usage.get(&id), usd_rate))
        })
        .collect();

    surface::card(ui).w_fill().min_w(0.0).children(|ui| {
        if let Some(error) = state.error.clone() {
            ui.column().w_fill().px(16.0).pt(12.0).children(|ui| {
                widgets::danger_box(ui, &error);
            });
        }
        if items.is_empty() {
            empty_state(ui, state, editable, ctx);
            return;
        }
        if visible.is_empty() {
            no_match_state(ui, state, ctx);
            return;
        }
        if ctx.compact {
            for item in &visible {
                compact_row(
                    ui,
                    state,
                    item,
                    editable,
                    clipboard,
                    kernel,
                    ctx,
                    usd_rate,
                    display_currency,
                    outcome,
                );
                ui.separator();
            }
        } else {
            header_row(ui, ctx);
            ui.separator();
            for item in &visible {
                wide_row(
                    ui,
                    state,
                    item,
                    editable,
                    clipboard,
                    kernel,
                    ctx,
                    usd_rate,
                    display_currency,
                    outcome,
                );
                ui.separator();
            }
        }
        let _ = muted;
    });
}

const COLUMN_WEIGHTS: [f32; 9] = [1.1, 1.5, 0.85, 0.5, 0.85, 0.95, 0.7, 0.7, 0.55];

fn header_row(ui: &mut Ui<'_>, ctx: &ApiKeysContext) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let usage_hint = t(
        lang,
        TextKey::CumulativeUsageWithinTheLogRetentionPeriodWithAQuotaSetShowsUsed,
    )
    .to_owned();
    ui.container(Style::column().w_fill().min_w(0.0))
        .children(|ui| {
            ui.grid_cols(9)
                .col_weights(&COLUMN_WEIGHTS)
                .w_fill()
                .min_w(0.0)
                .items_center()
                .gap(8.0)
                .px(16.0)
                .h(36.0)
                .children(|ui| {
                    for key in [
                        TextKey::KeyName,
                        TextKey::RoutingKey,
                        TextKey::Status,
                        TextKey::Calls,
                        TextKey::Token,
                        TextKey::Cost,
                        TextKey::LastUsed,
                        TextKey::Created,
                    ] {
                        let mut text = ui
                            .text(t(lang, key).to_owned())
                            .text_size(12.0)
                            .text_color(muted)
                            .truncate();
                        if matches!(key, TextKey::Calls | TextKey::Token | TextKey::Cost) {
                            text = text.tooltip(usage_hint.clone());
                        }
                        let _ = text;
                    }
                    ui.text("");
                });
        });
}

#[allow(clippy::too_many_arguments)]
fn wide_row(
    ui: &mut Ui<'_>,
    state: &mut ApiKeysUiState,
    item: &ApiKeyListItem,
    editable: bool,
    clipboard: &mut ClipboardFn,
    kernel: &mut ConfigKernel,
    ctx: &ApiKeysContext,
    usd_rate: f64,
    display_currency: DisplayCurrency,
    outcome: &mut ApiKeysOutcome,
) {
    let id = key_id_of(item);
    let usage = state.usage.get(&id).cloned();
    ui.container(Style::column().w_fill().min_w(0.0))
        .children(|ui| {
            ui.grid_cols(9)
                .col_weights(&COLUMN_WEIGHTS)
                .w_fill()
                .min_w(0.0)
                .items_center()
                .gap(8.0)
                .px(16.0)
                .py(8.0)
                .children(|ui| {
                    name_cell(ui, ctx.lang, item);
                    routing_key_cell(ui, state, item, &id, clipboard, ctx);
                    status_cell(
                        ui,
                        ctx.lang,
                        item,
                        effective_status(item, usage.as_ref(), usd_rate),
                    );
                    calls_cell(ui, usage.as_ref(), ctx);
                    quota_cell(
                        ui,
                        ctx,
                        usd_rate,
                        display_currency,
                        item,
                        usage.as_ref(),
                        ApiKeyQuotaMetric::Tokens,
                    );
                    quota_cell(
                        ui,
                        ctx,
                        usd_rate,
                        display_currency,
                        item,
                        usage.as_ref(),
                        ApiKeyQuotaMetric::Cost,
                    );
                    time_cell(ui, ctx.lang, state.last_used.get(&id).map(String::as_str));
                    time_cell(ui, ctx.lang, item.created_at.as_deref());
                    actions_cell(ui, state, item, &id, editable, kernel, ctx, outcome);
                });
        });
}

#[allow(clippy::too_many_arguments)]
fn compact_row(
    ui: &mut Ui<'_>,
    state: &mut ApiKeysUiState,
    item: &ApiKeyListItem,
    editable: bool,
    clipboard: &mut ClipboardFn,
    kernel: &mut ConfigKernel,
    ctx: &ApiKeysContext,
    usd_rate: f64,
    display_currency: DisplayCurrency,
    outcome: &mut ApiKeysOutcome,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let id = key_id_of(item);
    let usage = state.usage.get(&id).cloned();
    let muted = theme.muted_foreground;
    let last_used = state.last_used.get(&id).cloned();

    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .gap(8.0)
            .px(16.0)
            .py(10.0)
            .bg(theme.surface),
    )
    .children(|ui| {
        ui.row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(8.0)
            .children(|ui| {
                name_cell(ui, lang, item);
                ui.spacer();
                status_cell(
                    ui,
                    lang,
                    item,
                    effective_status(item, usage.as_ref(), usd_rate),
                );
            });
        routing_key_cell(ui, state, item, &id, clipboard, ctx);
        ui.grid_cols(2).w_fill().min_w(0.0).gap(8.0).children(|ui| {
            compact_field(ui, lang, TextKey::Calls, muted, |ui| {
                calls_cell(ui, usage.as_ref(), ctx);
            });
            compact_field(ui, lang, TextKey::Token, muted, |ui| {
                quota_cell(
                    ui,
                    ctx,
                    usd_rate,
                    display_currency,
                    item,
                    usage.as_ref(),
                    ApiKeyQuotaMetric::Tokens,
                );
            });
            compact_field(ui, lang, TextKey::Cost, muted, |ui| {
                quota_cell(
                    ui,
                    ctx,
                    usd_rate,
                    display_currency,
                    item,
                    usage.as_ref(),
                    ApiKeyQuotaMetric::Cost,
                );
            });
            compact_field(ui, lang, TextKey::LastUsed, muted, |ui| {
                time_cell(ui, lang, last_used.as_deref());
            });
            compact_field(ui, lang, TextKey::Created, muted, |ui| {
                time_cell(ui, lang, item.created_at.as_deref());
            });
        });
        ui.row().w_fill().justify_end().children(|ui| {
            actions_cell(ui, state, item, &id, editable, kernel, ctx, outcome);
        });
    });
}

fn compact_field(
    ui: &mut Ui<'_>,
    lang: Lang,
    label: TextKey,
    muted: cpui::Color,
    children: impl FnOnce(&mut Ui<'_>),
) {
    ui.column().min_w(0.0).gap(2.0).children(|ui| {
        ui.text(t(lang, label).to_owned())
            .text_size(10.5)
            .text_color(muted);
        children(ui);
    });
}

fn empty_state(ui: &mut Ui<'_>, state: &mut ApiKeysUiState, editable: bool, ctx: &ApiKeysContext) {
    let lang = ctx.lang;
    let theme = ui.theme();
    ui.column()
        .w_fill()
        .items_center()
        .justify_center()
        .gap(8.0)
        .px(24.0)
        .py(40.0)
        .children(|ui| {
            icons::draw(ui, "KeyRound", 32.0, theme.muted_foreground.alpha(0.45));
            ui.text(t(lang, TextKey::NoRoutingKeysConfigured).to_owned())
                .text_size(13.0)
                .text_color(theme.muted_foreground);
            ui.text(
                t(
                    lang,
                    TextKey::WithoutARoutingKeyTheGatewayRejectsEveryClientRequest401,
                )
                .to_owned(),
            )
            .text_size(11.0)
            .text_color(theme.muted_foreground.alpha(0.75));
            if ui
                .button(t(lang, TextKey::CreateARoutingKey))
                .primary()
                .icon(icons::icon_source("Plus", theme.accent_foreground))
                .disabled(!editable)
                .clicked()
            {
                state.open_add_dialog();
            }
        });
}

fn no_match_state(ui: &mut Ui<'_>, state: &mut ApiKeysUiState, ctx: &ApiKeysContext) {
    let lang = ctx.lang;
    let theme = ui.theme();
    ui.column()
        .w_fill()
        .items_center()
        .justify_center()
        .gap(8.0)
        .px(24.0)
        .py(40.0)
        .children(|ui| {
            ui.text(t(lang, TextKey::NoMatchingRoutingKeys).to_owned())
                .text_size(13.0)
                .text_color(theme.muted_foreground);
            if ui
                .button(t(lang, TextKey::ClearFilters))
                .outline()
                .small()
                .clicked()
            {
                state.query.clear();
                state.status_filter = ApiKeyStatusFilter::All;
            }
        });
}

fn name_cell(ui: &mut Ui<'_>, lang: Lang, item: &ApiKeyListItem) {
    ui.row().min_w(0.0).items_center().gap(6.0).children(|ui| {
        ui.text(item.name.clone())
            .text_size(12.5)
            .font_medium()
            .truncate()
            .tooltip(item.name.clone());
        if !item.models.is_empty() {
            let count = item.models.len();
            let label = if count == 1 {
                TextKey::ModelCountSingular
            } else {
                TextKey::ModelCountPlural
            };
            ui.badge(format!("{count} {}", t(lang, label)))
                .tooltip(item.models.join("\n"));
        }
    });
}

fn routing_key_cell(
    ui: &mut Ui<'_>,
    state: &mut ApiKeysUiState,
    item: &ApiKeyListItem,
    id: &str,
    clipboard: &mut ClipboardFn,
    ctx: &ApiKeysContext,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let revealed = state.is_revealed(id);
    let display = if revealed {
        item.key_value.clone()
    } else {
        item.masked.clone()
    };
    let reveal_aria = if revealed {
        t(lang, TextKey::HideRoutingKey).to_owned()
    } else {
        t(lang, TextKey::ShowRoutingKey).to_owned()
    };
    let mut copied_now = false;
    ui.row().min_w(0.0).items_center().gap(2.0).children(|ui| {
        if revealed {
            ui.text(display)
                .mono()
                .text_size(12.5)
                .font_medium()
                .truncate()
                .tooltip(item.key_value.clone());
        } else {
            ui.text(display)
                .mono()
                .text_size(12.5)
                .font_medium()
                .truncate();
        }
        let copied = feedback::is_copied(&state.copied, id);
        let copy_aria = t(lang, TextKey::CopyRoutingKey).to_owned();
        if feedback::copy_button(ui, lang, copied, false, copy_aria.clone(), copy_aria)
            && feedback::copy_value(ui, &mut state.copied, clipboard, lang, id, &item.key_value)
        {
            copied_now = true;
        }
        if ui
            .button("")
            .icon(icons::icon_source(
                if revealed { "EyeOff" } else { "Eye" },
                theme.muted_foreground,
            ))
            .icon_only()
            .ghost()
            .small()
            .tooltip(reveal_aria.clone())
            .aria_label(reveal_aria)
            .clicked()
        {
            state.toggle_revealed(id);
        }
    });
    if copied_now {
        ui.toast(t(lang, TextKey::CopiedRoutingKey))
            .success()
            .duration(feedback::TOAST_DURATION);
    }
}

fn status_cell(ui: &mut Ui<'_>, lang: Lang, item: &ApiKeyListItem, status: ApiKeyEffectiveStatus) {
    let theme = ui.theme();
    ui.column()
        .min_w(0.0)
        .items_start()
        .gap(3.0)
        .children(|ui| {
            match status {
                ApiKeyEffectiveStatus::Enabled => {
                    ui.badge(t(lang, TextKey::Enabled)).success();
                }
                ApiKeyEffectiveStatus::Disabled => {
                    ui.badge(t(lang, TextKey::Disabled));
                }
                ApiKeyEffectiveStatus::Expired => {
                    ui.badge(t(lang, TextKey::Expired)).danger();
                }
                ApiKeyEffectiveStatus::Exhausted => {
                    ui.badge(t(lang, TextKey::QuotaExhausted)).danger();
                }
            }
            let expires_at = item.expires_at.as_deref().filter(|value| !value.is_empty());
            let Some(expires_at) = expires_at else {
                return;
            };
            let expiration_status = api_key_expiration_status(Some(expires_at), None);
            if expiration_status == ApiKeyExpirationStatus::None {
                return;
            }
            let Some(short_date) = format_date_with_optional_year(expires_at, vm_lang(lang)) else {
                return;
            };
            let expiring = expiration_status == ApiKeyExpirationStatus::Expiring;
            let color = if expiring {
                theme.warning
            } else {
                theme.muted_foreground.alpha(0.8)
            };
            let line = format!("{} {}", t(lang, TextKey::Expires), short_date);
            let tooltip = format_datetime_full(expires_at, vm_lang(lang))
                .map(|full| format!("{} {}", t(lang, TextKey::Expires), full))
                .unwrap_or_else(|| line.clone());
            let _ = theme;
            ui.text(line)
                .text_size(10.5)
                .text_color(color)
                .truncate()
                .tooltip(tooltip);
        });
}

fn calls_cell(ui: &mut Ui<'_>, usage: Option<&QuotaUsageDto>, ctx: &ApiKeysContext) {
    let theme = ui.theme();
    let value = usage
        .and_then(|entry| entry.totals.as_ref())
        .map(|totals| format_compact_number(totals.request_count as f64, ctx.number_locale));
    match value {
        Some(text) => {
            ui.text(text)
                .text_size(12.0)
                .text_color(theme.foreground)
                .truncate();
        }
        None => {
            ui.text("—")
                .text_size(12.0)
                .text_color(theme.muted_foreground.alpha(0.5));
        }
    }
}

fn localized_window_label(lang: Lang, window_label: &str) -> String {
    match window_label {
        "All time" => t(lang, TextKey::AllTime).to_owned(),
        "per minute" => t(lang, TextKey::PerMinute).to_owned(),
        "per hour" => t(lang, TextKey::PerHour).to_owned(),
        "per day" => t(lang, TextKey::PerDay).to_owned(),
        "per week" => t(lang, TextKey::PerWeek).to_owned(),
        "per month" => t(lang, TextKey::PerMonth).to_owned(),
        other => match other.strip_prefix("per ") {
            Some(duration) => format!("{} {}", t(lang, TextKey::PerWindowPrefix), duration),
            None => other.to_owned(),
        },
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum QuotaTone {
    Normal,
    Warn,
    Exceeded,
}

fn quota_tone(ratio: Option<f64>) -> QuotaTone {
    match ratio {
        Some(ratio) if ratio >= 1.0 => QuotaTone::Exceeded,
        Some(ratio) if ratio >= 0.8 => QuotaTone::Warn,
        _ => QuotaTone::Normal,
    }
}

fn quota_cell(
    ui: &mut Ui<'_>,
    ctx: &ApiKeysContext,
    usd_rate: f64,
    display_currency: DisplayCurrency,
    item: &ApiKeyListItem,
    usage: Option<&QuotaUsageDto>,
    metric: ApiKeyQuotaMetric,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let lite = usage.map(ApiKeyQuotaUsageEntry::from);
    let meter = api_key_quota_meter(item.limits.as_ref(), lite.as_ref(), metric, usd_rate);
    let totals = usage.and_then(|entry| entry.totals.as_ref());

    let Some(meter) = meter else {
        let text = match (metric, totals) {
            (ApiKeyQuotaMetric::Tokens, Some(totals)) => Some(format_compact_number(
                totals.total_tokens as f64,
                ctx.number_locale,
            )),
            (ApiKeyQuotaMetric::Cost, Some(totals)) => Some(format_cost(
                Some(totals.cost_usd),
                display_currency,
                usd_rate,
                ctx.number_locale,
            )),
            _ => None,
        };
        match text {
            Some(text) => {
                ui.text(text)
                    .text_size(12.0)
                    .text_color(theme.foreground)
                    .truncate();
            }
            None => {
                ui.text("—").text_size(12.0).text_color(muted.alpha(0.5));
            }
        }
        return;
    };

    let tone = quota_tone(meter.ratio);
    let currency = api_key_cost_currency(item.limits.as_ref());
    let rate = safe_rate(usd_rate);
    let format_value = |value: f64| -> String {
        match metric {
            ApiKeyQuotaMetric::Tokens => format_compact_number(value, ctx.number_locale),
            ApiKeyQuotaMetric::Cost => format_cost(Some(value), currency, rate, ctx.number_locale),
        }
    };
    let limit_usd = if metric == ApiKeyQuotaMetric::Tokens || currency == DisplayCurrency::Usd {
        meter.limit
    } else {
        meter.limit / rate
    };
    let window = localized_window_label(lang, &meter.window_label);
    let used_text = meter
        .used
        .map(format_value)
        .unwrap_or_else(|| "—".to_owned());
    let limit_text = format!(" / {}", format_value(limit_usd));
    let tooltip = [
        meter
            .used
            .map(|used| format!("{} {}", t(lang, TextKey::Used), format_value(used))),
        Some(format!(
            "{} {}",
            t(lang, TextKey::Limit),
            format_value(limit_usd)
        )),
        Some(window.clone()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    let danger = theme.danger;
    let warn = theme.warning;
    let accent = theme.accent;
    let bar_width = meter
        .ratio
        .map(|ratio| (ratio.clamp(0.0, 1.0) as f32) * 112.0);

    ui.column().min_w(0.0).gap(3.0).children(|ui| {
        ui.row().min_w(0.0).items_center().gap(0.0).children(|ui| {
            let color = if tone == QuotaTone::Exceeded {
                danger
            } else {
                theme.foreground
            };
            ui.text(used_text)
                .text_size(12.0)
                .text_color(color)
                .truncate()
                .tooltip(tooltip.clone());
            ui.text(limit_text)
                .text_size(12.0)
                .text_color(muted)
                .truncate()
                .tooltip(tooltip);
        });
        if ctx.compact {
            return;
        }
        ui.container(Style::row().w(112.0).h(2.0).rounded(1.0).bg(theme.border))
            .children(|ui| {
                if let Some(width) = bar_width {
                    let color = match tone {
                        QuotaTone::Normal => accent,
                        QuotaTone::Warn => warn,
                        QuotaTone::Exceeded => danger,
                    };
                    ui.container(Style::row().w(width).h(2.0).rounded(1.0).bg(color));
                }
            });
        ui.text(window)
            .text_size(10.5)
            .text_color(muted.alpha(0.8))
            .truncate();
    });
}

fn time_cell(ui: &mut Ui<'_>, lang: Lang, value: Option<&str>) {
    let theme = ui.theme();
    let parsed = value.and_then(|value| {
        if value.trim().is_empty() {
            None
        } else {
            format_timestamp_parts(value, vm_lang(lang))
        }
    });
    let Some((date, time, full)) = parsed else {
        ui.text("-")
            .text_size(11.0)
            .text_color(theme.muted_foreground.alpha(0.5));
        return;
    };
    ui.column().min_w(0.0).gap(1.0).children(|ui| {
        ui.text(date)
            .text_size(11.0)
            .text_color(theme.muted_foreground)
            .truncate()
            .tooltip(full.clone());
        ui.text(time)
            .text_size(11.0)
            .text_color(theme.muted_foreground)
            .truncate()
            .tooltip(full);
    });
}

#[allow(clippy::too_many_arguments)]
fn actions_cell(
    ui: &mut Ui<'_>,
    state: &mut ApiKeysUiState,
    item: &ApiKeyListItem,
    id: &str,
    editable: bool,
    kernel: &mut ConfigKernel,
    ctx: &ApiKeysContext,
    outcome: &mut ApiKeysOutcome,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let disabled = !editable || state.saving;
    ui.row()
        .justify_end()
        .items_center()
        .gap(2.0)
        .children(|ui| {
            let toggle_aria = if item.enabled {
                t(lang, TextKey::DisableRoutingKey).to_owned()
            } else {
                t(lang, TextKey::EnableRoutingKey).to_owned()
            };
            let toggle_color = if item.enabled {
                theme.muted_foreground
            } else {
                theme.success
            };
            if ui
                .button("")
                .icon(icons::icon_source("Power", toggle_color))
                .icon_only()
                .ghost()
                .small()
                .disabled(disabled)
                .tooltip(toggle_aria.clone())
                .aria_label(toggle_aria)
                .clicked()
            {
                push_save(outcome, state.toggle_enabled(kernel, id));
            }
            let edit_aria = t(lang, TextKey::EditRoutingKey1d2663).to_owned();
            if ui
                .button("")
                .icon(icons::icon_source("Pencil", theme.muted_foreground))
                .icon_only()
                .ghost()
                .small()
                .disabled(disabled)
                .tooltip(edit_aria.clone())
                .aria_label(edit_aria)
                .clicked()
            {
                state.open_edit_dialog(item);
            }
            let remove_aria = t(lang, TextKey::RemoveRoutingKey).to_owned();
            if ui
                .button("")
                .icon(icons::icon_source("Trash2", theme.muted_foreground))
                .icon_only()
                .ghost()
                .small()
                .disabled(disabled)
                .tooltip(remove_aria.clone())
                .aria_label(remove_aria)
                .clicked()
            {
                state.delete_target = Some(id.to_owned());
            }
        });
}
