use glint_core::Color4;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_POINT_2F, D2D1_COLOR_F, D2D1_GRADIENT_STOP,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BUFFER_PRECISION_8BPC_UNORM, D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
    D2D1_COLOR_SPACE_SRGB, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
    ID2D1DeviceContext, ID2D1SolidColorBrush,
};

fn to_c(c: Color4) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

/// Renders a luxury 3D liquid crystal water droplet matching BrimDeck's smoothed
/// `LiquidLightPaint.cs` (silky smoky-slate upper dome transitioning continuously into a
/// translucent crystal lower hemisphere, zero hard equator line on white wallpapers).
pub fn draw_liquid_droplet(
    d2d: &ID2D1DeviceContext,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    radius: f32,
    accent: Color4,
    phase_pulse: f32,
    alpha: f32,
) {
    if radius <= 2.0 || alpha <= 0.01 {
        return;
    }
    let ell = D2D1_ELLIPSE {
        point: D2D_POINT_2F { x: cx, y: cy },
        radiusX: radius,
        radiusY: radius,
    };

    unsafe {
        // 1. Soft outer ambient halo tinted by agent state accent
        let halo_r = radius * (1.22 + 0.08 * phase_pulse);
        let halo_stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: to_c(accent.with_alpha((0.26 + 0.14 * phase_pulse) * alpha)),
            },
            D2D1_GRADIENT_STOP {
                position: 0.65,
                color: to_c(accent.with_alpha(0.08 * alpha)),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: to_c(accent.with_alpha(0.0)),
            },
        ];
        if let Ok(sc) = d2d.CreateGradientStopCollection(
            &halo_stops,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_BUFFER_PRECISION_8BPC_UNORM,
            D2D1_EXTEND_MODE_CLAMP,
            D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
        ) {
            let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: D2D_POINT_2F { x: cx, y: cy },
                gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 },
                radiusX: halo_r,
                radiusY: halo_r,
            };
            if let Ok(gb) = d2d.CreateRadialGradientBrush(&props, None, &sc) {
                let halo_ell = D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: halo_r,
                    radiusY: halo_r,
                };
                d2d.FillEllipse(&halo_ell, &gb);
            }
        }

        // 2. Silky continuous smoky-slate-to-crystal body (alpha 228 -> 48)
        let body_stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: to_c(Color4::rgba(22.0 / 255.0, 30.0 / 255.0, 44.0 / 255.0, 0.89 * alpha)),
            },
            D2D1_GRADIENT_STOP {
                position: 0.28,
                color: to_c(Color4::rgba(24.0 / 255.0, 34.0 / 255.0, 50.0 / 255.0, 0.78 * alpha)),
            },
            D2D1_GRADIENT_STOP {
                position: 0.56,
                color: to_c(Color4::rgba(28.0 / 255.0, 42.0 / 255.0, 60.0 / 255.0, 0.50 * alpha)),
            },
            D2D1_GRADIENT_STOP {
                position: 0.84,
                color: to_c(Color4::rgba(34.0 / 255.0, 50.0 / 255.0, 72.0 / 255.0, 0.28 * alpha)),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: to_c(Color4::rgba(42.0 / 255.0, 62.0 / 255.0, 88.0 / 255.0, 0.22 * alpha)),
            },
        ];
        if let Ok(sc) = d2d.CreateGradientStopCollection(
            &body_stops,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_BUFFER_PRECISION_8BPC_UNORM,
            D2D1_EXTEND_MODE_CLAMP,
            D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
        ) {
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F {
                    x: cx,
                    y: cy - radius,
                },
                endPoint: D2D_POINT_2F {
                    x: cx,
                    y: cy + radius,
                },
            };
            if let Ok(lb) = d2d.CreateLinearGradientBrush(&props, None, &sc) {
                d2d.FillEllipse(&ell, &lb);
            }
        }

        // 3. Internal living accent core glow
        let core_stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: to_c(accent.with_alpha((0.52 + 0.25 * phase_pulse) * alpha)),
            },
            D2D1_GRADIENT_STOP {
                position: 0.58,
                color: to_c(accent.with_alpha(0.16 * alpha)),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: to_c(accent.with_alpha(0.0)),
            },
        ];
        if let Ok(sc) = d2d.CreateGradientStopCollection(
            &core_stops,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_BUFFER_PRECISION_8BPC_UNORM,
            D2D1_EXTEND_MODE_CLAMP,
            D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
        ) {
            let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: D2D_POINT_2F {
                    x: cx,
                    y: cy + radius * 0.12,
                },
                gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 },
                radiusX: radius * 0.72,
                radiusY: radius * 0.72,
            };
            if let Ok(gb) = d2d.CreateRadialGradientBrush(&props, None, &sc) {
                d2d.FillEllipse(&ell, &gb);
            }
        }

        // 4. Upper-left crisp specular droplet dome glint
        brush.SetColor(&to_c(Color4::rgba(1.0, 1.0, 1.0, 0.36 * alpha)));
        let spec_ell = D2D1_ELLIPSE {
            point: D2D_POINT_2F {
                x: cx - radius * 0.28,
                y: cy - radius * 0.34,
            },
            radiusX: radius * 0.28,
            radiusY: radius * 0.18,
        };
        d2d.FillEllipse(&spec_ell, brush);

        // 5. Lower meniscus crystal bounce
        brush.SetColor(&to_c(Color4::rgba(0.88, 0.96, 1.0, 0.26 * alpha)));
        let bot_ell = D2D1_ELLIPSE {
            point: D2D_POINT_2F {
                x: cx,
                y: cy + radius * 0.64,
            },
            radiusX: radius * 0.44,
            radiusY: radius * 0.16,
        };
        d2d.FillEllipse(&bot_ell, brush);

        // 6. 360-degree glass rim (subtle upper edge + luminous bottom catchlight)
        let rim_stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: to_c(Color4::rgba(0.72, 0.80, 0.90, 0.22 * alpha)),
            },
            D2D1_GRADIENT_STOP {
                position: 0.55,
                color: to_c(Color4::rgba(0.66, 0.76, 0.88, 0.14 * alpha)),
            },
            D2D1_GRADIENT_STOP {
                position: 0.85,
                color: to_c(Color4::rgba(0.88, 0.95, 1.0, 0.32 * alpha)),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: to_c(Color4::rgba(1.0, 1.0, 1.0, 0.62 * alpha)),
            },
        ];
        if let Ok(sc) = d2d.CreateGradientStopCollection(
            &rim_stops,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_BUFFER_PRECISION_8BPC_UNORM,
            D2D1_EXTEND_MODE_CLAMP,
            D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
        ) {
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F {
                    x: cx,
                    y: cy - radius,
                },
                endPoint: D2D_POINT_2F {
                    x: cx,
                    y: cy + radius,
                },
            };
            if let Ok(lb) = d2d.CreateLinearGradientBrush(&props, None, &sc) {
                d2d.DrawEllipse(&ell, &lb, 1.05, None);
            }
        }
    }
}
