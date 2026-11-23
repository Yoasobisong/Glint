use crate::physics::{ClickRipple, Spring1D, WaveDissolveState, quartic_ease_out};
use crate::theme::ThemeKind;

/// The 7 Glint modules:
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

    pub fn subtitle(self) -> &'static str {
        match self {
            PageKind::Controls => "快捷开关 · 音量亮度滑块 · 外设电量圆环（M2 接入）",
            PageKind::Monitor => "四层响应式硬件总览 · 点击详情 · 双列进程表（M3 接入）",
            PageKind::Hub => "剪贴板历史 · 文件暂存拖放 · LocalSend 局域网传（M4 接入）",
            PageKind::Usage => "Claude / Codex / Cursor / Antigravity 配额与账单（M3 接入）",
            PageKind::Agents => "独立水滴玻璃球 · 多 Agent 实时状态监听（M2 接入）",
            PageKind::Assistant => "全新小助手占位 · 不照搬旧版 · 预留快捷键流与语音接口",
            PageKind::Music => "SMTC 播放控制与专辑封面（默认关闭，可在设置开启）",
        }
    }

    pub fn expanded_size_dip(self) -> (f32, f32) {
        match self {
            PageKind::Controls => (528.0, 256.0),
            PageKind::Monitor => (680.0, 344.0),
            PageKind::Hub => (620.0, 316.0),
            PageKind::Usage => (610.0, 304.0),
            PageKind::Agents => (520.0, 252.0),
            PageKind::Assistant => (464.0, 232.0),
            PageKind::Music => (496.0, 212.0),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct IslandMetrics {
    pub width_dip: f32,
    pub height_dip: f32,
    pub radius_dip: f32,
}

/// Active directional cross-fade + slide transition between two pages.
#[derive(Debug, Clone, Copy)]
pub struct PageTransition {
    pub from: PageKind,
    pub to: PageKind,
    /// `+1.0` when moving right (next page), `-1.0` when moving left.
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
    pub current_page: PageKind,
    pub transition: Option<PageTransition>,

    // Unified smooth reshape geometry (in DIP)
    width_spring: Spring1D,
    height_spring: Spring1D,
    radius_spring: Spring1D,
    expand_progress: f32,

    // Header active tab capsule glide (in visible tab index coordinates)
    capsule_from: f32,
    capsule_to: f32,
    capsule_elapsed: f32,
    capsule_duration: f32,

    // Click-only liquid water ripples (NEVER triggered on page switches!)
    pub ripples: Vec<ClickRipple>,

    // Collapsed-only audio wave + smooth ~180ms dissolve on expand
    pub wave: WaveDissolveState,

    // Drag / suppression blend factor: 1.0 = full GPU refraction, 0.0 = fallback frosted glass
    pub refraction_mix: f32,
    pub drag_suspended: bool,
    pub expanded_refraction: bool,

    // Demo/live audio activity toggle (replaced by real WASAPI levels in M2)
    pub demo_audio_active: bool,
    demo_clock_sec: f32,
}

impl IslandState {
    pub const COLLAPSED_WIDTH: f32 = 228.0;
    pub const COLLAPSED_HEIGHT: f32 = 36.0;
    pub const COLLAPSED_RADIUS: f32 = 18.0;
    pub const EXPANDED_RADIUS: f32 = 26.0;
    pub const MAX_CANVAS_WIDTH: f32 = 720.0;
    pub const MAX_CANVAS_HEIGHT: f32 = 388.0;

    pub fn new(theme: ThemeKind, expanded_refraction: bool, music_page_enabled: bool) -> Self {
        Self {
            theme,
            expanded: false,
            hovered: false,
            music_page_enabled,
            current_page: PageKind::Controls,
            transition: None,
            width_spring: Spring1D::new(Self::COLLAPSED_WIDTH, 390.0, 34.0),
            height_spring: Spring1D::new(Self::COLLAPSED_HEIGHT, 390.0, 34.0),
            radius_spring: Spring1D::new(Self::COLLAPSED_RADIUS, 390.0, 34.0),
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

    pub fn metrics(&self) -> IslandMetrics {
        IslandMetrics {
            width_dip: self.width_spring.value.max(120.0),
            height_dip: self.height_spring.value.max(30.0),
            radius_dip: self
                .radius_spring
                .value
                .clamp(12.0, self.height_spring.value * 0.5),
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
        if !self.expanded {
            self.sync_geometry_targets();
        }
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
        if self.ripples.len() >= 3 {
            self.ripples.remove(0);
        }
        self.ripples.push(ClickRipple::new(u, v));
    }

    pub fn cycle_theme(&mut self) -> ThemeKind {
        self.theme = self.theme.next();
        self.theme
    }

    pub fn set_drag_suspended(&mut self, suspended: bool) {
        self.drag_suspended = suspended;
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
        } else {
            let hover_boost = if self.hovered { 14.0 } else { 0.0 };
            self.width_spring
                .set_target(Self::COLLAPSED_WIDTH + hover_boost);
            self.height_spring
                .set_target(Self::COLLAPSED_HEIGHT + if self.hovered { 2.0 } else { 0.0 });
            self.radius_spring.set_target(Self::COLLAPSED_RADIUS);
        }
    }

    /// Advances all animations by `dt_sec`. Returns `true` if another frame is needed,
    /// or `false` when completely idle (enabling 0 FPS / 0.0% CPU sleep).
    pub fn tick(&mut self, dt_sec: f32) -> bool {
        let dt = dt_sec.clamp(0.0, 0.05);
        let mut active = false;

        active |= self.width_spring.step(dt);
        active |= self.height_spring.step(dt);
        active |= self.radius_spring.step(dt);

        let exp_target = if self.expanded { 1.0 } else { 0.0 };
        if (self.expand_progress - exp_target).abs() > 0.002 {
            let speed = if self.expanded { 9.0 } else { 11.0 };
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

        let mut levels = [0.0_f32; 6];
        if self.demo_audio_active {
            self.demo_clock_sec += dt;
            for (i, slot) in levels.iter_mut().enumerate() {
                let f = self.demo_clock_sec * (2.6 + i as f32 * 0.7) + i as f32 * 1.1;
                *slot = (0.35 + 0.48 * (f.sin() * 0.5 + 0.5) * ((f * 0.63).cos() * 0.5 + 0.5))
                    .clamp(0.08, 0.96);
            }
        }
        active |= self
            .wave
            .step(dt, self.expanded, self.demo_audio_active, &levels);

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
