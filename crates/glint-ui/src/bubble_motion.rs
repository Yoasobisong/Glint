//! Pure visual choreography (Preset 3 · 轻快啵弹):
//! Smooth semicircular island cap stretches gently outward while squeezing out a small round
//! droplet that inflates from 28% -> 100% through a real GPU C2-cubic SDF concave liquid neck,
//! snaps cleanly with dual elastic recoil on BOTH island and droplet, supports consecutive
//! domino slot shifting (1 -> 2 -> 3), and melts smoothly back into the island on exit.
use std::f32::consts::PI;

pub(crate) const BIRTH_DURATION: f32 = 0.64;
pub(crate) const EXIT_DURATION: f32 = 0.34;
pub(crate) const SLOT_SHIFT_DURATION: f32 = 0.38;

const SNAP_P: f32 = 0.54;
const BULGE_BASE: f32 = 4.2;
const BREATH_BASE: f32 = 0.8;
const RECOIL_BASE: f32 = -3.6;
const K_CUBIC_BASE: f32 = 3.3;
const BLOOM_OVERSHOOT: f32 = 0.10;
const OVERSHOOT_X_BASE: f32 = 3.8;
const STRETCH_MAX: f32 = 0.12;
const JIGGLE_AMP: f32 = 0.095;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct IslandDeform {
    /// Elastic outward stretch (+) / snap-back recoil (-) on the dock-facing cap (DIP).
    pub dock_delta_dip: f32,
    /// Subtle uniform thickness breath (DIP, keeps capsule caps pure semicircular).
    pub height_breath_dip: f32,
    /// Peak liquid cap reflection glow (0..1).
    pub rim_glow: f32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct BubblePose {
    pub cx: f32,
    pub cy: f32,
    pub radius: f32,
    pub sx: f32,
    pub sy: f32,
    pub birth: f32,
    /// GPU C2-cubic `sminCubic` fillet depth in DIP (`> 0.04` while tethered to island).
    pub blend_k: f32,
    /// Island cap pigment reflection intensity while tethered (`0..1`).
    pub rim_glow: f32,
    /// Smooth D2D `organic_fluid` interior overlay factor (`0..1`).
    pub overlay_alpha: f32,
    pub impact: f32,
    /// This orb's elastic island cap delta contribution (DIP).
    pub island_delta: f32,
    /// This orb's subtle uniform thickness breath contribution (DIP).
    pub island_breath: f32,
}

fn smooth(a: f32, b: f32, t: f32) -> f32 {
    let p = ((t - a) / (b - a)).clamp(0.0, 1.0);
    p * p * (3.0 - 2.0 * p)
}

fn ease_out_cubic(x: f32) -> f32 {
    let t = x.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn ease_in_out_cubic(x: f32) -> f32 {
    let t = x.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) * 0.5
    }
}

impl BubblePose {
    pub fn resting(cx: f32, cy: f32, radius: f32) -> Self {
        Self {
            cx,
            cy,
            radius,
            sx: 1.0,
            sy: 1.0,
            birth: 1.0,
            blend_k: 0.0,
            rim_glow: 0.0,
            overlay_alpha: 1.0,
            impact: 0.0,
            island_delta: 0.0,
            island_breath: 0.0,
        }
    }

    pub fn contains(&self, x: f32, y: f32, padding: f32) -> bool {
        let rx = (self.radius * self.sx + padding).max(0.5);
        let ry = (self.radius * self.sy + padding).max(0.5);
        ((x - self.cx) / rx).powi(2) + ((y - self.cy) / ry).powi(2) <= 1.0
    }
}

/// Evaluates Preset 3 (`轻快啵弹`) small-to-big C2 liquid-drip extrusion out of the island edge.
pub(crate) fn blow_bubble(
    x: f32,
    y: f32,
    r: f32,
    edge_x: f32,
    p: f32,
    _slot: f32,
    left: bool,
) -> BubblePose {
    if p >= 1.0 {
        return BubblePose::resting(x, y, r);
    }
    let p = p.clamp(0.0, 1.0);
    let direction = if left { -1.0 } else { 1.0 };
    let unit = (r / 17.5).clamp(0.85, 1.35);

    let bulge = BULGE_BASE * unit;
    let breath = BREATH_BASE * unit;
    let recoil = RECOIL_BASE * unit;
    let k_cubic = K_CUBIC_BASE * unit;
    let overshoot_x = OVERSHOOT_X_BASE * unit;

    // 1. Island pure capsule elastic stretch + snap-back recoil (never distorts endcaps).
    let pull = smooth(0.0, 0.36, p) * (1.0 - smooth(0.47, SNAP_P + 0.03, p));
    let snap_t = ((p - SNAP_P) / (1.0 - SNAP_P)).clamp(0.0, 1.0);
    let island_snap = if p > SNAP_P {
        (snap_t * PI * 2.4).sin() * (-snap_t * 4.5).exp() * recoil
    } else {
        0.0
    };
    let island_delta = pull * bulge + island_snap;
    let island_breath = pull * breath + island_snap * 0.16;

    // 2. Droplet radius: genuinely grows from small round bead (0.28R) -> 0.92R -> 1.10R bloom -> 1.0R.
    let grow_t = (p / SNAP_P).clamp(0.0, 1.0);
    let base_scale = 0.28 + 0.64 * (0.30 * grow_t + 0.70 * ease_in_out_cubic(grow_t));
    let snap_bloom = if p > SNAP_P - 0.02 {
        let bt = ((p - SNAP_P) / 0.44).clamp(0.0, 1.0);
        0.08 * smooth(SNAP_P - 0.02, SNAP_P + 0.08, p)
            + (bt * PI * 2.4).sin() * (-bt * 4.6).exp() * BLOOM_OVERSHOOT
    } else {
        0.0
    };
    let r_scale = (base_scale + snap_bloom).clamp(0.26, 1.13);
    let radius = r * r_scale;

    // 3. Strictly monotonic droplet center X during tether -> crisp elastic spring settle after snap.
    let dist_to_target = (x - edge_x).abs().max(r * 1.1);
    let start_x = edge_x - direction * (6.0 * unit);
    let snap_x = edge_x + direction * (24.5 * unit).min(dist_to_target * 0.92);
    let cx = if p <= SNAP_P {
        let t = (p / SNAP_P).clamp(0.0, 1.0);
        start_x + (snap_x - start_x) * (0.48 * ease_out_cubic(t) + 0.52 * t.powf(1.15))
    } else {
        let fly = ((p - SNAP_P) / (1.0 - SNAP_P)).clamp(0.0, 1.0);
        let spring_fly = 1.0 - (-fly * 6.5).exp() * (fly * PI * 2.05).cos();
        snap_x + (x - snap_x) * spring_fly + direction * (fly * PI).sin() * overshoot_x * (1.0 - fly)
    };

    // 4. Subtle volume-preserving squash & stretch (round & glossy throughout).
    let pull_stretch =
        smooth(0.14, 0.48, p) * (1.0 - smooth(0.49, SNAP_P + 0.03, p)) * STRETCH_MAX;
    let post_snap = if p > SNAP_P {
        -(snap_t * PI * 2.8).sin() * (-snap_t * 4.8).exp() * JIGGLE_AMP
    } else {
        0.0
    };
    let sx = (1.0 + pull_stretch + post_snap).clamp(0.88, 1.18);
    let sy = 1.0 / sx;

    // 5. C2 cubic smin fillet depth k (strictly narrower than droplet -> concave hourglass neck).
    let size_factor = (0.38 + 0.68 * r_scale).clamp(0.38, 1.0);
    let bridge_gate = smooth(0.04, 0.16, p) * (1.0 - smooth(0.47, SNAP_P + 0.01, p));
    let blend_k = k_cubic * size_factor * bridge_gate;
    let rim_glow = smooth(0.0, 0.22, p) * (1.0 - smooth(0.48, 0.72, p));
    let overlay_alpha = smooth(0.06, 0.20, p);

    BubblePose {
        cx,
        cy: y,
        radius,
        sx,
        sy,
        birth: p,
        blend_k,
        rim_glow,
        overlay_alpha,
        impact: 0.0,
        island_delta,
        island_breath,
    }
}

/// Evaluates reverse liquid absorption when a docked orb finishes and melts back into the island.
pub(crate) fn absorb_bubble(
    start_x: f32,
    y: f32,
    r: f32,
    edge_x: f32,
    exit_p: f32,
    left: bool,
) -> BubblePose {
    let p = exit_p.clamp(0.0, 1.0);
    let direction = if left { -1.0 } else { 1.0 };
    let unit = (r / 17.5).clamp(0.85, 1.35);
    let adjacent = (start_x - edge_x).abs() <= r * 2.6 + 14.0;

    if !adjacent {
        // Outer slots (slot 1 / 2) glide softly inward and shrink cleanly without jumping over slot 0.
        let ease = ease_in_out_cubic(p);
        let r_scale = (1.0 - 0.72 * smooth(0.15, 0.96, p)).clamp(0.24, 1.0);
        return BubblePose {
            cx: start_x - direction * (r * 0.65) * ease,
            cy: y,
            radius: r * r_scale,
            sx: 1.0 + 0.08 * (p * PI).sin(),
            sy: 1.0 / (1.0 + 0.08 * (p * PI).sin()),
            birth: 1.0,
            blend_k: 0.0,
            rim_glow: 0.0,
            overlay_alpha: 1.0 - smooth(0.55, 0.96, p),
            impact: 0.0,
            island_delta: 0.0,
            island_breath: 0.0,
        };
    }

    let bulge = BULGE_BASE * unit;
    let k_cubic = K_CUBIC_BASE * unit;
    let pull = ease_in_out_cubic(p);

    let r_scale = (1.0 - 0.70 * smooth(0.32, 0.96, p)).clamp(0.30, 1.0);
    let radius = r * r_scale;

    let reach = smooth(0.18, 0.48, p) * (1.0 - smooth(0.56, 0.78, p)) * (bulge * 0.72);
    let gulp_t = ((p - 0.62) / 0.38).clamp(0.0, 1.0);
    let gulp = if p > 0.62 {
        (gulp_t * PI * 2.2).sin() * (-gulp_t * 4.6).exp() * (3.4 * unit)
    } else {
        0.0
    };
    let island_delta = reach + gulp;
    let island_breath = reach * 0.18 - gulp * 0.22;

    let end_x = edge_x + direction * (island_delta - 6.5 * unit);
    let cx = start_x + (end_x - start_x) * pull;

    let size_factor = (0.45 + 0.55 * r_scale).clamp(0.45, 1.0);
    let blend_k = k_cubic
        * 1.05
        * size_factor
        * smooth(0.16, 0.40, p)
        * (1.0 - smooth(0.84, 0.98, p));
    let stretch = smooth(0.18, 0.54, p) * (1.0 - smooth(0.72, 1.0, p)) * 0.15;
    let sx = 1.0 + stretch;
    let sy = 1.0 / sx;
    let rim_glow = smooth(0.20, 0.58, p) * (1.0 - smooth(0.80, 1.0, p));
    let overlay_alpha = 1.0 - smooth(0.74, 0.94, p);

    BubblePose {
        cx,
        cy: y,
        radius,
        sx,
        sy,
        birth: 1.0,
        blend_k,
        rim_glow,
        overlay_alpha,
        impact: 0.0,
        island_delta,
        island_breath,
    }
}

/// Adds subtle velocity-aligned squash-and-stretch while an existing orb domino-slides
/// outward to make room for a newly squeezed orb (`1 -> 2 -> 3`).
pub(crate) fn apply_slot_slide_stretch(pose: &mut BubblePose, slot_delta_abs: f32) {
    let travel = (slot_delta_abs.clamp(0.0, 1.0) * PI).sin();
    let v_stretch = travel * 0.085;
    if v_stretch > 0.001 {
        pose.sx = (pose.sx * (1.0 + v_stretch)).clamp(0.86, 1.22);
        pose.sy = 1.0 / pose.sx;
    }
}

pub(crate) fn couple_bubbles(poses: &mut [BubblePose]) {
    let original = poses.to_vec();
    for (i, new) in original.iter().enumerate() {
        if new.birth <= 0.26 || new.birth >= 1.0 {
            continue;
        }
        for (j, old) in original.iter().enumerate() {
            if i == j || old.birth < new.birth + 0.06 {
                continue;
            }
            let sum = (new.radius + old.radius).max(1.0);
            let dx = new.cx - old.cx;
            let dy = new.cy - old.cy;
            let contact = smooth(1.18, 0.24, dx.hypot(dy) / sum)
                * smooth(0.26, 0.43, new.birth)
                * (1.0 - smooth(0.86, 1.0, new.birth));
            if contact < 0.001 {
                continue;
            }
            let bend = if i % 2 == 0 { -1.0 } else { 1.0 };
            poses[j].cx -= dx / sum * old.radius * 0.14 * contact;
            poses[j].cy += bend * old.radius * 0.08 * contact;
            let squash = 1.0 - 0.07 * contact;
            poses[j].sx *= squash;
            poses[j].sy /= squash;
            poses[j].impact = (poses[j].impact + contact * 0.8).min(1.0);
            poses[i].cy -= bend * new.radius * 0.10 * contact;
            let stretch = 1.0 + 0.08 * contact;
            poses[i].sx *= stretch;
            poses[i].sy /= stretch;
            poses[i].impact = (poses[i].impact + contact * 0.45).min(1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn squeeze_out_grows_small_to_big_with_c2_bridge_island_recoil_and_clean_settle() {
        let early = blow_bubble(127.5, 20.0, 17.5, 100.0, 0.16, 0.0, false);
        let mid = blow_bubble(127.5, 20.0, 17.5, 100.0, 0.36, 0.0, false);
        let snap = blow_bubble(127.5, 20.0, 17.5, 100.0, 0.62, 0.0, false);
        let rest = blow_bubble(127.5, 20.0, 17.5, 100.0, 1.0, 0.0, false);

        // Small -> big growth + active C2 liquid bridge + outward island stretch
        assert!(early.radius < mid.radius && mid.radius < 17.5);
        assert!(early.blend_k > 0.5 && mid.blend_k > early.blend_k);
        assert!(mid.island_delta > 2.0);
        // Strictly monotonic X during tether
        assert!(early.cx < mid.cx && mid.cx < snap.cx);
        // Post-snap: bridge detached, island recoiling inward, droplet blooming past 1.0R
        assert_eq!(snap.blend_k, 0.0);
        assert!(snap.island_delta < 0.0);
        assert!(snap.radius > 17.5);
        // Settled rest pose exact
        assert_eq!(
            (rest.cx, rest.cy, rest.radius, rest.sx, rest.sy, rest.blend_k, rest.island_delta),
            (127.5, 20.0, 17.5, 1.0, 1.0, 0.0, 0.0)
        );
    }

    #[test]
    fn reverse_absorption_forms_c2_bridge_and_shrinks_back_into_island() {
        let start = absorb_bubble(127.5, 20.0, 17.5, 100.0, 0.02, false);
        let mid = absorb_bubble(127.5, 20.0, 17.5, 100.0, 0.45, false);
        let end = absorb_bubble(127.5, 20.0, 17.5, 100.0, 0.96, false);
        assert!(mid.blend_k > 1.0 && mid.island_delta > 0.5);
        assert!(end.radius < mid.radius && mid.radius < start.radius);
        assert!(end.cx < start.cx && end.overlay_alpha < 0.1);
    }

    #[test]
    fn mirrored_dock_and_ellipse_hits_follow_the_actual_shape() {
        let a = blow_bubble(127.5, 20.0, 17.5, 100.0, 0.50, 0.0, false);
        let b = blow_bubble(72.5, 20.0, 17.5, 100.0, 0.50, 0.0, true);
        assert!((a.cx + b.cx - 200.0).abs() < 0.001);
        assert!((a.island_delta - b.island_delta).abs() < 0.001);
        assert!((a.blend_k - b.blend_k).abs() < 0.001);
        assert!(a.contains(a.cx, a.cy, 0.0));
        assert!(!a.contains(a.cx + a.radius * a.sx, a.cy + a.radius * a.sy, 0.0));
    }

    #[test]
    fn volume_preserving_stretch_stays_smooth_everywhere() {
        for i in 0..=100 {
            let p = blow_bubble(127.5, 20.0, 17.5, 100.0, i as f32 / 100.0, 0.0, false);
            assert!((p.sx * p.sy - 1.0).abs() < 0.001);
            assert!(p.radius > 0.0);
        }
    }
}
