//! Dynamic Island style Bluetooth connection notice with localized ambient glow,
//! wireless sonar pulse ripples, smooth cross-fade from "Connected" to battery dial,
//! and continuous battery interpolation (never snapping or resetting when real charge arrives).
use std::collections::BTreeSet;
use std::f32::consts::{FRAC_PI_2, TAU};

use glint_core::{
    AppSnapshot, Color4, CompactPart, CompactStyle, DeviceBattery, GlintConfig, ScreenEdge,
    ThemePalette,
};
use glint_render::{DeviceGlyph, TextAlign, TextStyle, UiPainter};

use crate::RectDip;

const BASE_SHOWN: f32 = 3.8;
const MAX_SHOWN: f32 = 5.4;
const LATE_SETTLE_TAIL: f32 = 1.55;
const OUT: f32 = 0.34;
const CHARGE_MIX_DUR: f32 = 0.34;
const INITIAL_FILL_DELAY: f32 = 0.24;
const INITIAL_FILL_DUR: f32 = 0.78;
const UPDATE_TWEEN_DUR: f32 = 0.48;

#[derive(Debug, Clone)]
struct Notice {
    key: String,
    device: DeviceBattery,
    elapsed: f32,
    duration: f32,
    has_charge: bool,
    charge_mix: f32,
    display_pct: f32,
    tween_from: f32,
    tween_to: f32,
    tween_t: f32,
    tween_dur: f32,
}

impl Notice {
    fn new(key: String, device: DeviceBattery) -> Self {
        let has_charge = device.percent <= 100;
        let target = if has_charge {
            device.percent as f32
        } else {
            0.0
        };
        Self {
            key,
            device,
            elapsed: 0.0,
            duration: BASE_SHOWN,
            has_charge,
            // If charge is already known on arrival, go straight to the battery dial without
            // ghosting "已连接" behind it; only cross-fade when charge arrives later.
            charge_mix: if has_charge { 1.0 } else { 0.0 },
            display_pct: 0.0,
            tween_from: 0.0,
            tween_to: target,
            tween_t: -INITIAL_FILL_DELAY,
            tween_dur: INITIAL_FILL_DUR,
        }
    }

    fn apply_device_update(&mut self, device: DeviceBattery) {
        let incoming_known = device.percent <= 100;
        if incoming_known {
            let new_target = device.percent as f32;
            if !self.has_charge {
                // First real battery reading arrived after "已连接": cross-fade in and sweep cleanly from 0%.
                self.has_charge = true;
                self.tween_from = 0.0;
                self.tween_to = new_target;
                self.tween_t = if self.elapsed < INITIAL_FILL_DELAY {
                    self.elapsed - INITIAL_FILL_DELAY
                } else {
                    0.0
                };
                self.tween_dur = INITIAL_FILL_DUR;
                self.extend_for_late_reading();
            } else if (new_target - self.tween_to).abs() >= 0.5 {
                // Real battery updated mid-notice (e.g. from cached reading): glide seamlessly
                // from current displayed value to the new target without snapping or resetting to 0%.
                self.tween_from = self.display_pct;
                self.tween_to = new_target;
                self.tween_t = 0.0;
                self.tween_dur = UPDATE_TWEEN_DUR;
                self.extend_for_late_reading();
            }
        }
        self.device = device;
    }

    fn extend_for_late_reading(&mut self) {
        // Only extend if the exit fade hasn't already begun, and always cap total notice length.
        if self.elapsed < self.duration - OUT && self.duration - self.elapsed < LATE_SETTLE_TAIL {
            self.duration = (self.elapsed + LATE_SETTLE_TAIL).min(MAX_SHOWN);
        }
    }

    fn step(&mut self, dt: f32) {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        self.elapsed += dt;
        if self.has_charge {
            if self.elapsed >= 0.14 {
                self.charge_mix = (self.charge_mix + dt / CHARGE_MIX_DUR).clamp(0.0, 1.0);
            }
            self.tween_t += dt;
            let u = (self.tween_t / self.tween_dur.max(0.001)).clamp(0.0, 1.0);
            self.display_pct = self.tween_from + (self.tween_to - self.tween_from) * ease_quint(u);
        }
    }

    fn is_sweeping(&self) -> bool {
        self.has_charge && self.tween_t >= 0.0 && self.tween_t < self.tween_dur
    }
}

#[derive(Debug, Clone, Default)]
pub struct DeviceNoticeMotion {
    seen_bt: BTreeSet<String>,
    synced_bt: bool,
    seen_wireless: BTreeSet<String>,
    synced_wireless: bool,
    current: Option<Notice>,
}

impl DeviceNoticeMotion {
    /// Always observe connections (both Bluetooth and 2.4G HID++ wireless), including
    /// hidden/expanded displays. Only a fresh arrival in an eligible collapsed row is
    /// announced, never startup. Connected headphones never silence mouse arrivals.
    pub fn sync(&mut self, data: &AppSnapshot, cfg: &GlintConfig, eligible: bool, dt: f32) -> bool {
        let was = self.current.is_some();
        if let Some(n) = self.current.as_mut() {
            n.step(dt);
        }
        if self.current.as_ref().is_some_and(|n| n.elapsed >= n.duration) {
            self.current = None;
        }
        let pref = cfg.collapsed_pref();
        let allowed = eligible
            && cfg.device_connect_notice
            && pref.style != CompactStyle::Line
            && !matches!(pref.edge, ScreenEdge::Left | ScreenEdge::Right)
            && pref
                .parts
                .iter()
                .any(|p| p.shown && p.part == CompactPart::Devices)
            && !crate::compact::offer_visible(data, cfg)
            && data.hub.transfer_progress.is_none()
            && data.hub.active_transfer.is_none();
        if !allowed {
            self.current = None;
        }

        // Honor per-device `show_collapsed` & `read_enabled` prefs without letting
        // already-connected headphones suppress newly arrived 2.4G or Bluetooth mice.
        let allowed_batteries = cfg.visible_batteries(&data.controls.batteries, true);

        let mut new_arrival: Option<(String, DeviceBattery)> = None;
        let mut observe = |ready: bool,
                           devices: &[(String, DeviceBattery)],
                           prefix: &str,
                           seen: &mut BTreeSet<String>,
                           synced: &mut bool| {
            if !ready {
                return;
            }
            let next = devices
                .iter()
                .map(|(k, _)| format!("{prefix}{k}"))
                .collect::<BTreeSet<_>>();
            if *synced && allowed {
                if let Some((key, device)) = devices
                    .iter()
                    .map(|(k, d)| (format!("{prefix}{k}"), d))
                    .filter(|(key, d)| {
                        !seen.contains(key)
                            && allowed_batteries
                                .iter()
                                .any(|v| v.name.eq_ignore_ascii_case(&d.name))
                    })
                    .min_by_key(|(_, d)| d.percent > 100)
                {
                    let prefer = new_arrival
                        .as_ref()
                        .is_none_or(|(_, cur)| cur.percent > 100 && device.percent <= 100);
                    if prefer {
                        new_arrival = Some((key, device.clone()));
                    }
                }
            }
            *seen = next;
            *synced = true;
        };

        observe(
            data.controls.bluetooth_devices_ready,
            &data.controls.bluetooth_devices,
            "bt:",
            &mut self.seen_bt,
            &mut self.synced_bt,
        );
        observe(
            data.controls.wireless_devices_ready,
            &data.controls.wireless_devices,
            "wl:",
            &mut self.seen_wireless,
            &mut self.synced_wireless,
        );

        if let Some((key, device)) = new_arrival {
            self.current = Some(Notice::new(key, device));
        }

        if let Some(n) = self.current.as_mut() {
            let live_update = if let Some(bt_key) = n.key.strip_prefix("bt:") {
                if data.controls.bluetooth_devices_ready {
                    Some(
                        data.controls
                            .bluetooth_devices
                            .iter()
                            .find(|(k, _)| k == bt_key)
                            .map(|(_, d)| d.clone()),
                    )
                } else {
                    None
                }
            } else if let Some(wl_key) = n.key.strip_prefix("wl:") {
                if data.controls.wireless_devices_ready {
                    Some(
                        data.controls
                            .wireless_devices
                            .iter()
                            .find(|(k, _)| k == wl_key)
                            .map(|(_, d)| d.clone()),
                    )
                } else {
                    None
                }
            } else {
                Some(None)
            };

            if let Some(found) = live_update {
                if let Some(device) = found {
                    n.apply_device_update(device);
                } else {
                    self.current = None;
                }
            }
        }
        was || self.current.is_some()
    }

    pub fn active(&self) -> bool {
        self.current.is_some()
    }

    pub fn extent(&self, cfg: &GlintConfig) -> Option<(f32, f32)> {
        let n = self.current.as_ref()?;
        let pref = cfg.collapsed_pref();
        let s = pref.height / 32.0;
        let pad = if pref.style == CompactStyle::Notch {
            30.0
        } else {
            16.0
        };
        let name = glint_render::compact_text_metrics(&cfg.ui_font, &cfg.language, 11.5, &n.device.name)
            .width
            .min(190.0);
        let width = (pad * 2.0 + 23.0 + 7.0 + name + 22.0 + trailing(cfg)) * s;
        Some((width.ceil().max(152.0 * s), pref.height))
    }

    pub(crate) fn draw(
        &self,
        p: &mut UiPainter<'_>,
        r: RectDip,
        state: &glint_core::IslandState,
        cfg: &GlintConfig,
        pal: &ThemePalette,
        alpha: f32,
    ) {
        let Some(n) = self.current.as_ref() else {
            return;
        };
        let motion = state.animations_enabled;
        let s = cfg.collapsed_pref().height / 32.0;
        let padding = if cfg.collapsed_pref().style == CompactStyle::Notch {
            30.0
        } else {
            16.0
        };
        let t = if motion { n.elapsed } else { 1.8 };
        let leaving = if motion {
            ((t - (n.duration - OUT)) / OUT).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let leave_ease = leaving * leaving * (3.0 - 2.0 * leaving);
        let a = alpha * (1.0 - leave_ease);
        if a <= 0.002 {
            return;
        }

        let enter = ease_cubic(t / 0.44);
        let badge_scale = if motion {
            0.48 + 0.52 * spring_back(t / 0.46)
        } else {
            1.0
        };
        let glyph_scale = if motion {
            0.55 + 0.45 * spring_back((t - 0.03) / 0.44)
        } else {
            1.0
        };
        let text_in = if motion {
            ease_cubic((t - 0.06) / 0.36)
        } else {
            1.0
        };
        let side_in = if motion {
            ease_cubic((t - 0.10) / 0.38)
        } else {
            1.0
        };

        let effective_pct = if motion {
            n.display_pct
        } else if n.has_charge {
            n.device.percent as f32
        } else {
            0.0
        };
        let pct_round = effective_pct.round().clamp(0.0, 100.0) as u8;
        let charge_mix = if !n.has_charge {
            0.0
        } else if motion {
            smoothstep(n.charge_mix)
        } else {
            1.0
        };

        let is_light = cfg
            .active_theme
            .as_ref()
            .map_or(cfg.theme, |theme| theme.kind())
            .is_light();
        let raw_tint = if n.has_charge && n.device.percent <= cfg.device_low_pct {
            Color4::from_hex(cfg.battery_color(&n.device.name, n.device.percent, false), 1.0)
        } else if n.has_charge && n.device.percent <= cfg.device_warn_pct {
            Color4::from_hex(cfg.battery_color(&n.device.name, n.device.percent, false), 1.0)
        } else if is_light {
            Color4::from_hex(0x22B567, 1.0)
        } else {
            Color4::from_hex(0x4ADE80, 1.0)
        };
        let surface = pal.surface_top.with_alpha(1.0);
        let tint = tint_readable(raw_tint, surface, 3.0);
        let words = tint_readable(raw_tint, surface, 4.6);

        let cy = r.y + r.h * 0.5;
        let icon_x = r.x + padding * s;
        let cx = icon_x + 11.0 * s;
        let right = r.x + r.w - padding * s;

        // Subtle inward pull on exit so the notice hands off cleanly to the compact row.
        let exit_scale = if motion && leaving > 0.001 {
            1.0 - 0.055 * leave_ease
        } else {
            1.0
        };
        let draw_body = |p: &mut UiPainter<'_>| {
            // 1. Seamless optical radial aura + dual wireless sonar pulse ripples,
            //    strictly clipped inside the pill/notch inner body (zero hard seams or blobs).
            let layout = crate::compute_layout(state, 0);
            let body = layout.island;
            let shoulder = layout.shoulder.min(body.w * 0.25).min(body.h * 0.5);
            if p.push_island_clip_opacity(
                body.x + shoulder,
                body.y,
                body.w - shoulder * 2.0,
                body.h,
                layout.radius_top,
                layout.radius_bot,
                state.edge,
                1.0,
            ) {
                let halo_boost = if motion {
                    1.0 + 0.30 * (1.0 - ease_cubic(t / 0.72))
                } else {
                    1.0
                };
                let aura_gain = if is_light { 0.72 } else { 1.0 };
                for (rad, op) in [(32.0_f32, 0.038_f32), (23.0, 0.055), (16.0, 0.075)] {
                    p.fill_circle(
                        cx,
                        cy,
                        rad * s * halo_boost,
                        tint.with_alpha(a * enter * op * aura_gain),
                    );
                }
                // Two delicate concentric wireless connection ripples radiating from the badge.
                if motion {
                    for (delay, dur, max_r, peak_a, base_w) in [
                        (0.05_f32, 0.72_f32, 23.0_f32, 0.48_f32, 1.35_f32),
                        (0.24_f32, 0.72_f32, 21.0_f32, 0.32_f32, 1.05_f32),
                    ] {
                        let wp = ((t - delay) / dur).clamp(0.0, 1.0);
                        if wp > 0.001 && wp < 0.999 {
                            let we = ease_cubic(wp);
                            let ripple_r = (10.5 + (max_r - 10.5) * we) * s;
                            let ripple_w = (base_w * (1.0 - 0.5 * we)).max(0.5) * s;
                            let ripple_a = a * peak_a * (1.0 - wp).powi(2);
                            p.stroke_circle(cx, cy, ripple_r, ripple_w, tint.with_alpha(ripple_a));
                        }
                    }
                }
                p.pop_round_clip();
            }

            // 2. Left device emblem badge (frosted tinted disc + crisp translucent rim + glyph).
            let badge_r = 10.5 * s * badge_scale;
            p.fill_circle_gradient(
                cx,
                cy,
                badge_r,
                tint.with_alpha(a * enter * if is_light { 0.22 } else { 0.24 }),
                tint.with_alpha(a * enter * if is_light { 0.10 } else { 0.09 }),
                false,
            );
            p.stroke_circle(
                cx,
                cy,
                badge_r,
                0.9 * s,
                tint.with_alpha(a * enter * if is_light { 0.38 } else { 0.34 }),
            );
            let glyph_size = 13.5 * s * glyph_scale;
            let flash = if motion {
                (1.0 - ease_cubic(t / 0.36)) * 0.45
            } else {
                0.0
            };
            let glyph_col = mix_color(pal.text_primary, tint, flash).with_alpha(a * enter);
            p.draw_device_glyph(
                crate::compact_devices::glyph(&n.device),
                cx - glyph_size * 0.5,
                cy - glyph_size * 0.5,
                glyph_size,
                glyph_col,
            );

            // 3. Center device name gliding cleanly into place.
            let name_x = icon_x + 28.5 * s - (1.0 - text_in) * 8.0 * s;
            let trail = trailing(cfg) * s;
            let room = (right - trail - 10.0 * s - name_x).max(1.0);
            p.push_clip(icon_x + 25.0 * s, r.y, room + 4.0 * s, r.h);
            p.draw_text_literal(
                &n.device.name,
                name_x,
                r.y,
                room,
                r.h,
                TextStyle::Sized {
                    dip: 11.5 * s,
                    semibold: true,
                    align: TextAlign::Left,
                },
                pal.text_primary.with_alpha(a * text_in),
            );
            p.pop_clip();

            // 4. Right side: sequential iOS-style slot-roll between "已连接" and battery dial
            //    so the two states NEVER ghost/overlap each other.
            let side_shift = (1.0 - side_in) * 10.0 * s;
            let side_a = a * side_in;
            // First 45% of charge_mix rolls "已连接" up and out; remaining 55% rolls battery dial up and in.
            let conn_out = smoothstep(charge_mix / 0.45);
            let dial_in = smoothstep((charge_mix - 0.42) / 0.58);

            p.push_clip(right - trail - 6.0 * s, r.y, trail + 18.0 * s, r.h);

            // 4a. "已连接" live status indicator.
            let conn_a = side_a * (1.0 - conn_out);
            if conn_a > 0.01 {
                let word = connected(cfg);
                let width =
                    glint_render::compact_text_metrics(&cfg.ui_font, &cfg.language, 11.5, word)
                        .width
                        * s;
                let lift = -8.0 * s * conn_out;
                let wx = right - width + side_shift;
                let dot_x = wx - 8.0 * s;
                let dot_y = cy + lift;
                let breathe = if motion {
                    0.5 + 0.5 * (t * 4.2).sin()
                } else {
                    0.5
                };
                p.fill_circle(
                    dot_x,
                    dot_y,
                    (4.4 + 1.0 * breathe) * s,
                    tint.with_alpha(conn_a * (0.18 + 0.12 * breathe)),
                );
                p.fill_circle(dot_x, dot_y, 2.5 * s, tint.with_alpha(conn_a));
                p.draw_text_literal(
                    word,
                    wx,
                    r.y + lift,
                    width + 1.5,
                    r.h,
                    TextStyle::Sized {
                        dip: 11.5 * s,
                        semibold: true,
                        align: TextAlign::Left,
                    },
                    words.with_alpha(conn_a),
                );
            }

            // 4b. Continuous battery ring + tightly paired percentage figure.
            let dial_a = side_a * dial_in;
            if dial_a > 0.01 {
                let drop_in = 8.0 * s * (1.0 - dial_in);
                let dial_cy = cy + drop_in;
                let target_label = format!("{}%", n.device.percent.min(100));
                let text = format!("{pct_round}%");
                let text_w = (glint_render::compact_text_metrics(
                    &cfg.ui_font,
                    &cfg.language,
                    11.5,
                    &target_label,
                )
                .width
                .ceil()
                    + 2.0)
                    * s;
                let x = right - text_w + side_shift;
                let ring_r = 8.4 * s;
                let ring_stroke = 2.1 * s;
                let ring_cx = x - 6.0 * s - ring_r;
                let frac = (effective_pct / 100.0).clamp(0.0, 1.0);

                p.draw_ring(
                    ring_cx,
                    dial_cy,
                    ring_r,
                    ring_stroke,
                    frac,
                    pal.ring_track.with_alpha(pal.ring_track.a * dial_a),
                    tint.with_alpha(dial_a),
                );
                // Luminous leading-edge highlight dot while the ring is actively sweeping.
                if motion && frac > 0.02 && n.is_sweeping() {
                    let angle = -FRAC_PI_2 + frac * TAU;
                    let tip_x = ring_cx + angle.cos() * ring_r;
                    let tip_y = dial_cy + angle.sin() * ring_r;
                    let tip_fade = (1.0 - (n.tween_t / n.tween_dur.max(0.001)).clamp(0.0, 1.0))
                        .sqrt()
                        .clamp(0.0, 1.0);
                    p.fill_circle(
                        tip_x,
                        tip_y,
                        2.6 * s,
                        tint.with_alpha(dial_a * 0.34 * tip_fade),
                    );
                    p.fill_circle(
                        tip_x,
                        tip_y,
                        1.25 * s,
                        Color4::new(1.0, 1.0, 1.0, dial_a * 0.78 * tip_fade),
                    );
                }
                if n.device.charging {
                    let bolt = 8.2 * s;
                    p.draw_device_glyph(
                        DeviceGlyph::Bolt,
                        ring_cx - bolt * 0.5,
                        dial_cy - bolt * 0.5,
                        bolt,
                        tint.with_alpha(dial_a),
                    );
                }
                p.draw_text_literal(
                    &text,
                    x,
                    r.y + drop_in,
                    text_w,
                    r.h,
                    TextStyle::Sized {
                        dip: 11.5 * s,
                        semibold: true,
                        align: TextAlign::Right,
                    },
                    words.with_alpha(dial_a),
                );
            }
            p.pop_clip();
        };

        if (exit_scale - 1.0).abs() > 0.001 {
            let pcx = r.x + r.w * 0.5;
            let pcy = r.y + r.h * 0.5;
            p.with_scale_at(
                pcx * (1.0 - exit_scale),
                pcy * (1.0 - exit_scale),
                exit_scale,
                draw_body,
            );
        } else {
            draw_body(p);
        }
    }
}

fn connected(cfg: &GlintConfig) -> &'static str {
    if cfg.language == "en-US" {
        "Connected"
    } else {
        "已连接"
    }
}

fn trailing(cfg: &GlintConfig) -> f32 {
    58.0_f32.max(
        13.0 + glint_render::compact_text_metrics(&cfg.ui_font, &cfg.language, 11.5, connected(cfg))
            .width,
    )
}

fn tint_readable(ink: Color4, surface: Color4, ratio: f64) -> Color4 {
    use glint_core::theme_readability::contrast;
    if contrast(ink, surface) >= ratio {
        return ink;
    }
    let target = if contrast(Color4::from_hex(0xffffff, 1.0), surface)
        > contrast(Color4::from_hex(0, 1.0), surface)
    {
        1.0
    } else {
        0.0
    };
    let mix = |t: f32| {
        Color4::rgba(
            ink.r + (target - ink.r) * t,
            ink.g + (target - ink.g) * t,
            ink.b + (target - ink.b) * t,
            1.0,
        )
    };
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..16 {
        let mid = (lo + hi) * 0.5;
        if contrast(mix(mid), surface) >= ratio {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    mix(hi)
}

fn mix_color(a: Color4, b: Color4, t: f32) -> Color4 {
    let t = t.clamp(0.0, 1.0);
    Color4::rgba(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a + (b.a - a.a) * t,
    )
}

fn ease_cubic(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

fn ease_quint(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(5)
}

fn smoothstep(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn spring_back(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0) - 1.0;
    1.0 + 2.4 * x * x * x + 1.4 * x * x
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(name: &str, pct: u8) -> AppSnapshot {
        let d = DeviceBattery {
            name: name.into(),
            percent: pct,
            charging: false,
            kind_label: "耳机".into(),
        };
        let mut data = AppSnapshot::default();
        data.controls.bluetooth_devices_ready = true;
        data.controls.bluetooth_devices = vec![("AABBCCDDEEFF".into(), d.clone())];
        data.controls.batteries = vec![d];
        data
    }

    fn notice() -> (DeviceNoticeMotion, GlintConfig, AppSnapshot) {
        let mut cfg = GlintConfig::default();
        cfg.compact_show_battery = true;
        let mut ui = DeviceNoticeMotion::default();
        let mut empty = AppSnapshot::default();
        empty.controls.bluetooth_devices_ready = true;
        ui.sync(&empty, &cfg, true, 0.0);
        let d = data("WH-CH720N", 255);
        ui.sync(&d, &cfg, true, 0.0);
        (ui, cfg, d)
    }

    #[test]
    fn startup_is_a_baseline_not_an_arrival() {
        let mut ui = DeviceNoticeMotion::default();
        ui.sync(&data("AirPods", 80), &GlintConfig::default(), true, 0.0);
        assert!(!ui.active());
    }

    #[test]
    fn arrival_without_charge_is_immediate_and_charge_transitions_smoothly() {
        let (mut ui, cfg, mut d) = notice();
        assert!(ui.active());
        let width = ui.extent(&cfg);
        ui.sync(&d, &cfg, true, 0.6);
        assert!(!ui.current.as_ref().unwrap().has_charge);
        assert_eq!(ui.current.as_ref().unwrap().charge_mix, 0.0);

        d.controls.bluetooth_devices[0].1.percent = 80;
        d.controls.batteries[0].percent = 80;
        ui.sync(&d, &cfg, true, 0.1);
        let n = ui.current.as_ref().unwrap();
        assert!((n.elapsed - 0.7).abs() < 0.001);
        assert!(n.has_charge);
        assert_eq!(n.tween_to, 80.0);
        assert_eq!(ui.extent(&cfg), width);

        // Charge mix and percentage ramp continuously without jumping to 80 in one frame.
        ui.sync(&d, &cfg, true, 0.17);
        let mid = ui.current.as_ref().unwrap();
        assert!(mid.charge_mix > 0.3 && mid.charge_mix < 0.9);
        assert!(mid.display_pct > 10.0 && mid.display_pct < 79.0);

        ui.sync(&d, &cfg, true, 3.2);
        assert!(!ui.active());
    }

    #[test]
    fn battery_update_mid_notice_glides_continuously_without_resetting_to_zero() {
        let mut cfg = GlintConfig::default();
        cfg.compact_show_battery = true;
        let mut ui = DeviceNoticeMotion::default();
        let mut empty = AppSnapshot::default();
        empty.controls.bluetooth_devices_ready = true;
        ui.sync(&empty, &cfg, true, 0.0);

        // Initial arrival at 60%, advance until settled at 60%.
        let mut d = data("AirPods Pro", 60);
        ui.sync(&d, &cfg, true, 0.0);
        for _ in 0..20 {
            ui.sync(&d, &cfg, true, 0.1);
        }
        let settled = ui.current.as_ref().unwrap().display_pct;
        assert!((settled - 60.0).abs() < 0.5);

        // Real battery 95% arrives late: must glide smoothly from ~60% -> 95%, never reset to 0%!
        d.controls.bluetooth_devices[0].1.percent = 95;
        d.controls.batteries[0].percent = 95;
        ui.sync(&d, &cfg, true, 0.05);
        let after_update = ui.current.as_ref().unwrap();
        assert!(after_update.tween_from >= 59.0);
        assert_eq!(after_update.tween_to, 95.0);
        assert!(after_update.display_pct >= 59.0);

        ui.sync(&d, &cfg, true, 0.16);
        let gliding = ui.current.as_ref().unwrap().display_pct;
        assert!(gliding > 65.0 && gliding < 95.0, "expected smooth glide, got {gliding}");

        for _ in 0..6 {
            ui.sync(&d, &cfg, true, 0.1);
        }
        let final_pct = ui.current.as_ref().unwrap().display_pct;
        assert!((final_pct - 95.0).abs() < 0.5);
    }

    #[test]
    fn hidden_or_expanded_arrivals_never_replay() {
        let (mut ui, cfg, d) = notice();
        ui.sync(&d, &cfg, false, 0.1);
        ui.sync(&d, &cfg, true, 0.1);
        assert!(!ui.active());
    }

    #[test]
    fn disabled_notice_side_edges_transfer_and_hidden_device_never_show() {
        let (mut ui, mut cfg, d) = notice();
        cfg.device_connect_notice = false;
        ui.sync(&d, &cfg, true, 0.0);
        assert!(!ui.active());
        let (mut ui, mut cfg, d) = notice();
        cfg.basic
            .collapsed
            .iter_mut()
            .filter(|p| p.style == cfg.compact_style)
            .for_each(|p| p.edge = ScreenEdge::Left);
        ui.sync(&d, &cfg, true, 0.0);
        assert!(!ui.active());
        let (mut ui, cfg, mut d) = notice();
        d.hub.transfer_progress = Some(0.1);
        ui.sync(&d, &cfg, true, 0.0);
        assert!(!ui.active());
    }

    #[test]
    fn disconnection_clears_and_reconnection_announces_once() {
        let (mut ui, cfg, d) = notice();
        let mut empty = AppSnapshot::default();
        empty.controls.bluetooth_devices_ready = true;
        ui.sync(&empty, &cfg, true, 0.1);
        assert!(!ui.active());
        ui.sync(&d, &cfg, true, 0.0);
        assert!(ui.active());
        ui.sync(&d, &cfg, true, 4.0);
        assert!(!ui.active());
        ui.sync(&d, &cfg, true, 0.1);
        assert!(!ui.active());
    }

    #[test]
    fn long_names_are_bounded_and_no_animation_is_still_timed() {
        let (mut ui, mut cfg, mut d) = notice();
        d.controls.bluetooth_devices[0].1.name = "Very long headphone name ".repeat(20);
        ui.sync(&d, &cfg, true, 0.1);
        assert!(ui.extent(&cfg).unwrap().0 < 400.0);
        cfg.animations_enabled = false;
        ui.sync(&d, &cfg, true, 4.0);
        assert!(!ui.active());
    }

    #[test]
    fn visibility_and_reading_preferences_suppress_arrivals() {
        for read in [true, false] {
            let (mut ui, mut cfg, d) = notice();
            let mut empty = AppSnapshot::default();
            empty.controls.bluetooth_devices_ready = true;
            ui.sync(&empty, &cfg, true, 0.0);
            let mut pref = cfg.device_pref("WH-CH720N");
            if read {
                pref.show_collapsed = false;
            } else {
                pref.read_enabled = false;
            }
            cfg.upsert_device_pref(pref);
            ui.sync(&d, &cfg, true, 0.0);
            assert!(!ui.active());
        }
    }

    #[test]
    fn name_updates_and_late_charge_keep_the_same_arrival_clock() {
        let (mut ui, cfg, mut d) = notice();
        ui.sync(&d, &cfg, true, 0.5);
        d.controls.bluetooth_devices[0].1.name = "Renamed headphones".into();
        d.controls.batteries[0].name = "Renamed headphones".into();
        ui.sync(&d, &cfg, true, 0.1);
        assert!((ui.current.as_ref().unwrap().elapsed - 0.6).abs() < 0.001);
    }

    #[test]
    fn fixed_width_is_restored_after_the_transient_notice() {
        let (mut notice, mut cfg, d) = notice();
        cfg.compact_auto_width = false;
        cfg.collapsed_width_dip = 140.0;
        let mut ui = crate::UiViewState::default();
        ui.device_notice = notice.clone();
        let state = glint_core::IslandState::new(cfg.theme, false, false);
        assert!(crate::compact_content_extent_with_ui(&state, &d, &cfg, &ui).0 > 140.0);
        notice.sync(&d, &cfg, true, 4.0);
        ui.device_notice = notice;
        assert_eq!(
            crate::compact_content_extent_with_ui(&state, &d, &cfg, &ui).0,
            140.0
        );
        assert_eq!(cfg.collapsed_width_dip, 140.0);
    }

    #[test]
    fn wireless_24g_and_bt_mouse_show_notice_even_while_headphones_are_connected() {
        let mut cfg = GlintConfig::default();
        cfg.compact_show_battery = true;
        let hp = DeviceBattery {
            name: "WH-CH720N".into(),
            percent: 50,
            charging: false,
            kind_label: "耳机".into(),
        };
        let mouse = DeviceBattery {
            name: "PRO X SUPERLIGHT".into(),
            percent: 82,
            charging: false,
            kind_label: "鼠标".into(),
        };
        let mut ui = DeviceNoticeMotion::default();
        let mut snap = AppSnapshot::default();
        snap.controls.bluetooth_devices_ready = true;
        snap.controls.bluetooth_devices = vec![("A8E6E82DB086".into(), hp.clone())];
        snap.controls.wireless_devices_ready = true;
        snap.controls.batteries = vec![hp.clone()];
        // Startup baseline: headphones already connected, no notice.
        ui.sync(&snap, &cfg, true, 0.0);
        assert!(!ui.active());

        // 2.4G Lightspeed mouse turns on while headphones stay connected -> MUST announce!
        snap.controls.wireless_devices = vec![("hidpp:vid_046d|1".into(), mouse.clone())];
        snap.controls.batteries = vec![hp.clone(), mouse.clone()];
        ui.sync(&snap, &cfg, true, 0.0);
        assert!(ui.active());
        assert_eq!(ui.current.as_ref().unwrap().device.name, "PRO X SUPERLIGHT");
        assert_eq!(ui.current.as_ref().unwrap().tween_to, 82.0);

        // Mouse turns off -> active notice dismisses immediately.
        snap.controls.wireless_devices.clear();
        snap.controls.batteries = vec![hp.clone()];
        ui.sync(&snap, &cfg, true, 0.05);
        assert!(!ui.active());

        // Bluetooth mouse connects while headphones stay connected -> MUST announce too!
        let bt_mouse = DeviceBattery {
            name: "MX Master 3S".into(),
            percent: 255,
            charging: false,
            kind_label: "鼠标".into(),
        };
        snap.controls.bluetooth_devices.push(("112233445566".into(), bt_mouse.clone()));
        snap.controls.batteries = vec![hp, bt_mouse];
        ui.sync(&snap, &cfg, true, 0.0);
        assert!(ui.active());
        assert_eq!(ui.current.as_ref().unwrap().device.name, "MX Master 3S");
    }

    #[test]
    fn notice_ring_and_figures_remain_readable_in_both_themes() {
        for light in [false, true] {
            let pal = if light {
                glint_core::ThemeKind::Light
            } else {
                glint_core::ThemeKind::Dark
            }
            .palette();
            for ratio in [3.0, 4.6] {
                let ink = tint_readable(
                    Color4::from_hex(0x4ADE80, 1.0),
                    pal.surface_top.with_alpha(1.0),
                    ratio,
                );
                assert!(
                    glint_core::theme_readability::contrast(ink, pal.surface_top.with_alpha(1.0))
                        >= ratio - 0.001
                );
            }
        }
    }
}
