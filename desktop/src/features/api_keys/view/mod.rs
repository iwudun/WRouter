//! 路由密钥列表页（方案 §9.1）：工具行（搜索 / 状态筛选 / 刷新用量 / 添加）、
//! 9 列密钥列表卡（宽版）/ 卡片式行（紧凑布局）、空态与筛选无结果态。

use cpui::{Style, Ui};
use wr_viewmodel::api_keys::{
    ApiKeyEffectiveStatus, ApiKeyExpirationStatus, ApiKeyListItem, ApiKeyQuotaMetric,
    ApiKeyQuotaUsageEntry, api_key_cost_currency, api_key_effective_status,
    api_key_expiration_status, api_key_matches_query, api_key_quota_meter, create_api_key_list,
};
use wr_viewmodel::datetime::{
    format_date_with_optional_year, format_datetime_full, format_timestamp_parts,
};
use wr_viewmodel::dto::AppConfig;
use wr_viewmodel::dto::usage::ApiKeyQuotaUsageEntry as QuotaUsageDto;
use wr_viewmodel::format::{DisplayCurrency, NumberUnitLocale, format_compact_number, format_cost};

use crate::features::api_keys::dialogs;
use crate::features::api_keys::state::{
    ApiKeySaveRequest, ApiKeyStatusFilter, ApiKeysUiState, key_id_of,
};
use crate::features::config::ConfigKernel;
use crate::features::settings::widgets;
use crate::ui::ClipboardFn;
use crate::ui::components::surface;
use crate::ui::feedback;
use crate::ui::i18n::{Lang, TextKey, t};
use crate::ui::icons;

mod cells;
mod list;
mod toolbar;

use cells::*;
use list::*;
use toolbar::*;

/// 交给应用执行的意图。
#[derive(Clone, Debug, PartialEq)]
pub enum ApiKeysAction {
    FetchUsage { manual: bool },
    SaveKeys(Box<ApiKeySaveRequest>),
}

/// 列表页只读输入（从应用状态借出的快照）。
#[derive(Clone, Copy)]
pub struct ApiKeysContext {
    pub lang: Lang,
    pub compact: bool,
    pub number_locale: NumberUnitLocale,
}

/// 列表页交给应用的意图集合。
#[derive(Debug, Default, PartialEq)]
pub struct ApiKeysOutcome {
    pub actions: Vec<ApiKeysAction>,
}

fn push_save(outcome: &mut ApiKeysOutcome, request: Option<ApiKeySaveRequest>) {
    if let Some(request) = request {
        outcome
            .actions
            .push(ApiKeysAction::SaveKeys(Box::new(request)));
    }
}

/// 默认汇率回退（与后端 `pricing::DEFAULT_USD_CNY_RATE` 同口径）。
const DEFAULT_USD_CNY_RATE: f64 = 7.2;

fn safe_rate(rate: f64) -> f64 {
    if rate.is_finite() && rate > 0.0 {
        rate
    } else {
        DEFAULT_USD_CNY_RATE
    }
}

/// 渲染路由密钥页（主内容滚动区内）。
pub fn view(
    ui: &mut Ui<'_>,
    state: &mut ApiKeysUiState,
    clipboard: &mut ClipboardFn,
    kernel: &mut ConfigKernel,
    ctx: &ApiKeysContext,
) -> ApiKeysOutcome {
    let mut outcome = ApiKeysOutcome::default();
    feedback::tick(ui, &mut state.copied);
    let editable = kernel.can_edit();
    let Some(config) = kernel.draft().cloned() else {
        ui.column().w_fill().gap(12.0).children(|ui| {
            widgets::config_missing(ui, ctx.lang, kernel.phase());
        });
        return outcome;
    };
    let items = create_api_key_list(&config);
    let counts = status_counts(state, &items, config.cost.usd_cny_rate);

    ui.column().w_fill().min_w(0.0).gap(12.0).children(|ui| {
        toolbar(ui, state, &counts, editable, ctx, &mut outcome);
        list_card(
            ui,
            state,
            &config,
            &items,
            editable,
            clipboard,
            kernel,
            ctx,
            &mut outcome,
        );
    });
    dialogs::view(ui, state, clipboard, kernel, ctx, &mut outcome);
    outcome
}
