//! 排行榜列表与指标页签（P8 方案 §12.1）：可视区约 3 条、全部条目内部
//! 滚动；行 = 名次 + 名称 / 说明行 + 主数值。

use cpui::{Style, Ui};

/// 一行排行（文案由调用方格式化好）。
#[derive(Clone, Debug, PartialEq)]
pub struct RankingRowData {
    pub key: String,
    pub name: String,
    pub title: String,
    pub secondary: String,
    pub primary: String,
}

/// 排行榜列表：占满剩余高度；空态显示居中说明。
pub fn list(ui: &mut Ui<'_>, rows: &[RankingRowData], empty_label: &str) {
    let theme = ui.theme();
    if rows.is_empty() {
        ui.container(
            Style::row()
                .w_fill()
                .min_h(120.0)
                .fill()
                .items_center()
                .justify_center()
                .px(8.0),
        )
        .children(|ui| {
            ui.text(empty_label.to_owned())
                .text_size(11.0)
                .text_color(theme.muted_foreground);
        });
        return;
    }
    ui.scroll()
        .w_fill()
        .min_w(0.0)
        .fill()
        .scrollbar(cpui::Scrollbar::Hover)
        .children(|ui| {
            ui.column().w_fill().min_w(0.0).children(|ui| {
                for (index, row) in rows.iter().enumerate() {
                    ui.container(
                        Style::row()
                            .w_fill()
                            .min_w(0.0)
                            .min_h(60.0)
                            .items_center()
                            .gap(12.0)
                            .py(6.0),
                    )
                    .children(|ui| {
                        ui.container(Style::row().w(20.0).justify_end())
                            .children(|ui| {
                                ui.text(format!("{}", index + 1))
                                    .text_size(13.5)
                                    .font_semibold()
                                    .text_color(theme.accent);
                            });
                        ui.column().w_fill().min_w(0.0).gap(3.0).children(|ui| {
                            ui.text(row.name.clone())
                                .text_size(13.5)
                                .font_medium()
                                .truncate()
                                .w_fill()
                                .tooltip(row.title.clone());
                            ui.text(row.secondary.clone())
                                .text_size(11.0)
                                .text_color(theme.muted_foreground)
                                .truncate()
                                .w_fill();
                        });
                        ui.container(Style::row().w(104.0).justify_end())
                            .children(|ui| {
                                ui.text(row.primary.clone()).text_size(14.0).font_semibold();
                            });
                    });
                    if index + 1 < rows.len() {
                        ui.container(Style::row().w_fill().h(1.0).bg(theme.border.alpha(0.6)));
                    }
                }
            });
        });
}

/// 指标 / 维度页签按钮（选中态 outline，未选中 ghost；客户端维度下性能
/// 指标置灰并带悬停原因）。
pub fn tab_button(
    ui: &mut Ui<'_>,
    label: &str,
    selected: bool,
    disabled: bool,
    tooltip: Option<&str>,
) -> bool {
    let mut button = ui.button(label).small();
    button = if selected {
        button.outline()
    } else {
        button.ghost()
    };
    if let Some(tip) = tooltip {
        button = button.tooltip(tip.to_owned());
    }
    button.disabled(disabled).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_data_keeps_key_and_texts() {
        let row = RankingRowData {
            key: "k".to_owned(),
            name: "model-a".to_owned(),
            title: "model-a".to_owned(),
            secondary: "8 Requests".to_owned(),
            primary: "1.2K".to_owned(),
        };
        assert_eq!(row.key, "k");
        assert_eq!(row.primary, "1.2K");
    }
}
