/// Unified `QuarticEase Out` curve (`1 - (1 - t)^4`) used across shell reshape,
/// header capsule glide, and cross-page transitions so all parts move as one organism.
#[inline]
pub fn quartic_ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    1.0 - inv * inv * inv * inv
}

/// Critically/slightly under-damped 1D spring for organic pill & droplet motion.
#[derive(Debug, Clone, Copy)]
pub struct Spring1D {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub stiffness: f32,
    pub damping: f32,
}

impl Spring1D {
    pub const fn new(initial: f32, stiffness: f32, damping: f32) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
            stiffness,
            damping,
        }
    }

    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    /// Advances the spring in stable substeps; returns `true` if still in motion.
    pub fn step(&mut self, dt_sec: f32) -> bool {
        let dt = dt_sec.clamp(0.0, 0.05);
        if dt <= 0.0 {
            return !self.is_settled();
        }
        // 2 substeps prevent overshoot at 60Hz with stiff springs
        let h = dt * 0.5;
        for _ in 0..2 {
            let force = (self.target - self.value) * self.stiffness;
            let drag = self.velocity * self.damping;
            self.velocity += (force - drag) * h;
            self.value += self.velocity * h;
        }
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }

    #[inline]
    pub fn is_settled(&self) -> bool {
        (self.target - self.value).abs() < 0.08 && self.velocity.abs() < 0.35
    }
}

/// Liquid water ripple triggered strictly by explicit user clicks (never page switches).
#[derive(Debug, Clone, Copy)]
pub struct ClickRipple {
    /// Origin in normalized island UV `[0, 1]`.
    pub origin_u: f32,
    pub origin_v: f32,
    pub elapsed_sec: f32,
    pub duration_sec: f32,
    pub strength: f32,
}

impl ClickRipple {
    pub const DEFAULT_DURATION: f32 = 0.56;

    pub fn new(origin_u: f32, origin_v: f32) -> Self {
        Self {
            origin_u: origin_u.clamp(0.0, 1.0),
            origin_v: origin_v.clamp(0.0, 1.0),
            elapsed_sec: 0.0,
            duration_sec: Self::DEFAULT_DURATION,
            strength: 1.0,
        }
    }

    pub fn progress(&self) -> f32 {
        (self.elapsed_sec / self.duration_sec).clamp(0.0, 1.0)
    }

    pub fn advance(&mut self, dt_sec: f32) -> bool {
        self.elapsed_sec += dt_sec.max(0.0);
        self.elapsed_sec < self.duration_sec
    }
}

/// Governs the LocalSend-style audio plasma wave strictly on the collapsed pill,
/// with a smooth ~180 ms fade + recede dissolve when expanding the dock.
#[derive(Debug, Clone)]
pub struct WaveDissolveState {
    pub opacity: f32,
    pub phase: f32,
    pub energy: f32,
    pub levels: [f32; 6],
}

impl Default for WaveDissolveState {
    fn default() -> Self {
        Self {
            opacity: 0.0,
            phase: 0.0,
            energy: 0.0,
            levels: [0.0; 6],
        }
    }
}

impl WaveDissolveState {
    /// Updates wave state.
    /// - When `expanded` is `true`, the wave smoothly dissolves over ~180 ms and recedes into the bottom rim.
    /// - When `expanded` is `false` and `audio_active` is `true`, it blooms cleanly.
    /// Returns `true` if another animation frame is required.
    pub fn step(
        &mut self,
        dt_sec: f32,
        expanded: bool,
        audio_active: bool,
        target_levels: &[f32; 6],
    ) -> bool {
        let dt = dt_sec.clamp(0.0, 0.05);
        let wants_wave = !expanded && audio_active;

        if wants_wave {
            // Smooth bloom in (~160 ms)
            self.opacity = (self.opacity + dt * 6.2).min(1.0);
            let mut peak = 0.0_f32;
            let blend = (dt * 14.0).min(1.0);
            for i in 0..6 {
                let t = target_levels[i].clamp(0.0, 1.0);
                self.levels[i] += (t - self.levels[i]) * blend;
                peak = peak.max(self.levels[i]);
            }
            self.energy += (peak - self.energy) * (dt * 10.0).min(1.0);
            self.phase = (self.phase + dt * (2.6 + self.energy * 3.4)) % std::f32::consts::TAU;
            true
        } else if self.opacity > 0.004 {
            // Smooth ~180 ms dissolve + recede into bottom rim on expand or pause
            self.opacity = (self.opacity - dt * 5.6).max(0.0);
            let decay = (1.0 - dt * 9.5).max(0.0);
            for l in &mut self.levels {
                *l *= decay;
            }
            self.energy *= decay;
            self.phase = (self.phase + dt * 2.2) % std::f32::consts::TAU;
            if self.opacity <= 0.004 {
                self.opacity = 0.0;
                self.energy = 0.0;
                self.levels = [0.0; 6];
                false
            } else {
                true
            }
        } else {
            self.opacity = 0.0;
            false
        }
    }

    pub fn is_visible(&self) -> bool {
        self.opacity > 0.004
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quartic_ease_out_is_monotone_and_bounded() {
        assert_eq!(quartic_ease_out(0.0), 0.0);
        assert_eq!(quartic_ease_out(1.0), 1.0);
        assert!(quartic_ease_out(0.5) > 0.9);
    }

    #[test]
    fn wave_dissolves_smoothly_in_about_180ms_when_expanded() {
        let mut wave = WaveDissolveState::default();
        let active_levels = [0.4, 0.7, 0.9, 0.8, 0.6, 0.5];
        for _ in 0..20 {
            wave.step(0.016, false, true, &active_levels);
        }
        assert!(wave.opacity > 0.95);
        assert!(wave.energy > 0.5);

        // Expand dock: after ~100ms still visibly fading (not a hard cut), after ~220ms fully gone
        for _ in 0..6 {
            wave.step(0.016, true, true, &active_levels);
        }
        assert!(wave.opacity > 0.25 && wave.opacity < 0.75);

        for _ in 0..10 {
            wave.step(0.016, true, true, &active_levels);
        }
        assert!(!wave.is_visible());
        assert_eq!(wave.opacity, 0.0);
    }
}
