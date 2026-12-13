use glint_core::Color4;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_POINT_2F, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_CAP_STYLE_ROUND, D2D1_ELLIPSE,
    D2D1_LINE_JOIN_ROUND, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES1,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, ID2D1DeviceContext, ID2D1Factory1, ID2D1SolidColorBrush,
    ID2D1StrokeStyle,
};

fn to_c(c: Color4) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

/// A timestamp-positioned run. The caller splits missing samples and long gaps,
/// so neither its line nor its fill connects across unavailable readings.
pub fn draw_chart_path(
    factory: &ID2D1Factory1,
    d2d: &ID2D1DeviceContext,
    brush: &ID2D1SolidColorBrush,
    points: &[(f32, f32)],
    baseline: f32,
    color: Color4,
    fill_alpha: f32,
    stroke_width: f32,
) {
    if points.len() < 2 {
        return;
    }
    unsafe {
        let (Ok(fill), Ok(line)) = (factory.CreatePathGeometry(), factory.CreatePathGeometry())
        else {
            return;
        };
        let (Ok(fs), Ok(ls)) = (fill.Open(), line.Open()) else {
            return;
        };
        fs.BeginFigure(
            D2D_POINT_2F {
                x: points[0].0,
                y: baseline,
            },
            D2D1_FIGURE_BEGIN_FILLED,
        );
        for (i, &(x, y)) in points.iter().enumerate() {
            let point = D2D_POINT_2F { x, y };
            fs.AddLine(point);
            if i == 0 {
                ls.BeginFigure(point, D2D1_FIGURE_BEGIN_HOLLOW);
            } else {
                ls.AddLine(point);
            }
        }
        fs.AddLine(D2D_POINT_2F {
            x: points.last().unwrap().0,
            y: baseline,
        });
        fs.EndFigure(D2D1_FIGURE_END_CLOSED);
        ls.EndFigure(D2D1_FIGURE_END_OPEN);
        if fs.Close().is_err() || ls.Close().is_err() {
            return;
        }
        brush.SetColor(&to_c(color.with_alpha(fill_alpha * color.a)));
        d2d.FillGeometry(&fill, brush, None);
        brush.SetColor(&to_c(color));
        let properties = D2D1_STROKE_STYLE_PROPERTIES1 {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            ..Default::default()
        };
        if let Ok(style) = factory.CreateStrokeStyle(&properties, None) {
            let style: ID2D1StrokeStyle = style.into();
            d2d.DrawGeometry(&line, brush, stroke_width, &style);
        } else {
            d2d.DrawGeometry(&line, brush, stroke_width, None);
        }
    }
}

/// Draws a smooth filled sparkline / 60s trend chart inside `(x, y, w, h)` for normalized `[0, 1]` samples.
pub fn draw_sparkline(
    factory: &ID2D1Factory1,
    d2d: &ID2D1DeviceContext,
    brush: &ID2D1SolidColorBrush,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    samples: &[f32],
    color: Color4,
    fill_alpha: f32,
    stroke_w: f32,
) {
    if samples.len() < 2 || w < 8.0 || h < 6.0 {
        return;
    }
    let n = samples.len();
    let dx = w / (n - 1) as f32;
    let base_y = y + h;

    unsafe {
        let Ok(fill_geo) = factory.CreatePathGeometry() else {
            return;
        };
        let Ok(line_geo) = factory.CreatePathGeometry() else {
            return;
        };
        let (Ok(fs), Ok(ls)) = (fill_geo.Open(), line_geo.Open()) else {
            return;
        };

        for (i, &raw) in samples.iter().enumerate() {
            let v = raw.clamp(0.0, 1.0);
            let px = x + i as f32 * dx;
            let py = base_y - v * (h - 2.0) - 1.0;
            let pt = D2D_POINT_2F { x: px, y: py };
            if i == 0 {
                fs.BeginFigure(D2D_POINT_2F { x: px, y: base_y }, D2D1_FIGURE_BEGIN_FILLED);
                fs.AddLine(pt);
                ls.BeginFigure(pt, D2D1_FIGURE_BEGIN_HOLLOW);
            } else {
                fs.AddLine(pt);
                ls.AddLine(pt);
            }
        }
        fs.AddLine(D2D_POINT_2F {
            x: x + w,
            y: base_y,
        });
        fs.EndFigure(D2D1_FIGURE_END_CLOSED);
        let _ = fs.Close();
        ls.EndFigure(D2D1_FIGURE_END_OPEN);
        let _ = ls.Close();

        if fill_alpha > 0.005 {
            brush.SetColor(&to_c(color.with_alpha(fill_alpha)));
            d2d.FillGeometry(&fill_geo, brush, None);
        }
        brush.SetColor(&to_c(color));
        let props = D2D1_STROKE_STYLE_PROPERTIES1 {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            ..Default::default()
        };
        if let Ok(st) = factory.CreateStrokeStyle(&props, None) {
            let base: ID2D1StrokeStyle = st.into();
            d2d.DrawGeometry(&line_geo, brush, stroke_w, &base);
        } else {
            d2d.DrawGeometry(&line_geo, brush, stroke_w, None);
        }
    }
}

/// Draws a bipolar network chart (download above midline, upload below midline).
pub fn draw_bipolar_chart(
    factory: &ID2D1Factory1,
    d2d: &ID2D1DeviceContext,
    brush: &ID2D1SolidColorBrush,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    down_norm: &[f32],
    up_norm: &[f32],
    down_col: Color4,
    up_col: Color4,
    mid_line: Color4,
) {
    let mid_y = y + h * 0.5;
    let half_h = (h * 0.5 - 2.0).max(4.0);
    unsafe {
        brush.SetColor(&to_c(mid_line));
        d2d.DrawLine(
            D2D_POINT_2F { x, y: mid_y },
            D2D_POINT_2F { x: x + w, y: mid_y },
            brush,
            0.75,
            None,
        );
    }
    draw_sparkline(
        factory, d2d, brush, x, y, w, half_h, down_norm, down_col, 0.18, 1.5,
    );

    if up_norm.len() >= 2 {
        let n = up_norm.len();
        let dx = w / (n - 1) as f32;
        unsafe {
            if let (Ok(fg), Ok(lg)) = (factory.CreatePathGeometry(), factory.CreatePathGeometry()) {
                if let (Ok(fs), Ok(ls)) = (fg.Open(), lg.Open()) {
                    for (i, &raw) in up_norm.iter().enumerate() {
                        let v = raw.clamp(0.0, 1.0);
                        let px = x + i as f32 * dx;
                        let py = mid_y + v * half_h;
                        let pt = D2D_POINT_2F { x: px, y: py };
                        if i == 0 {
                            fs.BeginFigure(
                                D2D_POINT_2F { x: px, y: mid_y },
                                D2D1_FIGURE_BEGIN_FILLED,
                            );
                            fs.AddLine(pt);
                            ls.BeginFigure(pt, D2D1_FIGURE_BEGIN_HOLLOW);
                        } else {
                            fs.AddLine(pt);
                            ls.AddLine(pt);
                        }
                    }
                    fs.AddLine(D2D_POINT_2F { x: x + w, y: mid_y });
                    fs.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = fs.Close();
                    ls.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = ls.Close();
                    brush.SetColor(&to_c(up_col.with_alpha(0.18)));
                    d2d.FillGeometry(&fg, brush, None);
                    brush.SetColor(&to_c(up_col));
                    d2d.DrawGeometry(&lg, brush, 1.5, None);
                }
            }
        }
    }
}

/// Draws vertical CPU per-core utilization columns (matching MonitorRedesign CoreColumnsChart).
pub fn draw_core_columns(
    d2d: &ID2D1DeviceContext,
    brush: &ID2D1SolidColorBrush,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    cores: &[f32],
    base_color: Color4,
    warn_color: Color4,
    crit_color: Color4,
    track_color: Color4,
) {
    if cores.is_empty() || w < 12.0 || h < 8.0 {
        return;
    }
    let n = cores.len().min(32);
    let gap = if n > 16 { 2.0 } else { 3.5 };
    let col_w = ((w - gap * (n - 1) as f32) / n as f32).max(2.0);
    let r = (col_w * 0.35).min(3.0);

    unsafe {
        for (i, &load) in cores.iter().take(n).enumerate() {
            let cx = x + i as f32 * (col_w + gap);
            let frac = (load / 100.0).clamp(0.0, 1.0);
            let track = D2D1_ROUNDED_RECT {
                rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                    left: cx,
                    top: y,
                    right: cx + col_w,
                    bottom: y + h,
                },
                radiusX: r,
                radiusY: r,
            };
            brush.SetColor(&to_c(track_color));
            d2d.FillRoundedRectangle(&track, brush);

            let bar_h = (h * frac).max(2.0);
            let c = if load >= 90.0 {
                crit_color
            } else if load >= 75.0 {
                warn_color
            } else {
                base_color
            };
            let bar = D2D1_ROUNDED_RECT {
                rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                    left: cx,
                    top: y + h - bar_h,
                    right: cx + col_w,
                    bottom: y + h,
                },
                radiusX: r,
                radiusY: r,
            };
            brush.SetColor(&to_c(c));
            d2d.FillRoundedRectangle(&bar, brush);
        }
    }
}

/// Draws a sleek battery / progress circular arc ring starting at 12 o'clock clockwise.
pub fn draw_progress_ring(
    factory: &ID2D1Factory1,
    d2d: &ID2D1DeviceContext,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    radius: f32,
    stroke_w: f32,
    fraction: f32,
    track: Color4,
    fill: Color4,
) {
    let frac = fraction.clamp(0.0, 1.0);
    unsafe {
        let ell = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: radius,
            radiusY: radius,
        };
        brush.SetColor(&to_c(track));
        d2d.DrawEllipse(&ell, brush, stroke_w, None);

        if frac <= 0.005 {
            return;
        }
        brush.SetColor(&to_c(fill));
        if frac >= 0.995 {
            d2d.DrawEllipse(&ell, brush, stroke_w, None);
            return;
        }
        let angle = frac * std::f32::consts::TAU;
        let start = D2D_POINT_2F {
            x: cx,
            y: cy - radius,
        };
        let end = D2D_POINT_2F {
            x: cx + radius * angle.sin(),
            y: cy - radius * angle.cos(),
        };
        if let Ok(geo) = factory.CreatePathGeometry() {
            if let Ok(sink) = geo.Open() {
                sink.BeginFigure(start, D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: end,
                    size: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F {
                        width: radius,
                        height: radius,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: if frac > 0.5 {
                        D2D1_ARC_SIZE_LARGE
                    } else {
                        D2D1_ARC_SIZE_SMALL
                    },
                });
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                let _ = sink.Close();
                let props = D2D1_STROKE_STYLE_PROPERTIES1 {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    ..Default::default()
                };
                if let Ok(st) = factory.CreateStrokeStyle(&props, None) {
                    let base: ID2D1StrokeStyle = st.into();
                    d2d.DrawGeometry(&geo, brush, stroke_w, &base);
                } else {
                    d2d.DrawGeometry(&geo, brush, stroke_w, None);
                }
            }
        }
    }
}
