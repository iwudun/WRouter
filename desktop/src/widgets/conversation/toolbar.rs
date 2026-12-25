use super::*;

use crate::ui::components::select::UiSelectExt;

impl ConversationUiState {
    /// 工具栏右侧的会话控件（搜索 / 角色筛选 / 开关 / 全部展开）。
    pub fn toolbar(&mut self, ui: &mut Ui<'_>, preview: &RequestBodyPreview, lang: Lang) {
        let theme = ui.theme();
        let muted = theme.muted_foreground;
        let messages = preview.messages.as_deref().unwrap_or(&[]);
        let role_counts = role_counts(messages);
        let placeholder = t(lang, TextKey::SearchMessages).to_owned();
        let role_options: Vec<(String, String)> =
            std::iter::once(("all".to_owned(), t(lang, TextKey::AllRoles).to_owned()))
                .chain(role_counts.keys().map(|role| (role.clone(), role.clone())))
                .collect();
        let role_aria = t(lang, TextKey::RoleFilter).to_owned();
        let mut role_filter = self.settings.role_filter.clone();
        ui.row()
            .w_fill()
            .min_w(0.0)
            .flex_wrap()
            .items_center()
            .gap(8.0)
            .children(|ui| {
                ui.text_input(&mut self.settings.search)
                    .icon(icons::icon_source("Search", muted))
                    .placeholder(placeholder)
                    .aria_label(t(lang, TextKey::SearchMessages).to_owned())
                    .w(190.0)
                    .small();
                if ui
                    .select_adaptive(&mut role_filter, &role_options)
                    .small()
                    .w(116.0)
                    .aria_label(role_aria)
                    .changed()
                {
                    self.settings.role_filter = role_filter.clone();
                }
                ui.checkbox(
                    &mut self.settings.show_reasoning,
                    t(lang, TextKey::ReasoningThinking).to_owned(),
                );
                ui.checkbox(
                    &mut self.settings.show_tool_args,
                    t(lang, TextKey::ToolArgs).to_owned(),
                );
                ui.checkbox(
                    &mut self.settings.show_tool_result,
                    t(lang, TextKey::ToolResult).to_owned(),
                );
                ui.checkbox(&mut self.settings.show_system, "system");
                let expand_label = t(
                    lang,
                    if self.settings.expand_all {
                        TextKey::CollapseAll
                    } else {
                        TextKey::ExpandAll
                    },
                );
                if ui
                    .button(expand_label)
                    .outline()
                    .small()
                    .icon(icons::icon_source(
                        if self.settings.expand_all {
                            "ChevronsDownUp"
                        } else {
                            "ChevronsUpDown"
                        },
                        muted,
                    ))
                    .clicked()
                {
                    self.settings.expand_all = !self.settings.expand_all;
                }
            });
    }
}
