//! 自定义请求头编辑器（P7 方案 §11，修 U3）。
//!
//! 行编辑：键 / 值输入框失焦或回车时置 `commit`（由调用方一次收敛落库，避免
//! 每次击键写配置）；行 `id` 稳定（自身提交后不重建行，焦点不丢）；同名键
//! （trim + 大小写不敏感）就地提示（U3：不再静默覆盖）。

use cpui::{Style, Ui};

use crate::ui::components::field::field_label_hint;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

/// 一行自定义请求头（`id` 稳定标识，由调用方分配并递增）。
#[derive(Clone, Debug, PartialEq)]
pub struct HeaderRow {
    pub id: u64,
    pub key: String,
    pub value: String,
}

/// 一帧的编辑结果。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeadersEditorOutcome {
    /// 失焦 / 回车 / 删除行后需要收敛落库。
    pub commit: bool,
    /// 行结构变化（添加 / 删除）。
    pub changed: bool,
}

pub fn headers_editor(
    ui: &mut Ui<'_>,
    rows: &mut Vec<HeaderRow>,
    next_id: &mut u64,
    duplicates: &[bool],
    lang: Lang,
    editable: bool,
) -> HeadersEditorOutcome {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let danger = theme.danger;
    let mut outcome = HeadersEditorOutcome::default();

    ui.column().w_fill().min_w(0.0).gap(6.0).children(|ui| {
        ui.row()
            .w_fill()
            .items_center()
            .justify_between()
            .gap(8.0)
            .children(|ui| {
                ui.row().min_w(0.0).items_center().gap(4.0).children(|ui| {
                    ui.text(t(lang, TextKey::CustomRequestHeaders).to_owned())
                        .text_size(12.0)
                        .font_medium();
                    let hint = format!(
                        "{}\n{}",
                        t(
                            lang,
                            TextKey::OverrideIndividualHeadersSuppliedByTheClientFingerprintPreset
                        ),
                        t(lang, TextKey::CustomRequestHeadersHint)
                    );
                    field_label_hint(ui, &hint);
                });
                let add_label = t(lang, TextKey::AddHeader).to_owned();
                if ui
                    .button(add_label)
                    .outline()
                    .small()
                    .icon(icons::icon_source("Plus", muted))
                    .disabled(!editable)
                    .clicked()
                {
                    *next_id = next_id.wrapping_add(1);
                    rows.push(HeaderRow {
                        id: *next_id,
                        key: String::new(),
                        value: String::new(),
                    });
                    outcome.changed = true;
                }
            });

        if rows.is_empty() {
            ui.container(
                Style::row()
                    .w_fill()
                    .items_center()
                    .justify_center()
                    .gap(6.0)
                    .px(12.0)
                    .py(10.0)
                    .rounded(theme.radius)
                    .border(1.0, theme.border.alpha(0.6))
                    .bg(theme.muted.alpha(0.2)),
            )
            .children(|ui| {
                icons::draw(ui, "Braces", 14.0, muted.alpha(0.5));
                ui.text(t(lang, TextKey::NoCustomHeadersYet).to_owned())
                    .text_size(11.0)
                    .text_color(muted);
            });
            return;
        }

        ui.row().w_fill().gap(6.0).px(2.0).children(|ui| {
            ui.text(t(lang, TextKey::HeaderName).to_owned())
                .text_size(10.5)
                .text_color(muted)
                .w(168.0);
            ui.text(t(lang, TextKey::HeaderValue).to_owned())
                .text_size(10.5)
                .text_color(muted);
        });

        let mut remove_index: Option<usize> = None;
        let key_aria = t(lang, TextKey::HeaderName).to_owned();
        let value_aria = t(lang, TextKey::HeaderValue).to_owned();
        for (index, row) in rows.iter_mut().enumerate() {
            let duplicate = duplicates.get(index).copied().unwrap_or(false);
            let remove_aria = if row.key.trim().is_empty() {
                format!("{} {}", t(lang, TextKey::Remove), key_aria)
            } else {
                format!("{} {}", t(lang, TextKey::Remove), row.key.trim())
            };
            ui.column().w_fill().min_w(0.0).gap(2.0).children(|ui| {
                ui.row()
                    .w_fill()
                    .min_w(0.0)
                    .items_center()
                    .gap(6.0)
                    .children(|ui| {
                        ui.container(Style::row().w(168.0).min_w(0.0))
                            .children(|ui| {
                                let response = ui
                                    .text_input(&mut row.key)
                                    .w_fill()
                                    .aria_label(key_aria.clone())
                                    .placeholder("User-Agent")
                                    .disabled(!editable)
                                    .response();
                                if response.lost_focus() || response.submitted() {
                                    outcome.commit = true;
                                }
                            });
                        ui.container(Style::row().w_fill().min_w(0.0))
                            .children(|ui| {
                                let response = ui
                                    .text_input(&mut row.value)
                                    .w_fill()
                                    .aria_label(value_aria.clone())
                                    .placeholder("value")
                                    .disabled(!editable)
                                    .response();
                                if response.lost_focus() || response.submitted() {
                                    outcome.commit = true;
                                }
                            });
                        if ui
                            .button("")
                            .icon(icons::icon_source("Trash2", muted))
                            .icon_only()
                            .ghost()
                            .small()
                            .disabled(!editable)
                            .tooltip(remove_aria.clone())
                            .aria_label(remove_aria)
                            .clicked()
                        {
                            remove_index = Some(index);
                        }
                    });
                if duplicate {
                    ui.text(t(lang, TextKey::DuplicateHeaderName).to_owned())
                        .text_size(10.5)
                        .text_color(danger);
                }
            });
        }
        if let Some(index) = remove_index {
            rows.remove(index);
            outcome.changed = true;
            outcome.commit = true;
        }
    });

    outcome
}
