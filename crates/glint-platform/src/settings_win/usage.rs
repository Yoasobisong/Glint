//! 1:1 BrimDeck Settings Center pages:
//! - Page 8: `配额与统计` (Quotas and usage) — SettingsWindow.cs + SettingsProviders.cs + SettingsApplications.cs
//! - Page 15: `模型价格` (Model prices) — SettingsPricing.cs

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, mpsc};

use glint_core::{
    AppQuotaAppearance, GlintConfig, MAXIMUM_OFF_PEAK_PERIODS, MAXIMUM_SHOWN_APPS,
    MAXIMUM_USAGE_REFRESH_SEC, MINIMUM_USAGE_REFRESH_SEC, ModelPrice, OffPeakPeriod,
    PricingTable, ProviderSnapshot, QuotaRingStyle, TokenPrices, UsageAppEntry, UsageProviderId,
    automatic_ring_ids, format_quota_label, normalize_ring_slots, ordered_ring_choices,
    resolve_quota_snapshot,
};

use super::*;

const COL_CARD: u32 = COL_GROUP;
const COL_BORDER: u32 = COL_DIVIDER;
const COL_INPUT: u32 = COL_SEG_BG;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Choice {
    QuotaSource(u64),
    UsageSource(u64),
    CollapsedAppearance(u64),
    RingSide(u64),
    SingleRingQuota(u64),
    NestedRingQuota(u64, u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    ToggleQuotaAlerts,
    ToggleIncludeWsl,
    SetRingStyle(QuotaRingStyle),
    SetRefreshSeconds(u32),
    ToggleExpandApp(u64),
    ToggleAppEnabled(u64),
    RemoveApp(u64),
    AddApp,
    ChooseQuotaSource(u64, UsageProviderId),
    ChooseUsageSource(u64, UsageProviderId),
    EditDisplayName(u64),
    ToggleQuotaOnline(u64),
    EditSite(u64),
    ToggleAllowHttp(u64),
    EditApiKey(u64),
    ToggleRevealKey(u64),
    TestConnection(u64),
    EditBalanceTarget(u64),
    SetCollapsedAppearance(u64, AppQuotaAppearance),
    SetRingRemaining(u64, bool),
    ToggleRingLetters(u64),
    SetSingleRingQuota(u64, usize),
    SetNestedRingQuota(u64, u8, usize),
    ResetNestedRings(u64),
    AddOffPeak(u64),
    RemoveOffPeak(u64, usize),
    EditOffPeakStart(u64, usize),
    EditOffPeakEnd(u64, usize),
    // Page 15: Model prices
    RefreshPrices,
    EditPriceSearch,
    ClearPriceSearch,
    PricePrevPage,
    PriceNextPage,
    BeginAddPrice,
    BeginEditPrice(usize),
    EditPriceField(PriceField),
    SavePriceEditor,
    DeleteManualPrice,
    CancelPriceEditor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PriceField {
    ModelId,
    Input,
    Output,
    CacheRead,
    CacheWrite,
    CacheWriteHour,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UsageEditTarget {
    DisplayName(u64),
    Site(u64),
    ApiKey(u64),
    BalanceTarget(u64),
    OffPeakStart(u64, usize),
    OffPeakEnd(u64, usize),
    PriceSearch,
    PriceField(PriceField),
}

#[derive(Debug, Clone, Default)]
pub(super) struct PriceEditorState {
    pub adding: bool,
    pub model_id: String,
    pub input: String,
    pub output: String,
    pub cache_read: String,
    pub cache_write: String,
    pub cache_write_hour: String,
    pub is_manual: bool,
    pub error: String,
}

#[derive(Debug, Clone, Default)]
pub(super) struct UsageSettingsUi {
    pub expanded_app: Option<u64>,
    pub revealed_key_app: Option<u64>,
    pub test_results: BTreeMap<u64, (String, String)>,
    pub snapshots: Vec<ProviderSnapshot>,
    pub pricing: PricingTable,
    pub pricing_loaded: bool,
    pub price_search: String,
    pub price_page: usize,
    pub price_editor: Option<PriceEditorState>,
    pub price_status: String,
    jobs: Arc<Mutex<UsageJobs>>,
}

#[derive(Debug)]
struct ConnectionJob { entry: UsageAppEntry, result: mpsc::Receiver<(String, String)> }
#[derive(Debug, Default)]
struct UsageJobs {
    connections: BTreeMap<u64, ConnectionJob>,
    prices: Option<mpsc::Receiver<Result<(PricingTable, usize), String>>>,
}
pub(super) const TASK_TIMER: usize = 0x7515;

// Workers own only cloned inputs and a channel. They never access HWND/state,
// so closing/reopening Settings cannot deliver into a recycled window handle.
pub(super) fn poll_tasks(ui: &mut UsageSettingsUi, cfg: &GlintConfig) -> bool {
    let Ok(mut jobs) = ui.jobs.try_lock() else { return false; };
    let mut changed = false;
    jobs.connections.retain(|id, job| {
        if cfg.usage_settings.entry(*id) != Some(&job.entry) { ui.test_results.remove(id); changed=true; return false; }
        let result = match job.result.try_recv() {
            Ok(value) => value,
            Err(mpsc::TryRecvError::Empty) => return true,
            Err(mpsc::TryRecvError::Disconnected) => ("读取失败".into(), "读取任务意外结束，请重试".into()),
        };
        if cfg.usage_settings.entry(*id) == Some(&job.entry) { ui.test_results.insert(*id, result); changed = true; }
        false
    });
    if let Some(receiver) = &jobs.prices {
        let result = match receiver.try_recv() {
            Ok(value) => Some(value),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("价格读取任务意外结束，请重试".into())),
        };
        if let Some(result) = result {
            jobs.prices = None;
            match result {
                Ok((table, n)) => {
                    // Preserve manual prices edited while the request was running.
                    ui.pricing.remote = table.remote; ui.pricing.updated_at_epoch = table.updated_at_epoch;
                    ui.pricing.last_error = table.last_error;
                    ui.price_status = if cfg.language == "en-US" { format!("Updated {n} models from OpenRouter") }
                        else { format!("已从 OpenRouter 更新 {n} 个模型价格") };
                }
                Err(error) => ui.price_status = error,
            }
            changed = true;
        }
    }
    changed
}
pub(super) fn tasks_pending(ui: &UsageSettingsUi) -> bool {
    ui.jobs.try_lock().map(|j| !j.connections.is_empty() || j.prices.is_some()).unwrap_or(true)
}

impl UsageSettingsUi {
    pub fn ensure_pricing_loaded(&mut self) {
        if !self.pricing_loaded {
            self.pricing = crate::usage::pricing::load_pricing_table();
            self.pricing_loaded = true;
        }
    }
}

fn is_en(cfg: &GlintConfig) -> bool {
    cfg.language == "en-US"
}

fn loc<'a>(cfg: &GlintConfig, zh: &'a str, en: &'a str) -> &'a str {
    if is_en(cfg) { en } else { zh }
}

fn app_ring_choices(cfg: &GlintConfig, ui: &basics::UiState, id: u64) -> Vec<glint_core::UsageMetric> {
    let Some(entry) = cfg.usage_settings.entry(id) else {
        return Vec::new();
    };
    let snap = resolve_quota_snapshot(entry, &ui.usage.snapshots);
    ordered_ring_choices(&snap)
}

pub(super) fn choice_options(
    id: Choice,
    cfg: &GlintConfig,
    ui: &basics::UiState,
) -> Vec<(String, SettingAction)> {
    let en = is_en(cfg);
    match id {
        Choice::QuotaSource(app_id) => UsageProviderId::QUOTA_SOURCES
            .iter()
            .map(|&src| {
                let prefix = if src.is_automatic_group() { "" } else { "· " };
                (
                    format!("{prefix}{}", src.name(en)),
                    SettingAction::Usage(Action::ChooseQuotaSource(app_id, src)),
                )
            })
            .collect(),
        Choice::UsageSource(app_id) => UsageProviderId::USAGE_SOURCES
            .iter()
            .map(|&src| {
                (
                    src.usage_name(en).to_string(),
                    SettingAction::Usage(Action::ChooseUsageSource(app_id, src)),
                )
            })
            .collect(),
        Choice::CollapsedAppearance(app_id) => [
            (AppQuotaAppearance::Rings, loc(cfg, "环（比例）", "Rings (share)")),
            (AppQuotaAppearance::Figures, loc(cfg, "数字（额度）", "Figures (amount)")),
            (AppQuotaAppearance::Hidden, loc(cfg, "不显示", "Hidden")),
        ]
        .into_iter()
        .map(|(mode, label)| {
            (
                label.to_string(),
                SettingAction::Usage(Action::SetCollapsedAppearance(app_id, mode)),
            )
        })
        .collect(),
        Choice::RingSide(app_id) => [
            (false, loc(cfg, "已用额度", "Used")),
            (true, loc(cfg, "剩余额度", "Left")),
        ]
        .into_iter()
        .map(|(rem, label)| {
            (
                label.to_string(),
                SettingAction::Usage(Action::SetRingRemaining(app_id, rem)),
            )
        })
        .collect(),
        Choice::SingleRingQuota(app_id) => {
            let choices = app_ring_choices(cfg, ui, app_id);
            let default_label = if let Some(acct) = choices.iter().find(|m| m.is_account_balance()) {
                format_quota_label(acct, en)
            } else if cfg
                .usage_settings
                .entry(app_id)
                .is_some_and(|e| e.quota_source.has_account_balance())
                && choices.is_empty()
            {
                loc(cfg, "账户余额", "Account balance").to_string()
            } else {
                loc(cfg, "已用最高的一项", "Most used").to_string()
            };
            let mut out = vec![(
                default_label,
                SettingAction::Usage(Action::SetSingleRingQuota(app_id, 0)),
            )];
            for (idx, m) in choices.iter().enumerate() {
                if m.is_account_balance() {
                    continue;
                }
                out.push((
                    format_quota_label(m, en),
                    SettingAction::Usage(Action::SetSingleRingQuota(app_id, idx + 1)),
                ));
            }
            out
        }
        Choice::NestedRingQuota(app_id, slot) => {
            let choices = app_ring_choices(cfg, ui, app_id);
            let mut out = vec![(
                loc(cfg, "不显示", "None").to_string(),
                SettingAction::Usage(Action::SetNestedRingQuota(app_id, slot, 0)),
            )];
            for (idx, m) in choices.iter().enumerate() {
                out.push((
                    format_quota_label(m, en),
                    SettingAction::Usage(Action::SetNestedRingQuota(app_id, slot, idx + 1)),
                ));
            }
            out
        }
    }
}

pub(super) fn app_color_hex(cfg: &GlintConfig, app_id: u64, off_peak: bool) -> String {
    let Some(entry) = cfg.usage_settings.entry(app_id) else {
        return "#FFFFFF".into();
    };
    if off_peak {
        if !entry.off_peak_color.is_empty() {
            entry.off_peak_color.clone()
        } else {
            format!("#{:06X}", entry.resolved_theme_rgb())
        }
    } else if !entry.theme_color.is_empty() {
        entry.theme_color.clone()
    } else {
        entry.quota_source.default_theme_hex().to_string()
    }
}

pub(super) fn set_app_color(
    cfg: &mut GlintConfig,
    app_id: u64,
    off_peak: bool,
    hex: Option<u32>,
) -> bool {
    let Some(entry) = cfg.usage_settings.entry_mut(app_id) else {
        return false;
    };
    let val = hex.map(glint_core::format_rgb_hex).unwrap_or_default();
    if off_peak {
        entry.off_peak_color = val;
    } else {
        entry.theme_color = val;
    }
    true
}

// ---------------------------------------------------------------------------
// Page 8: 配额与统计 (Quotas and usage)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
pub(super) fn render_quotas_page<Section, Group>(
    cv: &Canvas,
    fonts: &SettingsFonts,
    cfg: &GlintConfig,
    ui: &basics::UiState,
    cx: f32,
    cw: f32,
    hovered: Option<(f32, f32)>,
    y: &mut f32,
    hits: &mut Vec<HitZone>,
    sliders: &mut Vec<SliderHit>,
    section: Section,
    group: Group,
) where
    Section: Fn(&mut f32, &str),
    Group: Fn(&mut f32, &mut Vec<HitZone>, &mut Vec<SliderHit>, &[GroupRow<'_>]),
{
    let us = &cfg.usage_settings;
    let en = is_en(cfg);

    section(y, "自动刷新");
    group(
        y,
        hits,
        sliders,
        &[GroupRow::slider(
            "刷新间隔",
            "自动检查配额与用量的时间间隔（30–86400 秒）",
            us.refresh_seconds as f32,
            MINIMUM_USAGE_REFRESH_SEC as f32,
            MAXIMUM_USAGE_REFRESH_SEC as f32,
            30.0,
            "秒",
            SliderId::UsageRefreshSeconds,
        )
        .help("AI 用量自动读取的间隔：最低 30 秒（填更小的值按 30 秒算），最长 24 小时（86400 秒）。重新读取时收起栏和看板一起更新。")],
    );

    section(y, "提示");
    group(
        y,
        hits,
        sliders,
        &[GroupRow::toggle(
            "预警和告警提示",
            "用量升到 70% 预警或 90% 告警时在收起栏短暂提示约 5 秒",
            us.quota_alerts,
            SettingAction::Usage(Action::ToggleQuotaAlerts),
        )
        .help("开启后，某个应用的已用比例升到预警（70%）或告警（90%）时，收起的刘海或胶囊会短暂显示该应用的名称、比例和重置时间，约 5 秒后恢复。")],
    );

    section(y, "数据来源");
    group(
        y,
        hits,
        sliders,
        &[GroupRow::toggle(
            "同步 WSL 中的用量统计",
            "读取 WSL 子系统中 Claude Code 与 Codex CLI 的会话记录（默认关闭）",
            us.include_wsl,
            SettingAction::Usage(Action::ToggleIncludeWsl),
        )
        .help("开启后，会读取已安装的 WSL 子系统中 Claude Code 和 Codex CLI 的会话记录，并计入 Token 用量与费用统计。读取时会唤醒尚未运行的 WSL 子系统，默认关闭。")],
    );

    section(y, "配额显示");
    let ring_modes = [
        ("单环", SettingAction::Usage(Action::SetRingStyle(QuotaRingStyle::Single))),
        ("多环", SettingAction::Usage(Action::SetRingStyle(QuotaRingStyle::Nested))),
    ];
    group(
        y,
        hits,
        sliders,
        &[GroupRow::segments(
            "环的样式",
            "单环显示最高一项；多环最多三个同心环，分别显示不同额度",
            &ring_modes,
            if us.ring_style == QuotaRingStyle::Single { 0 } else { 1 },
        )
        .help("单环：每个应用一个环，默认显示已用比例最高的一项额度。\n多环：每个应用最多三个环，分别显示不同的额度。\n环的样式决定整行环的大小，所以对所有应用一致；显示已用还是剩余、是否显示首字母、收起时显示环还是数字，都在下方每个应用里单独设置。")],
    );

    section(y, "应用");
    render_app_table(cv, fonts, cfg, ui, cx, cw, hovered, y, hits, en);
}

#[allow(clippy::too_many_arguments)]
fn render_app_table(
    cv: &Canvas,
    fonts: &SettingsFonts,
    cfg: &GlintConfig,
    ui: &basics::UiState,
    cx: f32,
    cw: f32,
    hovered: Option<(f32, f32)>,
    y: &mut f32,
    hits: &mut Vec<HitZone>,
    en: bool,
) {
    let us = &cfg.usage_settings;
    let shown_full = us.shown_apps_full();

    // Column geometry matching BrimDeck `AppColumns()`:
    // [40 grip+chevron | 1* quota | 1* usage | 1.12* name | 50 swatch | 50 show | 32 remove]
    let col_left = 40.0;
    let col_swatch = if en { 60.0 } else { 50.0 };
    let col_show = 50.0;
    let col_remove = 32.0;
    let flex = (cw - col_left - col_swatch - col_show - col_remove - 12.0).max(240.0);
    let col_q = (flex * (1.0 / 3.12)).floor();
    let col_u = (flex * (1.0 / 3.12)).floor();
    let col_n = (flex - col_q - col_u).max(80.0);

    let x_q = cx + col_left;
    let x_u = x_q + col_q;
    let x_n = x_u + col_u;
    let x_sw = x_n + col_n;
    let x_sh = x_sw + col_swatch;
    let x_rm = x_sh + col_show;

    // Header row (32 DIP)
    let hy = *y;
    for (title, x, w) in [
        (loc(cfg, "配额来源", "Quota source"), x_q, col_q),
        (loc(cfg, "统计应用", "Usage app"), x_u, col_u),
        (loc(cfg, "显示名称", "Display name"), x_n, col_n),
        (loc(cfg, "主题", "Theme"), x_sw, col_swatch),
        (loc(cfg, "显示", "Show"), x_sh, col_show),
    ] {
        cv.text_raw(
            &fonts.small_center,
            title,
            x,
            hy,
            w,
            28.0,
            cv.color(COL_INK2, 1.0),
        );
    }
    *y += 30.0;
    cv.line(cx, *y, cx + cw, *y, 0.8, cv.color(COL_BORDER, 0.9));

    // App rows
    for (idx, entry) in us.apps.iter().enumerate() {
        let row_top = *y;
        let row_h = 62.0;
        let open = ui.usage.expanded_app == Some(entry.instance_id);

        if idx > 0 {
            cv.line(cx, row_top, cx + cw, row_top, 0.7, cv.color(COL_BORDER, 0.75));
        }

        let cy = row_top + row_h * 0.5;

        // 1. Drag grip (20px) + Expand chevron (20px)
        let grip_r = RectF::new(cx, row_top + 8.0, 18.0, row_h - 16.0);
        for dy in [-5.0, 0.0, 5.0] {
            for dx in [-2.5, 2.5] {
                cv.fill_circle(grip_r.x + 9.0 + dx, cy + dy, 1.1, cv.color(COL_INK3, 0.8));
            }
        }
        hits.push(HitZone {
            rect: grip_r,
            action: SettingAction::BeginListDrag(ListKind::UsageApps, idx),
            in_sidebar: false,
        });

        let chev_r = RectF::new(cx + 18.0, row_top + 12.0, 20.0, row_h - 24.0);
        let chev_hov = hovered.is_some_and(|(px, py)| chev_r.contains(px, py));
        if chev_hov {
            cv.fill_rr(chev_r.x, chev_r.y, chev_r.w, chev_r.h, 4.0, cv.color(COL_HOVER, 0.9));
        }
        let chev_txt = if open { "▾" } else { "▸" };
        cv.text_raw(
            &fonts.small_center,
            chev_txt,
            chev_r.x,
            chev_r.y,
            chev_r.w,
            chev_r.h,
            cv.color(COL_INK2, 1.0),
        );
        hits.push(HitZone {
            rect: chev_r,
            action: SettingAction::Usage(Action::ToggleExpandApp(entry.instance_id)),
            in_sidebar: false,
        });

        // 2. Quota source dropdown
        let q_r = RectF::new(x_q + 4.0, cy - 16.0, (col_q - 8.0).max(50.0), 32.0);
        draw_dropdown_box(
            cv,
            fonts,
            q_r,
            entry.quota_source.name(en),
            hovered,
            SettingAction::OpenChoice(ChoiceId::Usage(Choice::QuotaSource(entry.instance_id))),
            hits,
        );

        // 3. Usage source dropdown
        let u_r = RectF::new(x_u + 4.0, cy - 16.0, (col_u - 8.0).max(50.0), 32.0);
        draw_dropdown_box(
            cv,
            fonts,
            u_r,
            entry.usage_source.usage_name(en),
            hovered,
            SettingAction::OpenChoice(ChoiceId::Usage(Choice::UsageSource(entry.instance_id))),
            hits,
        );

        // 4. Display name inline input
        let n_r = RectF::new(x_n + 4.0, cy - 16.0, (col_n - 8.0).max(60.0), 32.0);
        let showing_default = entry.display_name.trim().is_empty();
        let display_txt = entry.name(en);
        draw_input_box(
            cv,
            fonts,
            n_r,
            &display_txt,
            showing_default,
            hovered,
            SettingAction::Usage(Action::EditDisplayName(entry.instance_id)),
            hits,
        );

        // 5. Theme color swatch dot
        let sw_cx = x_sw + col_swatch * 0.5;
        let sw_r = RectF::new(sw_cx - 14.0, cy - 14.0, 28.0, 28.0);
        let col_hex = entry.resolved_theme_rgb();
        cv.fill_circle(sw_cx, cy, 10.0, cv.color(col_hex, 1.0));
        cv.stroke_circle(sw_cx, cy, 10.5, 1.0, cv.color(COL_BORDER, 0.9));
        hits.push(HitZone {
            rect: sw_r,
            action: SettingAction::Basic(basics::Action::EditColor(
                basics::ColorTarget::UsageAppTheme(entry.instance_id),
            )),
            in_sidebar: false,
        });

        // 6. Show toggle switch
        let sw_w = 38.0;
        let sw_h = 20.0;
        let tog_r = RectF::new(x_sh + (col_show - sw_w) * 0.5, cy - sw_h * 0.5, sw_w, sw_h);
        let can_enable = entry.enabled || !shown_full;
        let bg = if entry.enabled {
            cv.color(COL_ACCENT, 1.0)
        } else {
            cv.color(COL_SWITCH_OFF, if can_enable { 1.0 } else { 0.45 })
        };
        cv.fill_rr(tog_r.x, tog_r.y, tog_r.w, tog_r.h, sw_h * 0.5, bg);
        let kx = if entry.enabled { tog_r.x + sw_w - 10.0 } else { tog_r.x + 10.0 };
        cv.fill_circle(kx, cy, 7.0, cv.color(0xFFFFFF, if can_enable { 1.0 } else { 0.55 }));
        if can_enable {
            hits.push(HitZone {
                rect: tog_r,
                action: SettingAction::Usage(Action::ToggleAppEnabled(entry.instance_id)),
                in_sidebar: false,
            });
        }

        // 7. Remove button (×)
        let rm_r = RectF::new(x_rm + 4.0, cy - 12.0, 24.0, 24.0);
        if hovered.is_some_and(|(px, py)| rm_r.contains(px, py)) {
            cv.fill_rr(rm_r.x, rm_r.y, rm_r.w, rm_r.h, 4.0, cv.color(COL_HOVER, 0.9));
        }
        cv.text_raw(
            &fonts.body,
            "×",
            rm_r.x + 7.0,
            rm_r.y,
            16.0,
            rm_r.h,
            cv.color(COL_INK2, 1.0),
        );
        hits.push(HitZone {
            rect: rm_r,
            action: SettingAction::Usage(Action::RemoveApp(entry.instance_id)),
            in_sidebar: false,
        });

        *y += row_h;

        // Expanded details panel (1:1 BrimDeck SettingsProviders.cs)
        if open {
            render_app_expanded_details(cv, fonts, cfg, ui, entry, cx + 44.0, (cw - 60.0).max(260.0), hovered, y, hits, en);
        }
    }

    cv.line(cx, *y, cx + cw, *y, 0.8, cv.color(COL_BORDER, 0.9));
    *y += 8.0;

    // "+ 添加应用" button
    let add_r = RectF::new(cx + 4.0, *y, 112.0, 32.0);
    let add_hov = hovered.is_some_and(|(px, py)| add_r.contains(px, py));
    if add_hov {
        cv.fill_rr(add_r.x, add_r.y, add_r.w, add_r.h, 6.0, cv.color(COL_HOVER, 0.95));
    }
    cv.text_raw(
        &fonts.body,
        loc(cfg, "+  添加应用", "+  Add app"),
        add_r.x + 10.0,
        add_r.y,
        add_r.w - 16.0,
        add_r.h,
        cv.color(COL_INK2, 1.0),
    );
    hits.push(HitZone {
        rect: add_r,
        action: SettingAction::Usage(Action::AddApp),
        in_sidebar: false,
    });
    *y += 42.0;
}

#[allow(clippy::too_many_arguments)]
fn render_app_expanded_details(
    cv: &Canvas,
    fonts: &SettingsFonts,
    cfg: &GlintConfig,
    ui: &basics::UiState,
    entry: &UsageAppEntry,
    lx: f32,
    lw: f32,
    hovered: Option<(f32, f32)>,
    y: &mut f32,
    hits: &mut Vec<HitZone>,
    en: bool,
) {
    let label_w = if en { 116.0 } else { 96.0 };
    let ctrl_x = lx + label_w;
    let ctrl_w = (lw - label_w).max(160.0);
    let id = entry.instance_id;

    let draw_label = |label: &str, top: f32| {
        cv.text_raw(
            &fonts.small,
            label,
            lx,
            top,
            label_w - 8.0,
            32.0,
            cv.color(COL_INK2, 1.0),
        );
    };

    // 1. Source-specific settings
    if entry.quota_source.has_online_switch() {
        draw_label(loc(cfg, "联网获取额度", "Fetch online"), *y);
        draw_small_toggle(
            cv,
            ctrl_x,
            *y + 6.0,
            entry.quota_online,
            SettingAction::Usage(Action::ToggleQuotaOnline(id)),
            hits,
        );
        *y += 38.0;
    } else if entry.quota_source.needs_manual_key() {
        if entry.quota_source.needs_site() {
            draw_label(loc(cfg, "站点地址", "Site address"), *y);
            let placeholder = if entry.quota_source == UsageProviderId::Custom {
                loc(cfg, "可选，作为 ctx.site 传给脚本", "Optional, passed as ctx.site")
            } else {
                loc(cfg, "末尾的 /、/v1 和控制台路径会自动去掉", "Trailing /, /v1 stripped automatically")
            };
            let shown = if entry.site.is_empty() { placeholder } else { entry.site.as_str() };
            draw_input_box(
                cv,
                fonts,
                RectF::new(ctrl_x, *y, ctrl_w.min(360.0), 32.0),
                shown,
                entry.site.is_empty(),
                hovered,
                SettingAction::Usage(Action::EditSite(id)),
                hits,
            );
            *y += 38.0;

            if !entry.site.is_empty() && glint_core::needs_https(&entry.site, entry.allow_http) {
                cv.text_raw(
                    &fonts.small,
                    loc(cfg, "须使用 HTTPS；HTTP 仅限本机地址", "Use HTTPS; HTTP is only for this PC"),
                    ctrl_x,
                    *y - 4.0,
                    ctrl_w,
                    20.0,
                    cv.color(0xE5C890, 1.0),
                );
                *y += 22.0;
            }

            draw_label(loc(cfg, "允许 HTTP", "Allow HTTP"), *y);
            draw_small_toggle(
                cv,
                ctrl_x,
                *y + 6.0,
                entry.allow_http,
                SettingAction::Usage(Action::ToggleAllowHttp(id)),
                hits,
            );
            *y += 38.0;
        }

        // API Key (DPAPI encrypted)
        draw_label(
            if entry.quota_source == UsageProviderId::Custom {
                loc(cfg, "API 密钥（可选）", "API key (opt)")
            } else {
                loc(cfg, "API 密钥", "API key")
            },
            *y,
        );
        let revealed = ui.usage.revealed_key_app == Some(id);
        let key_display = if revealed {
            crate::usage::secrets::read_secret(id)
                .unwrap_or_else(|| loc(cfg, "尚未保存密钥", "No key saved").to_string())
        } else if entry.secret_revision != 0 {
            loc(cfg, "已加密保存在本机，点击输入新密钥", "Encrypted locally; click to replace").to_string()
        } else {
            entry.quota_source.key_hint(en).to_string()
        };
        let key_w = (ctrl_w.min(360.0) - 54.0).max(120.0);
        draw_input_box(
            cv,
            fonts,
            RectF::new(ctrl_x, *y, key_w, 32.0),
            &key_display,
            !revealed,
            hovered,
            SettingAction::Usage(Action::EditApiKey(id)),
            hits,
        );
        let eye_r = RectF::new(ctrl_x + key_w + 6.0, *y, 48.0, 32.0);
        draw_outline_btn(
            cv,
            fonts,
            eye_r,
            if revealed { loc(cfg, "隐藏", "Hide") } else { loc(cfg, "显示", "Show") },
            hovered,
            SettingAction::Usage(Action::ToggleRevealKey(id)),
            hits,
        );
        *y += 38.0;

        // Test connection button + result
        let test_r = RectF::new(ctrl_x, *y, 100.0, 30.0);
        draw_outline_btn(
            cv,
            fonts,
            test_r,
            loc(cfg, "测试连接", "Test connection"),
            hovered,
            SettingAction::Usage(Action::TestConnection(id)),
            hits,
        );
        *y += 36.0;
        if let Some((title, detail)) = ui.usage.test_results.get(&id) {
            cv.text_raw(&fonts.body, title, ctrl_x, *y, ctrl_w, 20.0, cv.color(COL_INK1, 1.0));
            *y += 20.0;
            if !detail.is_empty() {
                cv.text_raw(&fonts.small, detail, ctrl_x, *y, ctrl_w, 36.0, cv.color(COL_INK2, 1.0));
                *y += 34.0;
            }
        }
    }

    // 2. Balance target (for account-balance sources)
    if entry.quota_source.has_account_balance() {
        draw_label(loc(cfg, "目标金额", "Target"), *y);
        let target_str = entry
            .balance_target
            .map(|v| format!("{v:.2}").trim_end_matches('0').trim_end_matches('.').to_string())
            .unwrap_or_else(|| loc(cfg, "未设置", "Not set").to_string());
        draw_input_box(
            cv,
            fonts,
            RectF::new(ctrl_x, *y, 120.0, 32.0),
            &target_str,
            entry.balance_target.is_none(),
            hovered,
            SettingAction::Usage(Action::EditBalanceTarget(id)),
            hits,
        );
        cv.text_raw(
            &fonts.small,
            loc(cfg, "账户余额按该金额计算已用比例，留空只显示金额", "100% target for account balance; empty shows amount only"),
            ctrl_x + 128.0,
            *y,
            (ctrl_w - 128.0).max(80.0),
            32.0,
            cv.color(COL_INK3, 1.0),
        );
        *y += 38.0;
    }

    // 3. Collapsed appearance (环 / 数字 / 不显示)
    draw_label(loc(cfg, "收起时", "Collapsed"), *y);
    let app_mode_txt = match entry.quota_appearance {
        AppQuotaAppearance::Rings => loc(cfg, "环（比例）", "Rings (share)"),
        AppQuotaAppearance::Figures => loc(cfg, "数字（额度）", "Figures (amount)"),
        AppQuotaAppearance::Hidden => loc(cfg, "不显示", "Hidden"),
    };
    draw_dropdown_box(
        cv,
        fonts,
        RectF::new(ctrl_x, *y, 150.0, 32.0),
        app_mode_txt,
        hovered,
        SettingAction::OpenChoice(ChoiceId::Usage(Choice::CollapsedAppearance(id))),
        hits,
    );
    *y += 38.0;

    // 4. Used vs Left
    draw_label(loc(cfg, "显示", "Shows"), *y);
    let rem = entry.ring_remaining.unwrap_or(cfg.usage_settings.ring_remaining);
    draw_dropdown_box(
        cv,
        fonts,
        RectF::new(ctrl_x, *y, 150.0, 32.0),
        if rem { loc(cfg, "剩余额度", "Left") } else { loc(cfg, "已用额度", "Used") },
        hovered,
        SettingAction::OpenChoice(ChoiceId::Usage(Choice::RingSide(id))),
        hits,
    );
    *y += 38.0;

    // 5. Letter in ring
    draw_label(loc(cfg, "环内首字母", "Letter in ring"), *y);
    let letters = entry.ring_letters.unwrap_or(cfg.usage_settings.ring_letters);
    draw_small_toggle(
        cv,
        ctrl_x,
        *y + 6.0,
        letters,
        SettingAction::Usage(Action::ToggleRingLetters(id)),
        hits,
    );
    *y += 38.0;

    // 6. Ring quota selection (Single vs Nested 3 rings)
    let snap = resolve_quota_snapshot(entry, &ui.usage.snapshots);
    let choices = ordered_ring_choices(&snap);
    if cfg.usage_settings.ring_style == QuotaRingStyle::Single {
        draw_label(loc(cfg, "配额环额度", "Ring quota"), *y);
        let cur_label = if entry.single_ring_quota.is_empty() {
            if let Some(acct) = choices.iter().find(|m| m.is_account_balance()) {
                format_quota_label(acct, en)
            } else {
                loc(cfg, "已用最高的一项", "Most used").to_string()
            }
        } else {
            choices
                .iter()
                .find(|m| m.id == entry.single_ring_quota)
                .map(|m| format_quota_label(m, en))
                .unwrap_or_else(|| entry.single_ring_quota.clone())
        };
        draw_dropdown_box(
            cv,
            fonts,
            RectF::new(ctrl_x, *y, 170.0, 32.0),
            &cur_label,
            hovered,
            SettingAction::OpenChoice(ChoiceId::Usage(Choice::SingleRingQuota(id))),
            hits,
        );
        *y += 38.0;
    } else if choices.is_empty() {
        draw_label(loc(cfg, "外环额度", "Outer ring"), *y);
        cv.text_raw(
            &fonts.small,
            loc(cfg, "读取到额度后可以选择。", "Can be chosen once quotas are read."),
            ctrl_x,
            *y,
            ctrl_w,
            32.0,
            cv.color(COL_INK3, 1.0),
        );
        *y += 36.0;
    } else {
        let auto_slots = automatic_ring_ids(&snap);
        let slots = if entry.ring_quotas.is_empty() {
            auto_slots
        } else {
            entry.ring_quotas.clone()
        };
        let ring_names = [
            loc(cfg, "外环额度", "Outer ring"),
            loc(cfg, "中环额度", "Middle ring"),
            loc(cfg, "内环额度", "Inner ring"),
        ];
        for (slot_idx, ring_name) in ring_names.iter().enumerate() {
            draw_label(ring_name, *y);
            let cur_id = slots.get(slot_idx).map(String::as_str).unwrap_or("");
            let lbl = if cur_id.is_empty() {
                loc(cfg, "不显示", "None").to_string()
            } else {
                choices
                    .iter()
                    .find(|m| m.id == cur_id)
                    .map(|m| format_quota_label(m, en))
                    .unwrap_or_else(|| cur_id.to_string())
            };
            draw_dropdown_box(
                cv,
                fonts,
                RectF::new(ctrl_x, *y, 160.0, 32.0),
                &lbl,
                hovered,
                SettingAction::OpenChoice(ChoiceId::Usage(Choice::NestedRingQuota(id, slot_idx as u8))),
                hits,
            );
            if slot_idx == 0 {
                draw_outline_btn(
                    cv,
                    fonts,
                    RectF::new(ctrl_x + 170.0, *y + 1.0, 86.0, 30.0),
                    loc(cfg, "恢复默认", "Defaults"),
                    hovered,
                    SettingAction::Usage(Action::ResetNestedRings(id)),
                    hits,
                );
            }
            *y += 38.0;
        }
    }

    // 7. Off-peak periods (up to 6) + Off-peak color
    draw_label(loc(cfg, "低峰时间", "Off-peak time"), *y);
    if entry.off_peak.is_empty() {
        draw_outline_btn(
            cv,
            fonts,
            RectF::new(ctrl_x, *y, 108.0, 30.0),
            loc(cfg, "+ 添加时段", "+ Add period"),
            hovered,
            SettingAction::Usage(Action::AddOffPeak(id)),
            hits,
        );
        *y += 38.0;
    } else {
        for (p_idx, period) in entry.off_peak.iter().enumerate() {
            let start_s = OffPeakPeriod::format_minutes(period.start);
            let end_s = OffPeakPeriod::format_minutes(period.end);
            draw_input_box(
                cv,
                fonts,
                RectF::new(ctrl_x, *y, 72.0, 30.0),
                &start_s,
                false,
                hovered,
                SettingAction::Usage(Action::EditOffPeakStart(id, p_idx)),
                hits,
            );
            cv.text_raw(
                &fonts.small_center,
                if period.end <= period.start {
                    loc(cfg, "– 次日", "– next")
                } else {
                    "–"
                },
                ctrl_x + 74.0,
                *y,
                42.0,
                30.0,
                cv.color(COL_INK2, 1.0),
            );
            draw_input_box(
                cv,
                fonts,
                RectF::new(ctrl_x + 118.0, *y, 72.0, 30.0),
                &end_s,
                false,
                hovered,
                SettingAction::Usage(Action::EditOffPeakEnd(id, p_idx)),
                hits,
            );
            draw_outline_btn(
                cv,
                fonts,
                RectF::new(ctrl_x + 198.0, *y, 28.0, 30.0),
                "×",
                hovered,
                SettingAction::Usage(Action::RemoveOffPeak(id, p_idx)),
                hits,
            );
            *y += 36.0;
        }
        if entry.off_peak.len() < MAXIMUM_OFF_PEAK_PERIODS {
            draw_outline_btn(
                cv,
                fonts,
                RectF::new(ctrl_x, *y, 108.0, 30.0),
                loc(cfg, "+ 添加时段", "+ Add period"),
                hovered,
                SettingAction::Usage(Action::AddOffPeak(id)),
                hits,
            );
            *y += 38.0;
        }

        // Off-peak color swatch
        draw_label(loc(cfg, "低峰颜色", "Off-peak color"), *y);
        let col_u32 = glint_core::parse_rgb_hex(&entry.off_peak_color)
            .unwrap_or_else(|| entry.resolved_theme_rgb());
        let sw_r = RectF::new(ctrl_x, *y + 2.0, 28.0, 28.0);
        cv.fill_circle(sw_r.x + 14.0, sw_r.y + 14.0, 10.0, cv.color(col_u32, 1.0));
        cv.stroke_circle(sw_r.x + 14.0, sw_r.y + 14.0, 10.5, 1.0, cv.color(COL_BORDER, 0.9));
        hits.push(HitZone {
            rect: sw_r,
            action: SettingAction::Basic(basics::Action::EditColor(
                basics::ColorTarget::UsageAppOffPeak(id),
            )),
            in_sidebar: false,
        });
        *y += 38.0;
    }

    *y += 6.0;
}

// ---------------------------------------------------------------------------
// Page 15: 模型价格 (Model prices) — 1:1 BrimDeck SettingsPricing.cs
// ---------------------------------------------------------------------------

const PRICE_ROWS_PER_PAGE: usize = 12;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_pricing_page(
    cv: &Canvas,
    fonts: &SettingsFonts,
    cfg: &GlintConfig,
    ui: &basics::UiState,
    cx: f32,
    cw: f32,
    hovered: Option<(f32, f32)>,
    y: &mut f32,
    hits: &mut Vec<HitZone>,
) {
    let en = is_en(cfg);
    // Description under page title
    cv.text_raw(
        &fonts.small,
        loc(
            cfg,
            "面板和模型明细中的费用按这里的单价估算。价格每天从 OpenRouter 更新，手动添加的价格优先。",
            "Costs in the panel and model details are estimated with these unit prices. Updated daily from OpenRouter; manual prices take precedence.",
        ),
        cx,
        *y,
        cw,
        34.0,
        cv.color(COL_INK2, 1.0),
    );
    *y += 38.0;

    // Toolbar: last updated status + "更新价格" button
    let status_text = if !ui.usage.price_status.is_empty() {
        ui.usage.price_status.clone()
    } else if let Some(err) = &ui.usage.pricing.last_error {
        err.clone()
    } else if let Some(ts) = ui.usage.pricing.updated_at_epoch {
        format!(
            "{} {}",
            loc(cfg, "上次更新", "Last updated"),
            format_epoch_short(ts)
        )
    } else {
        loc(cfg, "内置默认价格（尚未从 OpenRouter 更新）", "Built-in defaults (not updated yet)").to_string()
    };
    cv.text_raw(
        &fonts.small,
        &status_text,
        cx,
        *y,
        (cw - 120.0).max(120.0),
        32.0,
        cv.color(COL_INK3, 1.0),
    );
    draw_outline_btn(
        cv,
        fonts,
        RectF::new(cx + cw - 104.0, *y, 104.0, 32.0),
        loc(cfg, "更新价格", "Update prices"),
        hovered,
        SettingAction::Usage(Action::RefreshPrices),
        hits,
    );
    *y += 42.0;

    // Search bar
    cv.text_raw(
        &fonts.small,
        loc(cfg, "搜索模型", "Search models"),
        cx,
        *y,
        82.0,
        32.0,
        cv.color(COL_INK2, 1.0),
    );
    let search_w = (cw - 86.0 - if ui.usage.price_search.is_empty() { 0.0 } else { 58.0 }).max(140.0);
    let search_txt = if ui.usage.price_search.is_empty() {
        loc(cfg, "按模型 ID 搜索…", "Search by model ID…")
    } else {
        ui.usage.price_search.as_str()
    };
    draw_input_box(
        cv,
        fonts,
        RectF::new(cx + 86.0, *y, search_w, 32.0),
        search_txt,
        ui.usage.price_search.is_empty(),
        hovered,
        SettingAction::Usage(Action::EditPriceSearch),
        hits,
    );
    if !ui.usage.price_search.is_empty() {
        draw_outline_btn(
            cv,
            fonts,
            RectF::new(cx + cw - 52.0, *y, 52.0, 32.0),
            loc(cfg, "清除", "Clear"),
            hovered,
            SettingAction::Usage(Action::ClearPriceSearch),
            hits,
        );
    }
    *y += 42.0;

    // Optional inline Add/Edit Model Price card
    if let Some(editor) = &ui.usage.price_editor {
        render_price_editor_card(cv, fonts, cfg, editor, cx, cw, hovered, y, hits);
        *y += 14.0;
    }

    // Filter merged models
    let query = ui.usage.price_search.trim().to_ascii_lowercase();
    let all_models = ui.usage.pricing.merged_models();
    let filtered: Vec<&ModelPrice> = all_models
        .iter()
        .filter(|m| query.is_empty() || m.model.to_ascii_lowercase().contains(&query))
        .collect();
    let total_pages = filtered.len().div_ceil(PRICE_ROWS_PER_PAGE).max(1);
    let page = ui.usage.price_page.min(total_pages - 1);
    let start = page * PRICE_ROWS_PER_PAGE;
    let slice = &filtered[start..(start + PRICE_ROWS_PER_PAGE).min(filtered.len())];

    // Table card
    let row_h = 34.0;
    let header_h = 30.0;
    let table_h = header_h + (slice.len().max(1) as f32) * row_h + 6.0;
    cv.fill_rr(cx, *y, cw, table_h, 8.0, cv.color(COL_CARD, 1.0));
    cv.stroke_rr(cx + 0.5, *y + 0.5, cw - 1.0, table_h - 1.0, 7.5, 0.8, cv.color(COL_BORDER, 0.9));

    let edit_w = 54.0;
    let num_w = ((cw - edit_w - 24.0) * (1.0 / (if en { 6.4 } else { 6.8 }))).clamp(56.0, 88.0);
    let model_w = (cw - edit_w - num_w * 4.0 - 24.0).max(120.0);
    let x_m = cx + 12.0;
    let x_in = x_m + model_w;
    let x_out = x_in + num_w;
    let x_cr = x_out + num_w;
    let x_cw = x_cr + num_w;
    let x_ed = x_cw + num_w + 4.0;

    // Header row
    cv.text_raw(&fonts.small, loc(cfg, "模型", "Model"), x_m, *y, model_w, header_h, cv.color(COL_INK3, 1.0));
    for (lbl, x) in [
        (loc(cfg, "输入", "Input"), x_in),
        (loc(cfg, "输出", "Output"), x_out),
        (loc(cfg, "缓存读取", "Cache read"), x_cr),
        (loc(cfg, "缓存写入", "Cache write"), x_cw),
    ] {
        cv.text_raw(&fonts.plain_right, lbl, x, *y, num_w - 4.0, header_h, cv.color(COL_INK3, 1.0));
    }
    cv.line(cx + 1.0, *y + header_h, cx + cw - 1.0, *y + header_h, 0.7, cv.color(COL_BORDER, 0.8));

    if slice.is_empty() {
        cv.text_raw(
            &fonts.small,
            loc(cfg, "没有匹配的模型", "No matching models"),
            x_m,
            *y + header_h,
            cw - 24.0,
            row_h,
            cv.color(COL_INK3, 1.0),
        );
    } else {
        for (i, m) in slice.iter().enumerate() {
            let ry = *y + header_h + i as f32 * row_h;
            if i > 0 {
                cv.line(cx + 12.0, ry, cx + cw - 12.0, ry, 0.5, cv.color(COL_BORDER, 0.55));
            }
            let model_disp = if m.manual {
                format!("★ {}", m.model)
            } else {
                m.model.clone()
            };
            cv.text_raw(
                &fonts.small,
                &model_disp,
                x_m,
                ry,
                model_w - 6.0,
                row_h,
                cv.color(if m.manual { COL_ACCENT_LT } else { COL_INK1 }, 1.0),
            );
            for (val, x) in [
                (fmt_per_m(Some(m.prices.input)), x_in),
                (fmt_per_m(Some(m.prices.output)), x_out),
                (fmt_per_m(m.prices.cache_read), x_cr),
                (fmt_per_m(m.prices.cache_write), x_cw),
            ] {
                cv.text_raw(&fonts.plain_right, &val, x, ry, num_w - 4.0, row_h, cv.color(COL_INK2, 1.0));
            }
            draw_outline_btn(
                cv,
                fonts,
                RectF::new(x_ed, ry + 4.0, edit_w - 8.0, row_h - 8.0),
                loc(cfg, "编辑", "Edit"),
                hovered,
                SettingAction::Usage(Action::BeginEditPrice(start + i)),
                hits,
            );
        }
    }
    *y += table_h + 12.0;

    // Footer: "+ 添加模型" | pager | unit note + model count
    draw_outline_btn(
        cv,
        fonts,
        RectF::new(cx, *y, 112.0, 32.0),
        loc(cfg, "+  添加模型", "+  Add model"),
        hovered,
        SettingAction::Usage(Action::BeginAddPrice),
        hits,
    );

    if total_pages > 1 {
        let px = cx + 124.0;
        draw_outline_btn(
            cv,
            fonts,
            RectF::new(px, *y + 2.0, 28.0, 28.0),
            "‹",
            hovered,
            SettingAction::Usage(Action::PricePrevPage),
            hits,
        );
        cv.text_raw(
            &fonts.small_center,
            &format!("{} / {}", page + 1, total_pages),
            px + 30.0,
            *y,
            56.0,
            32.0,
            cv.color(COL_INK2, 1.0),
        );
        draw_outline_btn(
            cv,
            fonts,
            RectF::new(px + 88.0, *y + 2.0, 28.0, 28.0),
            "›",
            hovered,
            SettingAction::Usage(Action::PriceNextPage),
            hits,
        );
    }

    let count_str = if query.is_empty() {
        if en {
            format!("USD / 1M tokens  ·  {} models", filtered.len())
        } else {
            format!("单价单位：美元 / 百万 Token  ·  {} 个模型", filtered.len())
        }
    } else if en {
        format!("USD / 1M tokens  ·  {} / {} models", filtered.len(), all_models.len())
    } else {
        format!("单价单位：美元 / 百万 Token  ·  {} / {} 个模型", filtered.len(), all_models.len())
    };
    cv.text_raw(
        &fonts.plain_right,
        &count_str,
        cx + 240.0,
        *y,
        (cw - 240.0).max(100.0),
        32.0,
        cv.color(COL_INK3, 1.0),
    );
    *y += 42.0;
}

#[allow(clippy::too_many_arguments)]
fn render_price_editor_card(
    cv: &Canvas,
    fonts: &SettingsFonts,
    cfg: &GlintConfig,
    editor: &PriceEditorState,
    cx: f32,
    cw: f32,
    hovered: Option<(f32, f32)>,
    y: &mut f32,
    hits: &mut Vec<HitZone>,
) {
    let card_h = if editor.error.is_empty() { 244.0 } else { 268.0 };
    cv.fill_rr(cx, *y, cw, card_h, 8.0, cv.color(COL_CARD, 1.0));
    cv.stroke_rr(cx + 0.5, *y + 0.5, cw - 1.0, card_h - 1.0, 7.5, 1.0, cv.color(COL_ACCENT, 0.75));
    let mut ey = *y + 12.0;
    let ix = cx + 14.0;
    let iw = cw - 28.0;
    let title = if editor.adding {
        loc(cfg, "添加模型单价（美元 / 百万 Token）", "Add model price (USD / 1M tokens)")
    } else {
        loc(cfg, "编辑模型单价（美元 / 百万 Token）", "Edit model price (USD / 1M tokens)")
    };
    cv.text_raw(&fonts.body, title, ix, ey, iw, 22.0, cv.color(COL_INK1, 1.0));
    ey += 28.0;

    // Model ID field
    cv.text_raw(&fonts.small, loc(cfg, "模型 ID", "Model ID"), ix, ey, 74.0, 30.0, cv.color(COL_INK2, 1.0));
    let id_r = RectF::new(ix + 78.0, ey, iw - 78.0, 30.0);
    if editor.adding {
        draw_input_box(
            cv,
            fonts,
            id_r,
            if editor.model_id.is_empty() { "e.g. anthropic/claude-sonnet-4-6" } else { &editor.model_id },
            editor.model_id.is_empty(),
            hovered,
            SettingAction::Usage(Action::EditPriceField(PriceField::ModelId)),
            hits,
        );
    } else {
        cv.fill_rr(id_r.x, id_r.y, id_r.w, id_r.h, 5.0, cv.color(COL_INPUT, 0.55));
        cv.text_raw(&fonts.small, &editor.model_id, id_r.x + 8.0, id_r.y, id_r.w - 16.0, id_r.h, cv.color(COL_INK2, 1.0));
    }
    ey += 38.0;

    // 2-column grid for 5 price fields
    let half = (iw - 14.0) * 0.5;
    let fields: [(&str, &str, &str, PriceField); 5] = [
        (loc(cfg, "输入", "Input"), &editor.input, "0.0", PriceField::Input),
        (loc(cfg, "输出", "Output"), &editor.output, "0.0", PriceField::Output),
        (loc(cfg, "缓存读取", "Cache read"), &editor.cache_read, loc(cfg, "留空按 0", "Empty = 0"), PriceField::CacheRead),
        (loc(cfg, "缓存写入", "Cache write"), &editor.cache_write, loc(cfg, "留空按输入", "Empty = input"), PriceField::CacheWrite),
        (loc(cfg, "缓存写入 1h", "Cache write 1h"), &editor.cache_write_hour, loc(cfg, "留空按缓存写入", "Empty = write"), PriceField::CacheWriteHour),
    ];
    for (idx, (lbl, val, ph, fld)) in fields.iter().enumerate() {
        let col = idx % 2;
        let row = idx / 2;
        let fx = ix + col as f32 * (half + 14.0);
        let fy = ey + row as f32 * 38.0;
        cv.text_raw(&fonts.small, lbl, fx, fy, 86.0, 30.0, cv.color(COL_INK2, 1.0));
        draw_input_box(
            cv,
            fonts,
            RectF::new(fx + 88.0, fy, (half - 88.0).max(70.0), 30.0),
            if val.is_empty() { ph } else { val },
            val.is_empty(),
            hovered,
            SettingAction::Usage(Action::EditPriceField(*fld)),
            hits,
        );
    }
    ey += 3.0 * 38.0 + 4.0;

    if !editor.error.is_empty() {
        cv.text_raw(&fonts.small, &editor.error, ix, ey, iw, 20.0, cv.color(0xE78284, 1.0));
        ey += 22.0;
    }

    // Buttons: Save | Delete manual | Cancel
    let save_r = RectF::new(ix + iw - 78.0, ey, 78.0, 30.0);
    cv.fill_rr(save_r.x, save_r.y, save_r.w, save_r.h, 6.0, cv.color(COL_ACCENT, 1.0));
    cv.text_raw(&fonts.small_center, loc(cfg, "保存", "Save"), save_r.x, save_r.y, save_r.w, save_r.h, cv.color(0xFFFFFF, 1.0));
    hits.push(HitZone { rect: save_r, action: SettingAction::Usage(Action::SavePriceEditor), in_sidebar: false });

    draw_outline_btn(
        cv,
        fonts,
        RectF::new(ix + iw - 160.0, ey, 74.0, 30.0),
        loc(cfg, "取消", "Cancel"),
        hovered,
        SettingAction::Usage(Action::CancelPriceEditor),
        hits,
    );
    if editor.is_manual && !editor.adding {
        draw_outline_btn(
            cv,
            fonts,
            RectF::new(ix, ey, 118.0, 30.0),
            loc(cfg, "恢复目录单价", "Remove manual"),
            hovered,
            SettingAction::Usage(Action::DeleteManualPrice),
            hits,
        );
    }
    *y += card_h;
}

// ---------------------------------------------------------------------------
// Actions & Text Edit Handlers
// ---------------------------------------------------------------------------

pub(super) fn apply(st: &mut SettingsState, act: Action) -> bool {
    st.basic_ui.usage.ensure_pricing_loaded();
    let en = is_en(&st.config);
    match act {
        Action::ToggleQuotaAlerts => {
            st.config.usage_settings.quota_alerts = !st.config.usage_settings.quota_alerts;
            true
        }
        Action::ToggleIncludeWsl => {
            st.config.usage_settings.include_wsl = !st.config.usage_settings.include_wsl;
            true
        }
        Action::SetRingStyle(style) => {
            if st.config.usage_settings.ring_style == style {
                return false;
            }
            st.config.usage_settings.ring_style = style;
            true
        }
        Action::SetRefreshSeconds(secs) => {
            let clamped = secs.clamp(MINIMUM_USAGE_REFRESH_SEC, MAXIMUM_USAGE_REFRESH_SEC);
            if st.config.usage_settings.refresh_seconds == clamped {
                return false;
            }
            st.config.usage_settings.refresh_seconds = clamped;
            true
        }
        Action::ToggleExpandApp(id) => {
            st.basic_ui.usage.expanded_app = if st.basic_ui.usage.expanded_app == Some(id) {
                None
            } else {
                Some(id)
            };
            st.basic_ui.usage.revealed_key_app = None;
            false
        }
        Action::ToggleAppEnabled(id) => {
            let full = st.config.usage_settings.shown_apps_full();
            let Some(entry) = st.config.usage_settings.entry_mut(id) else {
                return false;
            };
            if !entry.enabled && full {
                st.basic_ui.status = format!("最多同时显示 {MAXIMUM_SHOWN_APPS} 个应用");
                return false;
            }
            entry.enabled = !entry.enabled;
            true
        }
        Action::RemoveApp(id) => {
            let name = st
                .config
                .usage_settings
                .entry(id)
                .map(|e| e.name(en))
                .unwrap_or_default();
            let prompt = format!("将从看板移除“{name}”，连同它的颜色和来源设置。");
            if !confirm_settings(st.hwnd, &st.config.language, &prompt, "移除应用") {
                return false;
            }
            st.config.usage_settings.apps.retain(|a| a.instance_id != id);
            crate::usage::secrets::delete_secret(id);
            if st.basic_ui.usage.expanded_app == Some(id) {
                st.basic_ui.usage.expanded_app = None;
            }
            st.basic_ui.usage.test_results.remove(&id);
            true
        }
        Action::AddApp => {
            let _id = st.config.usage_settings.add_default_app();
            true
        }
        Action::ChooseQuotaSource(id, src) => {
            let Some(entry) = st.config.usage_settings.entry_mut(id) else {
                return false;
            };
            if entry.quota_source != src {
                entry.quota_source = src;
                entry.site.clear();
                entry.script.clear();
                entry.secret_revision = 0;
                crate::usage::secrets::delete_secret(id);
                st.basic_ui.usage.test_results.remove(&id);
                if !src.is_built_in() {
                    st.basic_ui.usage.expanded_app = Some(id);
                }
                return true;
            }
            false
        }
        Action::ChooseUsageSource(id, src) => {
            let Some(entry) = st.config.usage_settings.entry_mut(id) else {
                return false;
            };
            if entry.usage_source == src {
                return false;
            }
            entry.usage_source = src;
            true
        }
        Action::EditDisplayName(id) => {
            let cur = st
                .config
                .usage_settings
                .entry(id)
                .map(|e| e.display_name.clone())
                .unwrap_or_default();
            basics::begin_edit(st, basics::EditTarget::Usage(UsageEditTarget::DisplayName(id)), cur);
            false
        }
        Action::ToggleQuotaOnline(id) => {
            if let Some(e) = st.config.usage_settings.entry_mut(id) {
                e.quota_online = !e.quota_online;
                return true;
            }
            false
        }
        Action::EditSite(id) => {
            let cur = st
                .config
                .usage_settings
                .entry(id)
                .map(|e| e.site.clone())
                .unwrap_or_default();
            basics::begin_edit(st, basics::EditTarget::Usage(UsageEditTarget::Site(id)), cur);
            false
        }
        Action::ToggleAllowHttp(id) => {
            if let Some(e) = st.config.usage_settings.entry_mut(id) {
                e.allow_http = !e.allow_http;
                st.basic_ui.usage.test_results.remove(&id);
                return true;
            }
            false
        }
        Action::EditApiKey(id) => {
            let cur = if st.basic_ui.usage.revealed_key_app == Some(id) {
                crate::usage::secrets::read_secret(id).unwrap_or_default()
            } else {
                String::new()
            };
            basics::begin_edit(st, basics::EditTarget::Usage(UsageEditTarget::ApiKey(id)), cur);
            false
        }
        Action::ToggleRevealKey(id) => {
            st.basic_ui.usage.revealed_key_app = if st.basic_ui.usage.revealed_key_app == Some(id) {
                None
            } else {
                Some(id)
            };
            false
        }
        Action::TestConnection(id) => {
            if let Some(entry) = st.config.usage_settings.entry(id).cloned() {
                let Ok(mut jobs) = st.basic_ui.usage.jobs.lock() else { return false; };
                if jobs.connections.contains_key(&id) { return false; }
                let (tx, rx) = mpsc::channel();
                let input = entry.clone();
                let task = std::thread::Builder::new().name("Glint settings connection test".into()).spawn(move || {
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::usage::test_provider_connection(&input, en)));
                    let value = match result {
                        Ok(res) => (format!("{} · {:.1} 秒", res.snapshot.status_label, res.seconds),
                            if res.logs.is_empty() { res.snapshot.status } else { res.logs.join("  |  ") }),
                        Err(_) => ("读取失败".into(), "读取任务意外结束，请重试".into()),
                    };
                    let _ = tx.send(value);
                });
                if task.is_ok() {
                    jobs.connections.insert(id, ConnectionJob { entry, result: rx });
                    st.basic_ui.usage.test_results.insert(id, (if en { "Testing…" } else { "正在测试…" }.into(), String::new()));
                    unsafe { windows::Win32::UI::WindowsAndMessaging::SetTimer(st.hwnd, TASK_TIMER, 100, None); }
                } else { st.basic_ui.usage.test_results.insert(id, ("读取失败".into(), "无法启动读取任务".into())); }
            }
            false
        }
        Action::EditBalanceTarget(id) => {
            let cur = st
                .config
                .usage_settings
                .entry(id)
                .and_then(|e| e.balance_target)
                .map(|v| format!("{v:.2}").trim_end_matches('0').trim_end_matches('.').to_string())
                .unwrap_or_default();
            basics::begin_edit(st, basics::EditTarget::Usage(UsageEditTarget::BalanceTarget(id)), cur);
            false
        }
        Action::SetCollapsedAppearance(id, mode) => {
            if let Some(e) = st.config.usage_settings.entry_mut(id) {
                if e.quota_appearance == mode {
                    return false;
                }
                e.quota_appearance = mode;
                return true;
            }
            false
        }
        Action::SetRingRemaining(id, rem) => {
            if let Some(e) = st.config.usage_settings.entry_mut(id) {
                e.ring_remaining = Some(rem);
                return true;
            }
            false
        }
        Action::ToggleRingLetters(id) => {
            let global = st.config.usage_settings.ring_letters;
            if let Some(e) = st.config.usage_settings.entry_mut(id) {
                let cur = e.ring_letters.unwrap_or(global);
                e.ring_letters = Some(!cur);
                return true;
            }
            false
        }
        Action::SetSingleRingQuota(id, idx) => {
            let choices = app_ring_choices(&st.config, &st.basic_ui, id);
            let chosen = if idx == 0 {
                String::new()
            } else {
                choices
                    .get(idx - 1)
                    .map(|m| m.id.clone())
                    .unwrap_or_default()
            };
            if let Some(e) = st.config.usage_settings.entry_mut(id) {
                e.single_ring_quota = chosen;
                return true;
            }
            false
        }
        Action::SetNestedRingQuota(id, slot, idx) => {
            let snap = st
                .config
                .usage_settings
                .entry(id)
                .map(|e| resolve_quota_snapshot(e, &st.basic_ui.usage.snapshots))
                .unwrap_or_default();
            let choices = ordered_ring_choices(&snap);
            let new_val = if idx == 0 {
                String::new()
            } else {
                choices
                    .get(idx - 1)
                    .map(|m| m.id.clone())
                    .unwrap_or_default()
            };
            let Some(e) = st.config.usage_settings.entry_mut(id) else {
                return false;
            };
            let mut slots = if e.ring_quotas.is_empty() {
                automatic_ring_ids(&snap)
            } else {
                e.ring_quotas.clone()
            };
            while slots.len() < 3 {
                slots.push(String::new());
            }
            let s = (slot as usize).min(2);
            if !new_val.is_empty() {
                if let Some(other) = slots.iter().position(|x| x == &new_val) {
                    if other != s {
                        slots[other] = slots[s].clone();
                    }
                }
            }
            slots[s] = new_val;
            e.ring_quotas = normalize_ring_slots(&slots);
            true
        }
        Action::ResetNestedRings(id) => {
            if let Some(e) = st.config.usage_settings.entry_mut(id) {
                if e.ring_quotas.is_empty() {
                    return false;
                }
                e.ring_quotas.clear();
                return true;
            }
            false
        }
        Action::AddOffPeak(id) => {
            if let Some(e) = st.config.usage_settings.entry_mut(id) {
                if e.off_peak.len() < MAXIMUM_OFF_PEAK_PERIODS {
                    e.off_peak.push(OffPeakPeriod::default());
                    return true;
                }
            }
            false
        }
        Action::RemoveOffPeak(id, idx) => {
            if let Some(e) = st.config.usage_settings.entry_mut(id) {
                if idx < e.off_peak.len() {
                    e.off_peak.remove(idx);
                    return true;
                }
            }
            false
        }
        Action::EditOffPeakStart(id, idx) => {
            let cur = st
                .config
                .usage_settings
                .entry(id)
                .and_then(|e| e.off_peak.get(idx))
                .map(|p| OffPeakPeriod::format_minutes(p.start))
                .unwrap_or_default();
            basics::begin_edit(st, basics::EditTarget::Usage(UsageEditTarget::OffPeakStart(id, idx)), cur);
            false
        }
        Action::EditOffPeakEnd(id, idx) => {
            let cur = st
                .config
                .usage_settings
                .entry(id)
                .and_then(|e| e.off_peak.get(idx))
                .map(|p| OffPeakPeriod::format_minutes(p.end))
                .unwrap_or_default();
            basics::begin_edit(st, basics::EditTarget::Usage(UsageEditTarget::OffPeakEnd(id, idx)), cur);
            false
        }
        // Page 15: Model prices
        Action::RefreshPrices => {
            let Ok(mut jobs) = st.basic_ui.usage.jobs.lock() else { return false; };
            if jobs.prices.is_some() { return false; }
            let mut pricing = st.basic_ui.usage.pricing.clone();
            let (tx, rx) = mpsc::channel();
            let task = std::thread::Builder::new().name("Glint settings model prices".into()).spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    crate::usage::pricing::refresh_openrouter_prices(&mut pricing).map(|n| (pricing, n))
                })).unwrap_or_else(|_| Err("价格读取任务意外结束，请重试".into()));
                let _ = tx.send(result);
            });
            if task.is_ok() {
                jobs.prices = Some(rx);
                st.basic_ui.usage.price_status = if en { "Updating prices…" } else { "正在更新价格…" }.into();
                unsafe { windows::Win32::UI::WindowsAndMessaging::SetTimer(st.hwnd, TASK_TIMER, 100, None); }
            } else { st.basic_ui.usage.price_status = "无法启动价格读取任务".into(); }
            false
        }
        Action::EditPriceSearch => {
            let cur = st.basic_ui.usage.price_search.clone();
            basics::begin_edit(st, basics::EditTarget::Usage(UsageEditTarget::PriceSearch), cur);
            false
        }
        Action::ClearPriceSearch => {
            st.basic_ui.usage.price_search.clear();
            st.basic_ui.usage.price_page = 0;
            false
        }
        Action::PricePrevPage => {
            st.basic_ui.usage.price_page = st.basic_ui.usage.price_page.saturating_sub(1);
            false
        }
        Action::PriceNextPage => {
            st.basic_ui.usage.price_page = st.basic_ui.usage.price_page.saturating_add(1);
            false
        }
        Action::BeginAddPrice => {
            st.basic_ui.usage.price_editor = Some(PriceEditorState {
                adding: true,
                ..Default::default()
            });
            false
        }
        Action::BeginEditPrice(filtered_idx) => {
            let query = st.basic_ui.usage.price_search.trim().to_ascii_lowercase();
            let all = st.basic_ui.usage.pricing.merged_models();
            let filtered: Vec<&ModelPrice> = all
                .iter()
                .filter(|m| query.is_empty() || m.model.to_ascii_lowercase().contains(&query))
                .collect();
            if let Some(m) = filtered.get(filtered_idx) {
                st.basic_ui.usage.price_editor = Some(PriceEditorState {
                    adding: false,
                    model_id: m.model.clone(),
                    input: fmt_raw_per_m(Some(m.prices.input)),
                    output: fmt_raw_per_m(Some(m.prices.output)),
                    cache_read: fmt_raw_per_m(m.prices.cache_read),
                    cache_write: fmt_raw_per_m(m.prices.cache_write),
                    cache_write_hour: fmt_raw_per_m(m.prices.cache_write_hour),
                    is_manual: m.manual,
                    error: String::new(),
                });
            }
            false
        }
        Action::EditPriceField(fld) => {
            let cur = st
                .basic_ui
                .usage
                .price_editor
                .as_ref()
                .map(|e| match fld {
                    PriceField::ModelId => e.model_id.clone(),
                    PriceField::Input => e.input.clone(),
                    PriceField::Output => e.output.clone(),
                    PriceField::CacheRead => e.cache_read.clone(),
                    PriceField::CacheWrite => e.cache_write.clone(),
                    PriceField::CacheWriteHour => e.cache_write_hour.clone(),
                })
                .unwrap_or_default();
            basics::begin_edit(st, basics::EditTarget::Usage(UsageEditTarget::PriceField(fld)), cur);
            false
        }
        Action::SavePriceEditor => {
            let Some(mut ed) = st.basic_ui.usage.price_editor.clone() else {
                return false;
            };
            let parse_req = |s: &str, name: &str| -> Result<f64, String> {
                let v = s.trim().parse::<f64>().map_err(|_| format!("{name}单价必须为零或正数"))?;
                if !v.is_finite() || v < 0.0 || v > 1_000_000_000.0 {
                    return Err(format!("{name}单价必须为零或正数"));
                }
                Ok(v)
            };
            let parse_opt = |s: &str, name: &str| -> Result<Option<f64>, String> {
                if s.trim().is_empty() {
                    return Ok(None);
                }
                parse_req(s, name).map(Some)
            };
            let res = (|| -> Result<TokenPrices, String> {
                let inp = parse_req(&ed.input, "输入")?;
                let out = parse_req(&ed.output, "输出")?;
                let cr = parse_opt(&ed.cache_read, "缓存读取")?;
                let cw = parse_opt(&ed.cache_write, "缓存写入")?;
                let cwh = parse_opt(&ed.cache_write_hour, "缓存写入 1h")?;
                Ok(TokenPrices::per_million(inp, out, cr, cw, cwh))
            })();
            match res.and_then(|tp| st.basic_ui.usage.pricing.set_manual(&ed.model_id, tp)) {
                Ok(()) => {
                    let _ = crate::usage::pricing::save_manual_prices(&st.basic_ui.usage.pricing);
                    st.basic_ui.usage.price_editor = None;
                    return true;
                }
                Err(err) => {
                    ed.error = err;
                    st.basic_ui.usage.price_editor = Some(ed);
                    return false;
                }
            }
        }
        Action::DeleteManualPrice => {
            if let Some(ed) = st.basic_ui.usage.price_editor.take() {
                st.basic_ui.usage.pricing.remove_manual(&ed.model_id);
                let _ = crate::usage::pricing::save_manual_prices(&st.basic_ui.usage.pricing);
                return true;
            }
            false
        }
        Action::CancelPriceEditor => {
            st.basic_ui.usage.price_editor = None;
            false
        }
    }
}

pub(super) fn commit_edit(st: &mut SettingsState, target: UsageEditTarget, text: &str) -> bool {
    let trimmed = text.trim();
    match target {
        UsageEditTarget::DisplayName(id) => {
            if let Some(e) = st.config.usage_settings.entry_mut(id) {
                e.display_name = trimmed.chars().take(64).collect();
                return true;
            }
            false
        }
        UsageEditTarget::Site(id) => {
            if let Some(e) = st.config.usage_settings.entry_mut(id) {
                let strip = e.quota_source != UsageProviderId::Custom;
                e.site = glint_core::normalize_site(trimmed, strip);
                st.basic_ui.usage.test_results.remove(&id);
                return true;
            }
            false
        }
        UsageEditTarget::ApiKey(id) => {
            if let Err(err) = crate::usage::secrets::write_secret(id, trimmed) {
                st.basic_ui.status = format!("密钥保存失败：{err}");
                return false;
            }
            if let Some(e) = st.config.usage_settings.entry_mut(id) {
                e.secret_revision = if trimmed.is_empty() {
                    0
                } else {
                    e.secret_revision.wrapping_add(1).max(1)
                };
                st.basic_ui.usage.test_results.remove(&id);
                return true;
            }
            false
        }
        UsageEditTarget::BalanceTarget(id) => {
            let clean = trimmed
                .trim_start_matches(['¥', '￥', '$'])
                .replace([',', '，'], "")
                .replace('．', ".");
            let val = if clean.trim().is_empty() {
                None
            } else {
                match clean.trim().parse::<f64>() {
                    Ok(v) if v.is_finite() && v > 0.0 && v <= glint_core::MAXIMUM_BALANCE_TARGET => {
                        Some((v * 100.0).round() / 100.0)
                    }
                    _ => {
                        st.basic_ui.status = "目标余额必须是大于 0 的金额，例如 100。".into();
                        return false;
                    }
                }
            };
            if let Some(e) = st.config.usage_settings.entry_mut(id) {
                e.balance_target = val;
                return true;
            }
            false
        }
        UsageEditTarget::OffPeakStart(id, idx) => {
            let Some(m) = OffPeakPeriod::try_parse(trimmed) else {
                st.basic_ui.status = "请输入有效时间，例如 00:00 或 8:30".into();
                return false;
            };
            if let Some(p) = st.config.usage_settings.entry_mut(id).and_then(|e| e.off_peak.get_mut(idx)) {
                p.start = m;
                return true;
            }
            false
        }
        UsageEditTarget::OffPeakEnd(id, idx) => {
            let Some(m) = OffPeakPeriod::try_parse(trimmed) else {
                st.basic_ui.status = "请输入有效时间，例如 08:00 或 23:30".into();
                return false;
            };
            if let Some(p) = st.config.usage_settings.entry_mut(id).and_then(|e| e.off_peak.get_mut(idx)) {
                p.end = m;
                return true;
            }
            false
        }
        UsageEditTarget::PriceSearch => {
            st.basic_ui.usage.price_search = trimmed.to_string();
            st.basic_ui.usage.price_page = 0;
            false
        }
        UsageEditTarget::PriceField(fld) => {
            if let Some(ed) = st.basic_ui.usage.price_editor.as_mut() {
                match fld {
                    PriceField::ModelId => ed.model_id = trimmed.to_string(),
                    PriceField::Input => ed.input = trimmed.to_string(),
                    PriceField::Output => ed.output = trimmed.to_string(),
                    PriceField::CacheRead => ed.cache_read = trimmed.to_string(),
                    PriceField::CacheWrite => ed.cache_write = trimmed.to_string(),
                    PriceField::CacheWriteHour => ed.cache_write_hour = trimmed.to_string(),
                }
                ed.error.clear();
            }
            false
        }
    }
}

pub(super) fn edit_action(target: UsageEditTarget) -> SettingAction {
    SettingAction::Usage(match target {
        UsageEditTarget::DisplayName(id) => Action::EditDisplayName(id),
        UsageEditTarget::Site(id) => Action::EditSite(id),
        UsageEditTarget::ApiKey(id) => Action::EditApiKey(id),
        UsageEditTarget::BalanceTarget(id) => Action::EditBalanceTarget(id),
        UsageEditTarget::OffPeakStart(id, idx) => Action::EditOffPeakStart(id, idx),
        UsageEditTarget::OffPeakEnd(id, idx) => Action::EditOffPeakEnd(id, idx),
        UsageEditTarget::PriceSearch => Action::EditPriceSearch,
        UsageEditTarget::PriceField(f) => Action::EditPriceField(f),
    })
}

// ---------------------------------------------------------------------------
// Small D2D drawing helpers matching SettingsWindow aesthetics
// ---------------------------------------------------------------------------

fn draw_dropdown_box(
    cv: &Canvas,
    fonts: &SettingsFonts,
    r: RectF,
    label: &str,
    hovered: Option<(f32, f32)>,
    action: SettingAction,
    hits: &mut Vec<HitZone>,
) {
    let hov = hovered.is_some_and(|(px, py)| r.contains(px, py));
    cv.fill_rr(r.x, r.y, r.w, r.h, 6.0, cv.color(if hov { COL_HOVER } else { COL_INPUT }, 1.0));
    cv.stroke_rr(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, 5.5, 0.85, cv.color(COL_BORDER, 1.0));
    cv.text_raw(&fonts.small, label, r.x + 8.0, r.y, (r.w - 24.0).max(16.0), r.h, cv.color(COL_INK1, 1.0));
    cv.text_raw(&fonts.small_center, "▾", r.x + r.w - 18.0, r.y, 14.0, r.h, cv.color(COL_INK2, 1.0));
    hits.push(HitZone { rect: r, action, in_sidebar: false });
}

fn draw_input_box(
    cv: &Canvas,
    fonts: &SettingsFonts,
    r: RectF,
    text: &str,
    muted: bool,
    hovered: Option<(f32, f32)>,
    action: SettingAction,
    hits: &mut Vec<HitZone>,
) {
    let hov = hovered.is_some_and(|(px, py)| r.contains(px, py));
    cv.fill_rr(r.x, r.y, r.w, r.h, 6.0, cv.color(COL_INPUT, 1.0));
    cv.stroke_rr(
        r.x + 0.5,
        r.y + 0.5,
        r.w - 1.0,
        r.h - 1.0,
        5.5,
        0.9,
        cv.color(if hov { COL_ACCENT } else { COL_BORDER }, 1.0),
    );
    cv.text_raw(
        &fonts.small,
        text,
        r.x + 8.0,
        r.y,
        (r.w - 16.0).max(12.0),
        r.h,
        cv.color(if muted { COL_INK3 } else { COL_INK1 }, 1.0),
    );
    hits.push(HitZone { rect: r, action, in_sidebar: false });
}

fn draw_outline_btn(
    cv: &Canvas,
    fonts: &SettingsFonts,
    r: RectF,
    label: &str,
    hovered: Option<(f32, f32)>,
    action: SettingAction,
    hits: &mut Vec<HitZone>,
) {
    let hov = hovered.is_some_and(|(px, py)| r.contains(px, py));
    cv.fill_rr(r.x, r.y, r.w, r.h, 6.0, cv.color(if hov { COL_HOVER } else { COL_INPUT }, 1.0));
    cv.stroke_rr(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, 5.5, 0.85, cv.color(COL_BORDER, 1.0));
    cv.text_raw(&fonts.small_center, label, r.x + 2.0, r.y, r.w - 4.0, r.h, cv.color(COL_INK1, 1.0));
    hits.push(HitZone { rect: r, action, in_sidebar: false });
}

fn draw_small_toggle(
    cv: &Canvas,
    x: f32,
    y: f32,
    on: bool,
    action: SettingAction,
    hits: &mut Vec<HitZone>,
) {
    let r = RectF::new(x, y, 38.0, 20.0);
    cv.fill_rr(r.x, r.y, r.w, r.h, 10.0, cv.color(if on { COL_ACCENT } else { COL_SWITCH_OFF }, 1.0));
    let kx = if on { r.x + 28.0 } else { r.x + 10.0 };
    cv.fill_circle(kx, r.y + 10.0, 7.0, cv.color(0xFFFFFF, 1.0));
    hits.push(HitZone { rect: r, action, in_sidebar: false });
}

fn fmt_per_m(per_token: Option<f64>) -> String {
    let Some(v) = per_token else {
        return "—".to_string();
    };
    let m = v * 1_000_000.0;
    let s = format!("{m:.4}");
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() { "0".into() } else { trimmed.into() }
}

fn fmt_raw_per_m(per_token: Option<f64>) -> String {
    per_token.map(|v| fmt_per_m(Some(v))).unwrap_or_default()
}

fn format_epoch_short(epoch: i64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    glint_core::format_last_seen(epoch, now, false)
}

#[cfg(test)] mod background_tests {
    use super::*;
    #[test] fn connection_results_do_not_wait_or_overwrite_changed_accounts() {
        let mut cfg=GlintConfig::default();let entry=cfg.usage_settings.apps[0].clone();let id=entry.instance_id;
        let mut ui=UsageSettingsUi::default();let (tx,rx)=mpsc::channel();
        ui.jobs.lock().unwrap().connections.insert(id,ConnectionJob{entry:entry.clone(),result:rx});
        assert!(!poll_tasks(&mut ui,&cfg));assert!(tasks_pending(&ui));
        tx.send(("ok".into(),"done".into())).unwrap();assert!(poll_tasks(&mut ui,&cfg));assert_eq!(ui.test_results[&id].0,"ok");
        let (_tx,rx)=mpsc::channel();ui.jobs.lock().unwrap().connections.insert(id,ConnectionJob{entry,result:rx});
        cfg.usage_settings.entry_mut(id).unwrap().secret_revision+=1;
        assert!(poll_tasks(&mut ui,&cfg));assert!(!ui.test_results.contains_key(&id));assert!(!tasks_pending(&ui));
    }
    #[test] fn price_result_preserves_manual_edits_and_disconnected_worker_finishes() {
        let cfg=GlintConfig::default();let mut ui=UsageSettingsUi::default();
        let mut table=PricingTable::with_builtin_defaults();let manual=table.remote.values().next().unwrap().clone();
        ui.pricing.manual.insert("edited-during-request".into(),manual);
        let (tx,rx)=mpsc::channel();ui.jobs.lock().unwrap().prices=Some(rx);let n=table.model_count();table.updated_at_epoch=Some(1234);
        tx.send(Ok((table,n))).unwrap();assert!(poll_tasks(&mut ui,&cfg));assert_eq!(ui.pricing.manual.len(),1);assert_eq!(ui.pricing.updated_at_epoch,Some(1234));
        let (tx,rx)=mpsc::channel();ui.jobs.lock().unwrap().prices=Some(rx);drop(tx);
        assert!(poll_tasks(&mut ui,&cfg));assert!(!tasks_pending(&ui));assert!(ui.price_status.contains("重试"));
    }
}
