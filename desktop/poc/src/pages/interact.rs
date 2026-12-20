//! 验证项 6：交互与布局。
//!
//! - 单模态 + 替换式二级弹窗；另测嵌套弹窗（两种声明顺序），结论回写 D17。
//! - `ui.reorderable`，含拖拽中列表收缩（0.4.0 会 panic，0.4.1 修复）。
//! - `hover_card`、`overlay_for`、tooltip、toast、文件对话框。
//! - 宽表：`ui.table`（固定表头、单一行高）与「固定表头 + 可变行高 + 横向同步」的手工做法。
//! - `ui.resizable`、`ui.animate` / `ui.spring`、`available_width() < 720`、`selectable()`。

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use cpui::{FileDialog, Place, Scrollbar, TableColumn, Ui};

/// 宽表的固定内容宽度（远超窗口）。
const WIDE_W: f32 = 1500.0;
const WIDE_ROWS: usize = 5000;
const HEADERS: [(&str, f32); 7] = [
    ("时间", 170.0),
    ("模型", 260.0),
    ("状态", 110.0),
    ("输入", 120.0),
    ("输出", 120.0),
    ("耗时", 120.0),
    ("备注（这一列很宽，用来看横向同步）", 400.0),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    First,
    Second,
}

pub struct Interact {
    pub replace_step: Step,
    pub confirm_name: String,
    /// 嵌套弹窗的声明顺序：真 = 内层先声明。
    pub inner_first: bool,
    pub outer_open: bool,
    pub inner_open: bool,
    pub inner_text: String,
    pub log: VecDeque<String>,
    pub items: Vec<(u32, &'static str)>,
    /// 到点移除末项：在拖拽进行中触发，验证收缩不再 panic。
    shrink_armed: Option<Instant>,
    pub shrink_note: Option<String>,
    split: f32,
    animate_on: bool,
    spring_on: bool,
    pub animate_value: f32,
    overlay_open: bool,
    selected_row: Option<usize>,
    sort: Option<cpui::Sort>,
    widths: Vec<f32>,
    pub clip: Option<String>,
    pub pick: Option<String>,
}

impl Default for Interact {
    fn default() -> Self {
        Self::new()
    }
}

impl Interact {
    pub fn new() -> Interact {
        Interact {
            replace_step: Step::First,
            confirm_name: String::new(),
            inner_first: false,
            outer_open: false,
            inner_open: false,
            inner_text: String::new(),
            log: VecDeque::new(),
            items: vec![
                (1, "供应商 A"),
                (2, "供应商 B"),
                (3, "供应商 C"),
                (4, "供应商 D"),
                (5, "供应商 E"),
                (6, "供应商 F"),
                (7, "供应商 G"),
                (8, "供应商 H"),
            ],
            shrink_armed: None,
            shrink_note: None,
            split: 240.0,
            animate_on: false,
            spring_on: false,
            animate_value: 0.0,
            overlay_open: false,
            selected_row: None,
            sort: None,
            widths: Vec::new(),
            clip: None,
            pick: None,
        }
    }

    fn note(&mut self, line: String) {
        self.log.push_front(line);
        while self.log.len() > 14 {
            self.log.pop_back();
        }
    }

    /// 移除末项（拖拽进行中也安全）。页面里的定时器与自动化测试共用。
    pub fn shrink(&mut self) -> String {
        let removed = self.items.pop();
        let line = format!(
            "拖拽中移除了 {}，列表长度 {}，没有 panic",
            removed.map(|(_, name)| name).unwrap_or("—"),
            self.items.len()
        );
        self.shrink_note = Some(line.clone());
        line
    }

    /// 取消「按下 1.5 秒后移除末项」的定时（测试里自己控制收缩时机）。
    pub fn cancel_shrink(&mut self) {
        self.shrink_armed = None;
    }

    /// 按 id 移除一项（比如正被拖拽的那一项）。移到了返回真。
    pub fn remove_id(&mut self, id: u32) -> bool {
        let Some(at) = self.items.iter().position(|(item, _)| *item == id) else {
            return false;
        };
        let (_, name) = self.items.remove(at);
        let line = format!(
            "移除了 #{id} {name}，列表长度 {}，没有 panic",
            self.items.len()
        );
        self.shrink_note = Some(line.clone());
        self.note(line);
        true
    }

    pub fn ui(&mut self, ui: &mut Ui<'_>) {
        let mut notes: Vec<String> = Vec::new();
        let theme = ui.theme();
        // 拖拽中收缩：到点移除末项。
        if self.shrink_armed.is_some_and(|at| Instant::now() >= at) {
            self.shrink_armed = None;
            let line = self.shrink();
            notes.push(line);
        }
        if self.shrink_armed.is_some() {
            ui.request_repaint_after(Duration::from_millis(50));
        }

        ui.scroll().fill().p(16.0).gap(12.0).children(|ui| {
            ui.card().p(12.0).gap(8.0).children(|ui| {
                ui.text("弹窗").font_semibold();
                ui.text("模态槽位是单值：替换式二级弹窗应完全可用；嵌套弹窗看下面两种声明顺序的实际表现。").muted().w_fill();
                ui.row().gap(8.0).flex_wrap().children(|ui| {
                    if ui.button("替换式二级弹窗").small().clicked() {
                        self.replace_step = Step::First;
                        ui.open_dialog("replace");
                    }
                    if ui.button("嵌套：内层后声明").small().clicked() {
                        self.inner_first = false;
                        ui.open_dialog("outer");
                    }
                    if ui.button("嵌套：内层先声明").small().clicked() {
                        self.inner_first = true;
                        ui.open_dialog("outer");
                    }
                });
            });

            ui.card().p(12.0).gap(8.0).children(|ui| {
                ui.row().w_fill().items_center().children(|ui| {
                    ui.text("拖拽排序").font_semibold();
                    ui.text("按下任意一项后 1.5 秒会移除末项（拖拽进行中）").muted();
                    if ui.button("恢复 8 项").small().clicked() {
                        self.items = (1..=8).map(|id| (id, NAMES[id as usize - 1])).collect();
                    }
                });
                let moved = ui
                    .reorderable(&mut self.items, |(id, _)| *id)
                    .gap(4.0)
                    .w_fill()
                    .show(|ui, (id, name), response| {
                        if response.pressed() && self.shrink_armed.is_none() {
                            self.shrink_armed = Some(Instant::now() + Duration::from_millis(1500));
                        }
                        ui.row().fill().items_center().px(10.0).gap(8.0).bg(theme.muted).rounded(6.0).children(|ui| {
                            ui.text("⠿").muted();
                            ui.text(format_args!("#{id} {name}"));
                            ui.spacer();
                            if ui.button("按钮仍可点").ghost().small().clicked() {
                                notes.push(format!("点了第 {id} 项里的按钮"));
                            }
                        });
                    });
                if let Some((from, to)) = moved {
                    notes.push(format!("拖拽排序：{from} → {to}"));
                }
                if let Some(line) = &self.shrink_note {
                    ui.text(line).text_color(theme.success);
                }
            });

            ui.card().p(12.0).gap(8.0).children(|ui| {
                ui.text("浮层").font_semibold();
                ui.row().gap(8.0).items_center().children(|ui| {
                    let anchor = ui.text("悬停看卡片").response();
                    ui.hover_card(&anchor).children(|ui| {
                        ui.text("悬停卡片").font_semibold();
                        ui.text("指针可以从触发处移进卡片里；Esc 关闭。").muted();
                    });
                    ui.tooltip(&anchor, "提示");
                    let trigger = ui.button("锚定浮层").small();
                    let response = trigger.response();
                    if response.clicked() {
                        self.overlay_open = !self.overlay_open;
                    }
                    if self.overlay_open {
                        ui.overlay_for(&response, Place::Anchored { anchor: response.rect(), side: cpui::Side::Bottom, align: cpui::Align::Start })
                            .children(|ui| {
                                ui.column().p(12.0).gap(6.0).bg(theme.surface).border(1.0, theme.border).rounded(8.0).children(|ui| {
                                    ui.text("锚定浮层").font_semibold();
                                    ui.text("跟随触发控件。").muted();
                                    if ui.button("关闭").small().clicked() {
                                        self.overlay_open = false;
                                    }
                                });
                            });
                    }
                    if ui.button("Toast").small().clicked() {
                        ui.toast("已保存：中文提示").success();
                    }
                    if ui.button("文件对话框").small().clicked() {
                        ui.show_file_dialog("pick", FileDialog::open_file().title("选一个文件"));
                    }
                    if let Some(paths) = ui.file_dialog_result("pick") {
                        self.pick = Some(paths.iter().map(|path| path.display().to_string()).collect::<Vec<_>>().join(", "));
                    }
                });
                if let Some(pick) = &self.pick {
                    ui.text(format_args!("选中：{pick}")).muted();
                }
            });

            ui.card().p(12.0).gap(8.0).children(|ui| {
                ui.text("宽表 A：ui.table（固定表头、单一行高、可排序调宽）").font_semibold();
                let columns = [
                    TableColumn::new("时间").w(170.0),
                    TableColumn::new("模型").w(260.0).sortable(),
                    TableColumn::new("状态").w(110.0),
                    TableColumn::new("耗时").w(120.0).sortable().resizable(),
                ];
                let table = ui
                    .table(&columns, WIDE_ROWS)
                    .row_height(28.0)
                    .h(260.0)
                    .selected(&mut self.selected_row)
                    .sort(&mut self.sort)
                    .column_widths(&mut self.widths)
                    .show(|row, index| {
                        row.text(format_args!("10:{:02}:{:02}", index / 600 % 60, index / 10 % 60));
                        row.text(MODELS[index % 4]);
                        row.text(if index % 7 == 0 { "失败" } else { "成功" });
                        row.text(format_args!("{} ms", 200 + index * 7 % 9000));
                    });
                if let Some(index) = table.activated() {
                    notes.push(format!("表格 A 双击了第 {index} 行"));
                }
            });

            ui.card().p(12.0).gap(8.0).children(|ui| {
                ui.text("宽表 B：固定表头 + 可变行高 + 横向同步（手工：横向 scroll 包虚拟 list，表头用同帧读到的偏移）").font_semibold();
                ui.text("横向滚动时看表头是否与列同步、有没有一帧滞后造成的抖动。").muted().w_fill();
                ui.row().w_fill().h(260.0).children(|ui| {
                    let body = ui
                        .scroll()
                        .flex_row()
                        .fill()
                        .scrollbar(Scrollbar::Never)
                        .border(1.0, theme.border)
                        .rounded(6.0)
                        .overflow_hidden()
                        .children_with_response(|ui| {
                            ui.column().w(WIDE_W).fill().children(|ui| {
                                ui.column().h(30.0);
                                let stripe = theme.background.mix(theme.foreground, 0.035);
                                ui.list(WIDE_ROWS).estimated_row_height(44.0).fill().show(|ui, index| {
                                    let note = if index % 3 == 0 {
                                        "这一行备注很长，会折成三行，用来验证可变行高：模型聚合网关把多家供应商统一成同一种调用方式"
                                    } else if index % 3 == 1 {
                                        "两行：短一点的备注文本"
                                    } else {
                                        "一行"
                                    };
                                    ui.row().w(WIDE_W).items_start().bg(if index % 2 == 1 { stripe } else { theme.background }).children(|ui| {
                                        for (column, (title, width)) in HEADERS.iter().enumerate() {
                                            let text = match column {
                                                0 => format!("10:{:02}:{:02}", index / 600 % 60, index / 10 % 60),
                                                2 => note.to_owned(),
                                                _ => title.to_string(),
                                            };
                                            ui.column().w(*width).p(8.0).border(1.0, theme.border).children(|ui| {
                                                ui.text(text).w_fill();
                                            });
                                        }
                                    });
                                });
                            });
                        });
                    let rect = body.1.rect();
                    let offset_x = ui.scroll_offset_x(&body.1);
                    // 表头盖在表体顶部：同一帧内读到表体的横向偏移并写进表头。
                    ui.overlay(Place::At(rect.x, rect.y)).children(|ui| {
                        let header = ui
                            .scroll()
                            .flex_row()
                            .w(rect.w)
                            .h(31.0)
                            .scrollbar(Scrollbar::Never)
                            .bg(theme.muted)
                            .border(1.0, theme.border_strong)
                            .children_with_response(|ui| {
                                ui.row().w(WIDE_W).items_center().children(|ui| {
                                    for (title, width) in HEADERS {
                                        ui.column().w(width).p(8.0).children(|ui| {
                                                ui.text(title).font_semibold();
                                            });
                                    }
                                });
                            });
                        ui.set_scroll_offset_x(&header.1, offset_x);
                    });
                });
            });

            ui.card().p(12.0).gap(8.0).children(|ui| {
                ui.text("分栏、动效、紧凑布局、文本选择").font_semibold();
                let split = self.split as u32;
                ui.row().w_fill().h(160.0).children(|ui| {
                    ui.resizable(&mut self.split).min(120.0).max(640.0).first(|ui| {
                        ui.column().fill().p(8.0).bg(theme.muted).rounded(6.0).children(|ui| {
                            ui.text(format_args!("左栏 {split}px")).muted();
                        });
                    }).second(|ui| {
                        ui.column().fill().p(8.0).children(|ui| {
                            ui.text("右栏：拖中间的分隔条");
                        });
                    });
                });
                ui.row().gap(8.0).items_center().children(|ui| {
                    if ui.button("切换目标").small().clicked() {
                        self.animate_on = !self.animate_on;
                    }
                    ui.checkbox(&mut self.spring_on, "用 spring");
                    let target = if self.animate_on { 1.0 } else { 0.0 };
                    let value = if self.spring_on { ui.spring("bar", target) } else { ui.animate("bar", target) };
                    self.animate_value = value;
                    ui.text(format_args!("{value:.3}")).w(48.0);
                });
                ui.row().w_fill().h(20.0).rounded(4.0).bg(theme.muted).children(|ui| {
                    ui.column().w(self.animate_value * 300.0).fill().bg(theme.accent);
                });
                ui.text("减少动效：在左侧导航里切换「减少动效」，上面的条应直接跳到终态。").muted().w_fill();

                let available = ui.available_width();
                let compact = available < 720.0;
                ui.text(format_args!("可用宽度 {available:.0}px → {}", if compact { "紧凑（< 720）" } else { "常规" }));
                if compact {
                    ui.column().gap(6.0).children(|ui| {
                        for name in ["一", "二", "三"] {
                            card(ui, name);
                        }
                    });
                } else {
                    ui.row().gap(6.0).children(|ui| {
                        for name in ["一", "二", "三"] {
                            card(ui, name);
                        }
                    });
                }

                ui.rich_text::<String>(|rt| {
                    rt.text("可选择文本：选中这段中文与 English 0123456789，然后点「读剪贴板」。");
                })
                .selectable()
                .w_fill();
                if ui.button("读剪贴板").small().clicked() {
                    self.clip = ui.clipboard_text();
                }
                if let Some(clip) = &self.clip {
                    ui.text(format_args!("剪贴板：{clip}")).muted();
                }
            });
        });

        // 弹窗声明（两种嵌套顺序 + 替换式）。
        let Interact {
            replace_step,
            confirm_name,
            inner_first,
            outer_open,
            inner_open,
            inner_text,
            ..
        } = self;
        if *inner_first {
            inner_dialog(ui, inner_open, inner_text, &mut notes);
            outer_dialog(ui, outer_open, inner_open, &mut notes);
        } else {
            outer_dialog(ui, outer_open, inner_open, &mut notes);
            inner_dialog(ui, inner_open, inner_text, &mut notes);
        }
        ui.dialog("replace").title("删除供应商").children(|ui| {
            ui.text("这一步是第一级：说明后果。").w_fill();
            match replace_step {
                Step::First => {
                    if ui.button("继续，进入第二级").primary().clicked() {
                        *replace_step = Step::Second;
                    }
                    if ui.button("取消").clicked() {
                        ui.close_dialog("replace");
                    }
                }
                Step::Second => {
                    ui.text("第二级替换了内容：输入名称确认。").muted().w_fill();
                    ui.field("名称确认").children(|ui| {
                        ui.text_input(confirm_name).placeholder("输入「供应商 A」");
                    });
                    let ready = confirm_name.trim() == "供应商 A";
                    ui.row().gap(8.0).justify_end().children(|ui| {
                        if ui.button("返回").clicked() {
                            *replace_step = Step::First;
                        }
                        if ui.button("删除").danger().disabled(!ready).clicked() {
                            ui.close_dialog("replace");
                            notes.push("替换式二级弹窗：已删除".to_owned());
                        }
                    });
                }
            }
        });
        if ui.dialog_dismissed("replace") {
            notes.push("替换式弹窗被 Esc / 遮罩关闭".to_owned());
        }
        for note in notes {
            self.note(note);
        }
    }
}

const NAMES: [&str; 8] = [
    "供应商 A",
    "供应商 B",
    "供应商 C",
    "供应商 D",
    "供应商 E",
    "供应商 F",
    "供应商 G",
    "供应商 H",
];
const MODELS: [&str; 4] = ["claude-sonnet-4-5", "gpt-5", "deepseek-chat", "gemini-pro"];

fn card(ui: &mut Ui<'_>, name: &str) {
    let theme = ui.theme();
    ui.column()
        .fill()
        .p(12.0)
        .gap(4.0)
        .bg(theme.surface)
        .border(1.0, theme.border)
        .rounded(8.0)
        .children(|ui| {
            ui.text(format_args!("卡片{name}")).font_semibold();
            ui.text("窄窗口时上下排，宽窗口时并排。").muted();
        });
}

fn outer_dialog(
    ui: &mut Ui<'_>,
    outer_open: &mut bool,
    inner_open: &mut bool,
    notes: &mut Vec<String>,
) {
    ui.dialog("outer").title("外层弹窗").children(|ui| {
        ui.text("在外层里再打开一个弹窗，看内层是否盖在上面、能否输入、Esc 关的是哪一个。")
            .w_fill();
        if ui.button("打开内层弹窗").primary().clicked() {
            *inner_open = true;
            ui.open_dialog("inner");
        }
        if ui.button("关闭外层").clicked() {
            ui.close_dialog("outer");
        }
    });
    if ui.dialog_dismissed("outer") {
        *outer_open = false;
        notes.push("外层弹窗被 Esc / 遮罩关闭".to_owned());
    }
}

fn inner_dialog(
    ui: &mut Ui<'_>,
    inner_open: &mut bool,
    inner_text: &mut String,
    notes: &mut Vec<String>,
) {
    ui.dialog("inner").title("内层弹窗").children(|ui| {
        ui.field("内层输入").children(|ui| {
            ui.text_input(inner_text).placeholder("看能否得到焦点");
        });
        if ui.button("关闭内层").clicked() {
            ui.close_dialog("inner");
        }
    });
    if ui.dialog_dismissed("inner") {
        *inner_open = false;
        notes.push("内层弹窗被 Esc / 遮罩关闭".to_owned());
    }
}
