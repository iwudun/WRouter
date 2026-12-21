//! 宽表（P8 方案 §12.1）：表头固定在滚动区外，表体用双轴 `ui.scroll()`
//! 承载可变行高行（展开行），每帧把表体的横向滚动偏移同步给表头。
//!
//! CPUI 0.4.1 的 `ui.table` 是单一行高、没有行展开；通用滚动容器没有粘性
//! 元素。表体行不用 `ui.list`（行不进无障碍树，行内复制按钮与展开入口在
//! cpui-test / 读屏里拿不到），直接声明为普通控件（每页最多 100 行）。

use cpui::{Scrollbar, Style, Ui};

/// 单元格水平对齐。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CellAlign {
    #[default]
    Start,
    Center,
    End,
}

/// 列定义：内容宽度与对齐（表头与行共用同一份，改列只改这里）。
#[derive(Clone, Copy, Debug)]
pub struct Column {
    pub width: f32,
    pub align: CellAlign,
}

impl Column {
    pub const fn new(width: f32, align: CellAlign) -> Self {
        Self { width, align }
    }
}

/// 宽表规格。
#[derive(Clone, Copy, Debug)]
pub struct WideTableSpec<'a> {
    pub columns: &'a [Column],
    pub header_height: f32,
    /// 表头与表体的最小内容宽度（列宽之和；不足视口时由调用方决定是否重算）。
    pub min_width: f32,
}

impl WideTableSpec<'_> {
    /// 列宽之和（`min_width` 至少覆盖全部列）。
    pub fn content_width(&self) -> f32 {
        let sum: f32 = self.columns.iter().map(|column| column.width).sum();
        sum.max(self.min_width)
    }
}

/// 建一个列单元格容器（固定宽度 + 对齐）。
pub fn cell<'u, 'a, R>(
    ui: &'u mut Ui<'a>,
    column: Column,
    content: impl FnOnce(&mut Ui<'a>) -> R,
) -> R {
    let style = match column.align {
        CellAlign::Start => Style::row()
            .w(column.width)
            .min_w(0.0)
            .items_center()
            .justify_start(),
        CellAlign::Center => Style::row()
            .w(column.width)
            .min_w(0.0)
            .items_center()
            .justify_center(),
        CellAlign::End => Style::row()
            .w(column.width)
            .min_w(0.0)
            .items_center()
            .justify_end(),
    }
    .px(8.0)
    .min_h(0.0);
    ui.container(style).children(|ui| content(ui))
}

/// 渲染宽表。调用方必须把本函数放在高度受约束的列容器里（表体占满剩余高度）。
///
/// - `header`：声明表头各列（放在一个宽度为 `content_width` 的行里）；
/// - `body`：声明表体内容（放在一个宽度为 `content_width` 的列里；表头高度
///   的占位由本函数自动加在表体顶部，避免第一行被表头盖住）。
pub fn view<'a>(
    ui: &mut Ui<'a>,
    spec: &WideTableSpec<'_>,
    header: impl FnOnce(&mut Ui<'a>),
    body: impl FnOnce(&mut Ui<'a>),
) {
    let theme = ui.theme();
    let content_width = spec.content_width();
    let header_height = spec.header_height;
    // 表头横向偏移与表体同步：表头在正常布局流中（不再盖浮层——浮层会拦截
    // 工具栏下拉等其他浮层的点击）；用上一帧的表体偏移，滚动时若不一致立
    // 即请求重绘，下一帧追平。
    let header_offset_x = ui.local_mut("wide_table_header_offset", || 0.0_f32, |offset| *offset);
    let mut body_offset_x: Option<f32> = None;
    ui.column().w_fill().fill().min_w(0.0).children(|ui| {
        let (header_pair, _) = ui
            .column()
            .w_fill()
            .min_w(0.0)
            .children_with_response(|ui| {
                ui.scroll()
                    .flex_row()
                    .w_fill()
                    .min_w(0.0)
                    .h(header_height)
                    .scrollbar(Scrollbar::Never)
                    .bg(theme.surface)
                    .children_with_response(|ui| {
                        ui.row()
                            .w(content_width)
                            .h(header_height)
                            .items_center()
                            .children(|ui| header(ui));
                    })
            });
        let header_response = header_pair.1;
        ui.set_scroll_offset_x(&header_response, header_offset_x);
        // 表头下边线（1px）。
        ui.container(Style::row().w_fill().h(1.0).bg(theme.border));
        // 表体：双轴滚动（行列可变高；每页最多 100 行，普通控件保证可访问性）。
        let (body_pair, _) = ui
            .column()
            .w_fill()
            .fill()
            .min_w(0.0)
            .children_with_response(|ui| {
                ui.scroll()
                    .both_axes()
                    .fill()
                    .w_fill()
                    .min_w(0.0)
                    .scrollbar(Scrollbar::Hover)
                    .children_with_response(|ui| {
                        ui.column()
                            .w(content_width)
                            .min_w(content_width)
                            .children(|ui| body(ui));
                    })
            });
        let body_response = body_pair.1;
        body_offset_x = Some(ui.scroll_offset_x(&body_response));
    });
    if let Some(offset_x) = body_offset_x {
        let differs = ui.local_mut(
            "wide_table_header_offset",
            || 0.0_f32,
            |offset| {
                let differs = (*offset - offset_x).abs() > 0.01;
                *offset = offset_x;
                differs
            },
        );
        if differs {
            ui.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_width_covers_all_columns() {
        let columns = [
            Column::new(24.0, CellAlign::Start),
            Column::new(200.0, CellAlign::End),
        ];
        let spec = WideTableSpec {
            columns: &columns,
            header_height: 36.0,
            min_width: 100.0,
        };
        assert_eq!(spec.content_width(), 224.0);
        let spec = WideTableSpec {
            min_width: 1310.0,
            ..spec
        };
        assert_eq!(spec.content_width(), 1310.0);
    }
}
