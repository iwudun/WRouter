//! 设置 · 网关子页：全局 IP 黑名单（`security.blockedIps`）。

use cpui::Ui;
use wr_viewmodel::api_keys::parse_allowed_ips;

use crate::features::config::ConfigKernel;
use crate::features::settings::SettingsContext;
use crate::features::settings::model::set_security_blocked_ips;
use crate::features::settings::state::SettingsUiState;
use crate::features::settings::widgets;
use crate::ui::components::{field, surface};
use crate::ui::i18n::{TextKey, t};

/// 「IP 黑名单」分区：多行输入（每行一个 IP/CIDR），合法输入去抖落库，
/// 非法输入就地提示且不写配置。
pub fn section(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    kernel: &mut ConfigKernel,
    ctx: &SettingsContext<'_>,
) {
    let lang = ctx.lang;
    let theme = ui.theme();
    let editable = kernel.can_edit();
    let blocked_ips = kernel
        .draft()
        .and_then(|config| config.security.as_ref())
        .map(|security| security.blocked_ips.clone())
        .unwrap_or_default();
    state.ip_blacklist_text.sync(blocked_ips.join("\n"));
    let now = ui.elapsed();

    ui.row().items_center().gap(4.0).children(|ui| {
        ui.text(t(lang, TextKey::IpBlacklist).to_owned())
            .text_size(13.5)
            .font_semibold();
        field::field_label_hint(ui, t(lang, TextKey::IpBlacklistHint));
    });
    surface::card(ui)
        .w_fill()
        .min_w(0.0)
        .p(12.0)
        .gap(6.0)
        .children(|ui| {
            if kernel.draft().is_none() {
                widgets::config_missing(ui, lang, kernel.phase());
                return;
            }
            let mut text = state.ip_blacklist_text.text.clone();
            let response = ui
                .textarea(&mut text)
                .w_fill()
                .h(88.0)
                .mono()
                .disabled(!editable)
                .aria_label(t(lang, TextKey::IpBlacklist).to_owned())
                .placeholder("203.0.113.7\n10.0.0.0/8")
                .response();
            if response.changed() && editable {
                state.ip_blacklist_text.edit(text);
                if let Some(ips) = parse_allowed_ips(&state.ip_blacklist_text.text) {
                    kernel.edit_input(now, |config| set_security_blocked_ips(config, ips));
                }
            }
            let parsed = parse_allowed_ips(&state.ip_blacklist_text.text);
            state.ip_blacklist_text.error = parsed.is_none().then_some(TextKey::IpBlacklistInvalid);
            if response.lost_focus() && parsed.is_some() && editable {
                state.ip_blacklist_text.dirty = false;
            }
            if let Some(error) = state.ip_blacklist_text.error {
                ui.text(t(lang, error).to_owned())
                    .text_size(11.0)
                    .line_height(16.0)
                    .text_color(theme.danger);
            }
        });
}
