use crate::physics::{ClickRipple, Spring1D, WaveDissolveState, quartic_ease_out};
use crate::theme::ThemeKind;

/// The 7 Glint modules matching user spec:
/// 6 enabled by default (Controls, Monitor, Hub, Usage, Agents, Assistant)
/// + 1 retained & disabled by default (Music).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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

    /// Faithful BrimDeck expanded dimensions per page (matching ControlGrid 800×300, Monitor/Hub 780, Usage/Agents 760).
    pub fn expanded_size_dip(self) -> (f32, f32) {
        match self {
            PageKind::Controls => (800.0, 300.0),
            PageKind::Monitor => (780.0, 336.0),
            PageKind::Hub => (780.0, 316.0),
            PageKind::Usage => (760.0, 290.0),
            PageKind::Agents => (760.0, 290.0),
            PageKind::Assistant => (680.0, 260.0),
            PageKind::Music => (560.0, 224.0),
        }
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

pub struct IslandState {
    pub theme: ThemeKind,
    pub expanded: bool,
    pub hovered: bool,
    pub music_page_enabled: bool,
    pub notch_mode: bool,
    pub line_mode: bool,
    pub collapsed_width_dip: f32,
    pub current_page: PageKind,
    pub transition: Option<PageTransition>,

    width_spring: Spring1D,
    height_spring: Spring1D,
    radius_spring: Spring1D,
    expand_progress: f32,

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
    pub const COLLAPSED_HEIGHT: f32 = 34.0;
    pub const COLLAPSED_RADIUS: f32 = 17.0;
    pub const EXPANDED_RADIUS: f32 = 22.0;
    pub const MAX_CANVAS_WIDTH: f32 = 960.0;
    pub const MAX_CANVAS_HEIGHT: f32 = 380.0;

    pub fn new(theme: ThemeKind, expanded_refraction: bool, music_page_enabled: bool) -> Self {
        Self {
            theme,
            expanded: false,
            hovered: false,
            music_page_enabled,
            notch_mode: false,
            line_mode: false,
            collapsed_width_dip: Self::COLLAPSED_WIDTH,
            current_page: PageKind::Controls,
            transition: None,
            width_spring: Spring1D::new(Self::COLLAPSED_WIDTH, 420.0, 36.0),
            height_spring: Spring1D::new(Self::COLLAPSED_HEIGHT, 420.0, 36.0),
            radius_spring: Spring1D::new(Self::COLLAPSED_RADIUS, 420.0, 36.0),
            expand_progress: 0.0,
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

    pub fn visible_pages(&self) -> &'static [PageKind] {
        PageKind::visible_pages(self.music_page_enabled)
    }

    pub fn visible_index(&self, page: PageKind) -> usize {
        self.visible_pages()
            .iter()
            .position(|&p| p == page)
            .unwrap_or(0)
    }

    pub fn set_music_page_enabled(&mut self, enabled: bool) {
        if self.music_page_enabled == enabled {
            return;
        }
        self.music_page_enabled = enabled;
        if !enabled && self.current_page == PageKind::Music {
            self.switch_page(PageKind::Controls, false);
        } else {
            let idx = self.visible_index(self.current_page) as f32;
            self.capsule_from = idx;
            self.capsule_to = idx;
            self.capsule_elapsed = self.capsule_duration;
        }
    }

    pub fn apply_compact_style(&mut self, style: crate::config::CompactStyle, width_dip: f32) {
        self.notch_mode = style == crate::config::CompactStyle::Notch;
        self.line_mode = style == crate::config::CompactStyle::Line;
        self.collapsed_width_dip = width_dip.clamp(220.0, 460.0);
        self.sync_geometry_targets();
    }

    pub fn metrics(&self) -> IslandMetrics {
        let w = self.width_spring.value.max(80.0);
        let h = self.height_spring.value.max(4.0);
        let r_bot = self.radius_spring.value.clamp(2.0, h * 0.5);
        let r_top = if self.notch_mode { 0.0 } else { r_bot };
        let shoulder_dip = if self.notch_mode && !self.line_mode { 16.0 } else { 0.0 };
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
        } else {
            self.hover_dwell_sec = 0.0;
        }
        if !self.expanded {
            self.sync_geometry_targets();
        }
    }

    /// BrimDeck-style hover dwell (140 ms to expand) & leave grace (300 ms to collapse).
    /// Pass `hold = true` while dragging sliders or while Settings window is open.
    pub fn step_hover_auto(&mut self, dt_sec: f32, hold: bool) -> bool {
        if !self.hover_to_expand || hold {
            self.hover_dwell_sec = 0.0;
            self.leave_grace_sec = 0.0;
            return false;
        }
        let dt = dt_sec.clamp(0.0, 0.05);
        if !self.expanded && self.hovered {
            self.hover_dwell_sec += dt;
            if self.hover_dwell_sec >= 0.14 {
                self.set_expanded(true);
            }
            return true;
        }
        if self.expanded && !self.hovered {
            self.leave_grace_sec += dt;
            if self.leave_grace_sec >= 0.30 {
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
        let duration = if via_wheel { 0.17 } else { 0.21 };
        let current_capsule = self.capsule_position();

        self.current_page = target;
        self.transition = Some(PageTransition {
            from: prev,
            to: target,
            direction: dir,
            elapsed_sec: 0.0,
            duration_sec: duration,
        });
        self.capsule_from = current_capsule;
        self.capsule_to = next_idx as f32;
        self.capsule_elapsed = 0.0;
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
        let pages = self.visible_pages();
        let cur = self.visible_index(self.current_page) as isize;
        let next_idx = (cur + delta_steps).rem_euclid(pages.len() as isize) as usize;
        self.switch_page(pages[next_idx], true);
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
        if self.expanded {
            let (w, h) = self.current_page.expanded_size_dip();
            self.width_spring.set_target(w);
            self.height_spring.set_target(h);
            self.radius_spring.set_target(Self::EXPANDED_RADIUS);
        } else if self.line_mode {
            self.width_spring.set_target(120.0);
            self.height_spring.set_target(5.0);
            self.radius_spring.set_target(2.5);
        } else {
            let hover_boost = if self.hovered { 12.0 } else { 0.0 };
            self.width_spring
                .set_target(self.collapsed_width_dip.clamp(220.0, 460.0) + hover_boost);
            self.height_spring
                .set_target(Self::COLLAPSED_HEIGHT + if self.hovered { 2.0 } else { 0.0 });
            self.radius_spring.set_target(Self::COLLAPSED_RADIUS);
        }
    }

    pub fn tick(&mut self, dt_sec: f32) -> bool {
        let dt = dt_sec.clamp(0.0, 0.05);
        let mut active = false;

        active |= self.width_spring.step(dt);
        active |= self.height_spring.step(dt);
        active |= self.radius_spring.step(dt);

        let exp_target = if self.expanded { 1.0 } else { 0.0 };
        if (self.expand_progress - exp_target).abs() > 0.002 {
            let speed = if self.expanded { 9.5 } else { 11.5 };
            self.expand_progress += (exp_target - self.expand_progress) * (dt * speed).min(1.0);
            if (self.expand_progress - exp_target).abs() <= 0.002 {
                self.expand_progress = exp_target;
            } else {
                active = true;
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
        active |= self.wave.step(dt, self.expanded, sound_on, &levels);

        active
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_visible_pages_are_six_and_exclude_music() {
        let state = IslandState::new(ThemeKind::Glass, true, false);
        assert_eq!(state.visible_pages(), &PageKind::DEFAULT_VISIBLE);
        assert!(!state.visible_pages().contains(&PageKind::Music));
        assert_eq!(state.current_page, PageKind::Controls);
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
    fn wheel_step_wraps_across_active_pages() {
        let mut state = IslandState::new(ThemeKind::Glass, true, false);
        state.set_expanded(true);
        state.step_page_wheel(-1);
        assert_eq!(state.current_page, PageKind::Assistant);
        state.step_page_wheel(1);
        assert_eq!(state.current_page, PageKind::Controls);
    }
}
