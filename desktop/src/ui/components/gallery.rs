//! 基础控件预览页（方案 §7.1）：全部控件走 CPUI 内建 + 主题 token。
//! 只用于控件截图基线与人工对照，不接入生产壳。

use crate::ui::components::select::UiSelectExt;
use cpui::Ui;

use crate::ui::components::{field, surface};
use crate::ui::icons;

/// 预览页的交互状态。
#[derive(Debug)]
pub struct GalleryState {
    pub input: String,
    pub textarea: String,
    pub switch: bool,
    pub checkbox: bool,
    pub select: &'static str,
    pub combo: &'static str,
    pub segment: &'static str,
    pub tab: &'static str,
}

impl Default for GalleryState {
    fn default() -> Self {
        Self {
            input: "WRouter".to_owned(),
            textarea: "多行输入示例\n第二行".to_owned(),
            switch: true,
            checkbox: true,
            select: "a",
            combo: "a",
            segment: "one",
            tab: "overview",
        }
    }
}

/// 声明控件预览页（整页滚动）。
pub fn gallery(ui: &mut Ui<'_>, state: &mut GalleryState) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    ui.scroll().fill().p(20.0).gap(14.0).children(|ui| {
        ui.heading("WRouter controls");

        // ---- 按钮 ----
        surface::card(ui).p(14.0).gap(10.0).children(|ui| {
            ui.text("Buttons").font_semibold();
            ui.row().gap(8.0).flex_wrap().items_center().children(|ui| {
                ui.button("Primary").primary();
                ui.button("Outline").outline();
                ui.button("Ghost").ghost();
                ui.button("Danger").danger();
                ui.button("Small").small().outline();
                ui.button("Loading").loading(true).outline();
                ui.button("Disabled").disabled(true).outline();
                if ui
                    .button("Next")
                    .primary()
                    .icon_end(icons::icon_source("ArrowRight", theme.accent_foreground))
                    .clicked()
                {}
            });
            ui.row().gap(8.0).items_center().children(|ui| {
                for (label, tone) in [
                    ("Neutral", 0u8),
                    ("Accent", 1),
                    ("Success", 2),
                    ("Warning", 3),
                    ("Danger", 4),
                ] {
                    let badge = ui.badge(label);
                    match tone {
                        1 => drop(badge.primary()),
                        2 => drop(badge.success()),
                        3 => drop(badge.warning()),
                        4 => drop(badge.danger()),
                        _ => drop(badge),
                    }
                }
                let anchor = ui.text("Tooltip").response();
                ui.tooltip(&anchor, "Tooltip text");
                ui.icon(cpui::IconName::Info).text_color(muted);
                ui.spinner().size(14.0);
            });
        });

        // ---- 输入控件 ----
        surface::card(ui).p(14.0).gap(10.0).children(|ui| {
            ui.text("Inputs").font_semibold();
            ui.row().gap(12.0).items_start().children(|ui| {
                ui.column().w(220.0).gap(4.0).children(|ui| {
                    field::field_label(ui, "Text input", Some("Single-line input\nSecond line"));
                    ui.text_input(&mut state.input).placeholder("Name");
                });
                ui.column().w(220.0).gap(4.0).children(|ui| {
                    field::field_label(ui, "Textarea", None);
                    ui.textarea(&mut state.textarea).h(70.0);
                });
            });
            ui.row().gap(12.0).items_center().children(|ui| {
                ui.switch(&mut state.switch, "Switch");
                ui.checkbox(&mut state.checkbox, "Checkbox");
                let select_options = [("a", "Alpha"), ("b", "Beta")];
                ui.select_adaptive(&mut state.select, &select_options)
                    .w(140.0)
                    .changed();
                let combo_options = [("a", "Alpha"), ("b", "Beta"), ("c", "Gamma")];
                ui.combobox(&mut state.combo, &combo_options)
                    .placeholder("Combobox")
                    .w(160.0);
            });
            ui.row().gap(12.0).items_center().children(|ui| {
                ui.with_theme(crate::ui::theme::segmented_theme(&ui.theme()), |ui| {
                    ui.segmented(&mut state.segment).children(|group| {
                        group.item("one", "One");
                        group.item("two", "Two");
                    });
                });
                ui.tabs(
                    &mut state.tab,
                    &[("overview", "Overview"), ("details", "Details")],
                );
            });
        });

        // ---- 浮层与反馈 ----
        surface::card(ui).p(14.0).gap(10.0).children(|ui| {
            ui.text("Overlays & feedback").font_semibold();
            ui.row().gap(8.0).flex_wrap().children(|ui| {
                if ui.button("Dialog").outline().clicked() {
                    ui.open_dialog("gallery-dialog");
                }
                if ui.button("Alert dialog").outline().clicked() {
                    ui.open_dialog("gallery-alert");
                }
                let popover_trigger = ui.button("Popover").outline().response();
                ui.popover(&popover_trigger).children(|ui| {
                    ui.text("Popover content").font_semibold();
                    ui.text("Anchored to its trigger.").muted();
                });
                let dropdown_trigger = ui.button("Dropdown").outline().response();
                ui.dropdown_menu(&dropdown_trigger).children(|ui| {
                    ui.menu_item("Rename");
                    ui.menu_item("Duplicate");
                    ui.menu_separator();
                    ui.menu_item("Delete").danger();
                });
                if ui.button("Toast").outline().clicked() {
                    ui.toast("Saved")
                        .success()
                        .duration(std::time::Duration::from_millis(1800));
                }
            });
            ui.alert("Neutral alert").title("Alert");
            ui.alert("Permission denied").danger().title("Error");
        });

        // ---- 数据展示 ----
        surface::card(ui).p(14.0).gap(10.0).children(|ui| {
            ui.text("Data display").font_semibold();
            let columns = [
                cpui::TableColumn::new("Name").w(160.0),
                cpui::TableColumn::new("State").w(100.0),
                cpui::TableColumn::new("Latency").w(100.0),
            ];
            ui.table(&columns, 6)
                .row_height(28.0)
                .h(140.0)
                .show(|row, index| {
                    row.text(format_args!("Provider {}", index + 1));
                    row.text("ready");
                    row.text(format_args!("{} ms", 12 + index * 3));
                });
            ui.list(30)
                .row_height(24.0)
                .h(110.0)
                .bordered()
                .show(|ui, index| {
                    ui.text(format_args!("List row {}", index + 1)).text_sm();
                });
            ui.row().gap(12.0).items_center().children(|ui| {
                ui.empty("No items")
                    .icon(icons::icon_source("Inbox", muted))
                    .description("Nothing here yet.");
                ui.column().gap(6.0).children(|ui| {
                    ui.skeleton().w(180.0).h(14.0);
                    ui.skeleton().w(120.0).h(14.0);
                });
            });
        });
    });

    ui.dialog("gallery-dialog").title("Dialog").children(|ui| {
        ui.text("Dialog body.");
        ui.row().gap(8.0).justify_end().children(|ui| {
            if ui.button("Close").outline().clicked() {
                ui.close_dialog("gallery-dialog");
            }
            if ui.button("Confirm").primary().clicked() {
                ui.close_dialog("gallery-dialog");
            }
        });
    });
    let _ = ui
        .alert_dialog("gallery-alert", "Delete item?")
        .description("This cannot be undone.")
        .confirm("Delete")
        .danger()
        .confirmed();
}
