//! 设置域共用界面小件：分区标题、开关行、键值行、提示框、配置缺失面板、
//! 带本地缓冲与就地校验的数值输入（U2）。

use cpui::{Color, Style, Ui};

use crate::features::config::ConfigPhase;
use crate::features::settings::state::DraftText;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

/// 分区标题（13.5 semibold）+ 可选说明（11 muted）。
pub fn section_header(ui: &mut Ui<'_>, title: &str, description: Option<&str>) {
    let theme = ui.theme();
    ui.column().w_fill().min_w(0.0).gap(2.0).children(|ui| {
        ui.text(title.to_owned()).text_size(13.5).font_semibold();
        if let Some(description) = description {
            ui.text(description.to_owned())
                .text_size(11.0)
                .line_height(16.0)
                .text_color(theme.muted_foreground);
        }
    });
}

/// 整行开关（图标片 + 标题 + 说明 + 右侧开关）；返回是否被切换。
pub fn switch_row(
    ui: &mut Ui<'_>,
    checked: &mut bool,
    disabled: bool,
    icon: &'static str,
    label: &str,
    description: &str,
) -> bool {
    let theme = ui.theme();
    let mut changed = false;
    let tile_bg = if *checked {
        theme.accent.alpha(0.12)
    } else {
        theme.muted
    };
    let icon_color = if *checked {
        theme.accent
    } else {
        theme.muted_foreground
    };
    ui.container(
        Style::row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(12.0)
            .p(12.0)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.25)),
    )
    .disabled(disabled)
    .children(|ui| {
        ui.container(
            Style::row()
                .w(32.0)
                .h(32.0)
                .items_center()
                .justify_center()
                .rounded(theme.radius)
                .bg(tile_bg),
        )
        .children(|ui| {
            icons::draw(ui, icon, 16.0, icon_color);
        });
        ui.column().w_fill().min_w(0.0).gap(2.0).children(|ui| {
            ui.text(label.to_owned()).text_size(13.5).font_semibold();
            ui.text(description.to_owned())
                .text_size(11.0)
                .line_height(16.0)
                .text_color(theme.muted_foreground);
        });
        changed = ui
            .switch(checked, "")
            .aria_label(label.to_owned())
            .disabled(disabled)
            .changed();
    });
    changed && !disabled
}

/// 键值行（`bg-muted/20`，宽版 label 固定 160 两列，紧凑布局竖排）。
pub fn kv_row(ui: &mut Ui<'_>, compact: bool, label: &str, value: &str, mono: bool) {
    let theme = ui.theme();
    ui.container(
        Style::row()
            .w_fill()
            .min_w(0.0)
            .items_center()
            .gap(8.0)
            .px(8.0)
            .py(6.0)
            .rounded(theme.radius)
            .bg(theme.muted.alpha(0.25))
            .when(compact, |style| style.flex_col().items_start().gap(2.0)),
    )
    .children(|ui| {
        ui.text(label.to_owned())
            .text_size(11.0)
            .font_medium()
            .text_color(theme.muted_foreground)
            .when(!compact, |text| text.w(160.0));
        ui.text(value.to_owned())
            .when(mono, |text| text.mono())
            .text_size(11.0)
            .text_color(theme.foreground)
            .w_fill();
    });
}

/// 浅色信息盒（`bg-muted/20` + 1px border）。
pub fn info_box(ui: &mut Ui<'_>, text: &str) {
    let theme = ui.theme();
    ui.container(
        Style::column()
            .w_fill()
            .px(12.0)
            .py(8.0)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.25)),
    )
    .children(|ui| {
        ui.text(text.to_owned())
            .text_size(11.0)
            .line_height(16.0)
            .text_color(theme.muted_foreground);
    });
}

/// 警告盒（非回环监听提示）。
pub fn warning_box(ui: &mut Ui<'_>, text: &str) {
    let theme = ui.theme();
    ui.container(
        Style::column()
            .w_fill()
            .px(12.0)
            .py(8.0)
            .rounded(theme.radius)
            .border(1.0, theme.warning.alpha(0.30))
            .bg(theme.warning.alpha(0.05)),
    )
    .children(|ui| {
        ui.text(text.to_owned())
            .text_size(11.0)
            .line_height(16.0)
            .text_color(theme.warning);
    });
}

/// 错误盒（`border-destructive/30 bg-destructive/5`）。
pub fn danger_box(ui: &mut Ui<'_>, text: &str) {
    let theme = ui.theme();
    ui.container(
        Style::row()
            .w_fill()
            .min_w(0.0)
            .items_start()
            .gap(8.0)
            .px(12.0)
            .py(8.0)
            .rounded(theme.radius)
            .border(1.0, theme.danger.alpha(0.30))
            .bg(theme.danger.alpha(0.05)),
    )
    .children(|ui| {
        icons::draw(ui, "CircleAlert", 14.0, theme.danger);
        ui.text(text.to_owned())
            .text_size(11.0)
            .line_height(16.0)
            .text_color(theme.danger)
            .w_fill();
    });
}

/// 成功盒（导出完成等）。
pub fn success_box(ui: &mut Ui<'_>, text: &str) {
    let theme = ui.theme();
    ui.container(
        Style::column()
            .w_fill()
            .px(12.0)
            .py(8.0)
            .rounded(theme.radius)
            .border(1.0, theme.success.alpha(0.30))
            .bg(theme.success.alpha(0.05)),
    )
    .children(|ui| {
        ui.text(text.to_owned())
            .text_size(11.0)
            .line_height(16.0)
            .text_color(theme.success);
    });
}

/// 配置尚未可用时的占位（骨架 / 加载失败提示 / 未配置）。
pub fn config_missing(ui: &mut Ui<'_>, lang: Lang, phase: &ConfigPhase) {
    let theme = ui.theme();
    match phase {
        ConfigPhase::Loading => {
            ui.column().w_fill().gap(8.0).children(|ui| {
                ui.skeleton().w_fill().h(16.0);
                ui.skeleton().w(260.0).h(16.0);
                ui.skeleton().w_fill().h(16.0);
            });
        }
        ConfigPhase::Failed(_) => {
            ui.text(t(lang, TextKey::ConfigLoadFailed))
                .text_size(12.5)
                .text_color(theme.muted_foreground);
        }
        ConfigPhase::Ready => {
            ui.text(t(lang, TextKey::NotConfigured))
                .text_size(12.5)
                .text_color(theme.muted_foreground);
        }
    }
}

/// 小图标片（32×32 圆角底）。
pub fn icon_tile(ui: &mut Ui<'_>, icon: &'static str, tint: Color) {
    let theme = ui.theme();
    ui.container(
        Style::row()
            .w(32.0)
            .h(32.0)
            .items_center()
            .justify_center()
            .rounded(theme.radius)
            .bg(tint.alpha(0.12)),
    )
    .children(|ui| {
        icons::draw(ui, icon, 16.0, tint);
    });
}

/// 带本地缓冲与就地校验的数值输入（U2）：
/// 输入变化时先改本地文本；仅当校验通过才返回新值交给配置草稿提交，
/// 无效输入就地展示错误、不写配置（清空不等于 0）。
pub fn numeric_field<T>(
    ui: &mut Ui<'_>,
    lang: Lang,
    label: &str,
    draft: &mut DraftText,
    disabled: bool,
    validate: impl Fn(&str) -> Result<T, TextKey>,
) -> Option<T> {
    let mut text = draft.text.clone();
    let error_text = draft.error.map(|key| t(lang, key).to_owned());
    let response = ui
        .field(label.to_owned())
        .when_some(error_text, |field, error| field.error(error))
        .children(|ui| ui.text_input(&mut text).disabled(disabled).response());
    let changed = response.changed();
    if changed && !disabled {
        draft.edit(text);
    }
    let result = validate(&draft.text);
    draft.error = result.as_ref().err().copied();
    if response.lost_focus() && result.is_ok() && !disabled {
        draft.dirty = false;
    }
    if changed && !disabled {
        result.ok()
    } else {
        None
    }
}
