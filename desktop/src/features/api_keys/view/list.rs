use super::*;

#[derive(Default, Clone, Copy)]
pub(super) struct StatusCounts {
    all: usize,
    enabled: usize,
    disabled: usize,
    expired: usize,
    exhausted: usize,
}

impl StatusCounts {
    pub(super) fn of(self, filter: ApiKeyStatusFilter) -> usize {
        match filter {
            ApiKeyStatusFilter::All => self.all,
            ApiKeyStatusFilter::Enabled => self.enabled,
            ApiKeyStatusFilter::Disabled => self.disabled,
            ApiKeyStatusFilter::Expired => self.expired,
            ApiKeyStatusFilter::Exhausted => self.exhausted,
        }
    }
}

pub(super) fn effective_status(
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
pub(super) fn status_counts(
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

#[allow(clippy::too_many_arguments)]
pub(super) fn list_card(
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

pub(super) const COLUMN_WEIGHTS: [f32; 9] = [1.1, 1.5, 0.85, 0.5, 0.85, 0.95, 0.7, 0.7, 0.55];

pub(super) fn header_row(ui: &mut Ui<'_>, ctx: &ApiKeysContext) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let usage_hint = t(
        lang,
        TextKey::CumulativeUsageWithinTheLogRetentionPeriodWithAQuotaSetShowsUsed,
    )
    .to_owned();
    // 固定高度的网格在 CPUI 里按内容行高排布，外层列容器负责把表头垂直居中。
    ui.container(Style::column().w_fill().min_w(0.0).h(36.0).justify_center())
        .children(|ui| {
            ui.grid_cols(9)
                .col_weights(&COLUMN_WEIGHTS)
                .w_fill()
                .min_w(0.0)
                .items_center()
                .gap(8.0)
                .px(16.0)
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
pub(super) fn wide_row(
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
pub(super) fn compact_row(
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

pub(super) fn compact_field(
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

pub(super) fn empty_state(
    ui: &mut Ui<'_>,
    state: &mut ApiKeysUiState,
    editable: bool,
    ctx: &ApiKeysContext,
) {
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

pub(super) fn no_match_state(ui: &mut Ui<'_>, state: &mut ApiKeysUiState, ctx: &ApiKeysContext) {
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
