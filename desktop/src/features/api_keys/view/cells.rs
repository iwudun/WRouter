use super::*;

pub(super) fn name_cell(ui: &mut Ui<'_>, lang: Lang, item: &ApiKeyListItem) {
    ui.row().min_w(0.0).items_center().gap(6.0).children(|ui| {
        ui.text(item.name.clone())
            .text_size(12.5)
            .font_medium()
            .truncate()
            .tooltip(item.name.clone());
        if let Some(source) = item.allowed_source {
            let (label_key, badge_kind) = match source {
                wr_viewmodel::RequestSource::Local => {
                    (TextKey::LocalOnly, crate::ui::theme::SourceBadge::Local)
                }
                wr_viewmodel::RequestSource::External => (
                    TextKey::ExternalOnly,
                    crate::ui::theme::SourceBadge::External,
                ),
            };
            let scoped = crate::ui::theme::source_badge_theme(&ui.theme(), badge_kind);
            ui.with_theme(scoped, |ui| {
                ui.badge(t(lang, label_key))
                    .tooltip(t(lang, TextKey::RequestSourceHint).to_owned());
            });
        }
        if !item.allowed_ips.is_empty() {
            ui.badge(format!("{} IP", item.allowed_ips.len()))
                .tooltip(item.allowed_ips.join("\n"));
        }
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

pub(super) fn routing_key_cell(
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

pub(super) fn status_cell(
    ui: &mut Ui<'_>,
    lang: Lang,
    item: &ApiKeyListItem,
    status: ApiKeyEffectiveStatus,
) {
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
            let Some(short_date) = format_date_with_optional_year(expires_at, lang.to_viewmodel())
            else {
                return;
            };
            let expiring = expiration_status == ApiKeyExpirationStatus::Expiring;
            let color = if expiring {
                theme.warning
            } else {
                theme.muted_foreground.alpha(0.8)
            };
            let line = format!("{} {}", t(lang, TextKey::Expires), short_date);
            let tooltip = format_datetime_full(expires_at, lang.to_viewmodel())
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

pub(super) fn calls_cell(ui: &mut Ui<'_>, usage: Option<&QuotaUsageDto>, ctx: &ApiKeysContext) {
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

pub(super) fn localized_window_label(lang: Lang, window_label: &str) -> String {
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
pub(super) enum QuotaTone {
    Normal,
    Warn,
    Exceeded,
}

pub(super) fn quota_tone(ratio: Option<f64>) -> QuotaTone {
    match ratio {
        Some(ratio) if ratio >= 1.0 => QuotaTone::Exceeded,
        Some(ratio) if ratio >= 0.8 => QuotaTone::Warn,
        _ => QuotaTone::Normal,
    }
}

pub(super) fn quota_cell(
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

pub(super) fn time_cell(ui: &mut Ui<'_>, lang: Lang, value: Option<&str>) {
    let theme = ui.theme();
    let parsed = value.and_then(|value| {
        if value.trim().is_empty() {
            None
        } else {
            format_timestamp_parts(value, lang.to_viewmodel())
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
pub(super) fn actions_cell(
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
            let edit_aria = t(lang, TextKey::EditRoutingKeyAria).to_owned();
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
