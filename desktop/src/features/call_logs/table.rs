//! 调用日志宽表：11 列（最小宽 1310，超出部分按权重分给弹性列）、表头与行
//! 单元格。列定义与行单元格共用同一份宽度，改列只改 [`columns`]。

use cpui::{Style, Ui};
use wr_viewmodel::RequestSource;
use wr_viewmodel::call_logs::{
    CALL_LOG_MIN_WIDTH, CallLogStatus, cache_hit_rate_tooltip, decode_tps, display_duration_ms,
    effective_status, entry_cache_hit_rate, format_hit_rate_cell, known_reasoning_effort,
    output_tps,
};
use wr_viewmodel::datetime::format_datetime_seconds;
use wr_viewmodel::dto::logs::CallLogEntry;
use wr_viewmodel::format::{format_compact_number, format_cost, format_duration};

use crate::features::call_logs::state::status_keys::{status_label_key, status_tone};
use crate::features::call_logs::{CallLogsContext, CallLogsUiState};
use crate::ui::ClipboardFn;
use crate::ui::feedback;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;
use crate::widgets::wide_table::{self, CellAlign, Column};

/// 表头高度。
pub const HEADER_HEIGHT: f32 = 36.0;

/// 每列的对齐与基础宽度 / 弹性权重（列 0 固定 24，其余 10 列按旧 grid 模板）。
const FLEX_BASE: [f32; 10] = [
    166.0, 92.0, 230.0, 84.0, 80.0, 220.0, 84.0, 96.0, 122.0, 112.0,
];
const FLEX_WEIGHT: [f32; 10] = [1.0, 0.6, 1.4, 0.55, 0.5, 1.2, 0.5, 0.55, 0.7, 0.65];

/// 依据可用宽度算出 11 列宽度：至少 `CALL_LOG_MIN_WIDTH`，多出的宽度按旧
/// grid 的 fr 权重分给弹性列。
pub fn columns(available_width: f32) -> Vec<Column> {
    let target = available_width.max(CALL_LOG_MIN_WIDTH);
    let extra = (target - CALL_LOG_MIN_WIDTH).max(0.0);
    let weight_sum: f32 = FLEX_WEIGHT.iter().sum();
    let mut columns = vec![Column::new(24.0, CellAlign::Center)];
    for (base, weight) in FLEX_BASE.iter().zip(FLEX_WEIGHT.iter()) {
        columns.push(Column::new(
            base + extra * weight / weight_sum,
            CellAlign::Center,
        ));
    }
    columns
}

pub fn content_width(columns: &[Column]) -> f32 {
    columns
        .iter()
        .map(|column| column.width)
        .sum::<f32>()
        .max(CALL_LOG_MIN_WIDTH)
}

/// 表头行（11 列）。
pub fn header(ui: &mut Ui<'_>, lang: crate::ui::i18n::Lang, columns: &[Column]) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let labels: [Option<&str>; 11] = [
        None,
        Some(t(lang, TextKey::Time)),
        Some(t(lang, TextKey::RequestID)),
        Some(t(lang, TextKey::Model)),
        Some(t(lang, TextKey::Key)),
        Some(t(lang, TextKey::Status)),
        Some(t(lang, TextKey::Usage)),
        Some(t(lang, TextKey::CacheHitRateColumn)),
        Some(t(lang, TextKey::CostColumn)),
        Some(t(lang, TextKey::FirstTokenTotal)),
        Some(t(lang, TextKey::DecodeOutputSpeed)),
    ];
    for (index, column) in columns.iter().enumerate() {
        wide_table::cell(ui, *column, |ui| {
            if let Some(label) = labels.get(index).copied().flatten() {
                ui.row().items_center().gap(2.0).children(|ui| {
                    ui.text(label.to_owned())
                        .text_size(11.5)
                        .font_semibold()
                        .text_color(muted);
                    if index == 10 {
                        ui.text("(tok/s)".to_owned())
                            .text_size(10.0)
                            .text_color(muted);
                    }
                });
            }
        });
    }
}

/// 请求 ID：全 ID + 复制；下方来源徽章（本地 / 外部；旧行缺来源不显示）。
fn log_cell_request_id(
    ui: &mut Ui<'_>,
    ctx: &CallLogsContext,
    columns: &[Column],
    item: &CallLogEntry,
    clipboard: &mut ClipboardFn,
    state: &mut CallLogsUiState,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    wide_table::cell(ui, columns[2], |ui| {
        ui.column()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(4.0)
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .min_w(0.0)
                    .items_center()
                    .justify_center()
                    .gap(2.0)
                    .children(|ui| {
                        ui.text(item.request_id.clone())
                            .mono()
                            .text_size(12.5)
                            .font_medium()
                            .truncate()
                            .tooltip(item.request_id.clone());
                        let key = format!("req:{}", item.id);
                        if feedback::copy_button(
                            ui,
                            lang,
                            feedback::is_copied(&state.copied, &key),
                            false,
                            t(lang, TextKey::CopyRequestID).to_owned(),
                            t(lang, TextKey::CopyRequestID).to_owned(),
                        ) {
                            feedback::copy_value(
                                ui,
                                &mut state.copied,
                                clipboard,
                                lang,
                                &key,
                                &item.request_id,
                            );
                        }
                    });
                let source = item
                    .request_source
                    .as_deref()
                    .and_then(RequestSource::parse);
                if source.is_some() || item.caller_ip.is_some() {
                    ui.row().items_center().gap(4.0).children(|ui| {
                        if let Some(source) = source {
                            let (label_key, tooltip_key, badge_kind) = match source {
                                RequestSource::Local => (
                                    TextKey::SourceLocal,
                                    TextKey::SourceLocalTooltip,
                                    crate::ui::theme::SourceBadge::Local,
                                ),
                                RequestSource::External => (
                                    TextKey::SourceExternal,
                                    TextKey::SourceExternalTooltip,
                                    crate::ui::theme::SourceBadge::External,
                                ),
                            };
                            let scoped = crate::ui::theme::source_badge_theme(&theme, badge_kind);
                            ui.with_theme(scoped, |ui| {
                                ui.badge(t(lang, label_key))
                                    .tooltip(t(lang, tooltip_key).to_owned());
                            });
                        }
                        if let Some(ip) =
                            item.caller_ip.as_deref().filter(|value| !value.is_empty())
                        {
                            ui.text(ip.to_owned())
                                .mono()
                                .text_size(10.5)
                                .text_color(theme.muted_foreground)
                                .truncate()
                                .tooltip(ip.to_owned());
                        }
                    });
                }
            });
    });
}

#[allow(clippy::too_many_arguments)]
fn log_cell_model(
    ui: &mut Ui<'_>,
    ctx: &CallLogsContext,
    columns: &[Column],
    item: &CallLogEntry,
    clipboard: &mut ClipboardFn,
    state: &mut CallLogsUiState,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    wide_table::cell(ui, columns[3], |ui| {
        let badge_max = columns[3].width - 16.0;
        ui.column()
            .w_fill()
            .min_w(0.0)
            .max_w(badge_max)
            .items_center()
            .gap(4.0)
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .min_w(0.0)
                    .items_center()
                    .justify_center()
                    .gap(2.0)
                    .children(|ui| {
                        ui.text(item.model_label.clone())
                            .text_size(12.5)
                            .truncate()
                            .tooltip(item.model_label.clone());
                        let key = format!("model:{}", item.id);
                        if feedback::copy_button(
                            ui,
                            lang,
                            feedback::is_copied(&state.copied, &key),
                            false,
                            t(lang, TextKey::CopyModelName).to_owned(),
                            t(lang, TextKey::CopyModelName).to_owned(),
                        ) {
                            feedback::copy_value(
                                ui,
                                &mut state.copied,
                                clipboard,
                                lang,
                                &key,
                                &item.model_label,
                            );
                        }
                    });
                ui.row()
                    .items_center()
                    .justify_center()
                    .gap(6.0)
                    .children(|ui| {
                        let stream_label = if item.is_stream {
                            t(lang, TextKey::Streaming)
                        } else {
                            t(lang, TextKey::NonStreaming)
                        };
                        if item.is_stream {
                            // 旧版流式胶囊取 `--network-active-bg`（与 warning 同值）。
                            ui.badge(stream_label)
                                .warning()
                                .tooltip(stream_label.to_owned());
                        } else {
                            // 旧版非流式胶囊：`--network-panel-muted` 底 + muted 文字。
                            let pill_theme = crate::ui::theme::muted_pill_theme(&theme);
                            ui.with_theme(pill_theme, |ui| {
                                ui.badge(stream_label).tooltip(stream_label.to_owned());
                            });
                        }
                        if let Some(effort) = item
                            .reasoning_effort
                            .as_deref()
                            .filter(|value| !value.is_empty())
                        {
                            let effort_text = reasoning_effort_label(lang, effort);
                            ui.badge(effort_text)
                                .primary()
                                .icon(icons::icon_source("Brain", theme.accent))
                                .tooltip(format!(
                                    "{}: {effort}",
                                    t(lang, TextKey::ReasoningEffort)
                                ));
                        }
                    });
            });
    });
}

fn log_cell_usage(ui: &mut Ui<'_>, ctx: &CallLogsContext, columns: &[Column], item: &CallLogEntry) {
    let lang = ctx.lang;
    let locale = ctx.number_locale;
    wide_table::cell(ui, columns[6], |ui| {
        let cache_read = if item.cache_read_tokens > 0 {
            format_compact_number(item.cache_read_tokens as f64, locale)
        } else {
            "-".to_owned()
        };
        let cache_write = if item.cache_write_tokens > 0 {
            format_compact_number(item.cache_write_tokens as f64, locale)
        } else {
            "-".to_owned()
        };
        let first_line = format!(
            "{} {} · {} {}",
            t(lang, TextKey::Input),
            format_compact_number(item.input_tokens as f64, locale),
            t(lang, TextKey::CacheReadShort),
            cache_read,
        );
        let mut second_line = format!(
            "{} {}",
            t(lang, TextKey::Output),
            format_compact_number(item.output_tokens as f64, locale),
        );
        if item.reasoning_tokens > 0 {
            second_line.push_str(&format!(
                " · {} {}",
                t(lang, TextKey::ReasoningThinking),
                format_compact_number(item.reasoning_tokens as f64, locale)
            ));
        }
        if item.cache_write_tokens > 0 {
            second_line.push_str(&format!(
                " · {} {}",
                t(lang, TextKey::CacheWriteShort),
                cache_write
            ));
        }
        let first_title = format!(
            "{}: {} · {}: {}",
            t(lang, TextKey::Input),
            format_compact_number(item.input_tokens as f64, locale),
            t(lang, TextKey::CacheReadShort),
            format_compact_number(item.cache_read_tokens as f64, locale)
        );
        let second_title = format!(
            "{}: {}{} · {}: {}",
            t(lang, TextKey::Output),
            format_compact_number(item.output_tokens as f64, locale),
            if item.reasoning_tokens > 0 {
                format!(
                    " · {}: {}",
                    t(lang, TextKey::Thinking),
                    format_compact_number(item.reasoning_tokens as f64, locale)
                )
            } else {
                String::new()
            },
            t(lang, TextKey::CacheWriteShort),
            format_compact_number(item.cache_write_tokens as f64, locale)
        );
        ui.column()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(2.0)
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .min_w(0.0)
                    .justify_center()
                    .children(|ui| {
                        ui.text(first_line)
                            .mono()
                            .text_size(11.5)
                            .font_medium()
                            .truncate()
                            .tooltip(first_title);
                    });
                ui.row()
                    .w_fill()
                    .min_w(0.0)
                    .justify_center()
                    .children(|ui| {
                        ui.text(second_line)
                            .mono()
                            .text_size(11.5)
                            .font_medium()
                            .truncate()
                            .tooltip(second_title);
                    });
            });
    });
}

fn log_cell_cost(ui: &mut Ui<'_>, ctx: &CallLogsContext, columns: &[Column], item: &CallLogEntry) {
    let lang = ctx.lang;
    wide_table::cell(ui, columns[8], |ui| {
        let text = if item.cost_unpriced == Some(true) {
            t(lang, TextKey::Unpriced).to_owned()
        } else if let Some(usd) = item.cost_usd {
            format_cost(Some(usd), ctx.currency, ctx.usd_cny_rate, ctx.number_locale)
        } else {
            "-".to_owned()
        };
        ui.text(text)
            .mono()
            .text_size(12.5)
            .font_medium()
            .tooltip(t(lang, TextKey::CostColumn).to_owned());
    });
}

fn log_cell_timing(
    ui: &mut Ui<'_>,
    columns: &[Column],
    item: &CallLogEntry,
    now_ms: i64,
    in_flight: bool,
    lang: Lang,
) {
    wide_table::cell(ui, columns[9], |ui| {
        let first = match item.first_byte_ms {
            Some(value) => format!("{} / ", format_duration(value)),
            None => "- / ".to_owned(),
        };
        let total = format_duration(display_duration_ms(item, now_ms));
        ui.text(format!("{first}{total}"))
            .mono()
            .text_size(12.5)
            .font_medium()
            .when(in_flight, |text| {
                text.tooltip(t(lang, TextKey::RunningInProgress).to_owned())
            });
    });
}

/// 一行的全部单元格（不含外层容器；展开时高亮背景由调用方给）。
#[allow(clippy::too_many_arguments)]
pub fn row_cells(
    ui: &mut Ui<'_>,
    ctx: &CallLogsContext,
    columns: &[Column],
    item: &CallLogEntry,
    expanded: bool,
    now_ms: i64,
    clipboard: &mut ClipboardFn,
    state: &mut CallLogsUiState,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let lang = ctx.lang;
    let status = effective_status(item);
    let in_flight = matches!(status, CallLogStatus::Pending | CallLogStatus::Processing);
    let hit_rate = entry_cache_hit_rate(item);

    // 0) 展开 / 收起按钮（纯图标 + tooltip；行内还有复制按钮，不做整行可点）。
    wide_table::cell(ui, columns[0], |ui| {
        let label = if expanded {
            t(lang, TextKey::Collapse)
        } else {
            t(lang, TextKey::Expand)
        };
        let aria = format!("{label} {}", item.request_id);
        if ui
            .button("")
            .icon(icons::icon_source(
                if expanded {
                    "ChevronDown"
                } else {
                    "ChevronRight"
                },
                muted,
            ))
            .icon_only()
            .ghost()
            .small()
            .tooltip(label.to_owned())
            .aria_label(aria)
            .clicked()
        {
            state.toggle_expanded(item.id);
        }
    });

    // 1) 时间（本地时间 YYYY-MM-DD HH:mm:ss，悬停原文时间串）。
    wide_table::cell(ui, columns[1], |ui| {
        let text = format_datetime_seconds(&item.created_at);
        ui.text(text)
            .mono()
            .text_size(12.5)
            .font_medium()
            .truncate()
            .tooltip(item.created_at.clone());
    });

    // 2) 请求 ID + 复制，下方来源徽章。
    log_cell_request_id(ui, ctx, columns, item, clipboard, state);

    // 3) 模型：全名 + 复制；下方流式 / 思考强度徽标。
    log_cell_model(ui, ctx, columns, item, clipboard, state);

    // 4) 密钥。
    wide_table::cell(ui, columns[4], |ui| {
        let name = item.api_key_name.clone().unwrap_or_default();
        let display = if name.is_empty() {
            "-".to_owned()
        } else {
            name.clone()
        };
        let has_name = !name.is_empty();
        ui.text(display)
            .text_size(12.5)
            .font_medium()
            .truncate()
            .when(has_name, |text| text.tooltip(name));
    });

    // 5) 状态徽标（悬停给 HTTP 码与结束原因）。
    wide_table::cell(ui, columns[5], |ui| {
        let label = t(lang, status_label_key(status));
        ui.badge(label)
            .tone(status_tone(status))
            .when_some(status_tooltip(item), |badge, tip| badge.tooltip(tip));
    });

    // 6) 用量：两行（约数）；展开区用精确值。
    log_cell_usage(ui, ctx, columns, item);

    // 7) 缓存率（单一口径 + 悬停计算式）。
    wide_table::cell(ui, columns[7], |ui| {
        let cell = format_hit_rate_cell(hit_rate.as_ref());
        let tooltip = hit_rate.as_ref().map(|rate| {
            cache_hit_rate_tooltip(
                item,
                rate,
                if lang.is_zh() {
                    wr_viewmodel::Lang::Zh
                } else {
                    wr_viewmodel::Lang::En
                },
                ctx.number_locale,
            )
        });
        ui.text(cell)
            .mono()
            .text_size(12.5)
            .font_medium()
            .when_some(tooltip, |text, tip| text.tooltip(tip));
    });

    // 8) 费用三档：未定价（带去定价入口）/ 金额 / 无数据「-」。
    log_cell_cost(ui, ctx, columns, item);

    // 9) 首字 / 总耗时（在途本地插值并在 answerEndMs 冻结）。
    log_cell_timing(ui, columns, item, now_ms, in_flight, lang);

    // 10) 解码 / 输出速度（后端统一计算，缺失「-」）。
    wide_table::cell(ui, columns[10], |ui| {
        let decode = decode_tps(item)
            .map(|value| format!("{}", value.round() as i64))
            .unwrap_or_else(|| "-".to_owned());
        let output = output_tps(item)
            .map(|value| format!("{}", value.round() as i64))
            .unwrap_or_else(|| "-".to_owned());
        ui.text(format!("{decode} / {output}"))
            .mono()
            .text_size(12.5)
            .font_medium()
            .tooltip(
                t(
                    lang,
                    TextKey::DecodeVisibleTokensMeasuredDecodeWindowAnswerFlowWhenReasoningIs,
                )
                .to_owned(),
            );
    });
}

pub fn status_tooltip(item: &CallLogEntry) -> Option<String> {
    if item.status_code != 0 {
        let mut text = format!("HTTP {}", item.status_code);
        if let Some(reason) = item.end_reason.as_deref().filter(|value| !value.is_empty()) {
            text.push_str(&format!(" · {reason}"));
        }
        Some(text)
    } else {
        item.end_reason.clone().filter(|value| !value.is_empty())
    }
}

/// 思考强度标签：已知归一枚举按界面语言翻译，未知取值按原文显示。
pub fn reasoning_effort_label(lang: crate::ui::i18n::Lang, effort: &str) -> String {
    if !known_reasoning_effort(effort) {
        return effort.to_owned();
    }
    let key = match effort {
        "minimal" => TextKey::Minimal,
        "low" => TextKey::Low,
        "medium" => TextKey::Medium,
        "high" => TextKey::High,
        "xhigh" => TextKey::Xhigh,
        _ => TextKey::None,
    };
    t(lang, key).to_owned()
}

/// 行外层容器（背景随展开态高亮；整行可点，悬停有底色反馈）。
pub fn row_container<'u, 'a>(
    ui: &'u mut Ui<'a>,
    width: f32,
    expanded: bool,
) -> cpui::Container<'u, 'a> {
    let theme = ui.theme();
    // 旧版 `.network-row-selected` = `--network-row-selected`（与 --accent 同值），
    // 悬停底 = `--network-row-hover`（与 --muted 同值）。
    let background = if expanded {
        crate::ui::theme::accent_soft(&theme)
    } else {
        theme.surface
    };
    let container = ui.container(
        Style::row()
            .w(width)
            .min_w(width)
            .min_h(56.0)
            .items_center()
            .bg(background),
    );
    if expanded {
        container
    } else {
        container.hover(move |style| style.bg(theme.muted))
    }
}
