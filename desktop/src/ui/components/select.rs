//! 自适应宽度下拉选择：触发框保持布局宽度，弹层按最长选项自动撑开。
//!
//! CPUI 0.4.1 的 `ui.select` 把弹层宽度锁成触发框宽度，长模型名会被截断；
//! 这里沿用字段外观，用 `dropdown_menu` 渲染自适应弹层，并保留
//! ComboBox / ListBoxOption 无障碍语义与受控值契约。

use std::fmt::Display;

use cpui::accesskit::Role;
use cpui::{Font, Response, Sizing, Style, Ui};

use crate::ui::icons;

const CHEVRON: (f32, f32) = (10.0, 6.0);
const GAP: f32 = 8.0;

pub trait UiSelectExt<'a> {
    fn select_adaptive<'u, V: PartialEq + Clone, T: Display>(
        &'u mut self,
        value: &'u mut V,
        options: &'u [(V, T)],
    ) -> AdaptiveSelect<'u, 'a, 'u, V, T>;
}

impl<'a> UiSelectExt<'a> for Ui<'a> {
    fn select_adaptive<'u, V: PartialEq + Clone, T: Display>(
        &'u mut self,
        value: &'u mut V,
        options: &'u [(V, T)],
    ) -> AdaptiveSelect<'u, 'a, 'u, V, T> {
        AdaptiveSelect {
            ui: self,
            value,
            options,
            width: None,
            small: false,
            large: false,
            is_disabled: false,
            off: Vec::new(),
            aria_label: None,
        }
    }
}

#[must_use = "call .changed() or .response() to place the select"]
pub struct AdaptiveSelect<'u, 'a, 'v, V, T> {
    ui: &'u mut Ui<'a>,
    value: &'v mut V,
    options: &'v [(V, T)],
    width: Option<Sizing>,
    small: bool,
    large: bool,
    is_disabled: bool,
    off: Vec<V>,
    aria_label: Option<String>,
}

impl<'u, 'a, 'v, V: PartialEq + Clone, T: Display> AdaptiveSelect<'u, 'a, 'v, V, T> {
    pub fn w(mut self, width: impl Into<Sizing>) -> Self {
        self.width = Some(width.into());
        self
    }

    pub fn w_fill(mut self) -> Self {
        self.width = Some(Sizing::FILL);
        self
    }

    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    pub fn large(mut self) -> Self {
        self.large = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.is_disabled = disabled;
        self
    }

    pub fn disabled_options(mut self, values: &[V]) -> Self {
        self.off = values.to_vec();
        self
    }

    pub fn aria_label(mut self, label: impl Display) -> Self {
        self.aria_label = Some(format!("{label}"));
        self
    }

    pub fn changed(self) -> bool {
        self.response().changed()
    }

    pub fn response(self) -> Response {
        let Self {
            ui,
            value,
            options,
            width,
            small,
            large,
            is_disabled,
            off,
            aria_label,
        } = self;
        let t = ui.theme();
        let (height, font, pad) = if small {
            (t.control_height_sm, t.font_size_sm, t.spacing * 1.25)
        } else if large {
            (t.control_height_lg, t.font_size + 1.0, t.spacing * 2.25)
        } else {
            (t.control_height, t.font_size, t.spacing * 1.75)
        };
        let px = pad * 12.0 / 14.0;
        let current = options.iter().position(|(v, _)| v == value);
        let current_label = current
            .map(|index| format!("{}", options[index].1))
            .unwrap_or_default();
        let width = width.unwrap_or_else(|| {
            let widest = options
                .iter()
                .map(|(_, label)| {
                    ui.font_system()
                        .measure(Font::ui(font), &format!("{label}"))
                })
                .fold(0.0f32, f32::max);
            Sizing::Fixed((widest + 2.0 * px + 2.0 * GAP + CHEVRON.0 + 2.0).ceil())
        });

        let base = Style::row()
            .w(width)
            .h(height)
            .px(px)
            .gap(GAP)
            .items_center()
            .bg(t.surface)
            .border(1.0, t.border)
            .rounded(t.radius)
            .dimmed(&t, is_disabled);
        let trigger = {
            let container = ui
                .container(base)
                .hover(move |style| style.border(1.0, t.border_strong));
            let (response, _) = container.children_with_response(|ui| {
                ui.text(current_label.clone())
                    .text_size(font)
                    .text_color(t.foreground)
                    .truncate();
                ui.spacer();
                ui.canvas(CHEVRON.0, CHEVRON.1).paint(|p| {
                    let color = t.muted_foreground;
                    p.line((1.0, 1.0), (CHEVRON.0 / 2.0, CHEVRON.1 - 1.0), 1.5, color);
                    p.line(
                        (CHEVRON.0 / 2.0, CHEVRON.1 - 1.0),
                        (CHEVRON.0 - 1.0, 1.0),
                        1.5,
                        color,
                    );
                });
                let mut button = ui.button("").link().w_fill();
                button = if small {
                    button.small()
                } else if large {
                    button.large()
                } else {
                    button
                };
                let mut button = button
                    .absolute()
                    .inset(0.0)
                    .disabled(is_disabled)
                    .aria_role(Role::ComboBox)
                    .aria_value(current_label.clone());
                if let Some(label) = aria_label {
                    button = button.aria_label(label);
                }
                button.response()
            });
            response
        };

        let mut chosen = None;
        ui.dropdown_menu(&trigger).children(|ui| {
            for (index, (option, label)) in options.iter().enumerate() {
                let text = format!("{label}");
                let disabled = off.iter().any(|value| value == option);
                let mut item = ui
                    .menu_item(&text)
                    .aria_role(Role::ListBoxOption)
                    .aria_label(&text)
                    .disabled(disabled);
                if Some(index) == current {
                    item = item.icon(icons::icon_source("Check", t.accent));
                }
                if item.clicked() {
                    chosen = Some(index);
                }
            }
        });

        let mut response = trigger;
        if let Some(index) = chosen {
            let next = options[index].0.clone();
            if next != *value {
                *value = next;
                response.mark_changed();
            }
        }
        response
    }
}
