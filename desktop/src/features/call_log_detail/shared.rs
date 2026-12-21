//! 详情页共用小件：复制 / 另存按钮、请求头响应头折叠块、精确数格式化。

use cpui::{Style, Ui};
use serde_json::Value;
use wr_viewmodel::call_log_detail::pretty_json;
use wr_viewmodel::format::{NumberUnitLocale, format_exact_number};
use wr_viewmodel::network::network_header_rows;

use crate::features::call_log_detail::state::{
    CallLogDetailAction, CallLogDetailOutcome, timestamp_ms,
};
use crate::ui::ClipboardFn;
use crate::ui::feedback::{self, CopiedFeedback};
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

/// `exactOrDash`：缺省显示 `-`，有值按千分位整数格式化。
pub(crate) fn exact_or_dash(value: Option<f64>, locale: NumberUnitLocale) -> String {
    match value {
        Some(value) => format_exact_number(value, locale),
        None => "-".to_owned(),
    }
}

/// 当前 epoch 毫秒（在途计时与 header 摘要用）。
pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or(0)
}

/// 带可见文案的复制按钮（成功显示对勾 +「已复制」）。返回是否被点击。
#[allow(clippy::too_many_arguments)]
pub(crate) fn copy_text_button(
    ui: &mut Ui<'_>,
    lang: Lang,
    copied: &mut Option<CopiedFeedback>,
    clipboard: &mut ClipboardFn,
    key: &str,
    value: &str,
    icon: &'static str,
    disabled: bool,
) -> bool {
    let theme = ui.theme();
    let copied_now = feedback::is_copied(copied, key);
    let label = if copied_now {
        t(lang, TextKey::Copied)
    } else {
        t(lang, TextKey::Copy)
    };
    let color = if copied_now {
        theme.success
    } else {
        theme.muted_foreground
    };
    let clicked = ui
        .button(label.to_owned())
        .outline()
        .small()
        .icon(icons::icon_source(
            if copied_now { "Check" } else { icon },
            color,
        ))
        .disabled(disabled)
        .clicked();
    if clicked {
        feedback::copy_value(ui, copied, clipboard, lang, key, value);
    }
    clicked
}

/// 另存按钮（带下载图标与可见文案）；点击产出 `SaveFile`（导出原始文本）。
pub(crate) fn save_button(
    ui: &mut Ui<'_>,
    lang: Lang,
    base_name: &str,
    extension: &str,
    content: &str,
    disabled: bool,
    outcome: &mut CallLogDetailOutcome,
) -> bool {
    let theme = ui.theme();
    let clicked = ui
        .button(t(lang, TextKey::Download).to_owned())
        .outline()
        .small()
        .icon(icons::icon_source("Download", theme.muted_foreground))
        .disabled(disabled)
        .clicked();
    if clicked {
        outcome.actions.push(CallLogDetailAction::SaveFile {
            suggested_name: format!("{base_name}-{}.{extension}", timestamp_ms()),
            content: content.to_owned(),
        });
    }
    clicked
}

/// 正文空态：未捕获时显式说明原因（捕获关闭或该记录无正文），不以空白代替。
pub(crate) fn empty_body_hint(
    ui: &mut Ui<'_>,
    lang: Lang,
    capture_status: Option<&str>,
    no_body_key: TextKey,
) {
    let theme = ui.theme();
    let text = if capture_status == Some("unavailable") {
        t(
            lang,
            TextKey::NoBodyCapturedBodyCaptureIsOffOrThisRecordHasNoBodyEnableItInSet,
        )
        .to_owned()
    } else {
        t(lang, no_body_key).to_owned()
    };
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .min_h(120.0)
            .items_center()
            .justify_center()
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.15)),
    )
    .children(|ui| {
        ui.text(text)
            .text_size(12.0)
            .text_color(theme.muted_foreground);
    });
}

/// 请求头 / 响应头折叠块（标题 + 计数 + 复制 / 另存；展开后逐行键值）。
#[allow(clippy::too_many_arguments)]
pub(crate) fn headers_block(
    ui: &mut Ui<'_>,
    lang: Lang,
    title: &str,
    empty_label: &str,
    headers: Option<&Value>,
    open: &mut bool,
    copied: &mut Option<CopiedFeedback>,
    copy_key: &str,
    clipboard: &mut ClipboardFn,
    outcome: &mut CallLogDetailOutcome,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let map = headers.and_then(Value::as_object);
    let rows = map.map(network_header_rows).unwrap_or_default();
    let count = rows.len();
    let pretty = headers.map(pretty_json).unwrap_or_else(|| "{}".to_owned());
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .rounded(theme.radius)
            .border(1.0, theme.border),
    )
    .children(|ui| {
        ui.container(
            Style::row()
                .w_fill()
                .min_w(0.0)
                .items_center()
                .gap(6.0)
                .px(10.0)
                .py(6.0),
        )
        .children(|ui| {
            let arrow_label = t(
                lang,
                if *open {
                    TextKey::Collapse
                } else {
                    TextKey::Expand
                },
            );
            if ui
                .button("")
                .icon(icons::icon_source(
                    if *open { "ChevronDown" } else { "ChevronRight" },
                    muted,
                ))
                .icon_only()
                .ghost()
                .small()
                .tooltip(arrow_label)
                .aria_label(arrow_label)
                .clicked()
            {
                *open = !*open;
            }
            ui.text(format!("{title} ({count})"))
                .text_size(11.0)
                .font_semibold()
                .text_color(muted);
            ui.spacer();
            if count > 0 {
                copy_text_button(
                    ui, lang, copied, clipboard, copy_key, &pretty, "Copy", false,
                );
                save_button(ui, lang, title, "json", &pretty, false, outcome);
            }
        });
        if *open {
            ui.container(Style::row().w_fill().h(1.0).bg(theme.border.alpha(0.6)));
            if count == 0 {
                ui.container(Style::row().w_fill().px(10.0).py(10.0))
                    .children(|ui| {
                        ui.text(empty_label.to_owned())
                            .text_size(11.0)
                            .text_color(muted);
                    });
            } else {
                for (index, (name, value)) in rows.iter().enumerate() {
                    if index > 0 {
                        ui.container(Style::row().w_fill().h(1.0).bg(theme.border.alpha(0.35)));
                    }
                    ui.container(
                        Style::row()
                            .w_fill()
                            .min_w(0.0)
                            .items_start()
                            .gap(10.0)
                            .px(10.0)
                            .py(5.0),
                    )
                    .children(|ui| {
                        ui.text(name.clone())
                            .mono()
                            .text_size(11.0)
                            .text_color(muted)
                            .w(170.0);
                        ui.text(value.clone())
                            .mono()
                            .text_size(11.0)
                            .w_fill()
                            .selectable();
                    });
                }
            }
        }
    });
}
