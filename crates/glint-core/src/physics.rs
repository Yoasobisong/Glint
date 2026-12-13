/// Unified `QuarticEase Out` curve (`1 - (1 - t)^4`) matching BrimDeck `PageReshapeEase`.
#[inline]
pub fn quartic_ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    1.0 - inv * inv * inv * inv
}

/// Smooth `CubicEase Out` (`1 - (1 - t)^3`) for crisp opacity & micro-scale handoffs.
#[inline]
pub fn cubic_ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    1.0 - inv * inv * inv
}

/// Evaluates a standard CSS/WPF cubic-bezier `(x1, y1, x2, y2)` at normalized time `x ∈ [0, 1]`.
/// Uses Newton-Raphson with guaranteed bisection fallback for exact `Soft.Out` / `Soft.Drawer` parity.
#[inline]
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let ax = 3.0 * x1 - 3.0 * x2 + 1.0;
    let bx = 3.0 * x2 - 6.0 * x1;
    let cx = 3.0 * x1;
    let sample_x = |u: f32| ((ax * u + bx) * u + cx) * u;
    let deriv_x = |u: f32| (3.0 * ax * u + 2.0 * bx) * u + cx;

    let mut u = x;
    for _ in 0..6 {
        let err = sample_x(u) - x;
        if err.abs() < 1e-6 {
            break;
        }
        let d = deriv_x(u);
        if d.abs() < 1e-6 {
            break;
        }
        u = (u - err / d).clamp(0.0, 1.0);
    }
    if (sample_x(u) - x).abs() > 1e-5 {
        let mut lo = 0.0_f32;
        let mut hi = 1.0_f32;
        u = x;
        for _ in 0..14 {
            let v = sample_x(u);
            if (v - x).abs() < 1e-6 {
                break;
            }
            if v < x {
                lo = u;
            } else {
                hi = u;
            }
            u = 0.5 * (lo + hi);
        }
    }
    let ay = 3.0 * y1 - 3.0 * y2 + 1.0;
    let by = 3.0 * y2 - 6.0 * y1;
    let cy = 3.0 * y1;
    ((ay * u + by) * u + cy) * u
}

/// Exact BrimDeck `Soft.Out` (`cubic-bezier(0.22, 0.80, 0.28, 1.0)`).
#[inline]
pub fn soft_out(t: f32) -> f32 {
    cubic_bezier(0.22, 0.80, 0.28, 1.0, t)
}

/// Exact BrimDeck `Soft.InOut` (`cubic-bezier(0.45, 0.0, 0.25, 1.0)`).
#[inline]
pub fn soft_in_out(t: f32) -> f32 {
    cubic_bezier(0.45, 0.0, 0.25, 1.0, t)
}

/// Exact BrimDeck `Soft.Drawer` (`cubic-bezier(0.32, 0.72, 0.0, 1.0)`):
/// smooth departure and whisper-soft arrival into the collapsed pill.
#[inline]
pub fn soft_drawer(t: f32) -> f32 {
    cubic_bezier(0.32, 0.72, 0.0, 1.0, t)
}

/// Exact BrimDeck `BrimDeck.Core.Curves.Bounce`:
/// underdamped harmonic spring (`damping = 0.91`, `decay = 6.2`) normalized so `f(0) = 0`, `f(1) = 1`.
/// Opens ~50% by `t = 0.105` and ~90% by `t = 0.31`, with a subtle ~0.32% elastic give at rest.
#[inline]
pub fn soft_bounce(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    const DECAY: f32 = 6.2;
    // damping = 0.91 -> omega = (DECAY / damping) * sqrt(1 - damping^2) = 2.8235374
    const OMEGA: f32 = 2.823_537_4;
    // path(1.0) = 1 - exp(-6.2) * cos(2.8235374) = 1.0019257
    const END: f32 = 1.001_925_7;
    (1.0 - (-DECAY * x).exp() * (OMEGA * x).cos()) / END
}

/// Exact BrimDeck `BrimDeck.Core.Curves.Follow` (`1.5 * x - 0.5 * x^3`).
#[inline]
pub fn soft_follow(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    1.5 * x - 0.5 * x * x * x
}

/// Compatibility alias for BrimDeck `soft_bounce` organic opening curve.
#[inline]
pub fn spring_ease_out(t: f32) -> f32 {
    soft_bounce(t)
}

/// Compatibility alias for BrimDeck `Soft.Drawer` closing curve.
#[inline]
pub fn drawer_ease(t: f32) -> f32 {
    soft_drawer(t)
}

/// Maps normalized global animation progress `t ∈ [0, 1]` onto sub-interval `[start, end]`.
#[inline]
pub fn track_progress(t: f32, start: f32, end: f32) -> f32 {
    let span = (end - start).max(0.0001);
    ((t - start) / span).clamp(0.0, 1.0)
}

/// Exact BrimDeck `BrimDeck.Core.Eased` cubic Hermite interpolator:
/// launches cleanly at 1.5x average speed, lands softly with zero overshoot, and preserves
/// live velocity smoothly when retargeted mid-flight (used by PowerMode segmented capsule,
/// 2nd-layer popup dimming, and smooth control transitions).
#[derive(Debug, Clone, Copy)]
pub struct EasedValue {
    from: f32,
    to: f32,
    speed: f32,
    elapsed: f32,
    duration: f32,
}

impl EasedValue {
    pub const DEFAULT_SEC: f32 = 0.42;
    pub const CHOOSE_SEC: f32 = 0.315; // BrimDeck Soft.Choose = Eased.Seconds * 0.75
    const LAUNCH: f32 = 1.5;
    const FASTEST: f32 = 3.0;
    const UNSEEN: f32 = 0.0035;

    pub const fn new(initial: f32, duration_sec: f32) -> Self {
        Self {
            from: initial,
            to: initial,
            speed: 0.0,
            elapsed: duration_sec,
            duration: duration_sec,
        }
    }

    pub fn snap(&mut self, value: f32) {
        self.from = value;
        self.to = value;
        self.speed = 0.0;
        self.elapsed = self.duration;
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    pub fn is_moving(&self) -> bool {
        self.duration > 0.001 && self.elapsed < self.duration
    }

    pub fn value(&self) -> f32 {
        if !self.is_moving() {
            return self.to;
        }
        let s = (self.elapsed / self.duration).clamp(0.0, 1.0);
        let s2 = s * s;
        let s3 = s2 * s;
        (2.0 * s3 - 3.0 * s2 + 1.0) * self.from
            + (s3 - 2.0 * s2 + s) * self.duration * self.speed
            + (3.0 * s2 - 2.0 * s3) * self.to
    }

    fn current_speed(&self) -> f32 {
        if !self.is_moving() {
            return 0.0;
        }
        let s = (self.elapsed / self.duration).clamp(0.0, 1.0);
        let s2 = s * s;
        let d = self.duration;
        (6.0 * s2 - 6.0 * s) * self.from / d
            + (3.0 * s2 - 4.0 * s + 1.0) * self.speed
            + (6.0 * s - 6.0 * s2) * self.to / d
    }

    /// Sets a new destination; returns `true` if the value is now animating.
    pub fn set(&mut self, target: f32, motion: bool, duration_sec: f32) -> bool {
        let target = if target.is_finite() { target } else { 0.0 };
        let moving = self.is_moving();
        if (target - self.to).abs() < 1e-5 && !moving {
            return false;
        }
        if !motion || duration_sec <= 0.001 {
            self.duration = duration_sec.max(0.001);
            self.snap(target);
            return false;
        }
        if (target - self.to).abs() < 1e-5 {
            return true;
        }
        let cur = self.value();
        let dist = target - cur;
        let prev_speed = if moving { self.current_speed() } else { 0.0 };
        let d = duration_sec.max(0.01);
        self.duration = d;
        if dist.abs() < Self::UNSEEN && !moving {
            self.snap(target);
            return false;
        }
        let carried = if moving && dist.abs() > 1e-5 {
            prev_speed * d / dist
        } else {
            0.0
        };
        self.speed = carried.max(Self::LAUNCH).clamp(0.0, Self::FASTEST) * dist / d;
        self.from = cur;
        self.to = target;
        self.elapsed = 0.0;
        true
    }

    /// Advances by `dt_sec`; returns `true` while still moving.
    pub fn step(&mut self, dt_sec: f32) -> bool {
        if !self.is_moving() {
            return false;
        }
        self.elapsed = (self.elapsed + dt_sec.clamp(0.0, 0.05)).min(self.duration);
        if self.elapsed >= self.duration {
            self.from = self.to;
            self.speed = 0.0;
            false
        } else {
            true
        }
    }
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
            // BrimDeck: 42-ms attack / 135-ms release, 90-ms average energy.
            self.opacity = (self.opacity + dt * 4.8).min(1.0);
            let mut sum = 0.0_f32;
            for i in 0..6 {
                let t = if target_levels[i].is_finite(){target_levels[i].clamp(0.0, 1.0)}else{0.0};
                let blend=1.0-(-dt/if t>self.levels[i]{0.042}else{0.135}).exp();
                self.levels[i] += (t - self.levels[i]) * blend;
                sum += self.levels[i];
            }
            self.energy += (sum/6.0 - self.energy) * (1.0-(-dt/0.09).exp());
            self.phase += dt;
            true
        } else if self.opacity > 0.004 {
            // Smooth ~180 ms dissolve + recede into bottom rim on expand or pause
            self.opacity = (self.opacity - dt * if expanded{5.6}else{4.2}).max(0.0);
            let decay = (1.0 - dt * if expanded{9.5}else{6.5}).max(0.0);
            for l in &mut self.levels {
                *l *= decay;
            }
            self.energy *= decay;
            self.phase += dt*0.65;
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
    fn brimdeck_curves_match_reference_kinematics() {
        assert_eq!(soft_bounce(0.0), 0.0);
        assert_eq!(soft_bounce(1.0), 1.0);
        // 50% open by ~10.5%, ~90% by 31%, tiny <=0.4% give, exact landing at 1.0
        assert!((soft_bounce(0.105) - 0.50).abs() < 0.02);
        assert!((soft_bounce(0.31) - 0.90).abs() < 0.02);
        let peak = (0..=100).map(|i| soft_bounce(i as f32 / 100.0)).fold(0.0_f32, f32::max);
        assert!(peak >= 1.0 && peak <= 1.005, "unexpected bounce peak {peak}");

        assert_eq!(soft_out(0.0), 0.0);
        assert_eq!(soft_out(1.0), 1.0);
        // At u=0.5, x=0.3125 -> y=0.80; at x=0.5, u~0.68 -> y~0.936
        assert!((soft_out(0.3125) - 0.80).abs() < 1e-4);
        assert!(soft_out(0.5) > 0.90 && soft_out(0.5) < 0.96);

        assert_eq!(soft_drawer(0.0), 0.0);
        assert_eq!(soft_drawer(1.0), 1.0);
        // At u=0.5, x=0.375*0.32+0.125=0.245 -> y=0.375*(0.72+1.0)+0.125=0.77
        assert!((soft_drawer(0.245) - 0.77).abs() < 1e-4);
        assert!(soft_drawer(0.5) > 0.90 && soft_drawer(0.5) < 0.99);
        assert!((soft_follow(0.5) - 0.6875).abs() < 1e-4);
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
