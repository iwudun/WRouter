use super::rows::*;
use super::state::{PanelAction, TreeRow};
use super::*;

/// 正文面板上下文。
#[derive(Clone, Copy)]
pub struct LogBodyProps<'a> {
    pub lang: Lang,
    pub number_locale: NumberUnitLocale,
    pub title: &'a str,
    pub subtitle: Option<&'a str>,
    pub subtitle_error: bool,
    /// 响应 tab 把搜索框上提到工具栏行（面板内隐藏搜索框）。
    pub hide_toolbar_search: bool,
}

fn content_height(ui: &mut Ui<'_>) -> f32 {
    (ui.window_size().1 - 380.0).clamp(240.0, 560.0)
}

// ---------------------------------------------------------------------------
// 渲染
// ---------------------------------------------------------------------------

fn render_toolbar(
    ui: &mut Ui<'_>,
    panel: &mut LogBodyPanelState,
    body: Option<&Arc<RequestLogBody>>,
    props: &LogBodyProps<'_>,
    force_search: bool,
    clipboard: &mut ClipboardFn,
    actions: &mut Vec<PanelAction>,
) {
    let lang = props.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let has_json = panel.view.as_ref().is_some_and(|view| view.root.is_some());
    let show_tree = has_json && panel.query.trim().is_empty() && !panel.prefer_text_body;
    let view_ready = panel.view.is_some();
    let hide_search = props.hide_toolbar_search && !force_search;
    let filter_aria = format!("{} {} JSON", t(lang, TextKey::Filter), props.title);
    let placeholder = t(lang, TextKey::FilterJSON).to_owned();
    ui.row()
        .w_fill()
        .min_w(0.0)
        .flex_wrap()
        .items_center()
        .gap(6.0)
        .children(|ui| {
            if !hide_search {
                ui.text_input(&mut panel.query)
                    .icon(icons::icon_source("Search", muted))
                    .placeholder(placeholder)
                    .aria_label(filter_aria)
                    .w(220.0)
                    .small();
            }
            if show_tree {
                let expand_label = t(lang, TextKey::ExpandAll).to_owned();
                if ui
                    .button("")
                    .icon(icons::icon_source("ChevronsUpDown", muted))
                    .icon_only()
                    .outline()
                    .small()
                    .tooltip(expand_label.clone())
                    .aria_label(expand_label)
                    .clicked()
                {
                    actions.push(PanelAction::ExpandAll);
                }
                let collapse_label = t(lang, TextKey::CollapseAll).to_owned();
                if ui
                    .button("")
                    .icon(icons::icon_source("ChevronsDownUp", muted))
                    .icon_only()
                    .outline()
                    .small()
                    .tooltip(collapse_label.clone())
                    .aria_label(collapse_label)
                    .clicked()
                {
                    actions.push(PanelAction::CollapseAll);
                }
            }
            if has_json && panel.query.trim().is_empty() {
                let label = if panel.prefer_text_body {
                    "JSON".to_owned()
                } else {
                    t(lang, TextKey::ShowFullContent).to_owned()
                };
                if ui.button(label).link().small().clicked() {
                    actions.push(PanelAction::TogglePreferText);
                }
            }
            if let Some(body) = body {
                if let Some(content_type) = body.content_type.as_deref().filter(|v| !v.is_empty()) {
                    ui.text(content_type.to_owned())
                        .text_size(10.5)
                        .text_color(muted);
                }
                if body.size_bytes > 0 {
                    ui.text(format_bytes(body.size_bytes as f64))
                        .text_size(10.5)
                        .text_color(muted);
                }
                if body.truncated {
                    ui.badge(t(lang, TextKey::Truncated).to_owned()).warning();
                }
            }
            ui.spacer();
            let fullscreen_label = t(lang, TextKey::OpenFullscreenJSONViewer).to_owned();
            if ui
                .button("")
                .icon(icons::icon_source("Maximize2", muted))
                .icon_only()
                .outline()
                .small()
                .tooltip(fullscreen_label.clone())
                .aria_label(fullscreen_label)
                .clicked()
            {
                actions.push(PanelAction::OpenFullscreen);
            }
            let copied = feedback::is_copied(&panel.copied, "body-copy");
            let copy_label = format!(
                "{} {} {}",
                t(lang, TextKey::Copy),
                props.title,
                t(lang, TextKey::Body)
            );
            if feedback::copy_button(
                ui,
                lang,
                copied,
                !view_ready,
                copy_label.clone(),
                copy_label,
            ) {
                let text = panel
                    .view
                    .as_ref()
                    .map(|view| view.text.clone())
                    .unwrap_or_default();
                feedback::copy_value(ui, &mut panel.copied, clipboard, lang, "body-copy", &text);
            }
        });
}

fn render_content(
    ui: &mut Ui<'_>,
    panel: &mut LogBodyPanelState,
    props: &LogBodyProps<'_>,
    height: f32,
    actions: &mut Vec<PanelAction>,
) {
    let lang = props.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0.0)
            .h(height)
            .rounded(theme.radius)
            .border(1.0, theme.border)
            .bg(theme.muted.alpha(0.18)),
    )
    .children(|ui| {
        let Some(view) = panel.view.as_ref() else {
            centered_hint(ui, t(lang, TextKey::ParsingBody), muted);
            return;
        };
        let show_tree =
            view.root.is_some() && panel.query.trim().is_empty() && !panel.prefer_text_body;
        if show_tree {
            if panel.rows.is_empty() {
                centered_hint(ui, "No body", muted);
                return;
            }
            let rows = &panel.rows;
            let overrides = &panel.string_overrides;
            ui.list(rows.len())
                .row_height(20.0)
                .scrollbar_gutter()
                .fill()
                .show(|ui, index| {
                    if let Some(row) = rows.get(index) {
                        render_tree_row(ui, row, overrides, props, actions);
                    }
                });
        } else {
            match panel.filter_result.as_ref() {
                None => {
                    centered_hint(ui, t(lang, TextKey::ParsingBody), muted);
                }
                Some(result) if !result.matched => {
                    centered_hint(ui, t(lang, TextKey::NoMatchingLines), muted);
                }
                Some(result) => {
                    let query = panel.query.clone();
                    ui.scroll().w_fill().min_w(0.0).fill().children(|ui| {
                        ui.column()
                            .w_fill()
                            .min_w(0.0)
                            .p(10.0)
                            .gap(1.0)
                            .children(|ui| {
                                for line in &result.lines {
                                    highlight_line(ui, line, &query, &theme);
                                }
                                if result.capped {
                                    ui.text(t(lang, TextKey::ShowingFirst2000LinesOnly).to_owned())
                                        .text_size(10.5)
                                        .text_color(muted);
                                }
                            });
                    });
                }
            }
        }
    });
}

fn centered_hint(ui: &mut Ui<'_>, text: &str, muted: cpui::Color) {
    ui.container(
        Style::column()
            .w_fill()
            .h_fill()
            .items_center()
            .justify_center(),
    )
    .children(|ui| {
        ui.text(text.to_owned()).text_size(12.0).text_color(muted);
    });
}

fn render_fullscreen(
    ui: &mut Ui<'_>,
    panel: &mut LogBodyPanelState,
    body: Option<&Arc<RequestLogBody>>,
    props: &LogBodyProps<'_>,
    clipboard: &mut ClipboardFn,
    actions: &mut Vec<PanelAction>,
) {
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let lang = props.lang;
    let full_props = LogBodyProps {
        hide_toolbar_search: false,
        ..*props
    };
    ui.overlay(Place::Fill).bg(theme.background).children(|ui| {
        ui.column()
            .fill()
            .min_w(0.0)
            .gap(8.0)
            .p(14.0)
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .min_w(0.0)
                    .items_center()
                    .gap(8.0)
                    .children(|ui| {
                        ui.text(props.title.to_owned()).text_size(15.0).font_bold();
                        if let Some(subtitle) = props.subtitle {
                            ui.text(subtitle.to_owned()).text_size(12.0).text_color(
                                if props.subtitle_error {
                                    theme.danger
                                } else {
                                    muted
                                },
                            );
                        }
                        ui.spacer();
                        let close_label = t(lang, TextKey::CloseFullscreenJSONViewer).to_owned();
                        if ui
                            .button("")
                            .icon(icons::icon_source("X", muted))
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(close_label.clone())
                            .aria_label(close_label)
                            .clicked()
                        {
                            actions.push(PanelAction::CloseFullscreen);
                        }
                    });
                render_toolbar(ui, panel, body, &full_props, true, clipboard, actions);
                let height = (ui.window_size().1 - 120.0).max(240.0);
                render_content(ui, panel, &full_props, height, actions);
            });
    });
}

fn render_tree_row(
    ui: &mut Ui<'_>,
    row: &TreeRow,
    overrides: &HashMap<String, LogBodyStringResult>,
    props: &LogBodyProps<'_>,
    actions: &mut Vec<PanelAction>,
) {
    let lang = props.lang;
    let theme = ui.theme();
    let muted = theme.muted_foreground;
    let base = Style::row()
        .w_fill()
        .min_w(0.0)
        .items_center()
        .gap(2.0)
        .h(20.0);
    match row {
        TreeRow::Container {
            path,
            depth,
            key,
            array,
            open,
            summary,
            empty,
            trailing_comma,
        } => {
            ui.container(base.pl(8.0 + *depth as f32 * 16.0))
                .children(|ui| {
                    if *empty {
                        ui.text("").w(16.0);
                        let open_ch = if *array { "[" } else { "{" };
                        let close_ch = if *array { "]" } else { "}" };
                        let _ = ui
                            .rich_text(|rt| {
                                if let Some(key) = key {
                                    push_key(rt, key, &theme);
                                }
                                rt.text(format!("{open_ch}{close_ch}")).mono();
                            })
                            .text_size(11.0);
                    } else {
                        let label = t(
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
                            .tooltip(label)
                            .aria_label(label)
                            .clicked()
                        {
                            actions.push(PanelAction::TogglePath(path.clone()));
                        }
                        let open_ch = if *array { "[" } else { "{" };
                        let close_ch = if *array { "]" } else { "}" };
                        let _ = ui
                            .rich_text(|rt| {
                                if let Some(key) = key {
                                    push_key(rt, key, &theme);
                                }
                                rt.text(open_ch).mono();
                                if !*open {
                                    rt.text(" ").mono().muted();
                                    rt.text(summary.clone()).mono().muted();
                                    rt.text(close_ch).mono();
                                    if *trailing_comma {
                                        rt.text(",").mono();
                                    }
                                }
                            })
                            .text_size(11.0);
                    }
                });
        }
        TreeRow::Primitive {
            path,
            depth,
            key,
            primitive,
            trailing_comma,
        } => {
            let override_value = overrides.get(path);
            ui.container(base.pl(8.0 + *depth as f32 * 16.0))
                .children(|ui| {
                    ui.text("").w(16.0);
                    let clicked = ui
                        .rich_text(|rt| {
                            if let Some(key) = key {
                                push_key(rt, key, &theme);
                            }
                            push_primitive(rt, path, primitive, override_value, &theme);
                            if *trailing_comma {
                                rt.text(",").mono();
                            }
                        })
                        .text_size(11.0)
                        .clicked_key();
                    if let Some(key) = clicked
                        && let Some(path) = key.strip_prefix("str:")
                    {
                        actions.push(PanelAction::ToggleString(path.to_owned()));
                    }
                });
        }
        TreeRow::Close { depth, array } => {
            ui.container(base.pl(8.0 + *depth as f32 * 16.0))
                .children(|ui| {
                    ui.text("").w(16.0);
                    ui.text(if *array { "]" } else { "}" })
                        .mono()
                        .text_size(11.0);
                });
        }
        TreeRow::More {
            path,
            depth,
            remaining,
        } => {
            ui.container(base.pl(8.0 + *depth as f32 * 16.0))
                .children(|ui| {
                    ui.text("").w(16.0);
                    let count = format_compact_number(*remaining as f64, props.number_locale);
                    let tip = t(lang, TextKey::LoadMore).to_owned();
                    if ui
                        .button(format!("... +{count}"))
                        .link()
                        .small()
                        .tooltip(tip)
                        .clicked()
                    {
                        actions.push(PanelAction::MoreChildren(path.clone()));
                    }
                });
        }
    }
}

fn highlight_line(ui: &mut Ui<'_>, line: &str, query: &str, theme: &cpui::Theme) {
    if line.is_empty() {
        ui.text(" ".to_owned()).mono().text_size(11.0);
        return;
    }
    let normalized = query.trim().to_lowercase();
    if normalized.is_empty() {
        ui.text(line.to_owned())
            .mono()
            .text_size(11.0)
            .selectable()
            .w_fill();
        return;
    }
    let segments = highlight_segments(line, &normalized);
    let _ = ui
        .rich_text::<String>(|rt| {
            for (text, matched) in &segments {
                if *matched {
                    rt.text((*text).to_owned())
                        .mono()
                        .bg(theme.warning.alpha(0.35))
                        .font_weight(FontWeight::SEMIBOLD);
                } else {
                    rt.text((*text).to_owned()).mono();
                }
            }
        })
        .text_size(11.0)
        .w_fill();
}

pub(super) fn highlight_segments<'a>(line: &'a str, normalized: &str) -> Vec<(&'a str, bool)> {
    if normalized.is_empty() {
        return vec![(line, false)];
    }
    let lower = line.to_lowercase();
    // 小写化改变字节长度时（少数字符扩展）放弃高亮，仍显示整行。
    if lower.len() != line.len() {
        return vec![(line, false)];
    }
    let mut segments = Vec::new();
    let mut index = 0usize;
    while index < line.len() {
        if let Some(found) = lower[index..].find(normalized) {
            let start = index + found;
            let end = start + normalized.len();
            if start > index {
                segments.push((&line[index..start], false));
            }
            segments.push((&line[start..end], true));
            index = end;
        } else {
            segments.push((&line[index..], false));
            break;
        }
    }
    if segments.is_empty() {
        segments.push((line, false));
    }
    segments
}

impl LogBodyPanelState {
    /// 渲染正文面板（含工具栏、内容区与全屏层）。
    pub fn view(
        &mut self,
        ui: &mut Ui<'_>,
        service: &mut LogBodyService,
        body: Option<&Arc<RequestLogBody>>,
        props: &LogBodyProps<'_>,
        clipboard: &mut ClipboardFn,
    ) {
        let elapsed = ui.elapsed();
        let key = body.map(|body| log_body_cache_key(Some(body.as_ref())));
        self.sync(service, key.clone(), body, elapsed);
        feedback::tick(ui, &mut self.copied);
        if self.fullscreen_open && ui.key_pressed(Key::Escape) {
            self.fullscreen_open = false;
        }
        let mut actions = Vec::new();
        if self.fullscreen_open {
            // 占位保持外层高度；实际内容在全屏浮层内渲染（避免同一棵树声明两次）。
            ui.container(Style::column().w_fill().min_w(0.0).h(160.0));
        } else {
            render_toolbar(ui, self, body, props, false, clipboard, &mut actions);
            let height = content_height(ui);
            render_content(ui, self, props, height, &mut actions);
        }
        if self.fullscreen_open {
            render_fullscreen(ui, self, body, props, clipboard, &mut actions);
        }
        if !actions.is_empty() {
            self.apply_actions(service, key.as_deref(), &actions);
            self.sync(service, key, body, elapsed);
            ui.request_repaint();
        }
        if let Some(deadline) = self.filter_deadline {
            let delay = deadline
                .saturating_sub(elapsed)
                .max(Duration::from_millis(1));
            ui.request_repaint_after(delay);
        }
    }
}
