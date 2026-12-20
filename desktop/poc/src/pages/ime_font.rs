//! 验证项 4（闸门）：中文输入法、字体与主题。
//!
//! 输入法本身要真机验证（候选窗位置、组合态按键、切换键盘布局）；页面把观测数据摆在旁边：
//! 当前组合串、最近一次提交、组合态下到达的按键、提交次数。

use std::collections::VecDeque;

use cpui::{FontWeight, Key, Response, Ui};

const OPTIONS: [(&str, &str); 4] = [
    ("deepseek-chat", "DeepSeek V3 深度求索"),
    ("glm-4.6", "智谱 GLM-4.6"),
    ("qwen3-max", "通义千问 Qwen3 Max"),
    ("kimi-k2", "月之暗面 Kimi K2"),
];

const SIZES: [(&str, f32); 3] = [("9.5", 9.5), ("12.5", 12.5), ("28", 28.0)];
const WEIGHTS: [(&str, FontWeight); 4] = [
    ("400", FontWeight::NORMAL),
    ("500", FontWeight::MEDIUM),
    ("600", FontWeight::SEMIBOLD),
    ("700", FontWeight::BOLD),
];
const MIXED: &str = "中文测试，。！？「」【】（）…—· WRouter 0123456789 ￥ € ✓ →";
const LATIN: &str = "Sphinx of black quartz, judge my vow. 0123456789";
const CJK: &str = "中文字重测试：模型聚合网关";
const STEPS: &str = "组合态测试步骤（微软拼音）：\n\
 1. 在「单行输入」键入 zhongwen（不选词），按 Enter：输入框应得到原样拼音，不应触发提交；\n\
 2. 再键入 nihao，按 Backspace：应只缩短拼音（变成 nih），不删已提交的文本；\n\
 3. 在「可搜索下拉」里重复 1、2，并看候选窗是否贴着光标；\n\
 4. Win+空格 切换键盘布局后再输入英文；\n\
 5. 复制一段中文后点「粘贴」，或 Ctrl+V。";

pub struct ImeFont {
    pub single: String,
    pub multi: String,
    /// 下拉选项：值是 `String`，与 `combo` 的类型对齐。
    options: Vec<(String, &'static str)>,
    pub combo: String,
    pub select: String,
    /// 观测：单行输入当前的组合串。
    ///
    /// 可搜索下拉的组合串读不到：`ime_on` 只认它内部输入框的 `Response`，控件没有暴露出来。
    pub preedit: String,
    /// 观测：最近一次输入法提交的文本。
    pub committed: String,
    /// 观测：提交次数（Enter 在组合态不应让它增加）。
    pub submits: u32,
    /// 观测：组合态下到达的按键，新的在前。
    pub key_log: VecDeque<String>,
    pub log: VecDeque<String>,
}

impl Default for ImeFont {
    fn default() -> Self {
        Self::new()
    }
}

impl ImeFont {
    pub fn new() -> ImeFont {
        ImeFont {
            single: String::new(),
            multi: String::new(),
            options: OPTIONS
                .iter()
                .map(|(value, label)| ((*value).to_owned(), *label))
                .collect(),
            combo: String::from("glm-4.6"),
            select: String::from("qwen3-max"),
            preedit: String::new(),
            committed: String::new(),
            submits: 0,
            key_log: VecDeque::new(),
            log: VecDeque::new(),
        }
    }

    fn note(&mut self, line: String) {
        self.log.push_front(line);
        while self.log.len() > 12 {
            self.log.pop_back();
        }
    }

    pub fn ui(&mut self, ui: &mut Ui<'_>, dark: &mut bool) {
        ui.scroll().fill().p(16.0).gap(12.0).children(|ui| {
            ui.card().p(12.0).gap(8.0).children(|ui| {
                ui.row().w_fill().items_center().children(|ui| {
                    ui.text("输入法").font_semibold();
                    ui.spacer();
                    ui.switch(dark, "暗色主题");
                });
                ui.text(STEPS)
                    .muted()
                    .text_size(11.0)
                    .line_height(16.0)
                    .w_fill();
                // 控件放进表单域：标签同时是无障碍名称（读屏与自动化测试都靠它找控件）。
                let mut single = None::<Response>;
                ui.form().children(|ui| {
                    ui.field("单行输入").children(|ui| {
                        single = Some(
                            ui.text_input(&mut self.single)
                                .placeholder("在这里用输入法键入中文")
                                .w_fill()
                                .response(),
                        );
                    });
                    ui.field("多行输入").children(|ui| {
                        ui.text_input(&mut self.multi).multiline(4).w_fill();
                    });
                    ui.field("可搜索下拉").children(|ui| {
                        ui.combobox(&mut self.combo, &self.options)
                            .placeholder("输入以筛选")
                            .w_fill();
                    });
                    ui.field("普通下拉").children(|ui| {
                        ui.select(&mut self.select, &self.options).w_fill();
                    });
                });
                let single = single.expect("已声明");
                self.observe(ui, &single, single.submitted());
                ui.row().gap(8.0).children(|ui| {
                    if ui.button("清空").small().clicked() {
                        self.single.clear();
                        self.multi.clear();
                        self.key_log.clear();
                        self.submits = 0;
                    }
                    if ui.button("粘贴剪贴板").small().clicked()
                        && let Some(text) = ui.clipboard_text()
                    {
                        self.single.push_str(&text);
                        self.note(format!("粘贴 {} 字符", text.chars().count()));
                    }
                });
                ui.text(format_args!(
                    "组合串：「{}」　最近提交：「{}」　提交次数：{}",
                    self.preedit, self.committed, self.submits
                ))
                .w_fill();
                ui.text("组合态下到达的按键（新的在前）：").muted();
                ui.column().gap(2.0).children(|ui| {
                    for line in &self.key_log {
                        ui.text(line).mono().text_size(11.0);
                    }
                });
            });

            ui.card().p(12.0).gap(8.0).children(|ui| {
                ui.text("字号").font_semibold();
                for (label, size) in SIZES {
                    ui.row().gap(12.0).items_baseline().children(|ui| {
                        ui.text(label).muted().w(32.0);
                        ui.text(MIXED).text_size(size);
                    });
                }
            });

            ui.card().p(12.0).gap(8.0).children(|ui| {
                ui.text("字重阶梯：拉丁走 Inter，汉字走 MiSans")
                    .font_semibold();
                for (label, weight) in WEIGHTS {
                    ui.row().gap(12.0).items_baseline().children(|ui| {
                        ui.text(label).muted().w(32.0);
                        ui.text(LATIN).font_weight(weight);
                        ui.text(CJK).font_weight(weight);
                    });
                }
            });

            ui.card().p(12.0).gap(8.0).children(|ui| {
                ui.text("等宽字体与富文本").font_semibold();
                ui.text(r#"{"model":"deepseek-chat","stream":true,"工具":"lookup_order"}"#)
                    .mono()
                    .text_size(11.5)
                    .w_fill();
                // 中文与不同颜色的行内 code、加粗相邻（0.4.1 修复 #551）。
                ui.rich_text::<String>(|rt| {
                    rt.text("相邻异色：字段 ");
                    rt.code("modelGroups");
                    rt.text(" 与 ");
                    rt.bold("加粗中文");
                    rt.text(" 之间不应重叠；链接 ");
                    rt.link("配置说明", "https://example.com".to_owned());
                    rt.code("WROUTER_DATA_DIR");
                    rt.bold("额度");
                    rt.text("。");
                })
                .w_fill();
                ui.rich_text::<String>(|rt| {
                    rt.text("可选择文本：");
                    rt.text("选中这一段中文与 English 0123456789 复制试试。");
                })
                .selectable()
                .w_fill();
            });

            ui.card().p(12.0).gap(8.0).children(|ui| {
                ui.text(
                    "Tooltip 与悬停卡片（暗色下看浮层底色；锚定浮层在「交互与布局」页点按钮验证）",
                )
                .font_semibold();
                let anchor = ui.text("把鼠标停在这里").response();
                ui.tooltip(&anchor, " Tooltip：中文提示 ");
                ui.hover_card(&anchor).children(|ui| {
                    ui.text("悬停卡片标题").font_semibold();
                    ui.text("卡片正文：说明这个控件的作用。").muted();
                });
            });
        });
    }

    /// 读取单行输入的输入法状态，并把组合态下到达的按键记进日志。
    fn observe(&mut self, ui: &mut Ui<'_>, response: &Response, submitted: bool) {
        let (composing, commit) = match ui.ime_on(response) {
            Some(ime) => {
                self.preedit = ime.preedit().to_owned();
                let text = ime.text();
                (true, (!text.is_empty()).then(|| text.to_owned()))
            }
            None => {
                self.preedit.clear();
                (false, None)
            }
        };
        let name = "单行输入";
        if let Some(text) = commit {
            self.committed = text.clone();
            self.note(format!("{name}：提交「{text}」"));
        }
        let preedit = self.preedit.clone();
        if submitted {
            self.submits += 1;
            self.note(format!("{name}：submitted()（当时组合中：{composing}）"));
        }
        if composing {
            // 组合态下控件会先吞掉按键（CPUI 的做法：组合中不让任何键生效），所以这里通常读不到；
            // 读得到说明按键漏到了控件之外，值得记一笔。
            for (label, key) in [
                ("Enter", Key::Enter),
                ("Backspace", Key::Backspace),
                ("Tab", Key::Tab),
                ("Escape", Key::Escape),
            ] {
                if ui.key_pressed(key) {
                    self.key_log
                        .push_front(format!("{name}: {label} 到达，组合串「{preedit}」"));
                    while self.key_log.len() > 8 {
                        self.key_log.pop_back();
                    }
                }
            }
        }
        ui.text(format_args!("观测：{name}　组合中：{composing}"))
            .muted();
        ui.column().gap(2.0).children(|ui| {
            for line in &self.log {
                ui.text(line).muted().text_size(11.0);
            }
        });
    }
}
