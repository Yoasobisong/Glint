use serde::{Deserialize, Serialize};

use crate::physics::{
    ClickRipple, WaveDissolveState, quartic_ease_out, soft_bounce, soft_drawer, soft_out,
    track_progress,
};
use crate::theme::ThemeKind;

/// The 7 Glint modules matching user spec:
/// 6 enabled by default (Controls, Monitor, Hub, Usage, Agents, Assistant)
/// + 1 retained & disabled by default (Music).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PageKind {
    Controls,
    Monitor,
    Hub,
    Usage,
    Agents,
    Assistant,
    Music,
}

impl PageKind {
    pub const DEFAULT_VISIBLE: [PageKind; 6] = [
        PageKind::Controls,
        PageKind::Monitor,
        PageKind::Hub,
        PageKind::Usage,
        PageKind::Agents,
        PageKind::Assistant,
    ];

    pub const ALL: [PageKind; 7] = [
        PageKind::Controls,
        PageKind::Monitor,
        PageKind::Hub,
        PageKind::Usage,
        PageKind::Agents,
        PageKind::Assistant,
        PageKind::Music,
    ];

    pub fn visible_pages(music_enabled: bool) -> &'static [PageKind] {
        if music_enabled {
            &Self::ALL
        } else {
            &Self::DEFAULT_VISIBLE
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PageKind::Controls => "控制台",
            PageKind::Monitor => "硬件监控",
            PageKind::Hub => "中转站",
            PageKind::Usage => "用量",
            PageKind::Agents => "Agent",
            PageKind::Assistant => "小助手",
            PageKind::Music => "音乐",
        }
    }

    pub fn settings_label(self) -> &'static str {
        match self {
            PageKind::Controls => "显示控制台",
            PageKind::Monitor => "显示系统监控",
            PageKind::Hub => "显示剪贴板与文件中转",
            PageKind::Usage => "显示 AI 用量",
            PageKind::Music => "显示音乐",
            PageKind::Agents => "显示 Agent",
            PageKind::Assistant => "显示小助手",
        }
    }

    /// Faithful BrimDeck expanded dimensions per page (matching ControlGrid 800×300, Monitor/Hub 780, Usage/Agents 760).
    pub fn expanded_size_dip(self) -> (f32, f32) {
        match self {
            PageKind::Controls => (800.0, 300.0),
            PageKind::Monitor => (780.0, 310.0),
            PageKind::Hub => (620.0, 220.0),
            PageKind::Usage => (520.0, 200.0),
            PageKind::Agents => (760.0, 340.0),
            PageKind::Assistant => (560.0, 280.0),
            PageKind::Music => (440.0, 200.0),
        }
    }

    pub fn fit_expanded_size(self, width: f32, height: f32) -> (f32, f32) {
        let (min_w, min_h) = match self {
            PageKind::Controls => (780.0, 290.0),
            PageKind::Monitor | PageKind::Hub | PageKind::Usage | PageKind::Music => (440.0, 140.0),
            PageKind::Agents => (440.0, 260.0),
            PageKind::Assistant => (440.0, 220.0),
        };
        let d = self.expanded_size_dip();
        (
            if width.is_finite() {
                width.clamp(min_w, 1200.0)
            } else {
                d.0
            },
            if height.is_finite() {
                height.clamp(min_h, 400.0)
            } else {
                d.1
            },
        )
    }
}

#[derive(Debug, Clone, Copy)]
pub struct IslandMetrics {
    pub width_dip: f32,
    pub height_dip: f32,
    pub radius_top_dip: f32,
    pub radius_bottom_dip: f32,
    /// Concave top shoulder radius in DIP (16.0 in Notch mode, 0.0 in Capsule mode).
    pub shoulder_dip: f32,
    /// Smooth 0..1 tall factor matching BrimDeck's `GlassPaint.TallFactor(height)`.
    pub tall_factor: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct PageTransition {
    pub from: PageKind,
    pub to: PageKind,
    pub direction: f32,
    pub elapsed_sec: f32,
    pub duration_sec: f32,
}

impl PageTransition {
    pub fn eased_progress(&self) -> f32 {
        quartic_ease_out((self.elapsed_sec / self.duration_sec).clamp(0.0, 1.0))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MorphKind {
    Opening,
    Closing,
    Reshaping,
    CompactResize,
    StyleMorph,
}

pub struct IslandState {
    pub theme: ThemeKind,
    pub expanded: bool,
    pub hovered: bool,
    pub music_page_enabled: bool,
    visible_pages_vec: Vec<PageKind>,
    page_sizes: Vec<(PageKind, f32, f32)>,
    pub edge: crate::ScreenEdge,
    pub canvas_width_dip:f32,
    pub canvas_height_dip:f32,
    pub expanded_offset_dip:f32,
    display_width_limit:f32,
    display_height_limit:f32,
    collapsed_length_limit:f32,
    pub notch_mode: bool,
    pub line_mode: bool,
    pub collapsed_width_dip: f32,
    pub collapsed_height_dip: f32,
    /// Retained for source compatibility; Capsule expansion NEVER snaps into a Notch.
    pub capsule_snap: bool,
    collapsed_side_depth:f32,
    pub current_page: PageKind,
    pub transition: Option<PageTransition>,

    // Choreographed BrimDeck-grade morph state (independent radii, shoulders & content tracks)
    cur_w: f32,
    cur_h: f32,
    cur_r_top: f32,
    cur_r_bot: f32,
    cur_shoulder: f32,
    cur_compact_alpha: f32,
    cur_compact_scale: f32,
    cur_expanded_alpha: f32,
    expand_progress: f32,
    from_w: f32,
    from_h: f32,
    from_r_top: f32,
    from_r_bot: f32,
    from_shoulder: f32,
    from_compact_alpha: f32,
    from_compact_scale: f32,
    from_expanded_alpha: f32,
    from_exp: f32,
    to_w: f32,
    to_h: f32,
    to_r_top: f32,
    to_r_bot: f32,
    to_shoulder: f32,
    to_compact_alpha: f32,
    to_compact_scale: f32,
    to_expanded_alpha: f32,
    to_exp: f32,
    morph_kind: MorphKind,
    morph_elapsed: f32,
    morph_duration: f32,
    morph_just_started: bool,
    morph_redirected: bool,

    pub animations_enabled: bool,
    pub anim_duration_ms: u32,
    pub expand_delay_ms: u32,
    pub collapse_delay_ms: u32,

    capsule_from: f32,
    capsule_to: f32,
    capsule_elapsed: f32,
    capsule_duration: f32,

    /// Click-ONLY water ripples (NEVER triggered on page switches!)
    pub ripples: Vec<ClickRipple>,
    /// Collapsed-only LocalSend-style audio plasma wave + smooth ~180ms dissolve on expand
    pub wave: WaveDissolveState,

    pub refraction_mix: f32,
    pub drag_suspended: bool,
    pub expanded_refraction: bool,
    pub hover_to_expand: bool,
    hover_dwell_sec: f32,
    leave_grace_sec: f32,

    pub audio_active: bool,
    pub audio_levels: [f32; 6],
    pub demo_audio_active: bool,
    demo_clock_sec: f32,
}

impl IslandState {
    pub const COLLAPSED_WIDTH: f32 = 346.0;
    pub const COLLAPSED_HEIGHT: f32 = 36.0;
    pub const COLLAPSED_RADIUS: f32 = 18.0;
    pub const EXPANDED_RADIUS: f32 = 24.0;
    pub const MAX_CANVAS_WIDTH: f32 = 1040.0;
    pub const MAX_CANVAS_HEIGHT: f32 = 440.0;

    pub fn new(theme: ThemeKind, expanded_refraction: bool, music_page_enabled: bool) -> Self {
        let visible_pages_vec = PageKind::visible_pages(music_page_enabled).to_vec();
        Self {
            theme,
            expanded: false,
            hovered: false,
            music_page_enabled,
            visible_pages_vec,
            page_sizes: Vec::new(),
            edge:crate::ScreenEdge::Top,
            canvas_width_dip:Self::MAX_CANVAS_WIDTH,canvas_height_dip:Self::MAX_CANVAS_HEIGHT,
            expanded_offset_dip:0.0,display_width_limit:1200.0,display_height_limit:400.0,collapsed_length_limit:8000.0,
            notch_mode: false,
            line_mode: false,
            collapsed_width_dip: Self::COLLAPSED_WIDTH,
            collapsed_height_dip: Self::COLLAPSED_HEIGHT,
            capsule_snap:false,collapsed_side_depth:Self::COLLAPSED_HEIGHT,
            current_page: PageKind::Controls,
            transition: None,
            cur_w: Self::COLLAPSED_WIDTH,
            cur_h: Self::COLLAPSED_HEIGHT,
            cur_r_top: Self::COLLAPSED_RADIUS,
            cur_r_bot: Self::COLLAPSED_RADIUS,
            cur_shoulder: 0.0,
            cur_compact_alpha: 1.0,
            cur_compact_scale: 1.0,
            cur_expanded_alpha: 0.0,
            expand_progress: 0.0,
            from_w: Self::COLLAPSED_WIDTH,
            from_h: Self::COLLAPSED_HEIGHT,
            from_r_top: Self::COLLAPSED_RADIUS,
            from_r_bot: Self::COLLAPSED_RADIUS,
            from_shoulder: 0.0,
            from_compact_alpha: 1.0,
            from_compact_scale: 1.0,
            from_expanded_alpha: 0.0,
            from_exp: 0.0,
            to_w: Self::COLLAPSED_WIDTH,
            to_h: Self::COLLAPSED_HEIGHT,
            to_r_top: Self::COLLAPSED_RADIUS,
            to_r_bot: Self::COLLAPSED_RADIUS,
            to_shoulder: 0.0,
            to_compact_alpha: 1.0,
            to_compact_scale: 1.0,
            to_expanded_alpha: 0.0,
            to_exp: 0.0,
            morph_kind: MorphKind::Reshaping,
            morph_elapsed: 1.0,
            morph_duration: 0.28,
            morph_just_started: false,
            morph_redirected: false,
            animations_enabled: true,
            anim_duration_ms: 280,
            expand_delay_ms: 0,
            collapse_delay_ms: 60,
            capsule_from: 0.0,
            capsule_to: 0.0,
            capsule_elapsed: 1.0,
            capsule_duration: 0.20,
            ripples: Vec::with_capacity(4),
            wave: WaveDissolveState::default(),
            refraction_mix: if theme.is_glass() { 1.0 } else { 0.0 },
            drag_suspended: false,
            expanded_refraction,
            hover_to_expand: true,
            hover_dwell_sec: 0.0,
            leave_grace_sec: 0.0,
            audio_active: false,
            audio_levels: [0.0; 6],
            demo_audio_active: false,
            demo_clock_sec: 0.0,
        }
    }

    pub fn visible_pages(&self) -> &[PageKind] {
        &self.visible_pages_vec
    }

    pub fn set_page_sizes(&mut self, sizes: &[(PageKind, f32, f32)]) {
        self.page_sizes.clear();
        for &(page, width, height) in sizes {
            let (w, h) = page.fit_expanded_size(width, height);
            if let Some(size) = self.page_sizes.iter_mut().find(|s| s.0 == page) {
                *size = (page, w, h);
            } else {
                self.page_sizes.push((page, w, h));
            }
        }
        self.recompute_canvas_size(true);
        self.sync_geometry_targets();
    }

    pub fn page_size(&self, page: PageKind) -> (f32, f32) {
        let raw = self.page_sizes
            .iter()
            .find(|s| s.0 == page)
            .map(|s| (s.1, s.2))
            .unwrap_or_else(|| page.expanded_size_dip());
        let (min_w,min_h)=page.fit_expanded_size(0.0,0.0);
        (raw.0.min(self.display_width_limit.max(min_w)),raw.1.min(self.display_height_limit.max(min_h)))
    }

    pub fn set_page_size(&mut self, page: PageKind, width: f32, height: f32, immediate: bool) {
        let (w, h) = page.fit_expanded_size(width, height);
        if let Some(size) = self.page_sizes.iter_mut().find(|p| p.0 == page) {
            *size = (page, w, h);
        } else {
            self.page_sizes.push((page, w, h));
        }
        self.recompute_canvas_size(false);
        if page == self.current_page {
            self.sync_geometry_targets();
            if immediate && self.expanded {
                self.settle_geometry();
            }
        }
    }

    pub fn visible_index(&self, page: PageKind) -> usize {
        self.visible_pages_vec
            .iter()
            .position(|&p| p == page)
            .unwrap_or(0)
    }

    pub fn set_visible_pages(&mut self, pages: &[PageKind]) {
        let mut next: Vec<PageKind> = Vec::with_capacity(7);
        for &p in pages {
            if !next.contains(&p) {
                next.push(p);
            }
        }
        if next.is_empty() {
            next.push(PageKind::Controls);
        }
        self.music_page_enabled = next.contains(&PageKind::Music);
        self.visible_pages_vec = next;
        if !self.visible_pages_vec.contains(&self.current_page) {
            let first = self.visible_pages_vec[0];
            self.current_page = first;
            self.transition = None;
            self.sync_geometry_targets();
        }
        let idx = self.visible_index(self.current_page) as f32;
        self.capsule_from = idx;
        self.capsule_to = idx;
        self.capsule_elapsed = self.capsule_duration;
    }

    pub fn set_music_page_enabled(&mut self, enabled: bool) {
        if self.music_page_enabled == enabled {
            return;
        }
        self.music_page_enabled = enabled;
        if enabled {
            if !self.visible_pages_vec.contains(&PageKind::Music) {
                let pos = self
                    .visible_pages_vec
                    .iter()
                    .position(|&p| p == PageKind::Agents)
                    .unwrap_or(self.visible_pages_vec.len());
                self.visible_pages_vec.insert(pos, PageKind::Music);
            }
        } else {
            self.visible_pages_vec.retain(|&p| p != PageKind::Music);
            if self.visible_pages_vec.is_empty() {
                self.visible_pages_vec.push(PageKind::Controls);
            }
        }
        if !enabled && self.current_page == PageKind::Music {
            let fallback = self.visible_pages_vec[0];
            self.switch_page(fallback, false);
        } else {
            let idx = self.visible_index(self.current_page) as f32;
            self.capsule_from = idx;
            self.capsule_to = idx;
            self.capsule_elapsed = self.capsule_duration;
        }
    }

    /// Fits the D3D11/DirectComposition canvas tightly to the actual pages + collapsed bar + orb
    /// room instead of unconditionally allocating a full-monitor-width swapchain (2x-3x less GPU work).
    fn recompute_canvas_size(&mut self, allow_shrink: bool) {
        let across = matches!(self.edge, crate::ScreenEdge::Left | crate::ScreenEdge::Right);
        let max_page_w = PageKind::ALL
            .iter()
            .fold(800.0_f32, |acc, &p| acc.max(self.page_size(p).0));
        let max_page_h = PageKind::ALL
            .iter()
            .fold(340.0_f32, |acc, &p| acc.max(self.page_size(p).1));
        let orb_margin = 200.0_f32;
        let needed_w = if across {
            (max_page_w + orb_margin).max(self.collapsed_side_depth + orb_margin)
        } else {
            (max_page_w + orb_margin).max(self.collapsed_width_dip + orb_margin)
        };
        let needed_h = if across {
            (max_page_h + 84.0).max(self.collapsed_width_dip + 120.0)
        } else {
            max_page_h + 84.0
        };
        let cap_w = (self.display_width_limit + 120.0).max(Self::MAX_CANVAS_WIDTH);
        let cap_h = (self.display_height_limit + 120.0).max(Self::MAX_CANVAS_HEIGHT);
        let target_w = needed_w.clamp(Self::MAX_CANVAS_WIDTH, cap_w).ceil();
        let target_h = needed_h.clamp(Self::MAX_CANVAS_HEIGHT, cap_h).ceil();
        if allow_shrink {
            self.canvas_width_dip = target_w;
            self.canvas_height_dip = target_h;
        } else {
            self.canvas_width_dip = self.canvas_width_dip.max(target_w);
            self.canvas_height_dip = self.canvas_height_dip.max(target_h);
        }
    }

    /// Effective geometry is fitted to the attached monitor, while the configuration stays intact.
    pub fn set_edge_frame(&mut self,edge:crate::ScreenEdge,screen_width:f32,screen_height:f32) {
        self.edge=edge;
        self.display_width_limit=screen_width.max(48.0);
        self.display_height_limit=screen_height.max(24.0);
        let across=matches!(edge,crate::ScreenEdge::Left|crate::ScreenEdge::Right);
        self.collapsed_length_limit=(if across {screen_height}else{screen_width}).max(24.0).min(8000.0);
        self.recompute_canvas_size(true);
        self.sync_geometry_targets();
    }
    pub fn prepare_expansion_at(&mut self,pointer:Option<(f32,f32)>,follow:bool) {
        self.expanded_offset_dip=0.0;
        if !follow {return;}
        let (w,h)=self.page_size(self.current_page);
        let across=matches!(self.edge,crate::ScreenEdge::Left|crate::ScreenEdge::Right);
        let capacity=(self.collapsed_width_dip-if across {h}else{w})*0.5;
        if capacity<=0.0 {return;}
        if let Some((x,y))=pointer {
            self.expanded_offset_dip=(if across {y-self.canvas_height_dip*0.5}else{x-self.canvas_width_dip*0.5}).clamp(-capacity,capacity);
        }
    }
    pub fn apply_compact_style(&mut self, style: crate::config::CompactStyle, width_dip: f32) {
        self.notch_mode = style == crate::config::CompactStyle::Notch;
        self.line_mode = style == crate::config::CompactStyle::Line;
        let min = match style { crate::CompactStyle::Notch => 72.0, crate::CompactStyle::Capsule => 48.0, crate::CompactStyle::Line => 24.0 };
        self.collapsed_width_dip = width_dip.clamp(min, self.collapsed_length_limit.max(min));
        self.recompute_canvas_size(true);
        self.sync_geometry_targets();
    }

    /// Content-width changes must not keep restarting an in-flight expansion.
    pub fn set_compact_width(&mut self, width_dip: f32) -> bool {
        if !width_dip.is_finite() {
            return false;
        }
        let min = if self.line_mode {24.0} else if self.notch_mode {72.0} else {48.0};
        let width = width_dip.clamp(min, self.collapsed_length_limit.max(min)).round();
        if (self.collapsed_width_dip - width).abs() < 0.5 {
            return false;
        }
        self.collapsed_width_dip = width;
        self.recompute_canvas_size(false);
        self.sync_geometry_targets();
        true
    }

    pub fn set_compact_depth(&mut self,depth:f32)->bool {
        if !depth.is_finite() {return false;}
        let depth=depth.clamp(2.0,self.display_width_limit.min(800.0).max(2.0));
        if (depth-self.collapsed_side_depth).abs()<0.5{return false;}
        self.collapsed_side_depth=depth;self.sync_geometry_targets();true
    }
    pub fn settle_geometry(&mut self) {
        self.cur_w = self.to_w;
        self.cur_h = self.to_h;
        self.cur_r_top = self.to_r_top;
        self.cur_r_bot = self.to_r_bot;
        self.cur_shoulder = self.to_shoulder;
        self.cur_compact_alpha = self.to_compact_alpha;
        self.cur_compact_scale = self.to_compact_scale;
        self.cur_expanded_alpha = self.to_expanded_alpha;
        self.expand_progress = self.to_exp;
        self.morph_elapsed = self.morph_duration;
        self.morph_just_started = false;
        self.morph_redirected = false;
    }

    pub fn apply_motion_prefs(
        &mut self,
        animations_enabled: bool,
        anim_duration_ms: u32,
        expand_delay_ms: u32,
        collapse_delay_ms: u32,
        collapsed_height_dip: f32,
    ) {
        self.animations_enabled = animations_enabled;
        self.anim_duration_ms = anim_duration_ms.clamp(100, 1000);
        self.expand_delay_ms = expand_delay_ms.min(2000);
        self.collapse_delay_ms = collapse_delay_ms.min(2000);
        self.collapsed_height_dip = collapsed_height_dip.clamp(2.0, 64.0);
        self.sync_geometry_targets();
    }

    pub fn metrics(&self) -> IslandMetrics {
        let w = self.cur_w.max(2.0);
        let h = self.cur_h.max(2.0);
        let max_r = (h * 0.5).min(w * 0.5);
        let r_bot = self.cur_r_bot.clamp(1.0, max_r.max(1.0));
        let r_top = self.cur_r_top.clamp(0.0, max_r);
        let shoulder_dip = self.cur_shoulder.clamp(0.0, 20.0);
        let t = ((h - 92.0) / 168.0).clamp(0.0, 1.0);
        let tall = t * t * (3.0 - 2.0 * t);
        IslandMetrics {
            width_dip: w,
            height_dip: h,
            radius_top_dip: r_top,
            radius_bottom_dip: r_bot,
            shoulder_dip,
            tall_factor: tall,
        }
    }

    pub fn expand_progress(&self) -> f32 {
        self.expand_progress
    }

    pub fn compact_alpha(&self) -> f32 {
        self.cur_compact_alpha.clamp(0.0, 1.0)
    }

    pub fn compact_scale(&self) -> f32 {
        self.cur_compact_scale.clamp(0.85, 1.05)
    }

    pub fn expanded_alpha(&self) -> f32 {
        self.cur_expanded_alpha.clamp(0.0, 1.0)
    }

    pub fn is_morphing(&self) -> bool {
        self.animations_enabled && self.morph_elapsed < self.morph_duration
    }

    pub fn target_size_dip(&self) -> (f32, f32) {
        (self.to_w.max(2.0), self.to_h.max(2.0))
    }

    pub fn collapsed_base_size_dip(&self) -> (f32, f32) {
        let mut w = if self.line_mode {
            self.collapsed_width_dip.clamp(24.0, 600.0)
        } else {
            self.collapsed_width_dip.clamp(
                if self.notch_mode { 72.0 } else { 48.0 },
                self.collapsed_length_limit.max(72.0),
            )
        };
        let mut h = if self.line_mode {
            self.collapsed_height_dip.clamp(2.0, 8.0)
        } else {
            self.collapsed_height_dip.clamp(24.0, 64.0)
        };
        if matches!(self.edge, crate::ScreenEdge::Left | crate::ScreenEdge::Right) {
            std::mem::swap(&mut w, &mut h);
            if !self.line_mode {
                w = self.collapsed_side_depth;
            }
        }
        (w, h)
    }

    pub fn capsule_position(&self) -> f32 {
        let t = quartic_ease_out((self.capsule_elapsed / self.capsule_duration).clamp(0.0, 1.0));
        self.capsule_from + (self.capsule_to - self.capsule_from) * t
    }

    pub fn set_expanded(&mut self, expanded: bool) {
        self.hover_dwell_sec = 0.0;
        self.leave_grace_sec = 0.0;
        if self.expanded == expanded {
            return;
        }
        self.expanded = expanded;
        self.sync_geometry_targets();
    }

    pub fn set_hovered(&mut self, hovered: bool) {
        if self.hovered == hovered {
            return;
        }
        self.hovered = hovered;
        if hovered {
            self.leave_grace_sec = 0.0;
            // Instant zero-delay hover expansion matching BrimDeck default (0 ms expand delay)
            if self.hover_to_expand && !self.expanded && self.expand_delay_ms == 0 {
                self.set_expanded(true);
                return;
            }
        } else {
            self.hover_dwell_sec = 0.0;
            if self.expanded && self.collapse_delay_ms == 0 {
                self.set_expanded(false);
                return;
            }
        }
        if !self.expanded {
            self.sync_geometry_targets();
        }
    }

    /// BrimDeck-style configurable hover expand & leave collapse.
    /// Pass `hold = true` while a button is held or a slider/panel is being dragged.
    pub fn step_hover_auto(&mut self, dt_sec: f32, hold: bool) -> bool {
        if hold {
            self.hover_dwell_sec = 0.0;
            self.leave_grace_sec = 0.0;
            return false;
        }
        let dt = dt_sec.clamp(0.0, 0.05);
        if !self.expanded && self.hovered && self.hover_to_expand {
            let need = self.expand_delay_ms as f32 / 1000.0;
            self.hover_dwell_sec += dt;
            if self.hover_dwell_sec >= need {
                self.set_expanded(true);
            }
            return true;
        }
        if self.expanded && !self.hovered {
            let need = self.collapse_delay_ms as f32 / 1000.0;
            self.leave_grace_sec += dt;
            if self.leave_grace_sec >= need {
                self.set_expanded(false);
            }
            return true;
        }
        self.hover_dwell_sec = 0.0;
        self.leave_grace_sec = 0.0;
        false
    }

    /// Switches active page smoothly WITHOUT triggering any click ripple.
    pub fn switch_page(&mut self, target: PageKind, via_wheel: bool) {
        if target == self.current_page || !self.visible_pages().contains(&target) {
            return;
        }
        let prev = self.current_page;
        let prev_idx = self.visible_index(prev);
        let next_idx = self.visible_index(target);
        let dir = if next_idx > prev_idx { 1.0 } else { -1.0 };
        let duration = if !self.animations_enabled {
            0.001
        } else if via_wheel {
            0.175
        } else {
            0.210
        };
        let current_capsule = self.capsule_position();

        self.current_page = target;
        if self.animations_enabled {
            self.transition = Some(PageTransition {
                from: prev,
                to: target,
                direction: dir,
                elapsed_sec: 0.0,
                duration_sec: duration,
            });
        } else {
            self.transition = None;
        }
        self.capsule_from = current_capsule;
        self.capsule_to = next_idx as f32;
        self.capsule_elapsed = if self.animations_enabled {
            0.0
        } else {
            duration
        };
        self.capsule_duration = duration;
        self.sync_geometry_targets();
    }

    pub fn step_page_wheel(&mut self, delta_steps: isize) {
        if delta_steps == 0 {
            return;
        }
        if !self.expanded {
            self.set_expanded(true);
            return;
        }
        let len = self.visible_pages_vec.len();
        if len == 0 {
            return;
        }
        let cur = self.visible_index(self.current_page) as isize;
        let next_idx = (cur + delta_steps).clamp(0, (len - 1) as isize) as usize;
        if next_idx == cur as usize {
            return;
        }
        let next_page = self.visible_pages_vec[next_idx];
        self.switch_page(next_page, true);
    }

    /// Explicit click ripple ONLY (never called by `switch_page`).
    pub fn trigger_click_ripple(&mut self, u: f32, v: f32) {
        if self.ripples.len() >= 2 {
            self.ripples.remove(0);
        }
        self.ripples.push(ClickRipple::new(u, v));
    }

    /// Converts up to 2 live click ripples to BrimDeck `WaterRipple.hlsl` `(u, v, front, amp)`.
    pub fn ripple_uniforms(&self) -> [[f32; 4]; 2] {
        let mut out = [[0.0_f32; 4]; 2];
        for (idx, r) in self.ripples.iter().take(2).enumerate() {
            let p = r.progress();
            let front = p.powf(0.78) * 1.15;
            let amp = (1.0 - p).powf(1.55) * (p * 14.0).min(1.0) * r.strength;
            out[idx] = [r.origin_u, r.origin_v, front, amp];
        }
        out
    }

    pub fn cycle_theme(&mut self) -> ThemeKind {
        self.theme = self.theme.next();
        self.theme
    }

    pub fn set_drag_suspended(&mut self, suspended: bool) {
        self.drag_suspended = suspended;
    }

    pub fn set_live_audio(&mut self, active: bool, levels: [f32; 6]) {
        self.audio_active = active;
        self.audio_levels = levels;
    }

    pub fn wants_live_refraction(&self) -> bool {
        self.theme.is_glass()
            && !self.drag_suspended
            && (!self.expanded || self.expanded_refraction)
    }

    fn sync_geometry_targets(&mut self) {
        let across = matches!(self.edge, crate::ScreenEdge::Left | crate::ScreenEdge::Right);
        // Notch stays anchored flush with flat top + concave shoulders (on Top/Bottom) in BOTH collapsed & expanded states.
        // Capsule and Line NEVER morph into a Notch — they stay floating rounded cards with 0 shoulders!
        let uses_notch_shape = self.notch_mode && !self.line_mode && !across;
        let t_shoulder = if uses_notch_shape { 16.0 } else { 0.0 };

        let (mut tw, mut th, tr_bot, texp) = if self.expanded {
            let (w, h) = self.page_size(self.current_page);
            (w, h, Self::EXPANDED_RADIUS, 1.0)
        } else if self.line_mode {
            let height = self.collapsed_height_dip.clamp(2.0, 8.0);
            (
                self.collapsed_width_dip.clamp(24.0, 600.0),
                height,
                height * 0.5,
                0.0,
            )
        } else {
            let hover_boost = if self.hovered { 8.0 } else { 0.0 };
            let ch = self.collapsed_height_dip.clamp(24.0, 64.0);
            let h = ch + if self.hovered { 1.5 } else { 0.0 };
            (
                self.collapsed_width_dip.clamp(
                    if self.notch_mode { 72.0 } else { 48.0 },
                    self.collapsed_length_limit.max(72.0),
                ) + hover_boost,
                h,
                h * 0.5,
                0.0,
            )
        };

        if !self.expanded && across {
            std::mem::swap(&mut tw, &mut th);
            if !self.line_mode {
                tw = self.collapsed_side_depth;
            }
        }

        let tr_top = if uses_notch_shape {
            0.0
        } else {
            tr_bot.min(th * 0.5).min(tw * 0.5)
        };
        let t_compact_alpha = if self.expanded || self.line_mode {
            0.0
        } else {
            1.0
        };
        let t_compact_scale = if self.expanded || self.line_mode {
            0.94
        } else {
            1.0
        };
        let t_expanded_alpha = if self.expanded { 1.0 } else { 0.0 };

        if (self.to_w - tw).abs() < 0.05
            && (self.to_h - th).abs() < 0.05
            && (self.to_r_top - tr_top).abs() < 0.05
            && (self.to_r_bot - tr_bot).abs() < 0.05
            && (self.to_shoulder - t_shoulder).abs() < 0.05
            && (self.to_exp - texp).abs() < 0.005
            && (self.to_compact_alpha - t_compact_alpha).abs() < 0.005
        {
            if !self.animations_enabled {
                self.settle_geometry();
            }
            return;
        }

        let was_open_target = self.to_exp > 0.5;
        let now_open_target = texp > 0.5;
        let turning = was_open_target != now_open_target;
        let style_changed = (self.to_shoulder - t_shoulder).abs() > 0.5
            || (!turning && !now_open_target && (self.to_r_top - tr_top).abs() > 2.0);
        let in_flight = self.morph_elapsed < self.morph_duration;

        // If a collapsed content-width change arrives mid-closing, update destination smoothly without restarting.
        if !turning && !now_open_target && !style_changed && in_flight && self.morph_kind == MorphKind::Closing {
            self.to_w = tw;
            self.to_h = th;
            self.to_r_top = tr_top;
            self.to_r_bot = tr_bot;
            self.to_shoulder = t_shoulder;
            return;
        }

        let prev_to_w = self.to_w;
        let prev_to_h = self.to_h;

        self.from_w = self.cur_w;
        self.from_h = self.cur_h;
        self.from_r_top = self.cur_r_top;
        self.from_r_bot = self.cur_r_bot;
        self.from_shoulder = self.cur_shoulder;
        self.from_compact_alpha = self.cur_compact_alpha;
        self.from_compact_scale = self.cur_compact_scale;
        self.from_expanded_alpha = self.cur_expanded_alpha;
        self.from_exp = self.expand_progress;

        self.to_w = tw;
        self.to_h = th;
        self.to_r_top = tr_top;
        self.to_r_bot = tr_bot;
        self.to_shoulder = t_shoulder;
        self.to_compact_alpha = t_compact_alpha;
        self.to_compact_scale = t_compact_scale;
        self.to_expanded_alpha = t_expanded_alpha;
        self.to_exp = texp;

        if !self.animations_enabled || self.anim_duration_ms <= 16 {
            self.morph_duration = 0.001;
            self.settle_geometry();
            return;
        }

        let base = (self.anim_duration_ms as f32 / 1000.0).clamp(0.10, 1.0);
        // Exact BrimDeck `PanelMotion.RemainingShare`: proportional duration on mid-flight redirect.
        let remaining_share = if turning && in_flight {
            let rw = (self.cur_w - tw).abs() / (prev_to_w - tw).abs().max(1.0);
            let rh = (self.cur_h - th).abs() / (prev_to_h - th).abs().max(1.0);
            rw.max(rh).clamp(0.40, 1.0)
        } else {
            1.0
        };
        self.morph_redirected = turning && in_flight;
        if turning && now_open_target {
            self.morph_kind = MorphKind::Opening;
            self.morph_duration = (base * remaining_share).max(0.10);
        } else if turning && !now_open_target {
            self.morph_kind = MorphKind::Closing;
            self.morph_duration = (base * 0.75 * remaining_share).max(0.09);
        } else if style_changed {
            self.morph_kind = MorphKind::StyleMorph;
            self.morph_duration = (base * 1.3).clamp(0.18, 0.50);
        } else if now_open_target {
            self.morph_kind = MorphKind::Reshaping;
            let page_dur = self.transition.map_or(0.210, |tr| tr.duration_sec);
            self.morph_duration = page_dur.clamp(0.14, 0.25);
        } else {
            // Collapsed content-width/depth changes (e.g. lyric auto-width): silky Dynamic Island glide.
            self.morph_kind = MorphKind::CompactResize;
            let delta = (self.cur_w - tw).abs().max((self.cur_h - th).abs());
            self.morph_duration = (0.20 + (delta / 240.0).clamp(0.0, 1.0) * 0.24).clamp(0.20, 0.44);
        }
        self.morph_elapsed = 0.0;
        self.morph_just_started = true;
    }

    pub fn tick(&mut self, dt_sec: f32) -> bool {
        self.tick_motion(dt_sec,true)
    }
    /// Host cadence: a music wave still advances but is not a window/layout
    /// animation, so it cannot indefinitely postpone background quota scans.
    pub fn tick_panel(&mut self,dt_sec:f32)->bool{self.tick_motion(dt_sec,false)}
    fn tick_motion(&mut self,dt_sec:f32,include_wave:bool)->bool {
        if !self.animations_enabled {
            self.sync_geometry_targets();
            self.transition = None;
            self.ripples.clear();
            self.capsule_elapsed = self.capsule_duration;
            self.refraction_mix = if self.wants_live_refraction() {
                1.0
            } else {
                0.0
            };
            let sound = self.audio_active || self.demo_audio_active;
            self.audio_levels = if sound { [0.35; 6] } else { [0.0; 6] };
            self.wave.opacity = if !self.expanded && sound { 1.0 } else { 0.0 };
            self.wave.phase = 0.0;
            self.wave.energy = if sound { 0.35 } else { 0.0 };
            self.wave.levels = self.audio_levels;
            return false;
        }
        // Frame-0 wake guard: waking from idle sleep must never jump 50ms into a fresh morph.
        let dt = if self.morph_just_started {
            self.morph_just_started = false;
            dt_sec.clamp(0.0, 0.016)
        } else {
            dt_sec.clamp(0.0, 0.05)
        };
        let mut active = false;

        if self.morph_elapsed < self.morph_duration {
            self.morph_elapsed = (self.morph_elapsed + dt).min(self.morph_duration);
            let raw = (self.morph_elapsed / self.morph_duration.max(0.001)).clamp(0.0, 1.0);

            let (shell_e, corner_e, shoulder_e, compact_e, expanded_e) = match self.morph_kind {
                MorphKind::Opening => {
                    // Exact BrimDeck Opening choreography (`MainWindow.xaml.cs:1021-1085`):
                    // Shell opens on `Curves.Bounce`, corners/shoulders on `Soft.Out`,
                    // Compact exits in 0..15%, Expanded enters unscaled as one atomic fade in 12..80%.
                    let shell = soft_bounce(raw);
                    let shape = soft_out(raw);
                    let compact = soft_out(track_progress(raw, 0.0, 0.15));
                    let expanded = soft_out(track_progress(raw, 0.12, 0.80));
                    (shell, shape, shape, compact, expanded)
                }
                MorphKind::Closing => {
                    // Exact BrimDeck Closing choreography (`MainWindow.xaml.cs:1086-1128`):
                    // Expanded leaves first (0..30%), shell glides shut on `Soft.Drawer` from 12%
                    // (0% on mid-flight redirect), compact settles in 62..100%.
                    let expanded = soft_out(track_progress(raw, 0.0, 0.30));
                    let surface_start = if self.morph_redirected { 0.0 } else { 0.12 };
                    let shell = soft_drawer(track_progress(raw, surface_start, 1.0));
                    let compact = soft_out(track_progress(raw, 0.62, 1.0));
                    (shell, shell, shell, compact, expanded)
                }
                MorphKind::StyleMorph => {
                    // Exact BrimDeck StyleMorph turn-taking (Notch <-> Capsule):
                    let shell = soft_out(raw);
                    let into_shoulders = self.to_shoulder > self.from_shoulder + 0.5;
                    let out_of_shoulders = self.from_shoulder > self.to_shoulder + 0.5;
                    let corner = if out_of_shoulders {
                        soft_out(track_progress(raw, 0.30, 0.70))
                    } else if into_shoulders {
                        soft_out(track_progress(raw, 0.0, 0.40))
                    } else {
                        shell
                    };
                    let shoulder = if into_shoulders {
                        soft_out(track_progress(raw, 0.40, 1.0))
                    } else if out_of_shoulders {
                        soft_out(track_progress(raw, 0.0, 0.30))
                    } else {
                        shell
                    };
                    let compact = soft_out(track_progress(raw, 0.55, 1.0));
                    (shell, corner, shoulder, compact, shell)
                }
                MorphKind::Reshaping => {
                    // Exact BrimDeck `PageReshapeEase`: QuarticEase Out
                    let e = quartic_ease_out(raw);
                    (e, e, e, e, e)
                }
                MorphKind::CompactResize => {
                    // Silky `Soft.Drawer` (cubic-bezier(0.32, 0.72, 0, 1)) for collapsed width/lyric transitions
                    let e = soft_drawer(raw);
                    (e, e, e, e, e)
                }
            };

            let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
            self.cur_w = lerp(self.from_w, self.to_w, shell_e).max(2.0);
            self.cur_h = lerp(self.from_h, self.to_h, shell_e).max(2.0);
            self.cur_r_top = lerp(self.from_r_top, self.to_r_top, corner_e);
            self.cur_r_bot = lerp(self.from_r_bot, self.to_r_bot, corner_e);
            self.cur_shoulder = lerp(self.from_shoulder, self.to_shoulder, shoulder_e);
            self.cur_compact_alpha = lerp(self.from_compact_alpha, self.to_compact_alpha, compact_e);
            self.cur_compact_scale = lerp(self.from_compact_scale, self.to_compact_scale, compact_e);
            self.cur_expanded_alpha = lerp(self.from_expanded_alpha, self.to_expanded_alpha, expanded_e);
            self.expand_progress = lerp(self.from_exp, self.to_exp, shell_e).clamp(0.0, 1.0);

            if self.morph_elapsed < self.morph_duration {
                active = true;
            } else {
                self.settle_geometry();
            }
        }

        if let Some(mut tr) = self.transition {
            tr.elapsed_sec += dt;
            if tr.elapsed_sec >= tr.duration_sec {
                self.transition = None;
            } else {
                self.transition = Some(tr);
                active = true;
            }
        }

        if self.capsule_elapsed < self.capsule_duration {
            self.capsule_elapsed = (self.capsule_elapsed + dt).min(self.capsule_duration);
            if self.capsule_elapsed < self.capsule_duration {
                active = true;
            }
        }

        self.ripples.retain_mut(|r| r.advance(dt));
        if !self.ripples.is_empty() {
            active = true;
        }

        let target_refraction = if self.wants_live_refraction() {
            1.0
        } else {
            0.0
        };
        if (self.refraction_mix - target_refraction).abs() > 0.005 {
            let speed = if self.drag_suspended { 24.0 } else { 10.0 };
            self.refraction_mix +=
                (target_refraction - self.refraction_mix) * (dt * speed).min(1.0);
            if (self.refraction_mix - target_refraction).abs() <= 0.005 {
                self.refraction_mix = target_refraction;
            } else {
                active = true;
            }
        }

        let mut levels = self.audio_levels;
        let sound_on = self.audio_active || self.demo_audio_active;
        if !self.audio_active && self.demo_audio_active {
            self.demo_clock_sec += dt;
            for (i, slot) in levels.iter_mut().enumerate() {
                let f = self.demo_clock_sec * (2.6 + i as f32 * 0.7) + i as f32 * 1.1;
                *slot = (0.35 + 0.48 * (f.sin() * 0.5 + 0.5) * ((f * 0.63).cos() * 0.5 + 0.5))
                    .clamp(0.08, 0.96);
            }
        }
        let wave_moving=self.wave.step(dt, self.expanded, sound_on, &levels);
        active||(include_wave&&wave_moving)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn music_wave_does_not_mark_the_native_panel_as_a_layout_animation(){
        let mut state=IslandState::new(ThemeKind::Dark,false,false);for _ in 0..200{state.tick(0.016);}
        state.set_live_audio(true,[0.5;6]);assert!(!state.tick_panel(0.016));assert!(state.wave.is_visible());assert!(state.tick(0.016));
    }

    #[test]
    fn default_visible_pages_are_six_and_exclude_music() {
        let state = IslandState::new(ThemeKind::Glass, true, false);
        assert_eq!(state.visible_pages(), &PageKind::DEFAULT_VISIBLE);
        assert!(!state.visible_pages().contains(&PageKind::Music));
        assert_eq!(state.current_page, PageKind::Controls);
    }

    #[test]
    fn zero_delay_hover_expands_immediately() {
        let mut state = IslandState::new(ThemeKind::Glass, true, false);
        state.set_hovered(true);
        assert!(
            state.expanded,
            "0ms expand_delay_ms must expand immediately on hover"
        );
        state.tick(0.016);
        assert!(
            state.metrics().width_dip > 420.0,
            "QuarticEase Out must jump open significantly on frame 1"
        );
    }

    #[test]
    fn enabling_and_disabling_music_page_falls_back_safely() {
        let mut state = IslandState::new(ThemeKind::Glass, true, false);
        state.set_music_page_enabled(true);
        assert!(state.visible_pages().contains(&PageKind::Music));
        state.switch_page(PageKind::Music, false);
        assert_eq!(state.current_page, PageKind::Music);
        state.set_music_page_enabled(false);
        assert_eq!(state.current_page, PageKind::Controls);
    }

    #[test]
    fn page_switch_never_triggers_click_ripple() {
        let mut state = IslandState::new(ThemeKind::Glass, true, false);
        state.set_expanded(true);
        state.switch_page(PageKind::Monitor, false);
        state.switch_page(PageKind::Agents, true);
        assert!(state.ripples.is_empty());
        assert_eq!(state.current_page, PageKind::Agents);
        assert!(state.transition.is_some());
    }

    #[test]
    fn click_triggers_ripple_and_settles_to_zero_fps_idle() {
        let mut state = IslandState::new(ThemeKind::Glass, true, false);
        state.trigger_click_ripple(0.5, 0.5);
        assert_eq!(state.ripples.len(), 1);
        let mut still_running = true;
        for _ in 0..120 {
            still_running = state.tick(0.016);
        }
        assert!(state.ripples.is_empty());
        assert!(!still_running, "idle state must settle to 0 FPS");
    }

    #[test]
    fn wheel_step_clamps_at_edge_pages() {
        let mut state = IslandState::new(ThemeKind::Glass, true, false);
        state.set_expanded(true);
        // Already at leftmost page (Controls): scrolling left stays on Controls
        state.step_page_wheel(-1);
        assert_eq!(state.current_page, PageKind::Controls);
        // Scroll all the way to rightmost page (Assistant) and verify scrolling right stays there
        for _ in 0..10 {
            state.step_page_wheel(1);
        }
        assert_eq!(state.current_page, PageKind::Assistant);
        state.step_page_wheel(1);
        assert_eq!(state.current_page, PageKind::Assistant);
    }

    fn settle(state: &mut IslandState) {
        for _ in 0..100 {
            state.tick(0.016);
        }
    }

    #[test]
    fn configured_page_size_is_used_for_expansion_and_return_visits() {
        let mut state = IslandState::new(ThemeKind::Dark, false, false);
        state.set_page_sizes(&[(PageKind::Controls, 820.0, 340.0)]);
        state.set_expanded(true);
        settle(&mut state);
        assert_eq!(
            (state.metrics().width_dip, state.metrics().height_dip),
            (820.0, 340.0)
        );
        state.switch_page(PageKind::Hub, false);
        settle(&mut state);
        assert_eq!(state.metrics().width_dip, 620.0);
        state.switch_page(PageKind::Controls, false);
        settle(&mut state);
        assert_eq!(state.metrics().height_dip, 340.0);
        state.set_page_size(PageKind::Controls, 780.0, 290.0, true);
        assert_eq!(
            (state.metrics().width_dip, state.metrics().height_dip),
            (780.0, 290.0)
        );
    }

    #[test]
    fn held_pointer_prevents_collapse_then_leave_closes_click_mode() {
        let mut state = IslandState::new(ThemeKind::Dark, false, false);
        state.hover_to_expand = false;
        state.set_expanded(true);
        for _ in 0..60 {
            state.step_hover_auto(0.016, true);
        }
        assert!(state.expanded);
        state.step_hover_auto(0.03, false);
        assert!(state.expanded);
        for _ in 0..3 {
            state.step_hover_auto(0.02, false);
        }
        assert!(!state.expanded);
    }

    #[test]
    fn returning_inside_resets_leave_grace() {
        let mut state = IslandState::new(ThemeKind::Dark, false, false);
        state.set_hovered(true);
        state.set_hovered(false);
        state.step_hover_auto(0.04, false);
        state.set_hovered(true);
        state.step_hover_auto(0.04, false);
        assert!(state.expanded);
        state.set_hovered(false);
        state.step_hover_auto(0.04, false);
        assert!(state.expanded);
    }

    #[test]
    fn compact_width_updates_do_not_restart_expanded_morph() {
        let mut state = IslandState::new(ThemeKind::Dark, false, false);
        state.set_expanded(true);
        for i in 0..30 {
            state.set_compact_width(260.0 + i as f32);
            state.tick(0.016);
        }
        assert_eq!(state.expand_progress(), 1.0);
        assert!(!state.set_compact_width(289.0));
        state.set_expanded(false);
        settle(&mut state);
        assert_eq!(state.metrics().width_dip, 289.0);
    }

    #[test]
    fn animations_off_updates_geometry_immediately() {
        let mut state = IslandState::new(ThemeKind::Dark, false, false);
        state.apply_motion_prefs(false, 260, 0, 0, 42.0);
        state.set_expanded(true);
        assert_eq!(state.metrics().width_dip, 800.0);
        state.set_expanded(false);
        assert_eq!(state.metrics().height_dip, 42.0);
    }

    #[test]
    fn capsule_expands_as_floating_rounded_card_never_notch() {
        let mut state = IslandState::new(ThemeKind::Dark, false, false);
        state.apply_compact_style(crate::CompactStyle::Capsule, 220.0);
        state.settle_geometry();
        assert_eq!(state.metrics().shoulder_dip, 0.0);
        assert!(state.metrics().radius_top_dip > 10.0);
        state.set_expanded(true);
        for _ in 0..30 {
            state.tick(0.016);
            let m = state.metrics();
            assert_eq!(m.shoulder_dip, 0.0, "Capsule expansion must never grow Notch shoulders");
            assert!(m.radius_top_dip >= 15.0, "Capsule expansion must keep rounded top corners");
        }
        assert_eq!(state.metrics().radius_top_dip, IslandState::EXPANDED_RADIUS);
        assert_eq!(state.metrics().radius_bottom_dip, IslandState::EXPANDED_RADIUS);
    }

    #[test]
    fn notch_keeps_flat_top_and_shoulders_and_closing_fades_expanded_first() {
        let mut state = IslandState::new(ThemeKind::Dark, false, false);
        state.apply_compact_style(crate::CompactStyle::Notch, 238.0);
        state.settle_geometry();
        assert_eq!(state.metrics().shoulder_dip, 16.0);
        assert_eq!(state.metrics().radius_top_dip, 0.0);
        state.set_expanded(true);
        settle(&mut state);
        assert_eq!(state.metrics().shoulder_dip, 16.0);
        assert_eq!(state.metrics().radius_top_dip, 0.0);
        assert_eq!(state.expanded_alpha(), 1.0);
        assert_eq!(state.compact_alpha(), 0.0);
        state.set_expanded(false);
        // After ~35% of closing duration, expanded content is already gone while compact hasn't popped in early
        for _ in 0..5 {
            state.tick(0.016);
        }
        assert!(state.expanded_alpha() < 0.05, "Closing must fade expanded content first");
        assert!(state.compact_alpha() < 0.05, "Closing must wait before revealing compact content");
        settle(&mut state);
        assert_eq!(state.compact_alpha(), 1.0);
        assert_eq!(state.expanded_alpha(), 0.0);
    }

    #[test]
    fn wake_from_idle_clamps_frame_zero_and_midflight_redirect_closes_immediately() {
        let mut state = IslandState::new(ThemeKind::Dark, false, false);
        state.set_expanded(true);
        // Simulate waking from a 100ms idle sleep: frame 0 must clamp dt <= 16ms instead of jumping 50ms!
        state.tick(0.100);
        assert!(
            state.expand_progress() < 0.45,
            "Frame 0 after idle must not leap past 45% (got {})",
            state.expand_progress()
        );
        // Advance to mid-flight, then redirect to Closing: shell must start closing immediately (0% delay)
        state.tick(0.032);
        let mid_w = state.metrics().width_dip;
        state.set_expanded(false);
        state.tick(0.016);
        assert!(
            state.metrics().width_dip < mid_w,
            "Mid-flight redirect to Closing must begin shrinking immediately on frame 1"
        );
    }
}
