//! BrimDeck AgentWorkbenchView/AgentTaskRow port. Geometry is shared by painting and input.
use crate::state::{AgentFilter, RectDip, UiAction, UiViewState};
use glint_core::agent_tasks::{self, AgentTask, AgentTaskLayout};
use glint_core::{
    AgentPhase as Phase, AgentProvider as Provider, AgentSnapshot, Color4, GlintConfig,
    ThemePalette,
};
use glint_render::{IconKind, TextAlign, TextStyle, UiPainter};
#[derive(Clone)]
pub struct AgentCell {
    pub rect: RectDip,
    pub task: Option<usize>,
    pub hidden: usize,
    pub compact: bool,
}
pub struct AgentPagePlan {
    pub rows: Vec<AgentTask>,
    pub badge: RectDip,
    pub chips: Vec<(AgentFilter, RectDip, String)>,
    pub sources: Vec<(Provider, RectDip)>,
    pub read: RectDip,
    pub settings: RectDip,
    pub body: RectDip,
    pub cells: Vec<AgentCell>,
    pub recent_header: Option<RectDip>,
    pub recent_count: usize,
    pub unread: usize,
    pub prev: RectDip,
    pub next: RectDip,
    pub page: usize,
    pub pages: usize,
    pub page_size: usize,
    pub scroll_max: f32,
}
fn label_width(text: &str) -> f32 {
    text.chars()
        .map(|c| if c.is_ascii() { 6.0 } else { 11.5 })
        .sum::<f32>()
        + 16.0
}
impl AgentPagePlan {
    pub fn new(area: RectDip, snap: &AgentSnapshot, ui: &UiViewState, cfg: &GlintConfig) -> Self {
        let mut hidden = ui.agent_hidden_sources.clone();
        for p in Provider::ALL {
            if !cfg.watches_agent(p) {
                hidden.insert(p);
            }
        }
        if let Some(only) = ui.agent_provider_filter {
            for p in Provider::ALL {
                if p != only {
                    hidden.insert(p);
                }
            }
        }
        let rows = agent_tasks::project(snap, &hidden);
        let waiting = rows
            .iter()
            .filter(|r| r.session.phase.needs_attention())
            .count();
        let running = rows
            .iter()
            .filter(|r| r.session.phase.is_active() && !r.session.phase.needs_attention())
            .count();
        let ended = rows.iter().filter(|r| r.session.phase.is_ending()).count();
        let en = cfg.language == "en-US";
        let labels = [
            (
                AgentFilter::All,
                format!("{} {}", if en { "All" } else { "全部" }, rows.len()),
            ),
            (
                AgentFilter::Active,
                if waiting > 0 {
                    if en {
                        format!("● {waiting} waiting · {running} live")
                    } else {
                        format!("● {waiting} 等你 · {running} 进行中")
                    }
                } else {
                    format!("{} {running}", if en { "Running" } else { "进行中" })
                },
            ),
            (
                AgentFilter::Ended,
                format!("{ended} {}", if en { "Ended" } else { "已结束" }),
            ),
        ];
        let settings = RectDip::new(area.x + area.w - 26.0, area.y + 2.0, 26.0, 26.0);
        let read = RectDip::new(settings.x - 26.0, settings.y, 26.0, 26.0);
        let providers: Vec<_> = Provider::ALL
            .into_iter()
            .filter(|p| cfg.watches_agent(*p))
            .collect();
        let sources: Vec<_> = providers
            .iter()
            .enumerate()
            .map(|(i, p)| {
                (
                    *p,
                    RectDip::new(
                        read.x - (providers.len() - i) as f32 * 26.0,
                        read.y,
                        26.0,
                        26.0,
                    ),
                )
            })
            .collect();
        let tools_x = sources.first().map_or(read.x, |(_, r)| r.x);
        let badge = RectDip::new(area.x, area.y + 2.0, 52.0, 29.0);
        let filter_width: f32 = labels.iter().map(|(_, l)| label_width(l) + 3.0).sum();
        let wrap = area.x + 62.0 + filter_width > tools_x - 12.0;
        let mut x = if wrap { area.x } else { area.x + 62.0 };
        let y = area.y + if wrap { 36.0 } else { 3.5 };
        let mut chips = vec![];
        for (filter, label) in labels {
            let width = label_width(&label);
            chips.push((filter, RectDip::new(x, y, width, 26.0), label));
            x += width + 3.0;
        }
        let body_y = y + 26.0 + 8.0;
        let body = RectDip::new(area.x, body_y, area.w, (area.y + area.h - body_y).max(0.0));
        let active: Vec<_> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.session.phase.is_active() && ui.agent_filter != AgentFilter::Ended)
            .map(|(i, _)| i)
            .collect();
        let mut recent: Vec<_> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                !r.session.phase.is_active()
                    && ui.agent_filter != AgentFilter::Active
                    && (ui.agent_filter != AgentFilter::Ended || r.session.phase.is_ending())
            })
            .map(|(i, _)| i)
            .collect();
        recent.sort_by_key(|i| {
            std::cmp::Reverse(
                rows[*i]
                    .session
                    .ended_epoch_sec
                    .unwrap_or(rows[*i].session.updated_epoch_sec),
            )
        });
        let geom = AgentTaskLayout::resolve(
            area.w,
            body.h
                - if !active.is_empty() && !recent.is_empty() {
                    6.0
                } else {
                    0.0
                },
            active.len(),
            recent.len(),
        );
        let slots = if ui.agent_filter == AgentFilter::Active {
            active.len()
        } else {
            geom.active_slots
        };
        let overflow = active.len() > slots && slots > 0;
        let shown = active.len().min(if overflow { slots - 1 } else { slots });
        let count = shown + usize::from(overflow);
        let colw = (area.w - (geom.columns - 1) as f32 * 8.0) / geom.columns as f32;
        let card_height =
            count.div_ceil(geom.columns) as f32 * 68.0 - if count > 0 { 8.0 } else { 0.0 };
        let scroll_max = if ui.agent_filter == AgentFilter::Active {
            (card_height - body.h).max(0.0)
        } else {
            0.0
        };
        let scroll = ui.agent_scroll.clamp(0.0, scroll_max);
        let mut cells = vec![];
        for i in 0..count {
            let wide = count == 1;
            let r = RectDip::new(
                area.x + (i % geom.columns) as f32 * (colw + 8.0),
                body.y + (i / geom.columns) as f32 * 68.0 - scroll,
                if wide { area.w } else { colw },
                60.0,
            );
            cells.push(AgentCell {
                rect: r,
                task: (i < shown).then(|| active[i]),
                hidden: if i == shown { active.len() - shown } else { 0 },
                compact: false,
            });
        }
        let recent_count = recent.len();
        let unread = recent
            .iter()
            .filter(|i| !rows[**i].dimmed && rows[**i].session.phase.is_ending())
            .count();
        let pages = recent.len().div_ceil(geom.recent_page_size).max(1);
        let page = ui.agent_recent_page.min(pages - 1);
        let header = (!recent.is_empty()).then(|| {
            RectDip::new(
                area.x,
                body.y + card_height + if count > 0 { 6.0 } else { 0.0 },
                area.w,
                24.0,
            )
        });
        if let Some(head) = header {
            for (slot, i) in recent
                .iter()
                .skip(page * geom.recent_page_size)
                .take(geom.recent_page_size)
                .enumerate()
            {
                cells.push(AgentCell {
                    rect: RectDip::new(
                        area.x + (slot % geom.columns) as f32 * (colw + 8.0),
                        head.y + 24.0 + (slot / geom.columns) as f32 * 29.0,
                        colw,
                        29.0,
                    ),
                    task: Some(*i),
                    hidden: 0,
                    compact: true,
                });
            }
        }
        let head_y = header.map_or(body.y, |r| r.y);
        Self {
            rows,
            badge,
            chips,
            sources,
            read,
            settings,
            body,
            cells,
            recent_header: header,
            recent_count,
            unread,
            prev: RectDip::new(area.x + area.w - 90.0, head_y, 26.0, 24.0),
            next: RectDip::new(area.x + area.w - 26.0, head_y, 26.0, 24.0),
            page,
            pages,
            page_size: geom.recent_page_size,
            scroll_max,
        }
    }
}
fn size(dip: f32, bold: bool, align: TextAlign) -> TextStyle {
    TextStyle::Sized {
        dip,
        semibold: bold,
        align,
    }
}
fn text(
    p: &mut UiPainter<'_>,
    s: &str,
    r: RectDip,
    dip: f32,
    bold: bool,
    align: TextAlign,
    color: Color4,
) {
    p.draw_text_literal(s, r.x, r.y, r.w, r.h, size(dip, bold, align), color);
}
fn duration(s: Option<u64>) -> String {
    let Some(s) = s else {
        return "—".into();
    };
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}
fn age(sec: u64, en: bool) -> String {
    if sec < 60 {
        if en { "Just now" } else { "刚刚" }.into()
    } else if sec < 3600 {
        if en {
            format!("{}m ago", sec / 60)
        } else {
            format!("{} 分钟前", sec / 60)
        }
    } else if sec < 86400 {
        if en {
            format!("{}h ago", sec / 3600)
        } else {
            format!("{} 小时前", sec / 3600)
        }
    } else {
        if en {
            format!("{}d ago", sec / 86400)
        } else {
            format!("{} 天前", sec / 86400)
        }
    }
}
fn provider_icon_kind(source: Provider) -> IconKind {
    match source {
        Provider::Codex => IconKind::ProviderCodex,
        Provider::Claude => IconKind::ProviderClaude,
        Provider::Dsh => IconKind::ProviderDeepSeek,
        // Visual identity only: keep reading the real Antigravity session source.
        Provider::Antigravity => IconKind::ProviderGemini,
    }
}
fn provider_icon(p: &mut UiPainter<'_>, source: Provider, r: RectDip, c: Color4) {
    let size = match source { Provider::Dsh => 18.0, Provider::Antigravity => 16.0, _ => 14.0 };
    p.draw_icon(provider_icon_kind(source), r.x + (r.w-size)*0.5, r.y + (r.h-size)*0.5, size, c);
}
fn progress_label(s:&glint_core::AgentSession,now:u64,en:bool)->Option<String> {
    if !s.phase.is_active() {return None;}
    let progress=s.reported_progress.filter(|v|v.is_finite()&&(0.0..=1.0).contains(v))?;
    let stale=s.progress_epoch_sec.is_some_and(|t|now.saturating_sub(t)>120);
    Some(format!("{:.0}%{}",progress*100.0,if stale {if en {" (last reported)"}else{"（上次上报）"}}else{""}))
}
pub(crate) fn fluid_color(s:&glint_core::AgentSession,cfg:&GlintConfig)->Color4 {
    // Failed always stays coral red; Interrupted uses a softened cool-silver blend of the source color.
    if s.phase==Phase::Failed { return Color4::from_hex(0xE78284, 1.0); }
    if s.phase==Phase::Interrupted {
        let base=cfg.agent_color(s.provider);
        return Color4::new(
            base.r*0.55+0.61*0.45,
            base.g*0.55+0.65*0.45,
            base.b*0.55+0.72*0.45,
            1.0,
        );
    }
    // The design's state palette is the default; explicit source colors remain authoritative.
    if (s.phase.is_active()||s.phase==Phase::Done)&&cfg.agent_colors[s.provider.index()].is_some() {return cfg.agent_color(s.provider);}
    Color4::from_hex(match s.phase {
        Phase::Thinking=>0x3899FF,Phase::Tool=>0x22D9BD,Phase::Replying=>0x54BBFF,
        Phase::Approval=>0xFFAA24,Phase::WaitingInput=>0xF7C663,
        Phase::Done=>return cfg.agent_color(s.provider),
        _=>return cfg.agent_status_color(s),
    },1.0)
}
fn status(
    p: &mut UiPainter<'_>, r: RectDip, s: &glint_core::AgentSession,
    c: Color4, light: bool, time: f32, motion: bool,
) {
    if p.draw_agent_fluid(r.x,r.y,r.w,s.phase,c,light,time,motion) { return; }
    // Fallback when Idle or texture unavailable: quiet ring/dot without static ticks or crosses.
    let cx=r.x+r.w*0.5;let cy=r.y+r.h*0.5;
    p.fill_circle(cx,cy,r.w*0.48,c.with_alpha(c.a*0.10));
    if s.phase==Phase::Idle {
        let size=r.w*0.55;
        p.draw_icon(IconKind::Moon,cx-size*0.5,cy-size*0.5,size,c);
        return;
    }
    p.stroke_circle(cx,cy,r.w*0.25,r.w*0.07,c.with_alpha(c.a*0.70));
    p.fill_circle(cx,cy,r.w*0.055,Color4::new(1.0,1.0,1.0,c.a*0.75));
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_dock_status(
    p: &mut UiPainter<'_>,r:RectDip,s:&glint_core::AgentSession,c:Color4,
    light:bool,is_glass:bool,time:f32,motion:bool,
) {
    if is_glass && p.draw_agent_fluid_glass(r.x,r.y,r.w,s.phase,c,light,time,motion) { return; }
    status(p,r,s,c,light,time,motion);
}
fn detail_label(s: &str, en: bool) -> String {
    if !en {
        return s.into();
    }
    match s {
        "思考中" => "Thinking",
        "正在开始" => "Starting",
        "输出回复" | "回复中" => "Writing reply",
        "需要你回答问题" | "等待回答" => "Waiting for your answer",
        "需要你在原会话确认" | "等待确认" => "Confirm in the original session",
        "运行命令" => "Running command",
        "执行工具" => "Using tool",
        "查看文件" => "Reading files",
        "查找相关内容" => "Searching",
        "修改文件" => "Editing files",
        "运行测试" => "Running tests",
        "编译项目" => "Building",
        "处理当前步骤" => "Planning",
        "已完成" => "Completed",
        "已中断" => "Interrupted",
        "出错" => "Failed",
        "状态未确认" => "Unconfirmed",
        "这一步未成功，任务仍继续" => "Step failed; task continues",
        _ => s,
    }
    .into()
}
pub fn draw(
    p: &mut UiPainter<'_>,
    area: RectDip,
    snap: &AgentSnapshot,
    palette: &ThemePalette,
    ui: &UiViewState,
    is_glass: bool,
    is_light: bool,
    time: f32,
    alpha: f32,
    cfg: &GlintConfig,
) {
    let plan = AgentPagePlan::new(area, snap, ui, cfg);
    let en = cfg.language == "en-US";
    let now = snap.observed_epoch_sec;
    let primary = palette.text_primary.with_alpha(alpha);
    let secondary = palette.text_secondary.with_alpha(alpha);
    p.fill_round_rect(
        plan.badge.x,
        plan.badge.y,
        plan.badge.w,
        plan.badge.h,
        10.0,
        palette.card_fill.with_alpha(palette.card_fill.a * alpha),
    );
    p.fill_round_rect(
        plan.badge.x + 2.0,
        plan.badge.y + 2.0,
        plan.badge.w - 4.0,
        25.0,
        8.0,
        palette.pill_fill.with_alpha(palette.pill_fill.a * alpha),
    );
    text(
        p,
        "Agent",
        plan.badge,
        11.5,
        true,
        TextAlign::Center,
        primary,
    );
    for (f, r, label) in &plan.chips {
        let selected = ui.agent_filter == *f;
        let hover = ui.hovered_pt.is_some_and(|(x, y)| r.contains(x, y));
        if selected || hover {
            p.fill_round_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                8.0,
                if selected {
                    palette.pill_fill
                } else {
                    palette.card_hover
                }
                .with_alpha(
                    if selected {
                        palette.pill_fill.a
                    } else {
                        palette.card_hover.a
                    } * alpha,
                ),
            );
        }
        text(
            p,
            label,
            *r,
            11.5,
            selected,
            TextAlign::Center,
            if *f == AgentFilter::Active
                && plan.rows.iter().any(|r| r.session.phase.needs_attention())
            {
                palette.warning.with_alpha(alpha)
            } else if selected {
                primary
            } else {
                secondary
            },
        );
    }
    for (source, r) in &plan.sources {
        let hidden = ui.agent_hidden_sources.contains(source);
        provider_icon(
            p,
            *source,
            *r,
            cfg.agent_color(*source)
                .with_alpha(alpha * if hidden { 0.35 } else { 1.0 }),
        );
    }
    let has_unread = plan
        .rows
        .iter()
        .any(|r| r.session.phase.is_ending() && !r.dimmed);
    p.draw_icon(
        IconKind::CheckDouble,
        plan.read.x + 6.0,
        plan.read.y + 6.0,
        14.0,
        secondary.with_alpha(alpha * if has_unread { 1.0 } else { 0.35 }),
    );
    p.draw_icon(
        IconKind::Settings,
        plan.settings.x + 6.0,
        plan.settings.y + 6.0,
        14.0,
        secondary,
    );
    p.push_clip(plan.body.x, plan.body.y, plan.body.w, plan.body.h);
    if plan.cells.is_empty() {
        let title = if snap.reading {
            if en {
                "Finding local tasks…"
            } else {
                "正在寻找本地任务…"
            }
        } else if snap.sessions.is_empty() {
            if en {
                "No tasks yet"
            } else {
                "还没有任务"
            }
        } else {
            if en {
                "No tasks match this filter"
            } else {
                "这个筛选下没有任务"
            }
        };
        text(
            p,
            title,
            RectDip::new(
                plan.body.x,
                plan.body.y + plan.body.h * 0.5 - 26.0,
                plan.body.w,
                24.0,
            ),
            12.0,
            false,
            TextAlign::Center,
            secondary,
        );
        let help = if en {
            "Start a Codex, Claude Code, DeepSeek Harness or Antigravity session"
        } else {
            "开始一次 Codex、Claude Code、DeepSeek Harness 或 Antigravity 会话，它会出现在这里"
        };
        p.draw_text_wrapped(
            help,
            plan.body.x + 20.0,
            plan.body.y + plan.body.h * 0.5 + 2.0,
            (plan.body.w - 40.0).max(0.0),
            52.0,
            size(12.0, false, TextAlign::Center),
            secondary,
        );
    }
    let fade = ui.agent_page_fade.value().clamp(0.0, 1.0);
    for cell in &plan.cells {
        let mut r = cell.rect;
        if r.y >= plan.body.y + plan.body.h || r.y + r.h <= plan.body.y {
            continue;
        }
        if cell.compact {
            r.x += 6.0 * (1.0 - fade);
        }
        let opacity = alpha * if cell.compact { fade } else { 1.0 };
        let hovered = ui.hovered_pt.is_some_and(|(x, y)| cell.rect.contains(x, y));
        let Some(index) = cell.task else {
            p.draw_glass_tile(
                r.x, r.y, r.w, r.h, 12.0, is_glass, is_light, hovered, opacity,
            );
            text(
                p,
                &if en {
                    format!("+ {} more running tasks", cell.hidden)
                } else {
                    format!("另有 {} 个进行中任务", cell.hidden)
                },
                RectDip::new(r.x + 14.0, r.y + 8.0, r.w - 28.0, 24.0),
                12.5,
                true,
                TextAlign::Left,
                primary,
            );
            text(
                p,
                if en {
                    "Show all running tasks →"
                } else {
                    "查看全部进行中 →"
                },
                RectDip::new(r.x + 14.0, r.y + 33.0, r.w - 28.0, 16.0),
                11.0,
                false,
                TextAlign::Left,
                secondary,
            );
            continue;
        };
        let row = &plan.rows[index];
        let s = &row.session;
        let c = cfg
            .agent_status_color(s)
            .with_alpha(opacity * if row.dimmed { 0.45 } else { 1.0 });
        if !cell.compact {
            if s.phase.needs_attention() {
                p.fill_round_rect(r.x, r.y, r.w, r.h, 12.0, c.with_alpha(opacity * 0.10));
                p.stroke_round_rect(
                    r.x + 0.5,
                    r.y + 0.5,
                    r.w - 1.0,
                    r.h - 1.0,
                    11.5,
                    1.0,
                    c.with_alpha(opacity * 0.34),
                );
            } else {
                p.draw_glass_tile(
                    r.x, r.y, r.w, r.h, 12.0, is_glass, is_light, hovered, opacity,
                );
            }
        } else if hovered {
            p.fill_round_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                8.0,
                palette
                    .card_hover
                    .with_alpha(palette.card_hover.a * opacity),
            );
        }
        let icon = RectDip::new(
            r.x + if cell.compact { 19.0 } else { 12.0 },
            r.y + if cell.compact { 5.5 } else { 12.0 },
            if cell.compact { 18.0 } else { 36.0 },
            if cell.compact { 18.0 } else { 36.0 },
        );
        status(p, icon, s, fluid_color(s,cfg).with_alpha(c.a), is_light, time, cfg.animations_enabled);
        let tx = r.x + if cell.compact { 47.0 } else { 58.0 };
        let meta_w = if r.w < 300.0 { 90.0 } else { 128.0 };
        let tw = (r.x + r.w - 14.0 - meta_w - 10.0 - tx).max(0.0);
        text(
            p,
            &s.title,
            RectDip::new(
                tx,
                r.y + if cell.compact { 0.0 } else { 8.0 },
                tw,
                if cell.compact { 29.0 } else { 20.0 },
            ),
            12.5,
            !row.dimmed,
            TextAlign::Left,
            if row.dimmed {
                secondary.with_alpha(opacity)
            } else {
                primary.with_alpha(opacity)
            },
        );
        let meta_x = r.x + r.w - 14.0 - meta_w;
        if !cell.compact {
            let label = if s.phase == Phase::Idle {
                detail_label(s.phase.label(), en)
            } else {
                format!(
                    "{}{}{}",
                    if s.title != s.project() {
                        s.project() + " · "
                    } else {
                        String::new()
                    },
                    detail_label(&s.status_detail, en),
                    if row.subagents > 0 {
                        format!(
                            " · {} {}",
                            if en { "subtasks" } else { "子任务" },
                            row.subagents
                        )
                    } else {
                        String::new()
                    }
                )
            };
            let label=progress_label(s,now,en).map(|progress|format!("{label} · {progress}")).unwrap_or(label);
            text(
                p,
                &label,
                RectDip::new(tx, r.y + 32.0, tw, 16.0),
                11.5,
                false,
                TextAlign::Left,
                if s.phase.needs_attention() {
                    c
                } else {
                    secondary.with_alpha(opacity)
                },
            );
            let model = if s.model.is_empty() {
                s.provider.name()
            } else {
                &s.model
            };
            text(
                p,
                &format!(
                    "{model}{}",
                    if s.effort.is_empty() {
                        String::new()
                    } else {
                        format!(" · {}", s.effort)
                    }
                ),
                RectDip::new(meta_x, r.y + 33.0, meta_w, 16.0),
                11.0,
                false,
                TextAlign::Right,
                cfg.agent_color(s.provider).with_alpha(opacity),
            );
        }
        let copy = copy_rect(r, cell.compact);
        if hovered && !s.resume_command.is_empty() {
            p.fill_round_rect(
                copy.x,
                copy.y,
                copy.w,
                copy.h,
                5.0,
                palette.pill_fill.with_alpha(palette.pill_fill.a * opacity),
            );
            text(
                p,
                if en {
                    "Copy resume"
                } else {
                    "复制恢复命令"
                },
                copy,
                10.5,
                false,
                TextAlign::Center,
                primary.with_alpha(opacity),
            );
        } else {
            let label = if cell.compact {
                if s.phase == Phase::Idle {
                    if en { "Unconfirmed" } else { "状态未确认" }.into()
                } else {
                    format!(
                        "{} · {}",
                        age(
                            now.saturating_sub(s.ended_epoch_sec.unwrap_or(s.updated_epoch_sec)),
                            en
                        ),
                        duration(s.duration_at(now))
                    )
                }
            } else {
                duration(s.duration_at(now))
            };
            text(
                p,
                &label,
                RectDip::new(
                    meta_x,
                    r.y + if cell.compact { 0.0 } else { 8.0 },
                    meta_w,
                    if cell.compact { 29.0 } else { 20.0 },
                ),
                if cell.compact { 11.0 } else { 13.0 },
                false,
                TextAlign::Right,
                if cell.compact {
                    palette.text_muted.with_alpha(opacity)
                } else {
                    primary.with_alpha(opacity)
                },
            );
        }
    }
    if let Some(head) = plan.recent_header {
        let label = format!(
            "{}  {}{}",
            if ui.agent_filter == AgentFilter::Ended {
                if en { "Recently ended" } else { "最近结束" }
            } else {
                if en { "Recent records" } else { "最近记录" }
            },
            plan.recent_count,
            if plan.unread > 0 {
                if en {
                    format!(" · {} unread", plan.unread)
                } else {
                    format!(" · {} 条未读", plan.unread)
                }
            } else {
                String::new()
            }
        );
        text(
            p,
            &label,
            RectDip::new(head.x, head.y, head.w - 100.0, 24.0),
            11.5,
            false,
            TextAlign::Left,
            palette.text_muted.with_alpha(alpha),
        );
        if plan.pages > 1 {
            p.draw_icon(
                IconKind::Back,
                plan.prev.x + 6.0,
                plan.prev.y + 6.0,
                14.0,
                secondary.with_alpha(alpha * if plan.page > 0 { 1.0 } else { 0.25 }),
            );
            text(
                p,
                &format!("{} / {}", plan.page + 1, plan.pages),
                RectDip::new(plan.prev.x + 26.0, head.y, 38.0, 24.0),
                11.0,
                false,
                TextAlign::Center,
                secondary,
            );
            p.draw_icon(
                IconKind::ChevronRight,
                plan.next.x + 6.0,
                plan.next.y + 6.0,
                14.0,
                secondary.with_alpha(
                    alpha
                        * if plan.page + 1 < plan.pages {
                            1.0
                        } else {
                            0.25
                        },
                ),
            );
        }
    }
    p.pop_clip();
    if let Some((x, y)) = ui.hovered_pt {
        if plan.body.contains(x, y) {
            if let Some(row) = plan
                .cells
                .iter()
                .find(|c| c.rect.contains(x, y) && !copy_rect(c.rect, c.compact).contains(x, y))
                .and_then(|c| c.task)
                .map(|i| &plan.rows[i])
            {
                let s = &row.session;
                let mut lines = vec![format!(
                    "{} · {}",
                    s.provider.name(),
                    detail_label(s.phase.label(), en)
                )];
                if let Some(progress)=progress_label(s,now,en) {
                    lines.push(format!("{}: {progress}",if en {"Reported progress"}else{"上报进度"}));
                }
                if !s.directory.is_empty() {
                    lines.push(s.directory.clone());
                }
                for step in s.steps.iter().rev().take(8).rev() {
                    lines.push(format!(
                        "{}  {}",
                        duration(Some(
                            step.at
                                .saturating_sub(s.started_epoch_sec.unwrap_or(step.at))
                        )),
                        detail_label(&step.label, en)
                    ));
                }
                let w = 300.0_f32.min(area.w);
                let h = (lines.len() as f32 * 18.0 + 18.0)
                    .min(area.h - 10.0)
                    .max(34.0);
                let tx = (x + 12.0).clamp(area.x, area.x + area.w - w);
                let ty = if y + h + 12.0 <= area.y + area.h {
                    y + 12.0
                } else {
                    (y - h - 12.0).max(area.y)
                };
                p.fill_round_rect(
                    tx,
                    ty,
                    w,
                    h,
                    8.0,
                    palette.surface_top.with_alpha(0.98 * alpha),
                );
                p.stroke_round_rect(
                    tx + 0.5,
                    ty + 0.5,
                    w - 1.0,
                    h - 1.0,
                    7.5,
                    0.8,
                    palette.rim.with_alpha(alpha),
                );
                p.push_clip(tx, ty, w, h);
                for (i, line) in lines.iter().enumerate() {
                    text(
                        p,
                        line,
                        RectDip::new(tx + 10.0, ty + 8.0 + i as f32 * 18.0, w - 20.0, 18.0),
                        11.0,
                        i == 0,
                        TextAlign::Left,
                        primary,
                    );
                }
                p.pop_clip();
            }
        }
    }
}
fn copy_rect(r: RectDip, compact: bool) -> RectDip {
    RectDip::new(
        r.x + r.w - 96.0,
        r.y + if compact { 4.5 } else { 8.0 },
        82.0,
        20.0,
    )
}
pub fn hit_test(
    area: RectDip,
    x: f32,
    y: f32,
    snap: &AgentSnapshot,
    ui: &UiViewState,
    cfg: &GlintConfig,
) -> UiAction {
    if !area.contains(x, y) {
        return UiAction::None;
    }
    let plan = AgentPagePlan::new(area, snap, ui, cfg);
    for (f, r, _) in &plan.chips {
        if r.contains(x, y) {
            return UiAction::SetAgentFilter(*f);
        }
    }
    for (p, r) in &plan.sources {
        if r.contains(x, y) {
            return UiAction::ToggleAgentProvider(*p);
        }
    }
    if plan.settings.contains(x, y) {
        return UiAction::OpenSettings;
    }
    if plan.read.contains(x, y)
        && plan
            .rows
            .iter()
            .any(|r| r.session.phase.is_ending() && !r.dimmed)
    {
        return UiAction::MarkAllAgentsRead;
    }
    if plan.pages > 1 {
        if plan.prev.contains(x, y) && plan.page > 0 {
            return UiAction::AgentPrevPage;
        }
        if plan.next.contains(x, y) && plan.page + 1 < plan.pages {
            return UiAction::AgentNextPage;
        }
    }
    if plan.body.contains(x, y) {
        for cell in &plan.cells {
            if cell.rect.y >= plan.body.y + plan.body.h || cell.rect.y + cell.rect.h <= plan.body.y
            {
                continue;
            }
            if cell.rect.contains(x, y) {
                let Some(index) = cell.task else {
                    return UiAction::SetAgentFilter(AgentFilter::Active);
                };
                let row = &plan.rows[index];
                if copy_rect(cell.rect, cell.compact).contains(x, y)
                    && !row.session.resume_command.is_empty()
                {
                    return UiAction::CopyAgentResume(row.navigation);
                }
                return UiAction::ActivateAgentWindow(row.navigation);
            }
        }
    }
    UiAction::None
}
pub fn scroll(
    area: RectDip,
    snap: &AgentSnapshot,
    cfg: &GlintConfig,
    ui: &mut UiViewState,
    x: f32,
    y: f32,
    delta: i32,
) -> bool {
    let p = AgentPagePlan::new(area, snap, ui, cfg);
    if !p.body.contains(x, y) {
        return false;
    }
    if p.scroll_max > 0.0 {
        ui.agent_scroll = (ui.agent_scroll + delta as f32 * 34.0).clamp(0.0, p.scroll_max);
        return true;
    }
    if let Some(head) = p.recent_header {
        if y >= head.y && p.pages > 1 {
            ui.agent_recent_page =
                (p.page as isize + delta.signum() as isize).clamp(0, p.pages as isize - 1) as usize;
            return true;
        }
    }
    !p.cells.is_empty()
}
#[cfg(test)]
mod tests {
    use super::*;
    use glint_core::{AgentPhase, AgentSession};
    #[test]
    fn source_icons_keep_order_and_real_source_filter_mapping() {
        assert_eq!(Provider::ALL.map(provider_icon_kind), [IconKind::ProviderCodex,
            IconKind::ProviderClaude, IconKind::ProviderDeepSeek, IconKind::ProviderGemini]);
        let cfg = GlintConfig::default();
        let ui = UiViewState::default();
        let data = AgentSnapshot::default();
        let area = RectDip::new(0.0, 0.0, 720.0, 246.0);
        for (source, r) in AgentPagePlan::new(area, &data, &ui, &cfg).sources {
            assert_eq!(hit_test(area, r.x+13.0, r.y+13.0, &data, &ui, &cfg),
                UiAction::ToggleAgentProvider(source));
        }
    }
    fn snap(active: usize, ended: usize) -> AgentSnapshot {
        AgentSnapshot {
            sessions: (0..active + ended)
                .map(|i| AgentSession {
                    key: format!("task-{i}"),
                    id: format!("task-{i}"),
                    phase: if i < active {
                        AgentPhase::Tool
                    } else {
                        AgentPhase::Done
                    },
                    title: format!("Task {i}"),
                    resume_command: "fixture".into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }
    #[test]
    fn source_filters_are_independent_and_settings_is_present() {
        let area = RectDip::new(10.0, 20.0, 720.0, 246.0);
        let data = snap(3, 3);
        let cfg = GlintConfig::default();
        let mut ui = UiViewState::default();
        let p = AgentPagePlan::new(area, &data, &ui, &cfg);
        assert_eq!(p.sources.len(), 4);
        assert_eq!(
            hit_test(
                area,
                p.settings.x + 13.0,
                p.settings.y + 13.0,
                &data,
                &ui,
                &cfg
            ),
            UiAction::OpenSettings
        );
        ui.agent_hidden_sources.insert(Provider::Codex);
        assert!(AgentPagePlan::new(area, &data, &ui, &cfg).rows.is_empty());
    }
    #[test]
    fn single_card_spans_width_overflow_opens_running_filter() {
        let area = RectDip::new(0.0, 0.0, 720.0, 246.0);
        let cfg = GlintConfig::default();
        let ui = UiViewState::default();
        assert_eq!(
            AgentPagePlan::new(area, &snap(1, 0), &ui, &cfg).cells[0]
                .rect
                .w,
            720.0
        );
        let s = snap(20, 8);
        let p = AgentPagePlan::new(area, &s, &ui, &cfg);
        let overflow = p.cells.iter().find(|c| c.hidden > 0).unwrap();
        assert_eq!(
            hit_test(
                area,
                overflow.rect.x + 20.0,
                overflow.rect.y + 30.0,
                &s,
                &ui,
                &cfg
            ),
            UiAction::SetAgentFilter(AgentFilter::Active)
        );
    }
    #[test]
    fn rendered_and_clickable_cells_are_identical_across_sizes() {
        let cfg = GlintConfig::default();
        let s = snap(12, 25);
        for width in [400.0, 480.0, 720.0, 1100.0] {
            for height in [150.0, 246.0, 560.0] {
                let area = RectDip::new(12.0, 42.0, width, height);
                let ui = UiViewState::default();
                let p = AgentPagePlan::new(area, &s, &ui, &cfg);
                for c in &p.cells {
                    let x = c.rect.x + 50.0;
                    let y = c.rect.y + 15.0;
                    let act = hit_test(area, x, y, &s, &ui, &cfg);
                    let visible = c.rect.y < p.body.y + p.body.h && c.rect.y + c.rect.h > p.body.y;
                    if visible && area.contains(x, y) && p.body.contains(x, y) {
                        assert!(!matches!(act, UiAction::None));
                    }
                }
            }
        }
    }
    #[test]
    fn four_state_default_palette_respects_explicit_source_colors() {
        let mut cfg=GlintConfig::default();
        let mut s=glint_core::AgentSession{provider:Provider::Claude,phase:Phase::Thinking,..Default::default()};
        assert_eq!(fluid_color(&s,&cfg),Color4::from_hex(0x3899FF,1.0));
        cfg.agent_colors[Provider::Claude.index()]=Some(0xD874AD);
        assert_eq!(fluid_color(&s,&cfg),cfg.agent_status_color(&s));
        for phase in [Phase::Thinking,Phase::Tool,Phase::Replying,Phase::Approval,Phase::WaitingInput] {
            s.phase=phase;assert_eq!(fluid_color(&s,&cfg),cfg.agent_color(s.provider));
        }
        assert_ne!(fluid_color(&s,&cfg),cfg.agent_status_color(&s),"warning labels keep their semantic color");
        s.phase=Phase::Done;assert_eq!(fluid_color(&s,&cfg),cfg.agent_color(s.provider));
    }

    #[test]
    fn reported_progress_survives_the_ring_replacement_without_an_invented_default() {
        let mut s=glint_core::AgentSession{phase:Phase::Tool,..Default::default()};
        assert_eq!(progress_label(&s,200,false),None);
        s.reported_progress=Some(0.32);s.progress_epoch_sec=Some(180);
        assert_eq!(progress_label(&s,200,false).as_deref(),Some("32%"));
        assert_eq!(progress_label(&s,400,false).as_deref(),Some("32%（上次上报）"));
        s.reported_progress=Some(f32::NAN);assert_eq!(progress_label(&s,200,false),None);
        s.reported_progress=Some(0.32);s.phase=Phase::Done;assert_eq!(progress_label(&s,200,false),None);
    }

}
