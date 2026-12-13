//! Adapted from BrimDeck docs/design/brimdeck-liquid-glass-v6.html (Apache-2.0).
//! Only the four fluid choreographies and the progress-driven meniscus are ported:
//! no backdrop sampling, glass bevel, refraction, specular rim or outside halo.
//! Small, device-local textures are updated in place and shared by cards/dock.
use std::cell::RefCell;

use glint_core::{AgentPhase, Color4, ScreenEdge, TransferPhase};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

pub fn agent_fluid_phase(phase: AgentPhase) -> Option<u8> {
    match phase {
        AgentPhase::Thinking => Some(1),
        AgentPhase::Tool => Some(2),
        AgentPhase::Replying => Some(3),
        AgentPhase::Approval => Some(4),
        AgentPhase::Done => Some(5),
        AgentPhase::Failed => Some(6),
        AgentPhase::Interrupted => Some(7),
        AgentPhase::WaitingInput => Some(8),
        AgentPhase::Idle => None,
    }
}
pub fn transfer_fluid_animated(phase: TransferPhase) -> bool {
    // Done is present only for LocalSend's 2.6-second ending hold.
    matches!(
        phase,
        TransferPhase::Waiting | TransferPhase::Running | TransferPhase::Done
    )
}
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn gauss(x: f32) -> f32 {
    let x = x * x;
    if x > 16.0 { 0.0 } else { (-x).exp() }
}
fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
fn add(a: &mut [f32; 3], b: [f32; 3], k: f32) {
    for i in 0..3 {
        a[i] += b[i] * k;
    }
}
fn safe(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}
fn clock(time: f32, motion: bool) -> (u64, f32) {
    if !motion || !time.is_finite() || time < 0.0 {
        return (0, 0.0);
    }
    let frame = (time as f64 * 30.0).floor() as u64;
    (frame, frame as f32 / 30.0)
}
fn store_pixel(out: &mut [u8], rgb: [f32; 3], alpha: f32) {
    let a = safe(alpha);
    out[0] = (safe(rgb[2]) * a * 255.0).round() as u8;
    out[1] = (safe(rgb[1]) * a * 255.0).round() as u8;
    out[2] = (safe(rgb[0]) * a * 255.0).round() as u8;
    out[3] = (a * 255.0).round() as u8;
}

const ORB: u32 = 80;
const STRIP_W: u32 = 384;
const STRIP_H: u32 = 48;
const MAX_TEXTURES: usize = 24;
#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    kind: u8,
    color: [u32; 3],
    light: bool,
    glass: bool,
}
struct Entry {
    key: Key,
    stamp: [u64; 5],
    pixels: Vec<u8>,
    bitmap: ID2D1Bitmap1,
    used: u64,
}
#[derive(Default)]
pub(crate) struct OrganicFluidPaint {
    entries: RefCell<Vec<Entry>>,
    serial: RefCell<u64>,
}
impl OrganicFluidPaint {
    fn texture(
        &self,
        d: &ID2D1DeviceContext,
        key: Key,
        stamp: [u64; 5],
        paint: impl FnOnce(&mut [u8]),
    ) -> windows::core::Result<ID2D1Bitmap1> {
        let mut entries = self.entries.borrow_mut();
        let mut serial = self.serial.borrow_mut();
        *serial = serial.wrapping_add(1);
        let (w, h) = if key.kind <= 8 {
            (ORB, ORB)
        } else {
            (STRIP_W, STRIP_H)
        };
        if let Some(e) = entries.iter_mut().find(|e| e.key == key) {
            e.used = *serial;
            if e.stamp != stamp {
                paint(&mut e.pixels);
                unsafe {
                    e.bitmap
                        .CopyFromMemory(None, e.pixels.as_ptr().cast(), w * 4)?;
                }
                e.stamp = stamp;
            }
            return Ok(e.bitmap.clone());
        }
        let mut pixels = vec![0; (w * h * 4) as usize];
        paint(&mut pixels);
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let bitmap = unsafe {
            d.CreateBitmap(
                D2D_SIZE_U {
                    width: w,
                    height: h,
                },
                Some(pixels.as_ptr().cast()),
                w * 4,
                &props,
            )?
        };
        if entries.len() >= MAX_TEXTURES {
            let oldest = entries
                .iter()
                .enumerate()
                .min_by_key(|(_, e)| e.used)
                .unwrap()
                .0;
            entries.remove(oldest);
        }
        entries.push(Entry {
            key,
            stamp,
            pixels,
            bitmap: bitmap.clone(),
            used: *serial,
        });
        Ok(bitmap)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn agent(
        &self,
        d: &ID2D1DeviceContext,
        x: f32,
        y: f32,
        size: f32,
        phase: AgentPhase,
        accent: Color4,
        light: bool,
        time: f32,
        motion: bool,
    ) -> bool {
        self.agent_with_mode(d, x, y, size, phase, accent, light, false, time, motion)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn agent_with_mode(
        &self,
        d: &ID2D1DeviceContext,
        x: f32,
        y: f32,
        size: f32,
        phase: AgentPhase,
        accent: Color4,
        light: bool,
        glass_overlay: bool,
        time: f32,
        motion: bool,
    ) -> bool {
        let Some(kind) = agent_fluid_phase(phase) else {
            return false;
        };
        if size < 2.0 || accent.a <= 0.001 {
            return true;
        }
        let (frame, t) = clock(time, motion);
        let key = Key {
            kind,
            color: [accent.r.to_bits(), accent.g.to_bits(), accent.b.to_bits()],
            light,
            glass: glass_overlay,
        };
        let Ok(bitmap) = self.texture(d, key, [frame, 0, 0, 0, 0], |out| {
            raster_agent_mode(out, kind, accent, light, glass_overlay, t)
        }) else {
            return false;
        };
        unsafe {
            d.DrawBitmap(
                &bitmap,
                Some(&D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + size,
                    bottom: y + size,
                }),
                safe(accent.a),
                D2D1_INTERPOLATION_MODE_LINEAR,
                None,
                None,
            );
        }
        true
    }
    #[allow(clippy::too_many_arguments)]
    pub fn transfer(
        &self,
        d: &ID2D1DeviceContext,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: f32,
        phase: TransferPhase,
        fraction: f32,
        incoming: bool,
        edge: ScreenEdge,
        light: bool,
        time: f32,
        motion: bool,
        alpha: f32,
    ) {
        if phase == TransferPhase::Idle || width < 4.0 || height < 4.0 || alpha <= 0.001 {
            return;
        }
        let (a, b, c, e, tx, ty, w, h) = match edge {
            ScreenEdge::Top => (1.0, 0.0, 0.0, 1.0, x, y, width, height),
            ScreenEdge::Bottom => (1.0, 0.0, 0.0, -1.0, x, y + height, width, height),
            ScreenEdge::Left => (0.0, 1.0, 1.0, 0.0, x, y, height, width),
            ScreenEdge::Right => (0.0, 1.0, -1.0, 0.0, x + width, y, height, width),
        };
        let band = if h <= 64.0 {
            (h * 0.44).clamp(10.0, 20.0)
        } else {
            32.0
        };
        let tail = 3.5;
        let (frame, t) = clock(time, motion && transfer_fluid_animated(phase));
        let progress = safe(fraction);
        let key = Key {
            kind: 10 + phase as u8,
            color: [0; 3],
            light,
            glass: false,
        };
        let stamp = [
            frame,
            progress.to_bits() as u64,
            (incoming as u64) | ((motion as u64) << 1),
            w.to_bits() as u64,
            ((radius.to_bits() as u64) << 32) | band.to_bits() as u64,
        ];
        let Ok(bitmap) = self.texture(d, key, stamp, |out| {
            raster_transfer(
                out, phase, progress, incoming, light, t, w, band, radius, motion,
            )
        }) else {
            return;
        };
        unsafe {
            let mut old = Matrix3x2::default();
            d.GetTransform(&mut old);
            let transform = Matrix3x2 {
                M11: a * old.M11 + b * old.M21,
                M12: a * old.M12 + b * old.M22,
                M21: c * old.M11 + e * old.M21,
                M22: c * old.M12 + e * old.M22,
                M31: tx * old.M11 + ty * old.M21 + old.M31,
                M32: tx * old.M12 + ty * old.M22 + old.M32,
            };
            d.SetTransform(&transform);
            d.DrawBitmap(
                &bitmap,
                Some(&D2D_RECT_F {
                    left: 0.0,
                    top: h - band,
                    right: w,
                    bottom: h + tail,
                }),
                safe(alpha),
                D2D1_INTERPOLATION_MODE_LINEAR,
                None,
                None,
            );
            d.SetTransform(&old);
        }
    }
}

#[cfg(test)]
fn raster_agent(out: &mut [u8], phase: u8, accent: Color4, light: bool, t: f32) {
    raster_agent_mode(out, phase, accent, light, false, t);
}

fn raster_agent_mode(
    out: &mut [u8],
    phase: u8,
    accent: Color4,
    light: bool,
    glass_overlay: bool,
    t: f32,
) {
    let colors=crate::agent_palette::AgentPalette::new(accent);
    let base=mix(if light {[0.93,0.94,0.96]}else{[0.035,0.045,0.07]},colors.primary,
        if light{0.10}else{0.12});
    // Positions/tempo retain the four existing choreographies. Pigment and tiny white heads
    // have independent weights: broad colored trails never turn into a single clipped RGB blob.
    let mut blobs=[([0.0;2],0.0_f32,0.0_f32,0.0_f32);12];
    if phase==2 {
        for k in 0..2 {for trail in 0..6 {
            let a=t*(2.0+k as f32*0.55)+k as f32*std::f32::consts::PI-trail as f32*0.42;
            let x=a.cos()*0.64;let y=a.sin()*0.40+(t*0.8+k as f32).sin()*0.06;
            let tilt:f32=if k==0{0.45}else{-0.45};
            let fade=1.0-trail as f32/6.0;
            blobs[k*6+trail]=([x*tilt.cos()-y*tilt.sin(),x*tilt.sin()+y*tilt.cos()],
                fade*(0.86+0.14*a.sin()),4.6+trail as f32*0.30,if k==0{0.04}else{0.98});
        }}
    }
    // The expensive tool trails are separable Gaussians: exp(-(x²+y²))
    // = exp(-x²)*exp(-y²). Compute each axis once, not for every pixel.
    let falloffs=if phase==2 {std::array::from_fn::<_,12,_>(|i| {
        let (pt,_,width,_)=blobs[i];
        let axis=|center:f32,w:f32| -> [f32;ORB as usize] {std::array::from_fn(|i| {
            let coord=(i as f32+0.5)/ORB as f32*2.0-1.0;
            gauss((coord-center)*w)
        })};
        (axis(pt[0],width),axis(pt[1],width),axis(pt[0],13.0),axis(pt[1],13.0))
    })}else{[([0.0;ORB as usize],[0.0;ORB as usize],[0.0;ORB as usize],[0.0;ORB as usize]);12]};
    let cycle=(t*0.78).fract();
    let beat=gauss((cycle-0.14)/0.055)+0.68*gauss((cycle-0.32)/0.07);
    for ix in 0..ORB {
        let x=(ix as f32+0.5)/ORB as f32*2.0-1.0;
        let env=smooth(0.98,0.18,x.abs());
        let water=-0.03+0.10*x*x+(x*3.8+t*1.25).sin()*0.14+(x*6.5-t*0.95).cos()*0.06;
        let breath=0.78+0.22*(t*1.9).sin();
        let shine=gauss((x-(t*0.8).sin()*0.52)*4.4);
        let waves=[-0.06+(x*5.2-t*3.4).sin()*0.25*env,
            0.10+(x*7.1+t*2.8+1.2).sin()*0.20*env,
            0.22+(x*4.4-t*3.7+2.4).cos()*0.18*env];
        for iy in 0..ORB {
            let y=(iy as f32+0.5)/ORB as f32*2.0-1.0;
            let rad=x.hypot(y);
            let coverage=((1.0-rad)*ORB as f32*0.5+0.5).clamp(0.0,1.0);
            let mut col=base;
            if coverage>0.0 {
                let (mut main,mut aux,mut white)=(0.0,0.0,0.0);
                match phase {
                    1=>{
                        let dist=y-water;
                        main=gauss(dist*4.2)*env*1.15*breath;
                        aux=gauss((dist-0.20)*8.0)*env*0.42*breath;
                        white=gauss(dist*23.0)*env*(0.10+0.55*shine)*breath;
                    }
                    2=>{
                        for (i,(_,fade,_,secondary)) in blobs.iter().enumerate() {
                            let (wide_x,wide_y,head_x,head_y)=&falloffs[i];
                            let weight=wide_x[ix as usize]*wide_y[iy as usize]*fade*if i<6{1.05}else{0.55};
                            main+=weight*(1.0-secondary);aux+=weight*secondary;
                            // White heads remain bright, but have much smaller area than their trails.
                            let head=if i%6==0{0.95}else if i%6==1{0.16}else{0.025};
                            white+=head_x[ix as usize]*head_y[iy as usize]*fade*head;
                        }
                    }
                    3=>{
                        let r1=gauss((y-waves[0])*8.5)*env;
                        let r2=gauss((y-waves[1])*8.0)*env;
                        let r3=gauss((y-waves[2])*9.0)*env;
                        main=r1*1.25+r2*0.18+r3*0.43;
                        aux=r2*0.60+r3*0.14;
                        white=(r1*r2+r2*r3)*0.14+gauss((y-waves[0])*25.0)*env*shine*0.44;
                    }
                    4=>{
                        let ring=gauss((rad-smooth(0.1,0.95,cycle)*0.95)*10.0)
                            *(1.0-cycle)*smooth(0.08,0.25,cycle);
                        let dist=y-water;
                        main=gauss(dist*7.5)*env*(0.80+0.80*beat)+ring*0.85;
                        aux=gauss((dist-0.18)*10.0)*env*0.22+ring*0.14;
                        white=gauss(dist*23.0)*env*shine*(0.14+0.65*beat);
                    }
                    5=>{
                        // Completion: gathered liquid settles into a closed, gently
                        // breathing bloom around one pearl. Not a running spinner,
                        // progress meter, static tick, or an outside celebration halo.
                        let angle=y.atan2(x);
                        let bloom=0.49+0.065*(angle*3.0+t*0.42).sin()+0.03*(angle*2.0-t*0.31).cos();
                        let ribbon=gauss((rad-bloom)*10.5);
                        let pearl=gauss(rad*7.2);
                        let calm=0.88+0.12*(t*1.35).sin();
                        main=ribbon*(0.96+0.14*(angle+t*0.22).cos())+gauss(rad*3.4)*0.32;
                        aux=gauss((rad-bloom-0.09)*14.0)*(0.20+0.18*(angle-t*0.30).sin().max(0.0));
                        white=pearl*0.86*calm+gauss((rad-bloom)*28.0)
                            *gauss((angle-(t*0.42).sin()*1.6)*2.6)*0.40;
                    }
                    6=>{
                        // Failed: fractured diagonal fluid embers with an unstable shuddering core.
                        let jitter=(t*5.4).sin()*0.028+(t*11.3).cos()*0.014;
                        let u=(x+y)*0.7071;
                        let v=(y-x)*0.7071;
                        let span_u=smooth(0.84,0.22,v.abs());
                        let span_v=smooth(0.84,0.22,u.abs());
                        let b1=gauss((u-jitter-0.04*(v*4.0+t*2.0).sin())*7.8)*span_u;
                        let b2=gauss((v+jitter+0.04*(u*4.0-t*2.3).cos())*7.8)*span_v;
                        let flicker=0.72+0.28*(t*3.6).sin().abs();
                        let core=gauss(rad*5.4)*flicker;
                        main=(b1+b2)*0.92*flicker+core*0.58;
                        aux=(gauss((u+0.14)*9.0)*span_u+gauss((v-0.14)*9.0)*span_v)*0.22;
                        white=(b1*b2)*0.78*flicker+gauss(rad*11.5)*0.48*flicker;
                    }
                    7=>{
                        // Interrupted: suspended twin vertical fluid columns separated by a calm gap.
                        let drift=(t*0.55).sin()*0.03;
                        let v_env=smooth(0.78,0.22,(y-drift).abs());
                        let left_col=gauss((x+0.28)*8.6)*v_env;
                        let right_col=gauss((x-0.28)*8.6)*v_env;
                        let breath_col=0.86+0.14*(t*0.95).sin();
                        main=(left_col+right_col)*0.96*breath_col;
                        aux=(gauss((x+0.28)*4.8)+gauss((x-0.28)*4.8))*v_env*0.24;
                        white=(gauss((x+0.28)*19.0)+gauss((x-0.28)*19.0))*v_env*0.30*breath_col;
                    }
                    8=>{
                        // WaitingInput: two gentle floating liquid pearls conversing with a soft outer halo.
                        let bob1=(t*1.45).sin()*0.075;
                        let bob2=(t*1.45+2.2).sin()*0.075;
                        let d1=(x+0.23).hypot(y-bob1);
                        let d2=(x-0.25).hypot(y+0.04-bob2);
                        let p1=gauss(d1*4.8);
                        let p2=gauss(d2*6.2);
                        let halo_cycle=(t*0.46).fract();
                        let halo=gauss((rad-smooth(0.24,0.90,halo_cycle)*0.86)*11.0)
                            *(1.0-halo_cycle)*smooth(0.06,0.26,halo_cycle)*0.52;
                        main=p1*1.05+p2*0.82+halo*0.65;
                        aux=gauss(d1*3.1)*0.24+gauss(d2*3.8)*0.26+halo*0.24;
                        white=gauss(d1*11.5)*0.72+gauss(d2*13.5)*0.56;
                    }
                    _=>{}
                }
                if glass_overlay {
                    let m = main.max(0.0);
                    let a = aux.max(0.0);
                    let total = m + a;
                    let pigment = if total > 0.0001 {
                        std::array::from_fn(|i| (colors.primary[i] * m + colors.secondary[i] * a) / total)
                    } else {
                        colors.primary
                    };
                    let intensity = 1.0 - (-total * 1.75).exp();
                    let glow = 1.0 - (-white.max(0.0) * 2.5).exp();
                    let feather = smooth(0.98, 0.66, rad);
                    let alpha = (intensity * 0.92 + glow * 0.96).clamp(0.0, 1.0) * feather * coverage;
                    let rgb = std::array::from_fn(|i| safe(pigment[i] + (colors.white[i] - pigment[i]) * glow));
                    let offset = ((iy * ORB + ix) * 4) as usize;
                    store_pixel(&mut out[offset..offset + 4], rgb, alpha);
                    continue;
                }
                col=colors.compose(base,main,aux,white,light);
            }
            let offset=((iy*ORB+ix)*4) as usize;
            store_pixel(&mut out[offset..offset+4],col,if glass_overlay{0.0}else{coverage});
        }
    }
}

fn waiting_crest(u: f32, t: f32) -> f32 {
    (u * 12.2 - t * 1.85 + 0.35 * (u * 5.0 + t * 0.7).sin()).sin()
        + 0.38 * (u * 20.0 + t * 1.25 + 0.8).cos()
}

#[allow(clippy::too_many_arguments)]
fn raster_transfer(
    out: &mut [u8],
    phase: TransferPhase,
    progress: f32,
    incoming: bool,
    light: bool,
    t: f32,
    width: f32,
    band: f32,
    radius: f32,
    motion: bool,
) {
    let progress = safe(progress);
    let r = radius.max(0.0).min(width * 0.5);
    for ix in 0..STRIP_W {
        let u = (ix as f32 + 0.5) / STRIP_W as f32;
        let flow = if incoming { 1.0 - u } else { u };
        let taper = smooth(0.02, 0.16, u) * smooth(0.98, 0.84, u);
        let head = if phase == TransferPhase::Running {
            gauss((flow - progress) * 12.0)
        } else {
            0.0
        };
        let bulge = if phase == TransferPhase::Running && motion {
            gauss((flow - progress) * 10.0) * 2.6 * taper
        } else {
            0.0
        };
        // Circle-corner inset: the conducted edge never cuts across rounded corners.
        let from_side = (u * width).min((1.0 - u) * width);
        let inset = if from_side < r {
            r - (r * r - (from_side - r).powi(2)).max(0.0).sqrt()
        } else {
            0.0
        };
        let surf = 0.74 + 0.26 * (flow * 28.0 - t * 9.5 + (flow * 9.0).sin() * 1.5).sin();
        let dist_c = (u - 0.5).abs() * 2.0;
        let wait_wave = (0.5 + 0.5 * (dist_c * 13.0 + t * 6.0).sin()).powf(2.2);
        let wait_pool = gauss(dist_c * 4.2) * (0.78 + 0.32 * (t * 5.2).sin());
        let crest = waiting_crest(flow, t);
        let filled = smooth(progress + 0.028, progress - 0.015, flow);
        let done_pulse = 0.88 + 0.22 * (t * 6.5).sin();
        for iy in 0..STRIP_H {
            let vertical = (iy as f32 + 0.5) / STRIP_H as f32;
            let swell = if phase == TransferPhase::Waiting && motion {
                crest * taper * band * 0.10
            } else {
                0.0
            };
            let distance = band - vertical * (band + 3.5) - inset + bulge;
            let above = (distance - swell).max(0.0);
            let coverage = smooth(-0.6, 0.5, distance);
            let v_fade = smooth(0.04, 0.92, vertical);
            let band_w = (-above / band.max(1.0)).exp() * v_fade * v_fade;
            let band_m = (-above / (band * 0.34).max(1.0)).exp() * v_fade;
            let band_c = (-above / 1.9).exp() * smooth(0.45, 0.98, vertical);

            let (mut rgb, lum) = match phase {
                TransferPhase::Waiting => {
                    let body = (band_w * 0.65 + band_m * 1.05) * (wait_wave * 0.85 + wait_pool);
                    let rim = band_c * (wait_wave * 0.85 + wait_pool * 1.45);
                    let mut c = [0.22 * body, 0.76 * body, 1.0 * body];
                    if !light {
                        add(&mut c, [0.95, 0.99, 1.0], rim);
                    }
                    (c, body + rim)
                }
                TransferPhase::Running => {
                    let tc = mix([0.14, 0.68, 1.0], [0.22, 0.98, 0.86], flow);
                    let body = (band_w * 0.74 + band_m * 1.15) * filled * surf;
                    let rim = band_c * filled * 1.05;
                    let head_aura = band_w * 1.30 * head;
                    let head_core = (band_m * 1.35 + band_c * 1.75) * head;
                    let mut c = [tc[0] * body, tc[1] * body, tc[2] * body];
                    add(&mut c, [0.48, 0.96, 1.0], head_aura);
                    if !light {
                        add(&mut c, [0.92, 0.99, 1.0], rim);
                        add(&mut c, [1.0, 1.0, 1.0], head_core);
                    } else {
                        add(&mut c, [0.18, 0.72, 0.96], head_core * 0.55);
                    }
                    (c, body + rim + head_aura + head_core)
                }
                TransferPhase::Done => {
                    let body = (band_w * 0.82 + band_m * 1.25) * done_pulse;
                    let rim = band_c * 1.25 * done_pulse;
                    let mut c = [0.16 * body, 0.92 * body, 0.56 * body];
                    if !light {
                        add(&mut c, [0.92, 1.0, 0.96], rim);
                    }
                    (c, body + rim)
                }
                TransferPhase::Failed => {
                    let body = band_w * 0.68 + band_m * 0.95;
                    let rim = band_c * 0.90;
                    let mut c = [0.94 * body, 0.32 * body, 0.36 * body];
                    if !light {
                        add(&mut c, [1.0, 0.86, 0.88], rim);
                    }
                    (c, body + rim)
                }
                TransferPhase::Idle => ([0.0; 3], 0.0),
            };
            let alpha = coverage * (1.0 - (-lum * 1.15).exp()) * if light { 0.76 } else { 0.96 };
            if lum > 0.0001 {
                let peak = rgb[0].max(rgb[1]).max(rgb[2]).max(1.0);
                for ch in &mut rgb {
                    *ch = safe(*ch / peak);
                }
            }
            let offset = ((iy * STRIP_W + ix) * 4) as usize;
            store_pixel(&mut out[offset..offset + 4], rgb, alpha);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
fn reference_raster_agent(out: &mut [u8], phase: u8, accent: Color4, light: bool, t: f32) {
    let colors=crate::agent_palette::AgentPalette::new(accent);
    let base=mix(if light {[0.93,0.94,0.96]}else{[0.035,0.045,0.07]},colors.primary,
        if light{0.10}else{0.12});
    // Positions/tempo retain the four existing choreographies. Pigment and tiny white heads
    // have independent weights: broad colored trails never turn into a single clipped RGB blob.
    let mut blobs=[([0.0;2],0.0_f32,0.0_f32,0.0_f32);12];
    if phase==2 {
        for k in 0..2 {for trail in 0..6 {
            let a=t*(2.0+k as f32*0.55)+k as f32*std::f32::consts::PI-trail as f32*0.42;
            let x=a.cos()*0.64;let y=a.sin()*0.40+(t*0.8+k as f32).sin()*0.06;
            let tilt:f32=if k==0{0.45}else{-0.45};
            let fade=1.0-trail as f32/6.0;
            blobs[k*6+trail]=([x*tilt.cos()-y*tilt.sin(),x*tilt.sin()+y*tilt.cos()],
                fade*(0.86+0.14*a.sin()),4.6+trail as f32*0.30,if k==0{0.04}else{0.98});
        }}
    }
    let cycle=(t*0.78).fract();
    let beat=gauss((cycle-0.14)/0.055)+0.68*gauss((cycle-0.32)/0.07);
    for ix in 0..ORB {
        let x=(ix as f32+0.5)/ORB as f32*2.0-1.0;
        let env=smooth(0.98,0.18,x.abs());
        let water=-0.03+0.10*x*x+(x*3.8+t*1.25).sin()*0.14+(x*6.5-t*0.95).cos()*0.06;
        let breath=0.78+0.22*(t*1.9).sin();
        let shine=gauss((x-(t*0.8).sin()*0.52)*4.4);
        let waves=[-0.06+(x*5.2-t*3.4).sin()*0.25*env,
            0.10+(x*7.1+t*2.8+1.2).sin()*0.20*env,
            0.22+(x*4.4-t*3.7+2.4).cos()*0.18*env];
        for iy in 0..ORB {
            let y=(iy as f32+0.5)/ORB as f32*2.0-1.0;
            let rad=x.hypot(y);
            let coverage=((1.0-rad)*ORB as f32*0.5+0.5).clamp(0.0,1.0);
            let mut col=base;
            if coverage>0.0 {
                let (mut main,mut aux,mut white)=(0.0,0.0,0.0);
                match phase {
                    1=>{
                        let dist=y-water;
                        main=gauss(dist*4.2)*env*1.15*breath;
                        aux=gauss((dist-0.20)*8.0)*env*0.42*breath;
                        white=gauss(dist*23.0)*env*(0.10+0.55*shine)*breath;
                    }
                    2=>{
                        for (i,(pt,fade,width,secondary)) in blobs.iter().enumerate() {
                            let d=(x-pt[0]).hypot(y-pt[1]);
                            let weight=gauss(d*width)*fade*if i<6{1.05}else{0.55};
                            main+=weight*(1.0-secondary);aux+=weight*secondary;
                            // White heads remain bright, but have much smaller area than their trails.
                            let head=if i%6==0{0.95}else if i%6==1{0.16}else{0.025};
                            white+=gauss(d*13.0)*fade*head;
                        }
                    }
                    3=>{
                        let r1=gauss((y-waves[0])*8.5)*env;
                        let r2=gauss((y-waves[1])*8.0)*env;
                        let r3=gauss((y-waves[2])*9.0)*env;
                        main=r1*1.25+r2*0.18+r3*0.43;
                        aux=r2*0.60+r3*0.14;
                        white=(r1*r2+r2*r3)*0.14+gauss((y-waves[0])*25.0)*env*shine*0.44;
                    }
                    4=>{
                        let ring=gauss((rad-smooth(0.1,0.95,cycle)*0.95)*10.0)
                            *(1.0-cycle)*smooth(0.08,0.25,cycle);
                        let dist=y-water;
                        main=gauss(dist*7.5)*env*(0.80+0.80*beat)+ring*0.85;
                        aux=gauss((dist-0.18)*10.0)*env*0.22+ring*0.14;
                        white=gauss(dist*23.0)*env*shine*(0.14+0.65*beat);
                    }
                    5=>{
                        // Completion: gathered liquid settles into a closed, gently
                        // breathing bloom around one pearl. Not a running spinner,
                        // progress meter, static tick, or an outside celebration halo.
                        let angle=y.atan2(x);
                        let bloom=0.49+0.065*(angle*3.0+t*0.42).sin()+0.03*(angle*2.0-t*0.31).cos();
                        let ribbon=gauss((rad-bloom)*10.5);
                        let pearl=gauss(rad*7.2);
                        let calm=0.88+0.12*(t*1.35).sin();
                        main=ribbon*(0.96+0.14*(angle+t*0.22).cos())+gauss(rad*3.4)*0.32;
                        aux=gauss((rad-bloom-0.09)*14.0)*(0.20+0.18*(angle-t*0.30).sin().max(0.0));
                        white=pearl*0.86*calm+gauss((rad-bloom)*28.0)
                            *gauss((angle-(t*0.42).sin()*1.6)*2.6)*0.40;
                    }
                    6=>{
                        // Failed: fractured diagonal fluid embers with an unstable shuddering core.
                        let jitter=(t*5.4).sin()*0.028+(t*11.3).cos()*0.014;
                        let u=(x+y)*0.7071;
                        let v=(y-x)*0.7071;
                        let span_u=smooth(0.84,0.22,v.abs());
                        let span_v=smooth(0.84,0.22,u.abs());
                        let b1=gauss((u-jitter-0.04*(v*4.0+t*2.0).sin())*7.8)*span_u;
                        let b2=gauss((v+jitter+0.04*(u*4.0-t*2.3).cos())*7.8)*span_v;
                        let flicker=0.72+0.28*(t*3.6).sin().abs();
                        let core=gauss(rad*5.4)*flicker;
                        main=(b1+b2)*0.92*flicker+core*0.58;
                        aux=(gauss((u+0.14)*9.0)*span_u+gauss((v-0.14)*9.0)*span_v)*0.22;
                        white=(b1*b2)*0.78*flicker+gauss(rad*11.5)*0.48*flicker;
                    }
                    7=>{
                        // Interrupted: suspended twin vertical fluid columns separated by a calm gap.
                        let drift=(t*0.55).sin()*0.03;
                        let v_env=smooth(0.78,0.22,(y-drift).abs());
                        let left_col=gauss((x+0.28)*8.6)*v_env;
                        let right_col=gauss((x-0.28)*8.6)*v_env;
                        let breath_col=0.86+0.14*(t*0.95).sin();
                        main=(left_col+right_col)*0.96*breath_col;
                        aux=(gauss((x+0.28)*4.8)+gauss((x-0.28)*4.8))*v_env*0.24;
                        white=(gauss((x+0.28)*19.0)+gauss((x-0.28)*19.0))*v_env*0.30*breath_col;
                    }
                    8=>{
                        // WaitingInput: two gentle floating liquid pearls conversing with a soft outer halo.
                        let bob1=(t*1.45).sin()*0.075;
                        let bob2=(t*1.45+2.2).sin()*0.075;
                        let d1=(x+0.23).hypot(y-bob1);
                        let d2=(x-0.25).hypot(y+0.04-bob2);
                        let p1=gauss(d1*4.8);
                        let p2=gauss(d2*6.2);
                        let halo_cycle=(t*0.46).fract();
                        let halo=gauss((rad-smooth(0.24,0.90,halo_cycle)*0.86)*11.0)
                            *(1.0-halo_cycle)*smooth(0.06,0.26,halo_cycle)*0.52;
                        main=p1*1.05+p2*0.82+halo*0.65;
                        aux=gauss(d1*3.1)*0.24+gauss(d2*3.8)*0.26+halo*0.24;
                        white=gauss(d1*11.5)*0.72+gauss(d2*13.5)*0.56;
                    }
                    _=>{}
                }
                col=colors.compose(base,main,aux,white,light);
            }
            let offset=((iy*ORB+ix)*4) as usize;
            store_pixel(&mut out[offset..offset+4],col,coverage);
        }
    }
}


    #[test]
    fn optimized_trails_match_reference_pixels() {
        let mut a=vec![0;(ORB*ORB*4) as usize];let mut b=a.clone();
        for light in [false,true] {for color in [0xFF8900,0x3899FF,0x98DBB0] {
            for frame in 0..90 {
                let accent=Color4::from_hex(color,1.0);let time=frame as f32/13.0;
                raster_agent(&mut a,2,accent,light,time);
                reference_raster_agent(&mut b,2,accent,light,time);
                let delta=a.iter().zip(&b).map(|(a,b)|a.abs_diff(*b)).max().unwrap();
                assert!(delta<=1,"one 8-bit rounding unit, not an appearance change: {delta}");
            }
        }}
    }
    #[test]
    fn optimized_trail_cpu_comparison() {
        let mut out=vec![0;(ORB*ORB*4) as usize];let mut timings=[0.0;2];
        for (i,paint) in [reference_raster_agent as fn(&mut [u8],u8,Color4,bool,f32),raster_agent].into_iter().enumerate() {
            let start=std::time::Instant::now();
            for frame in 0..300 {paint(&mut out,2,Color4::from_hex(0xFF8900,1.0),false,frame as f32/30.0);std::hint::black_box(&out);}
            timings[i]=start.elapsed().as_secs_f64()*1000.0/300.0;
        }
        println!("Tool orb reference {:.3} ms/frame; optimized {:.3} ms/frame; {:.1}% less CPU raster time",timings[0],timings[1],(1.0-timings[1]/timings[0])*100.0);
    }
    #[test]
    fn orange_tool_keeps_local_white_heads_without_bleaching_the_whole_ball() {
        let mut saw_white=false;let mut saw_primary=false;let mut saw_secondary=false;
        for frame in 0..60 {
            let mut pixels=vec![0;(ORB*ORB*4) as usize];
            raster_agent(&mut pixels,2,Color4::from_hex(0xFF8900,1.0),false,frame as f32/10.0);
            let mut white=0;let mut inside=0;
            for px in pixels.chunks_exact(4).filter(|p|p[3]==255) {
                inside+=1;let (b,g,r)=(px[0] as i32,px[1] as i32,px[2] as i32);
                if b.min(g).min(r)>210 && b.max(g).max(r)-b.min(g).min(r)<40{white+=1;}
                saw_primary|=r>110&&r>g+25&&r>b+25;
                saw_secondary|=b>90&&b>g+25;
            }
            saw_white|=white>0;
            assert!(white*10<inside,"white heads must stay local, frame {frame}");
        }
        assert!(saw_white&&saw_primary&&saw_secondary,"preserve white light AND both pigments");
    }
    #[test]
    fn waiting_swells_are_asymmetric_and_smooth_through_the_middle() {
        for frame in 0..120 {
            let t=frame as f32/30.0;
            let h=0.0005;
            let a=waiting_crest(0.5-h,t);let b=waiting_crest(0.5,t);let c=waiting_crest(0.5+h,t);
            assert!((a-2.0*b+c).abs()<0.0005,"no cusp or crossed peak at the centre");
            let imbalance=(waiting_crest(0.2,t)-waiting_crest(0.8,t)).abs()
                +(waiting_crest(0.32,t)-waiting_crest(0.68,t)).abs();
            assert!(imbalance>0.02,"not mirrored swells");
        }
        for i in 0..100 {
            let u=i as f32/100.0;
            assert!((waiting_crest(u,0.43)-waiting_crest(u,0.43+1.0/30.0)).abs()<0.1);
        }
    }
    #[test]
    fn lifecycle_mapping_preserves_terminal_and_unknown_states() {
        assert_eq!(agent_fluid_phase(AgentPhase::Approval), Some(4));
        assert_eq!(agent_fluid_phase(AgentPhase::Done), Some(5));
        assert_eq!(agent_fluid_phase(AgentPhase::Failed), Some(6));
        assert_eq!(agent_fluid_phase(AgentPhase::Interrupted), Some(7));
        assert_eq!(agent_fluid_phase(AgentPhase::WaitingInput), Some(8));
        assert_eq!(agent_fluid_phase(AgentPhase::Idle), None);
        assert!(transfer_fluid_animated(TransferPhase::Done));
        assert!(!transfer_fluid_animated(TransferPhase::Failed));
    }
    #[test]
    fn five_distinct_moving_opaque_orbs_without_outside_halo() {
        let mut prev = Vec::new();
        for light in [false, true] {
            for phase in 1..=8 {
                let mut a = vec![0; (ORB * ORB * 4) as usize];
                let mut b = a.clone();
                raster_agent(&mut a, phase, Color4::from_hex(0x52ABFF, 1.0), light, 0.0);
                raster_agent(&mut b, phase, Color4::from_hex(0x52ABFF, 1.0), light, 0.27);
                assert_ne!(a, b);
                assert_ne!(a, prev);
                prev = a.clone();
                assert_eq!(a[3], 0);
                assert_eq!(a[((ORB / 2 * ORB + ORB / 2) * 4 + 3) as usize], 255);
                for px in a.chunks_exact(4) {
                    assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
                }
            }
        }
    }
    #[test]
    fn reduced_motion_is_time_independent_and_cache_clock_is_bounded() {
        assert_eq!(clock(12.0, false), clock(99.0, false));
        assert_eq!(clock(f32::NAN, true), (0, 0.0));
        assert_eq!(clock(0.01, true), clock(0.02, true));
        assert_ne!(clock(0.02, true), clock(0.05, true));
    }
    #[test]
    fn transfer_uses_reported_progress_and_receive_reverses_direction() {
        let raster = |p, incoming| {
            let mut out = vec![0; (STRIP_W * STRIP_H * 4) as usize];
            raster_transfer(
                &mut out,
                TransferPhase::Running,
                p,
                incoming,
                false,
                0.5,
                384.0,
                24.0,
                16.0,
                true,
            );
            out
        };
        let a = raster(0.3, false);
        let b = raster(0.7, false);
        assert_ne!(a, b);
        let rx = raster(0.3, true);
        for y in 0..STRIP_H {
            for x in 0..STRIP_W {
                let i = ((y * STRIP_W + x) * 4) as usize;
                let j = ((y * STRIP_W + STRIP_W - 1 - x) * 4) as usize;
                assert!((a[i + 3] as i32 - rx[j + 3] as i32).abs() <= 2);
            }
        }
        assert_eq!(raster(f32::NAN, false), raster(0.0, false));
    }
    #[test]
    fn device_textures_update_in_place_and_deduplicate_the_same_frame() {
        use windows::core::Interface;
        let pal = glint_core::ThemeKind::Dark.palette();
        let params = crate::GlassDrawParams {
            canvas_w_px: 64.0,
            canvas_h_px: 64.0,
            dpi_scale: 1.0,
            tall_factor: 0.0,
            time_sec: 0.0,
            rect_left_px: 8.0,
            rect_top_px: 8.0,
            rect_w_px: 48.0,
            rect_h_px: 48.0,
            radius_top_px: 16.0,
            radius_bot_px: 16.0,
            shoulder_px: 0.0,
            refraction_mix: 0.0,
            is_glass: false,
            is_light: false,
            shadow_opacity: 0.0,
            surface_top: pal.surface_top,
            surface_bot: pal.surface_bottom,
            rim_color: pal.rim,
            ripples: [[0.0; 4]; 2],
            orbs: [crate::DropletOrbUniform::default(); 3],
            effects: crate::GlassEffects::from_palette(pal, ScreenEdge::Top, false),
        };
        crate::render_ui_offscreen(64, 64, 96, &params, |_, d, _| {
            let paint = OrganicFluidPaint::default();
            let key = Key {
                kind: 1,
                color: [0; 3],
                light: false,
                glass: false,
            };
            let a = paint.texture(d, key, [0; 5], |out| out.fill(0)).unwrap();
            let b = paint
                .texture(d, key, [0; 5], |_| {
                    panic!("same frame must not be regenerated")
                })
                .unwrap();
            let c = paint.texture(d, key, [1; 5], |out| out.fill(42)).unwrap();
            assert_eq!(a.as_raw(), b.as_raw());
            assert_eq!(a.as_raw(), c.as_raw());
            assert_eq!(paint.entries.borrow().len(), 1);
            let completed=Key{kind:8,..key};let transfer=Key{kind:11,..key};
            let done=paint.texture(d,completed,[0;5],|out|{assert_eq!(out.len(),(ORB*ORB*4) as usize);out.fill(0);}).unwrap();
            let strip=paint.texture(d,transfer,[0;5],|out|{assert_eq!(out.len(),(STRIP_W*STRIP_H*4) as usize);out.fill(0);}).unwrap();
            assert_ne!(done.as_raw(),strip.as_raw());
            for i in 1..=32 {
                let key = Key {
                    kind: 1,
                    color: [i; 3],
                    light: false,
                    glass: false,
                };
                paint.texture(d, key, [0; 5], |out| out.fill(0)).unwrap();
            }
            assert_eq!(paint.entries.borrow().len(), MAX_TEXTURES);
        })
        .unwrap();
    }
    #[test]
    fn fluid_cpu_frame_cost_report() {
        // Same bounded working set as a frame with all four states and a transfer.
        let mut orb = vec![0; (ORB * ORB * 4) as usize];
        let mut strip = vec![0; (STRIP_W * STRIP_H * 4) as usize];
        let start = std::time::Instant::now();
        for frame in 0..30 {
            for phase in 1..=4 {
                raster_agent(
                    &mut orb,
                    phase,
                    Color4::from_hex(0x3899FF, 1.0),
                    false,
                    frame as f32 / 30.0,
                );
                std::hint::black_box(&orb);
            }
            raster_transfer(
                &mut strip,
                TransferPhase::Running,
                0.32,
                false,
                false,
                frame as f32 / 30.0,
                760.0,
                24.0,
                24.0,
                true,
            );
            std::hint::black_box(&strip);
        }
        println!(
            "Four states + LocalSend CPU raster: {:.3} ms/frame (30 frames)",
            start.elapsed().as_secs_f64() * 1000.0 / 30.0
        );
    }
}
