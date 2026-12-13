use glint_core::{Color4, WaveDissolveState};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_POINT_2F, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BUFFER_PRECISION_8BPC_UNORM, D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
    D2D1_COLOR_SPACE_SRGB, D2D1_EXTEND_MODE_CLAMP, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_ROUNDED_RECT, ID2D1DeviceContext, ID2D1Factory1,
};

fn to_d2d_color(c: Color4) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

/// Only the fluid rotates with the attachment edge; text and controls stay upright.
#[allow(clippy::too_many_arguments)]
pub fn draw_audio_wave_on_edge(factory:&ID2D1Factory1,d2d:&ID2D1DeviceContext,
    left:f32,top:f32,width:f32,height:f32,radius:f32,wave:&WaveDissolveState,accent:Color4,edge:glint_core::ScreenEdge) {
    use glint_core::ScreenEdge;
    use windows::Foundation::Numerics::Matrix3x2;
    if edge==ScreenEdge::Top {draw_audio_wave(factory,d2d,left,top,width,height,radius,wave,accent);return;}
    let (a,b,c,d,tx,ty,w,h)=match edge {
        ScreenEdge::Bottom=>(1.0,0.0,0.0,-1.0,left,top+height,width,height),
        ScreenEdge::Left=>(0.0,1.0,1.0,0.0,left,top,height,width),
        ScreenEdge::Right=>(0.0,1.0,-1.0,0.0,left+width,top,height,width),
        ScreenEdge::Top=>unreachable!(),
    };
    let mut old=Matrix3x2::default();unsafe{d2d.GetTransform(&mut old);}
    let transform=Matrix3x2{M11:a*old.M11+b*old.M21,M12:a*old.M12+b*old.M22,
        M21:c*old.M11+d*old.M21,M22:c*old.M12+d*old.M22,
        M31:tx*old.M11+ty*old.M21+old.M31,M32:tx*old.M12+ty*old.M22+old.M32};
    unsafe{d2d.SetTransform(&transform);}
    draw_audio_wave(factory,d2d,0.0,0.0,w,h,radius,wave,accent);
    unsafe{d2d.SetTransform(&old);}
}

/// Draws the LocalSend-style customizable audio plasma wave clipped cleanly inside the pill.
/// Automatically fades and recedes into the bottom rim during the ~180 ms expand transition.
pub fn draw_audio_wave(
    factory: &ID2D1Factory1,
    d2d: &ID2D1DeviceContext,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    radius: f32,
    wave: &WaveDissolveState,
    accent: Color4,
) {
    if !wave.is_visible() || width < 24.0 || height < 12.0 {
        return;
    }
    let op = wave.opacity.clamp(0.0, 1.0);
    let bottom = top + height;
    let max_amp = (height * 0.44).min(18.0) * (0.28 + 0.72 * wave.energy.clamp(0.0, 1.0)) * op;

    unsafe {
        let rr = D2D1_ROUNDED_RECT {
            rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                left,
                top,
                right: left + width,
                bottom,
            },
            radiusX: radius,
            radiusY: radius,
        };
        let Ok(clip_geom) = factory.CreateRoundedRectangleGeometry(&rr) else {
            return;
        };
        let Ok(layer) = d2d.CreateLayer(None) else {
            return;
        };
        let layer_params = windows::Win32::Graphics::Direct2D::D2D1_LAYER_PARAMETERS1 {
            contentBounds: rr.rect,
            geometricMask: std::mem::ManuallyDrop::new(Some(clip_geom.into())),
            maskAntialiasMode:
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: windows::Foundation::Numerics::Matrix3x2::identity(),
            opacity: op,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: windows::Win32::Graphics::Direct2D::D2D1_LAYER_OPTIONS1_NONE,
        };
        d2d.PushLayer(&layer_params, &layer);
        // Drop geometricMask cleanly after PushLayer copied its COM ref
        let _ = std::mem::ManuallyDrop::into_inner(layer_params.geometricMask);

        // Two layered sinusoidal fluid waves (back bloom + front plasma crest)
        for pass in 0..2 {
            let is_front = pass == 1;
            let phase_off = if is_front { 0.0 } else { 1.45 };
            let freq = if is_front { 2.35 } else { 1.85 };
            let amp_scale = if is_front { 0.92 } else { 1.08 };
            let steps = 28usize;

            let Ok(fill_geo) = factory.CreatePathGeometry() else {
                continue;
            };
            let Ok(sink) = fill_geo.Open() else {
                continue;
            };
            let Ok(crest_geo) = factory.CreatePathGeometry() else {
                let _ = sink.Close();
                continue;
            };
            let Ok(crest_sink) = crest_geo.Open() else {
                let _ = sink.Close();
                continue;
            };

            let mut first = D2D_POINT_2F { x: left, y: bottom };
            for i in 0..=steps {
                let u = i as f32 / steps as f32;
                let x = left + u * width;
                // Taper gently near rounded corners so wave sits naturally inside the pill
                let edge_env = (u * std::f32::consts::PI).sin().powf(0.55);
                let band_f = u * 5.0;
                let b0 = (band_f.floor() as usize).min(5);
                let b1 = (b0 + 1).min(5);
                let frac = band_f - b0 as f32;
                let band_lvl = wave.levels[b0] * (1.0 - frac) + wave.levels[b1] * frac;
                let h = (2.2 * op)
                    + max_amp
                        * amp_scale
                        * edge_env
                        * (0.42
                            + 0.34
                                * ((u * std::f32::consts::TAU * freq + wave.phase + phase_off)
                                    .sin()
                                    * 0.5
                                    + 0.5)
                            + 0.24 * band_lvl);
                let pt = D2D_POINT_2F {
                    x,
                    y: (bottom - h).max(top + 2.0),
                };
                if i == 0 {
                    first = pt;
                    sink.BeginFigure(D2D_POINT_2F { x: left, y: bottom }, D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(pt);
                    crest_sink.BeginFigure(pt, D2D1_FIGURE_BEGIN_HOLLOW);
                } else {
                    sink.AddLine(pt);
                    crest_sink.AddLine(pt);
                }
            }
            let _ = first;
            sink.AddLine(D2D_POINT_2F {
                x: left + width,
                y: bottom,
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            crest_sink.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = crest_sink.Close();

            let top_alpha = if is_front { 0.56 } else { 0.30 };
            let bot_alpha = if is_front { 0.24 } else { 0.10 };
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: to_d2d_color(accent.with_alpha(top_alpha)),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: to_d2d_color(accent.with_alpha(bot_alpha)),
                },
            ];
            if let Ok(stop_col) = d2d.CreateGradientStopCollection(
                &stops,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_BUFFER_PRECISION_8BPC_UNORM,
                D2D1_EXTEND_MODE_CLAMP,
                D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
            ) {
                let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F {
                        x: left,
                        y: bottom - max_amp - 4.0,
                    },
                    endPoint: D2D_POINT_2F { x: left, y: bottom },
                };
                if let Ok(brush) = d2d.CreateLinearGradientBrush(&props, None, &stop_col) {
                    d2d.FillGeometry(&fill_geo, &brush, None);
                }
            }

            if is_front {
                let crest_col = Color4::rgba(
                    (accent.r * 0.55 + 0.45).min(1.0),
                    (accent.g * 0.55 + 0.45).min(1.0),
                    (accent.b * 0.55 + 0.45).min(1.0),
                    0.82 * op,
                );
                if let Ok(crest_brush) = d2d.CreateSolidColorBrush(&to_d2d_color(crest_col), None) {
                    d2d.DrawGeometry(&crest_geo, &crest_brush, 1.35, None);
                }
            }
        }

        d2d.PopLayer();
    }
}
