use glint_core::Color4;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_F, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F,
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_CAP_STYLE_ROUND,
    D2D1_ELLIPSE, D2D1_LINE_JOIN_ROUND, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES1,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE, ID2D1DeviceContext,
    ID2D1Factory1, ID2D1SolidColorBrush, ID2D1StrokeStyle,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    Controls,
    Monitor,
    Hub,
    Usage,
    Agents,
    Assistant,
    Music,
    MusicNote,
    Settings,
    Refresh,
    Theme,
    Wave,
    Close,
    Wifi,
    Bluetooth,
    Volume,
    VolumeLow,
    VolumeOff,
    Brightness,
    Play,
    Pause,
    Prev,
    Next,
    LocalSend,
    Back,
    Airplane,
    Hotspot,
    Projection,
    Moon,
    Coffee,
    Mic,
    MicOff,
    ScreenTimeout,
    AudioOutput,
    Repeat,
    Heart,
    Mouse,
    Keyboard,
    Headphones,
    Search,
    Trash,
    Star,
    Folder,
    FileDoc,
    Image,
    CheckDouble,
    PowerGauge,
    ExpandArrows,
    VolumeMuted,
    ProviderCodex,
    ProviderClaude,
    ProviderAntigravity,
    ProviderDeepSeek,
    ProviderGemini,
    ChevronRight,
    Check,
    MonitorDisplay,
    BatteryDevice,
    TextLines,
    Link,
    Code,
    Phone,
    Desktop,
    Tray,
    Plus,
}

/// Renders BrimDeck's exact 24×24 vector icon family (`ControlGlyphs.cs` + `PageIcons.cs`),
/// combining true Direct2D filled path silhouettes and circular arcs with crisp rounded strokes.
pub struct IconPainter {
    factory: ID2D1Factory1,
    stroke: ID2D1StrokeStyle,
    devices: crate::device_glyphs::DeviceGlyphCache,
}

impl IconPainter {
    pub fn new(factory: &ID2D1Factory1) -> windows::core::Result<Self> {
        let props = D2D1_STROKE_STYLE_PROPERTIES1 {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 4.0,
            ..Default::default()
        };
        let stroke = unsafe { factory.CreateStrokeStyle(&props, None)? };
        Ok(Self {
            factory: factory.clone(),
            stroke: stroke.into(),
            devices: Default::default(),
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_device(&self,d2d:&ID2D1DeviceContext,brush:&ID2D1SolidColorBrush,
        glyph:crate::DeviceGlyph,x:f32,y:f32,size:f32,color:Color4) {
        self.devices.draw(&self.factory,d2d,brush,&self.stroke,glyph,x,y,size,color);
    }

    pub fn draw_dual_chevron(
        &self,
        d2d: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        x: f32,
        cy: f32,
        color: Color4,
    ) {
        if color.a <= 0.002 {
            return;
        }
        unsafe {
            brush.SetColor(&D2D1_COLOR_F {
                r: color.r,
                g: color.g,
                b: color.b,
                a: color.a,
            });
            let w = 2.6_f32;
            let gap = 1.6_f32;
            let h = 2.1_f32;
            let cx = x + w;
            let sw = 1.35_f32;
            // Upper chevron ⌃
            d2d.DrawLine(
                D2D_POINT_2F { x: cx - w, y: cy - gap },
                D2D_POINT_2F { x: cx, y: cy - gap - h },
                brush,
                sw,
                &self.stroke,
            );
            d2d.DrawLine(
                D2D_POINT_2F { x: cx, y: cy - gap - h },
                D2D_POINT_2F { x: cx + w, y: cy - gap },
                brush,
                sw,
                &self.stroke,
            );
            // Lower chevron ⌄
            d2d.DrawLine(
                D2D_POINT_2F { x: cx - w, y: cy + gap },
                D2D_POINT_2F { x: cx, y: cy + gap + h },
                brush,
                sw,
                &self.stroke,
            );
            d2d.DrawLine(
                D2D_POINT_2F { x: cx, y: cy + gap + h },
                D2D_POINT_2F { x: cx + w, y: cy + gap },
                brush,
                sw,
                &self.stroke,
            );
        }
    }

    fn fill_poly(
        &self,
        d2d: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        x: f32,
        y: f32,
        s: f32,
        pts: &[(f32, f32)],
    ) {
        if pts.len() < 3 {
            return;
        }
        unsafe {
            let Ok(path) = self.factory.CreatePathGeometry() else {
                return;
            };
            let Ok(sink) = path.Open() else {
                return;
            };
            sink.BeginFigure(
                D2D_POINT_2F {
                    x: x + pts[0].0 * s,
                    y: y + pts[0].1 * s,
                },
                D2D1_FIGURE_BEGIN_FILLED,
            );
            for &(ux, uy) in &pts[1..] {
                sink.AddLine(D2D_POINT_2F {
                    x: x + ux * s,
                    y: y + uy * s,
                });
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            if sink.Close().is_ok() {
                d2d.FillGeometry(&path, brush, None);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_arc(
        &self,
        d2d: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        cx: f32,
        cy: f32,
        r: f32,
        start_deg: f32,
        sweep_deg: f32,
        stroke_w: f32,
    ) {
        if r <= 0.2 || sweep_deg.abs() < 1.0 {
            return;
        }
        let a0 = start_deg.to_radians();
        let a1 = (start_deg + sweep_deg).to_radians();
        let p0 = D2D_POINT_2F {
            x: cx + a0.cos() * r,
            y: cy + a0.sin() * r,
        };
        let p1 = D2D_POINT_2F {
            x: cx + a1.cos() * r,
            y: cy + a1.sin() * r,
        };
        unsafe {
            let Ok(path) = self.factory.CreatePathGeometry() else {
                return;
            };
            let Ok(sink) = path.Open() else {
                return;
            };
            sink.BeginFigure(p0, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: p1,
                size: D2D_SIZE_F {
                    width: r,
                    height: r,
                },
                rotationAngle: 0.0,
                sweepDirection: if sweep_deg >= 0.0 {
                    D2D1_SWEEP_DIRECTION_CLOCKWISE
                } else {
                    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
                },
                arcSize: if sweep_deg.abs() > 180.0 {
                    D2D1_ARC_SIZE_LARGE
                } else {
                    D2D1_ARC_SIZE_SMALL
                },
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            if sink.Close().is_ok() {
                d2d.DrawGeometry(&path, brush, stroke_w, &self.stroke);
            }
        }
    }

    fn draw_speaker_body(
        &self,
        d2d: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        x: f32,
        y: f32,
        s: f32,
        x_shift: f32,
    ) {
        // Authentic iOS SF Symbols `speaker.fill` smooth plump silhouette
        let pt = |ux: f32, uy: f32| D2D_POINT_2F {
            x: x + (ux + x_shift) * s,
            y: y + uy * s,
        };
        unsafe {
            if let Ok(path) = self.factory.CreatePathGeometry()
                && let Ok(sink) = path.Open()
            {
                sink.BeginFigure(pt(3.2, 8.7), D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLine(pt(6.8, 8.7));
                sink.AddLine(pt(11.4, 4.6));
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pt(12.3, 3.8),
                    point2: pt(13.4, 4.4),
                    point3: pt(13.4, 5.6),
                });
                sink.AddLine(pt(13.4, 18.4));
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pt(13.4, 19.6),
                    point2: pt(12.3, 20.2),
                    point3: pt(11.4, 19.4),
                });
                sink.AddLine(pt(6.8, 15.3));
                sink.AddLine(pt(3.2, 15.3));
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pt(2.1, 15.3),
                    point2: pt(1.4, 14.6),
                    point3: pt(1.4, 13.5),
                });
                sink.AddLine(pt(1.4, 10.5));
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pt(1.4, 9.4),
                    point2: pt(2.1, 8.7),
                    point3: pt(3.2, 8.7),
                });
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                if sink.Close().is_ok() {
                    d2d.FillGeometry(&path, brush, None);
                }
            }
        }
    }

    fn stroke_polyline(
        &self,
        d2d: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        x: f32,
        y: f32,
        s: f32,
        pts: &[(f32, f32)],
        closed: bool,
        stroke_w: f32,
    ) {
        if pts.len() < 2 {
            return;
        }
        unsafe {
            let Ok(path) = self.factory.CreatePathGeometry() else {
                return;
            };
            let Ok(sink) = path.Open() else {
                return;
            };
            sink.BeginFigure(
                D2D_POINT_2F {
                    x: x + pts[0].0 * s,
                    y: y + pts[0].1 * s,
                },
                D2D1_FIGURE_BEGIN_HOLLOW,
            );
            for &(ux, uy) in &pts[1..] {
                sink.AddLine(D2D_POINT_2F {
                    x: x + ux * s,
                    y: y + uy * s,
                });
            }
            sink.EndFigure(if closed {
                D2D1_FIGURE_END_CLOSED
            } else {
                D2D1_FIGURE_END_OPEN
            });
            if sink.Close().is_ok() {
                d2d.DrawGeometry(&path, brush, stroke_w, &self.stroke);
            }
        }
    }

    pub fn draw(
        &self,
        d2d: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        kind: IconKind,
        x: f32,
        y: f32,
        size: f32,
        color: Color4,
    ) {
        if color.a <= 0.002 || size <= 1.0 {
            return;
        }
        let s = size / 24.0;
        let sw = (1.85 * s).max(1.15);
        let p = |ux: f32, uy: f32| D2D_POINT_2F {
            x: x + ux * s,
            y: y + uy * s,
        };
        let line_w = |a: (f32, f32), b: (f32, f32), w: f32| unsafe {
            d2d.DrawLine(p(a.0, a.1), p(b.0, b.1), brush, w, &self.stroke);
        };
        let line = |a: (f32, f32), b: (f32, f32)| line_w(a, b, sw);
        let poly = |pts: &[(f32, f32)], closed: bool| {
            for w in pts.windows(2) {
                line(w[0], w[1]);
            }
            if closed && pts.len() >= 2 {
                line(pts[pts.len() - 1], pts[0]);
            }
        };

        unsafe {
            brush.SetColor(&D2D1_COLOR_F {
                r: color.r,
                g: color.g,
                b: color.b,
                a: color.a,
            });
        }

        match kind {
            // BrimDeck PageIcons.Devices (stacked diamond layers = 控制台)
            IconKind::Controls => {
                poly(&[(12.0, 3.2), (20.8, 7.8), (12.0, 12.4), (3.2, 7.8)], true);
                poly(&[(3.2, 12.1), (12.0, 16.7), (20.8, 12.1)], false);
                poly(&[(3.2, 16.4), (12.0, 21.0), (20.8, 16.4)], false);
            }
            // BrimDeck PageIcons.Monitor (ECG heartbeat pulse)
            IconKind::Monitor => {
                poly(
                    &[
                        (2.2, 12.0),
                        (6.2, 12.0),
                        (9.2, 3.5),
                        (13.2, 20.5),
                        (16.2, 12.0),
                        (21.8, 12.0),
                    ],
                    false,
                );
            }
            // BrimDeck PageIcons.Clipboard (中转站)
            IconKind::Hub => {
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + 4.5 * s,
                        top: y + 4.5 * s,
                        right: x + 19.5 * s,
                        bottom: y + 21.5 * s,
                    },
                    radiusX: 2.2 * s,
                    radiusY: 2.2 * s,
                };
                let clip = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + 8.8 * s,
                        top: y + 2.3 * s,
                        right: x + 15.2 * s,
                        bottom: y + 6.0 * s,
                    },
                    radiusX: 1.2 * s,
                    radiusY: 1.2 * s,
                };
                unsafe {
                    d2d.DrawRoundedRectangle(&rr, brush, sw, &self.stroke);
                    d2d.DrawRoundedRectangle(&clip, brush, sw, &self.stroke);
                }
            }
            // BrimDeck PageIcons.Usage (4 bars + rising arrow)
            IconKind::Usage => {
                line((3.5, 20.8), (3.5, 15.0));
                line((8.5, 20.8), (8.5, 12.2));
                line((13.5, 20.8), (13.5, 15.0));
                line((18.5, 20.8), (18.5, 10.2));
                poly(&[(3.5, 10.2), (8.5, 5.2), (13.5, 10.0), (20.8, 2.8)], false);
                poly(&[(16.2, 2.8), (20.8, 2.8), (20.8, 7.4)], false);
            }
            // BrimDeck PageIcons.Agent (bot head + antenna + eyes)
            IconKind::Agents => {
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + 3.2 * s,
                        top: y + 6.2 * s,
                        right: x + 20.8 * s,
                        bottom: y + 19.8 * s,
                    },
                    radiusX: 2.8 * s,
                    radiusY: 2.8 * s,
                };
                unsafe {
                    d2d.DrawRoundedRectangle(&rr, brush, sw, &self.stroke);
                    d2d.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: p(8.8, 11.4),
                            radiusX: 1.25 * s,
                            radiusY: 1.25 * s,
                        },
                        brush,
                    );
                    d2d.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: p(15.2, 11.4),
                            radiusX: 1.25 * s,
                            radiusY: 1.25 * s,
                        },
                        brush,
                    );
                }
                line((12.0, 6.2), (12.0, 3.0));
                line((9.2, 15.6), (14.8, 15.6));
            }
            // BrimDeck PageIcons.Assistant (4-point sparkle + twin stars)
            IconKind::Assistant => {
                poly(
                    &[
                        (10.8, 3.2),
                        (13.0, 8.8),
                        (18.6, 11.0),
                        (13.0, 13.2),
                        (10.8, 18.8),
                        (8.6, 13.2),
                        (3.0, 11.0),
                        (8.6, 8.8),
                    ],
                    true,
                );
                line((19.0, 3.2), (19.0, 6.8));
                line((17.2, 5.0), (20.8, 5.0));
                line((19.0, 17.2), (19.0, 20.8));
                line((17.2, 19.0), (20.8, 19.0));
            }
            // Toolbar eighth note
            IconKind::Music => {
                poly(&[(10.0, 18.0), (10.0, 3.5), (19.5, 7.0)], false);
                let note = D2D1_ELLIPSE {
                    point: p(6.8, 18.0),
                    radiusX: 3.3 * s,
                    radiusY: 2.9 * s,
                };
                unsafe {
                    d2d.DrawEllipse(&note, brush, sw, &self.stroke);
                }
            }
            // ControlGlyph.Note: solid beamed eighth-notes `♫` (`ControlGlyphs.cs` L119-121)
            IconKind::MusicNote => {
                unsafe {
                    d2d.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: p(6.5, 17.8),
                            radiusX: 2.9 * s,
                            radiusY: 2.4 * s,
                        },
                        brush,
                    );
                    d2d.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: p(16.5, 15.8),
                            radiusX: 2.9 * s,
                            radiusY: 2.4 * s,
                        },
                        brush,
                    );
                }
                self.fill_poly(
                    d2d,
                    brush,
                    x,
                    y,
                    s,
                    &[(8.4, 5.8), (19.4, 3.6), (19.4, 7.6), (8.4, 9.8)],
                );
                line_w((9.1, 17.4), (9.1, 6.6), 2.0 * s);
                line_w((19.1, 15.4), (19.1, 4.6), 2.0 * s);
            }
            // Refined 6-lobe sculpted gear (Lucide `settings` / Apple SF Symbols `gearshape` geometry):
            // 12 exact alternating convex/concave circular arcs of radius 2.34 in 24×24 viewBox + inner ring.
            IconKind::Settings => {
                let r_ring = 8.202_f32;
                let r_arc = 2.34_f32 * s;
                let half_tooth = 16.5_f32;
                let gear_sw = (1.68 * s).max(1.12);
                let pt_at = |deg: f32| {
                    let rad = deg.to_radians();
                    p(12.0 + r_ring * rad.cos(), 12.0 + r_ring * rad.sin())
                };
                unsafe {
                    if let Ok(geo) = self.factory.CreatePathGeometry() {
                        if let Ok(sink) = geo.Open() {
                            sink.BeginFigure(pt_at(-90.0 - half_tooth), D2D1_FIGURE_BEGIN_HOLLOW);
                            for k in 0..6 {
                                let base = -90.0 + k as f32 * 60.0;
                                let next_base = -90.0 + ((k + 1) % 6) as f32 * 60.0;
                                // Convex rounded tooth tip
                                sink.AddArc(&D2D1_ARC_SEGMENT {
                                    point: pt_at(base + half_tooth),
                                    size: D2D_SIZE_F {
                                        width: r_arc,
                                        height: r_arc,
                                    },
                                    rotationAngle: 0.0,
                                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                                    arcSize: D2D1_ARC_SIZE_SMALL,
                                });
                                // Concave sculpted valley to next tooth
                                sink.AddArc(&D2D1_ARC_SEGMENT {
                                    point: pt_at(next_base - half_tooth),
                                    size: D2D_SIZE_F {
                                        width: r_arc,
                                        height: r_arc,
                                    },
                                    rotationAngle: 0.0,
                                    sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                                    arcSize: D2D1_ARC_SIZE_SMALL,
                                });
                            }
                            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                            if sink.Close().is_ok() {
                                d2d.DrawGeometry(&geo, brush, gear_sw, &self.stroke);
                            }
                        }
                    }
                    let inner = D2D1_ELLIPSE {
                        point: p(12.0, 12.0),
                        radiusX: 3.05 * s,
                        radiusY: 3.05 * s,
                    };
                    d2d.DrawEllipse(&inner, brush, gear_sw, &self.stroke);
                }
            }
            IconKind::Refresh => {
                self.draw_arc(d2d, brush, x + 12.0 * s, y + 12.0 * s, 7.4 * s, -145.0, 120.0, sw);
                self.draw_arc(d2d, brush, x + 12.0 * s, y + 12.0 * s, 7.4 * s, 35.0, 120.0, sw);
                poly(&[(18.5, 4.5), (18.8, 8.6), (14.7, 8.4)], false);
                poly(&[(5.5, 19.5), (5.2, 15.4), (9.3, 15.6)], false);
            }
            IconKind::Theme => {
                let circle = D2D1_ELLIPSE {
                    point: p(12.0, 12.0),
                    radiusX: 7.5 * s,
                    radiusY: 7.5 * s,
                };
                unsafe {
                    d2d.DrawEllipse(&circle, brush, sw, &self.stroke);
                }
                line((12.0, 4.5), (12.0, 19.5));
                line((12.0, 8.5), (17.5, 8.5));
                line((12.0, 12.0), (19.0, 12.0));
                line((12.0, 15.5), (17.5, 15.5));
            }
            IconKind::Wave => {
                poly(
                    &[
                        (3.0, 14.0),
                        (6.5, 8.0),
                        (10.0, 16.0),
                        (14.0, 6.0),
                        (17.5, 15.0),
                        (21.0, 11.0),
                    ],
                    false,
                );
            }
            IconKind::Close => {
                line((6.0, 6.0), (18.0, 18.0));
                line((18.0, 6.0), (6.0, 18.0));
            }
            // iOS SF Symbol `wifi`: 3 bold concentric circular arcs + solid circular dot, optically centered
            IconKind::Wifi => {
                let w_arc = (2.45 * s).max(1.45);
                let cy = y + 18.6 * s;
                let cx = x + 12.0 * s;
                self.draw_arc(d2d, brush, cx, cy, 13.4 * s, -135.0, 90.0, w_arc);
                self.draw_arc(d2d, brush, cx, cy, 9.2 * s, -134.0, 88.0, w_arc);
                self.draw_arc(d2d, brush, cx, cy, 5.0 * s, -133.0, 86.0, w_arc);
                unsafe {
                    d2d.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: p(12.0, 18.6),
                            radiusX: 2.05 * s,
                            radiusY: 2.05 * s,
                        },
                        brush,
                    );
                }
            }
            // iOS Bluetooth rune: single continuous rounded-join path with crisp architectural proportions
            IconKind::Bluetooth => {
                let wb = (2.30 * s).max(1.4);
                self.stroke_polyline(
                    d2d,
                    brush,
                    x,
                    y,
                    s,
                    &[
                        (7.4, 7.2),
                        (16.8, 16.5),
                        (12.1, 21.0),
                        (12.1, 3.0),
                        (16.8, 7.5),
                        (7.4, 16.8),
                    ],
                    false,
                    wb,
                );
            }
            // iOS SF Symbol `speaker.wave.2.fill`: plump rounded speaker + 2 smooth circular arcs
            IconKind::Volume => {
                self.draw_speaker_body(d2d, brush, x, y, s, 0.0);
                let wv = (2.30 * s).max(1.35);
                self.draw_arc(d2d, brush, x + 12.8 * s, y + 12.0 * s, 4.7 * s, -44.0, 88.0, wv);
                self.draw_arc(d2d, brush, x + 12.8 * s, y + 12.0 * s, 8.5 * s, -45.0, 90.0, wv);
            }
            // iOS SF Symbol `speaker.wave.1.fill`
            IconKind::VolumeLow => {
                self.draw_speaker_body(d2d, brush, x, y, s, 0.4);
                let wv = (2.35 * s).max(1.35);
                self.draw_arc(d2d, brush, x + 13.2 * s, y + 12.0 * s, 4.7 * s, -44.0, 88.0, wv);
            }
            // iOS SF Symbol `speaker.fill` (optically centered right when no waves)
            IconKind::VolumeOff => {
                self.draw_speaker_body(d2d, brush, x, y, s, 2.2);
            }
            // iOS SF Symbol `speaker.slash.fill`: clean diagonal cutout speaker + bold slash
            IconKind::VolumeMuted => {
                unsafe {
                    if let Ok(path) = self.factory.CreatePathGeometry()
                        && let Ok(sink) = path.Open()
                    {
                        // Upper-right wedge above slash
                        sink.BeginFigure(p(9.7, 7.0), D2D1_FIGURE_BEGIN_FILLED);
                        sink.AddLine(p(13.5, 3.8));
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(14.4, 3.1),
                            point2: p(15.5, 3.7),
                            point3: p(15.5, 4.9),
                        });
                        sink.AddLine(p(15.5, 12.8));
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);

                        // Lower-left body below slash
                        sink.BeginFigure(p(4.9, 8.7), D2D1_FIGURE_BEGIN_FILLED);
                        sink.AddLine(p(6.9, 8.7));
                        sink.AddLine(p(15.5, 17.3));
                        sink.AddLine(p(15.5, 19.0));
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(15.5, 20.1),
                            point2: p(14.4, 20.7),
                            point3: p(13.5, 20.0),
                        });
                        sink.AddLine(p(8.9, 15.8));
                        sink.AddLine(p(4.9, 15.8));
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(3.8, 15.8),
                            point2: p(3.1, 15.1),
                            point3: p(3.1, 14.0),
                        });
                        sink.AddLine(p(3.1, 10.5));
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(3.1, 9.4),
                            point2: p(3.8, 8.7),
                            point3: p(4.9, 8.7),
                        });
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        if sink.Close().is_ok() {
                            d2d.FillGeometry(&path, brush, None);
                        }
                    }
                }
                line_w((4.0, 3.4), (20.4, 19.8), (2.35 * s).max(1.4));
            }
            // iOS SF Symbol `sun.max.fill`: balanced solid disc + 8 thick pill rays
            IconKind::Brightness => {
                unsafe {
                    d2d.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: p(12.0, 12.0),
                            radiusX: 4.7 * s,
                            radiusY: 4.7 * s,
                        },
                        brush,
                    );
                }
                let ray_w = (2.45 * s).max(1.45);
                for i in 0..8 {
                    let rad = (i as f32 * 45.0).to_radians();
                    let (c, sn) = (rad.cos(), rad.sin());
                    line_w(
                        (12.0 + c * 7.6, 12.0 + sn * 7.6),
                        (12.0 + c * 10.2, 12.0 + sn * 10.2),
                        ray_w,
                    );
                }
            }
            // iOS SF Symbol `play.fill`: smooth rounded triangle
            IconKind::Play => {
                unsafe {
                    if let Ok(path) = self.factory.CreatePathGeometry()
                        && let Ok(sink) = path.Open()
                    {
                        sink.BeginFigure(p(6.8, 4.0), D2D1_FIGURE_BEGIN_FILLED);
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(5.7, 3.3),
                            point2: p(4.8, 3.9),
                            point3: p(4.8, 5.2),
                        });
                        sink.AddLine(p(4.8, 18.8));
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(4.8, 20.1),
                            point2: p(5.7, 20.7),
                            point3: p(6.8, 20.0),
                        });
                        sink.AddLine(p(19.4, 13.1));
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(20.5, 12.5),
                            point2: p(20.5, 11.5),
                            point3: p(19.4, 10.9),
                        });
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        if sink.Close().is_ok() {
                            d2d.FillGeometry(&path, brush, None);
                        }
                    }
                }
            }
            // iOS SF Symbol `pause.fill`: two plump rounded bars
            IconKind::Pause => {
                for lx in [4.2_f32, 14.0_f32] {
                    let rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: x + lx * s,
                            top: y + 4.2 * s,
                            right: x + (lx + 5.8) * s,
                            bottom: y + 19.8 * s,
                        },
                        radiusX: 1.5 * s,
                        radiusY: 1.5 * s,
                    };
                    unsafe {
                        d2d.FillRoundedRectangle(&rr, brush);
                    }
                }
            }
            // iOS SF Symbol `backward.fill` (rounded double left triangles)
            IconKind::Prev => {
                for ox in [0.0_f32, 8.6_f32] {
                    unsafe {
                        if let Ok(path) = self.factory.CreatePathGeometry()
                            && let Ok(sink) = path.Open()
                        {
                            sink.BeginFigure(p(11.6 + ox, 6.2), D2D1_FIGURE_BEGIN_FILLED);
                            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                                point1: p(12.3 + ox, 5.7),
                                point2: p(13.0 + ox, 6.1),
                                point3: p(13.0 + ox, 7.0),
                            });
                            sink.AddLine(p(13.0 + ox, 17.0));
                            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                                point1: p(13.0 + ox, 17.9),
                                point2: p(12.3 + ox, 18.3),
                                point3: p(11.6 + ox, 17.8),
                            });
                            sink.AddLine(p(4.2 + ox, 12.9));
                            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                                point1: p(3.6 + ox, 12.5),
                                point2: p(3.6 + ox, 11.5),
                                point3: p(4.2 + ox, 11.1),
                            });
                            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                            if sink.Close().is_ok() {
                                d2d.FillGeometry(&path, brush, None);
                            }
                        }
                    }
                }
            }
            // iOS SF Symbol `forward.fill` (rounded double right triangles)
            IconKind::Next => {
                for ox in [0.0_f32, 8.6_f32] {
                    unsafe {
                        if let Ok(path) = self.factory.CreatePathGeometry()
                            && let Ok(sink) = path.Open()
                        {
                            sink.BeginFigure(p(3.8 + ox, 6.2), D2D1_FIGURE_BEGIN_FILLED);
                            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                                point1: p(3.1 + ox, 5.7),
                                point2: p(2.4 + ox, 6.1),
                                point3: p(2.4 + ox, 7.0),
                            });
                            sink.AddLine(p(2.4 + ox, 17.0));
                            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                                point1: p(2.4 + ox, 17.9),
                                point2: p(3.1 + ox, 18.3),
                                point3: p(3.8 + ox, 17.8),
                            });
                            sink.AddLine(p(11.2 + ox, 12.9));
                            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                                point1: p(11.8 + ox, 12.5),
                                point2: p(11.8 + ox, 11.5),
                                point3: p(11.2 + ox, 11.1),
                            });
                            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                            if sink.Close().is_ok() {
                                d2d.FillGeometry(&path, brush, None);
                            }
                        }
                    }
                }
            }
            IconKind::LocalSend => {
                poly(&[(4.0, 12.0), (19.5, 4.5), (15.0, 19.5), (11.5, 13.5)], true);
                line((11.5, 13.5), (19.5, 4.5));
            }
            IconKind::Back => {
                poly(&[(15.0, 5.0), (8.0, 12.0), (15.0, 19.0)], false);
            }
            // iOS SF Symbol `airplane`: smooth horizontal right-pointing jet with rounded nose & swept wings
            IconKind::Airplane => {
                unsafe {
                    if let Ok(path) = self.factory.CreatePathGeometry()
                        && let Ok(sink) = path.Open()
                    {
                        sink.BeginFigure(p(21.4, 12.0), D2D1_FIGURE_BEGIN_FILLED);
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(21.4, 13.2),
                            point2: p(20.2, 13.8),
                            point3: p(18.7, 13.8),
                        });
                        sink.AddLine(p(14.2, 13.8));
                        sink.AddLine(p(10.3, 20.7));
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(10.0, 21.2),
                            point2: p(9.5, 21.4),
                            point3: p(8.9, 21.4),
                        });
                        sink.AddLine(p(7.6, 21.4));
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(7.1, 21.4),
                            point2: p(6.9, 21.0),
                            point3: p(7.1, 20.5),
                        });
                        sink.AddLine(p(9.5, 13.8));
                        sink.AddLine(p(5.8, 13.8));
                        sink.AddLine(p(3.9, 16.3));
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(3.7, 16.6),
                            point2: p(3.4, 16.7),
                            point3: p(3.0, 16.7),
                        });
                        sink.AddLine(p(2.2, 16.7));
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(1.9, 16.7),
                            point2: p(1.7, 16.4),
                            point3: p(1.8, 16.1),
                        });
                        sink.AddLine(p(2.9, 12.0));
                        sink.AddLine(p(1.8, 7.9));
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(1.7, 7.6),
                            point2: p(1.9, 7.3),
                            point3: p(2.2, 7.3),
                        });
                        sink.AddLine(p(3.0, 7.3));
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(3.4, 7.3),
                            point2: p(3.7, 7.4),
                            point3: p(3.9, 7.7),
                        });
                        sink.AddLine(p(5.8, 10.2));
                        sink.AddLine(p(9.5, 10.2));
                        sink.AddLine(p(7.1, 3.5));
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(6.9, 3.0),
                            point2: p(7.1, 2.6),
                            point3: p(7.6, 2.6),
                        });
                        sink.AddLine(p(8.9, 2.6));
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(9.5, 2.6),
                            point2: p(10.0, 2.8),
                            point3: p(10.3, 3.3),
                        });
                        sink.AddLine(p(14.2, 10.2));
                        sink.AddLine(p(18.7, 10.2));
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(20.2, 10.2),
                            point2: p(21.4, 10.8),
                            point3: p(21.4, 12.0),
                        });
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        if sink.Close().is_ok() {
                            d2d.FillGeometry(&path, brush, None);
                        }
                    }
                }
            }
            // iOS SF Symbol `personalhotspot`: two clean interlocking horizontal chain-link stadium rings
            IconKind::Hotspot => {
                let wh = (2.35 * s).max(1.4);
                let r = 4.4_f32;
                // Left stadium: continuous path from top-right (10.4, 7.6) around left semicircle to bottom-right interlock
                unsafe {
                    if let Ok(path) = self.factory.CreatePathGeometry()
                        && let Ok(sink) = path.Open()
                    {
                        sink.BeginFigure(p(10.4, 12.0 - r), D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddLine(p(7.2, 12.0 - r));
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: p(7.2, 12.0 + r),
                            size: D2D_SIZE_F { width: r * s, height: r * s },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.AddLine(p(10.4, 12.0 + r));
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: p(14.4, 13.8),
                            size: D2D_SIZE_F { width: r * s, height: r * s },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);

                        sink.BeginFigure(p(13.6, 12.0 + r), D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddLine(p(16.8, 12.0 + r));
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: p(16.8, 12.0 - r),
                            size: D2D_SIZE_F { width: r * s, height: r * s },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.AddLine(p(13.6, 12.0 - r));
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: p(9.6, 10.2),
                            size: D2D_SIZE_F { width: r * s, height: r * s },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);

                        if sink.Close().is_ok() {
                            d2d.DrawGeometry(&path, brush, wh, &self.stroke);
                        }
                    }
                }
            }
            // iOS SF Symbol `rectangle.on.rectangle` / Screen Mirroring: two sleek overlapping rounded display frames
            IconKind::Projection => {
                let wp = (2.25 * s).max(1.35);
                let front = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + 8.2 * s,
                        top: y + 9.2 * s,
                        right: x + 21.0 * s,
                        bottom: y + 18.8 * s,
                    },
                    radiusX: 1.9 * s,
                    radiusY: 1.9 * s,
                };
                unsafe {
                    d2d.DrawRoundedRectangle(&front, brush, wp, &self.stroke);
                    if let Ok(path) = self.factory.CreatePathGeometry()
                        && let Ok(sink) = path.Open()
                    {
                        let cr = 1.9_f32;
                        sink.BeginFigure(p(8.2, 14.8), D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddLine(p(3.0 + cr, 14.8));
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: p(3.0, 14.8 - cr),
                            size: D2D_SIZE_F { width: cr * s, height: cr * s },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.AddLine(p(3.0, 5.2 + cr));
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: p(3.0 + cr, 5.2),
                            size: D2D_SIZE_F { width: cr * s, height: cr * s },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.AddLine(p(16.2 - cr, 5.2));
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: p(16.2, 5.2 + cr),
                            size: D2D_SIZE_F { width: cr * s, height: cr * s },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.AddLine(p(16.2, 8.6));
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        if sink.Close().is_ok() {
                            d2d.DrawGeometry(&path, brush, wp, &self.stroke);
                        }
                    }
                }
            }
            // iOS SF Symbol `moon.fill`: smooth plump balanced crescent moon
            IconKind::Moon => {
                unsafe {
                    if let Ok(path) = self.factory.CreatePathGeometry()
                        && let Ok(sink) = path.Open()
                    {
                        let tip_top = p(9.2, 4.2);
                        let tip_bot = p(19.8, 14.8);
                        sink.BeginFigure(tip_bot, D2D1_FIGURE_BEGIN_FILLED);
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: tip_top,
                            size: D2D_SIZE_F { width: 8.4 * s, height: 8.4 * s },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_LARGE,
                        });
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: tip_bot,
                            size: D2D_SIZE_F { width: 6.9 * s, height: 6.9 * s },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        if sink.Close().is_ok() {
                            d2d.FillGeometry(&path, brush, None);
                        }
                    }
                }
            }
            // iOS-style Keep Awake coffee mug (`cup.and.saucer.fill` family)
            IconKind::Coffee => {
                unsafe {
                    if let Ok(path) = self.factory.CreatePathGeometry()
                        && let Ok(sink) = path.Open()
                    {
                        sink.BeginFigure(p(4.5, 9.0), D2D1_FIGURE_BEGIN_FILLED);
                        sink.AddLine(p(15.8, 9.0));
                        sink.AddLine(p(15.8, 13.8));
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: p(4.5, 13.8),
                            size: D2D_SIZE_F { width: 5.65 * s, height: 5.2 * s },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        if sink.Close().is_ok() {
                            d2d.FillGeometry(&path, brush, None);
                        }
                    }
                }
                let wc = (2.20 * s).max(1.3);
                unsafe {
                    if let Ok(path) = self.factory.CreatePathGeometry()
                        && let Ok(sink) = path.Open()
                    {
                        sink.BeginFigure(p(15.8, 9.8), D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddLine(p(17.6, 9.8));
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: p(17.6, 15.2),
                            size: D2D_SIZE_F { width: 2.7 * s, height: 2.7 * s },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.AddLine(p(15.8, 15.2));
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        if sink.Close().is_ok() {
                            d2d.DrawGeometry(&path, brush, wc, &self.stroke);
                        }
                    }
                }
                line_w((3.6, 21.0), (17.0, 21.0), wc);
                line_w((8.0, 3.2), (8.0, 5.8), wc);
                line_w((12.2, 2.4), (12.2, 5.8), wc);
            }
            // iOS SF Symbol `mic.fill`: plump capsule + crisp U-cradle + stem + base
            IconKind::Mic => {
                let cap = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + 8.6 * s,
                        top: y + 2.4 * s,
                        right: x + 15.4 * s,
                        bottom: y + 14.6 * s,
                    },
                    radiusX: 3.4 * s,
                    radiusY: 3.4 * s,
                };
                unsafe {
                    d2d.FillRoundedRectangle(&cap, brush);
                }
                let wm = (2.30 * s).max(1.35);
                unsafe {
                    if let Ok(path) = self.factory.CreatePathGeometry()
                        && let Ok(sink) = path.Open()
                    {
                        sink.BeginFigure(p(5.8, 10.6), D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddLine(p(5.8, 11.4));
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: p(18.2, 11.4),
                            size: D2D_SIZE_F { width: 6.2 * s, height: 6.2 * s },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.AddLine(p(18.2, 10.6));
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        if sink.Close().is_ok() {
                            d2d.DrawGeometry(&path, brush, wm, &self.stroke);
                        }
                    }
                }
                line_w((12.0, 17.6), (12.0, 21.2), wm);
                line_w((8.8, 21.2), (15.2, 21.2), wm);
            }
            // iOS SF Symbol `mic.slash.fill`
            IconKind::MicOff => {
                let cap = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + 8.6 * s,
                        top: y + 2.4 * s,
                        right: x + 15.4 * s,
                        bottom: y + 14.6 * s,
                    },
                    radiusX: 3.4 * s,
                    radiusY: 3.4 * s,
                };
                unsafe {
                    d2d.FillRoundedRectangle(&cap, brush);
                }
                let wm = (2.30 * s).max(1.35);
                self.draw_arc(d2d, brush, x + 12.0 * s, y + 11.4 * s, 6.2 * s, 12.0, 156.0, wm);
                line_w((12.0, 17.6), (12.0, 21.2), wm);
                line_w((8.8, 21.2), (15.2, 21.2), wm);
                line_w((3.6, 3.6), (20.4, 20.4), (2.35 * s).max(1.4));
            }
            // iOS SF Symbol `timer` (Auto Screen-Off): bold circular dial + 12 o'clock tick + pointer hand + hub
            IconKind::ScreenTimeout => {
                let wt = (2.40 * s).max(1.45);
                self.draw_arc(d2d, brush, x + 12.0 * s, y + 12.5 * s, 8.6 * s, -90.0, 308.0, wt);
                line_w((12.0, 3.9), (12.0, 5.7), wt);
                line_w((12.0, 12.5), (7.8, 8.3), wt);
                unsafe {
                    d2d.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: p(12.0, 12.5),
                            radiusX: 1.75 * s,
                            radiusY: 1.75 * s,
                        },
                        brush,
                    );
                }
            }
            // iOS SF Symbol `airplayaudio`: 2 bold concentric radio arcs + center dot + solid rounded base triangle
            IconKind::AudioOutput => {
                let wo = (2.10 * s).max(1.25);
                self.draw_arc(d2d, brush, x + 12.0 * s, y + 11.6 * s, 8.8 * s, -222.0, 264.0, wo);
                self.draw_arc(d2d, brush, x + 12.0 * s, y + 11.6 * s, 5.1 * s, -220.0, 260.0, wo);
                unsafe {
                    d2d.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: p(12.0, 11.8),
                            radiusX: 1.55 * s,
                            radiusY: 1.55 * s,
                        },
                        brush,
                    );
                    if let Ok(path) = self.factory.CreatePathGeometry()
                        && let Ok(sink) = path.Open()
                    {
                        sink.BeginFigure(p(12.0, 13.8), D2D1_FIGURE_BEGIN_FILLED);
                        sink.AddLine(p(17.7, 20.5));
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(18.2, 21.1),
                            point2: p(17.9, 21.4),
                            point3: p(17.2, 21.4),
                        });
                        sink.AddLine(p(6.8, 21.4));
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(6.1, 21.4),
                            point2: p(5.8, 21.1),
                            point3: p(6.3, 20.5),
                        });
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        if sink.Close().is_ok() {
                            d2d.FillGeometry(&path, brush, None);
                        }
                    }
                }
            }
            // iOS SF Symbol `repeat`
            IconKind::Repeat => {
                let wr = (2.10 * s).max(1.25);
                unsafe {
                    if let Ok(path) = self.factory.CreatePathGeometry()
                        && let Ok(sink) = path.Open()
                    {
                        let r = 2.6_f32;
                        sink.BeginFigure(p(3.4, 10.0), D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddLine(p(3.4, 5.4 + r));
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: p(3.4 + r, 5.4),
                            size: D2D_SIZE_F { width: r * s, height: r * s },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.AddLine(p(20.4, 5.4));
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);

                        sink.BeginFigure(p(20.6, 14.0), D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddLine(p(20.6, 18.6 - r));
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: p(20.6 - r, 18.6),
                            size: D2D_SIZE_F { width: r * s, height: r * s },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.AddLine(p(3.6, 18.6));
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        if sink.Close().is_ok() {
                            d2d.DrawGeometry(&path, brush, wr, &self.stroke);
                        }
                    }
                }
                self.stroke_polyline(d2d, brush, x, y, s, &[(17.6, 2.6), (20.4, 5.4), (17.6, 8.2)], false, wr);
                self.stroke_polyline(d2d, brush, x, y, s, &[(6.4, 15.8), (3.6, 18.6), (6.4, 21.4)], false, wr);
            }
            IconKind::Heart => {
                unsafe {
                    if let Ok(path) = self.factory.CreatePathGeometry()
                        && let Ok(sink) = path.Open()
                    {
                        sink.BeginFigure(p(12.0, 19.6), D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(12.0, 19.6),
                            point2: p(3.5, 14.2),
                            point3: p(3.5, 8.8),
                        });
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(3.5, 5.6),
                            point2: p(6.2, 4.2),
                            point3: p(8.8, 5.2),
                        });
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(10.4, 5.8),
                            point2: p(11.4, 7.0),
                            point3: p(12.0, 8.0),
                        });
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(12.6, 7.0),
                            point2: p(13.6, 5.8),
                            point3: p(15.2, 5.2),
                        });
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(17.8, 4.2),
                            point2: p(20.5, 5.6),
                            point3: p(20.5, 8.8),
                        });
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: p(20.5, 14.2),
                            point2: p(12.0, 19.6),
                            point3: p(12.0, 19.6),
                        });
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        if sink.Close().is_ok() {
                            d2d.DrawGeometry(&path, brush, (1.95 * s).max(1.2), &self.stroke);
                        }
                    }
                }
            }
            // Crisp wireless mouse icon matching Screenshot 13 (`PRO 2 LIGHTSPEED`)
            IconKind::Mouse => {
                let wm = (2.0 * s).max(1.25);
                let body = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + 6.4 * s,
                        top: y + 3.0 * s,
                        right: x + 17.6 * s,
                        bottom: y + 21.0 * s,
                    },
                    radiusX: 5.6 * s,
                    radiusY: 5.6 * s,
                };
                unsafe {
                    d2d.DrawRoundedRectangle(&body, brush, wm, &self.stroke);
                }
                line_w((6.8, 10.5), (17.2, 10.5), (1.6 * s).max(1.0));
                line_w((12.0, 3.4), (12.0, 10.5), (1.6 * s).max(1.0));
            }
            IconKind::Keyboard => {
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + 2.8 * s,
                        top: y + 6.0 * s,
                        right: x + 21.2 * s,
                        bottom: y + 18.0 * s,
                    },
                    radiusX: 2.2 * s,
                    radiusY: 2.2 * s,
                };
                unsafe {
                    d2d.DrawRoundedRectangle(&rr, brush, sw, &self.stroke);
                }
                for kx in [6.8_f32, 10.3, 13.7, 17.2] {
                    line((kx, 9.8), (kx + 0.4, 9.8));
                }
                line((8.0, 14.5), (16.0, 14.5));
            }
            // Crisp headphones icon matching Screenshot 13 (`WH-CH720N`)
            IconKind::Headphones => {
                let wh = (2.1 * s).max(1.3);
                self.draw_arc(d2d, brush, x + 12.0 * s, y + 13.0 * s, 7.6 * s, -180.0, 180.0, wh);
                let l = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + 4.0 * s,
                        top: y + 12.5 * s,
                        right: x + 8.0 * s,
                        bottom: y + 19.2 * s,
                    },
                    radiusX: 2.0 * s,
                    radiusY: 2.0 * s,
                };
                let r = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + 16.0 * s,
                        top: y + 12.5 * s,
                        right: x + 20.0 * s,
                        bottom: y + 19.2 * s,
                    },
                    radiusX: 2.0 * s,
                    radiusY: 2.0 * s,
                };
                unsafe {
                    d2d.FillRoundedRectangle(&l, brush);
                    d2d.FillRoundedRectangle(&r, brush);
                }
            }
            IconKind::Search => {
                let c = D2D1_ELLIPSE {
                    point: p(10.5, 10.5),
                    radiusX: 6.2 * s,
                    radiusY: 6.2 * s,
                };
                unsafe {
                    d2d.DrawEllipse(&c, brush, sw, &self.stroke);
                }
                line((15.2, 15.2), (20.2, 20.2));
            }
            IconKind::Trash => {
                line((4.5, 6.5), (19.5, 6.5));
                line((9.0, 4.0), (15.0, 4.0));
                poly(&[(6.5, 6.5), (7.5, 20.0), (16.5, 20.0), (17.5, 6.5)], false);
                line((10.0, 10.5), (10.0, 16.5));
                line((14.0, 10.5), (14.0, 16.5));
            }
            IconKind::Star => {
                poly(
                    &[
                        (12.0, 3.5),
                        (14.6, 9.0),
                        (20.5, 9.8),
                        (16.2, 14.0),
                        (17.3, 20.0),
                        (12.0, 17.0),
                        (6.7, 20.0),
                        (7.8, 14.0),
                        (3.5, 9.8),
                        (9.4, 9.0),
                    ],
                    true,
                );
            }
            IconKind::Folder => {
                poly(
                    &[
                        (3.5, 6.0),
                        (9.5, 6.0),
                        (11.5, 8.5),
                        (20.5, 8.5),
                        (20.5, 19.0),
                        (3.5, 19.0),
                    ],
                    true,
                );
            }
            IconKind::FileDoc => {
                poly(
                    &[
                        (6.0, 3.5),
                        (14.5, 3.5),
                        (18.5, 7.5),
                        (18.5, 20.5),
                        (6.0, 20.5),
                    ],
                    true,
                );
                line((9.0, 11.5), (15.5, 11.5));
                line((9.0, 15.5), (14.0, 15.5));
            }
            IconKind::Image => {
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + 3.5 * s,
                        top: y + 4.5 * s,
                        right: x + 20.5 * s,
                        bottom: y + 19.5 * s,
                    },
                    radiusX: 2.0 * s,
                    radiusY: 2.0 * s,
                };
                unsafe {
                    d2d.DrawRoundedRectangle(&rr, brush, sw, &self.stroke);
                }
                poly(
                    &[(5.5, 17.0), (10.0, 12.0), (13.5, 15.2), (16.5, 12.5), (19.0, 17.0)],
                    false,
                );
            }
            IconKind::CheckDouble => {
                poly(&[(2.5, 12.5), (6.5, 16.5), (14.0, 7.5)], false);
                poly(&[(9.5, 14.0), (12.5, 17.0), (21.0, 7.5)], false);
            }
            // ControlGlyph.Gauge: circular speedometer arc + needle + pivot (`ControlGlyphs.cs` L175-177, Screenshot 13!)
            IconKind::PowerGauge => {
                let wg = (2.0 * s).max(1.2);
                self.draw_arc(d2d, brush, x + 12.0 * s, y + 14.5 * s, 8.2 * s, -200.0, 220.0, wg);
                line_w((12.0, 14.5), (16.2, 9.2), wg);
                unsafe {
                    d2d.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: p(12.0, 14.5),
                            radiusX: 1.5 * s,
                            radiusY: 1.5 * s,
                        },
                        brush,
                    );
                }
            }
            // ControlGlyph.Expand: `⤢` (`ControlGlyphs.cs` L164, etched top-right of Microphone!)
            IconKind::ExpandArrows => {
                let we = (2.1 * s).max(1.15);
                line_w((4.5, 9.8), (4.5, 4.5), we);
                line_w((4.5, 4.5), (9.8, 4.5), we);
                line_w((4.8, 4.8), (10.2, 10.2), we);
                line_w((19.5, 14.2), (19.5, 19.5), we);
                line_w((19.5, 19.5), (14.2, 19.5), we);
                line_w((19.2, 19.2), (13.8, 13.8), we);
            }
            IconKind::ProviderCodex => {
                poly(&[(9.5, 6.5), (4.0, 12.0), (9.5, 17.5)], false);
                poly(&[(14.5, 6.5), (20.0, 12.0), (14.5, 17.5)], false);
            }
            IconKind::ProviderClaude => {
                for deg in [0.0_f32, 60.0, 120.0] {
                    let rad = deg.to_radians();
                    let (c, sn) = (rad.cos(), rad.sin());
                    line(
                        (12.0 - c * 7.5, 12.0 - sn * 7.5),
                        (12.0 + c * 7.5, 12.0 + sn * 7.5),
                    );
                }
            }
            IconKind::ProviderAntigravity => {
                let ring = D2D1_ELLIPSE {
                    point: p(12.0, 12.5),
                    radiusX: 7.0 * s,
                    radiusY: 5.2 * s,
                };
                unsafe {
                    d2d.DrawEllipse(&ring, brush, sw, &self.stroke);
                    d2d.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: p(17.5, 7.5),
                            radiusX: 1.9 * s,
                            radiusY: 1.9 * s,
                        },
                        brush,
                    );
                }
            }
            IconKind::ProviderDeepSeek => {
                // Small-size whale silhouette: smooth belly, lifted tail and a true eye cutout.
                // Original optical redraw, not the angular outlined workbench placeholder.
                unsafe {
                    if let Ok(path) = self.factory.CreatePathGeometry()
                        && let Ok(sink) = path.Open()
                    {
                        sink.BeginFigure(p(1.4, 10.3), D2D1_FIGURE_BEGIN_FILLED);
                        for (a, b, end) in [
                            ((3.0, 6.6), (7.4, 5.3), (11.5, 7.0)),
                            ((14.0, 7.9), (15.0, 10.2), (17.3, 10.7)),
                            ((17.2, 8.1), (19.0, 5.9), (22.8, 5.5)),
                            ((22.5, 7.6), (21.7, 9.3), (20.5, 10.4)),
                            ((22.1, 10.9), (23.0, 12.4), (23.2, 14.4)),
                            ((20.8, 14.5), (18.8, 13.9), (17.8, 12.6)),
                            ((17.1, 16.5), (13.4, 19.1), (9.5, 18.3)),
                            ((9.3, 19.3), (8.3, 20.0), (7.0, 19.7)),
                            ((7.2, 18.8), (7.4, 18.4), (7.1, 17.8)),
                            ((3.9, 16.9), (2.0, 14.2), (1.4, 10.3)),
                        ] {
                            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                                point1: p(a.0, a.1), point2: p(b.0, b.1), point3: p(end.0, end.1),
                            });
                        }
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        // Alternate fill leaves a transparent eye in both light and dark themes.
                        sink.BeginFigure(p(5.0, 10.7), D2D1_FIGURE_BEGIN_FILLED);
                        for (a, b, end) in [
                            ((5.0, 9.5), (6.7, 9.5), (6.7, 10.7)),
                            ((6.7, 11.9), (5.0, 11.9), (5.0, 10.7)),
                        ] {
                            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                                point1: p(a.0, a.1), point2: p(b.0, b.1), point3: p(end.0, end.1),
                            });
                        }
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        if sink.Close().is_ok() { d2d.FillGeometry(&path, brush, None); }
                    }
                }
            }
            IconKind::ProviderGemini => {
                // Gemini's concave four-point sparkle, filled rather than a thin orbit outline.
                unsafe {
                    if let Ok(path) = self.factory.CreatePathGeometry()
                        && let Ok(sink) = path.Open()
                    {
                        sink.BeginFigure(p(12.0, 1.5), D2D1_FIGURE_BEGIN_FILLED);
                        for (a, b, end) in [
                            ((12.9, 7.8), (16.2, 11.1), (22.5, 12.0)),
                            ((16.2, 12.9), (12.9, 16.2), (12.0, 22.5)),
                            ((11.1, 16.2), (7.8, 12.9), (1.5, 12.0)),
                            ((7.8, 11.1), (11.1, 7.8), (12.0, 1.5)),
                        ] {
                            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                                point1: p(a.0, a.1), point2: p(b.0, b.1), point3: p(end.0, end.1),
                            });
                        }
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        if sink.Close().is_ok() { d2d.FillGeometry(&path, brush, None); }
                    }
                }
            }
            IconKind::ChevronRight => {
                poly(&[(9.5, 6.0), (15.5, 12.0), (9.5, 18.0)], false);
            }
            IconKind::Check => {
                let wc = (2.40 * s).max(1.45);
                self.stroke_polyline(d2d, brush, x, y, s, &[(4.8, 12.2), (9.8, 17.2), (19.4, 6.8)], false, wc);
            }
            IconKind::MonitorDisplay => {
                let wd = (2.05 * s).max(1.25);
                let frame = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + 2.8 * s,
                        top: y + 4.0 * s,
                        right: x + 21.2 * s,
                        bottom: y + 16.0 * s,
                    },
                    radiusX: 2.0 * s,
                    radiusY: 2.0 * s,
                };
                unsafe {
                    d2d.DrawRoundedRectangle(&frame, brush, wd, &self.stroke);
                }
                line_w((12.0, 16.0), (12.0, 19.6), wd);
                line_w((8.0, 19.6), (16.0, 19.6), wd);
            }
            IconKind::BatteryDevice => {
                let wb = (2.0 * s).max(1.25);
                let body = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + 2.2 * s,
                        top: y + 6.8 * s,
                        right: x + 19.4 * s,
                        bottom: y + 17.2 * s,
                    },
                    radiusX: 2.2 * s,
                    radiusY: 2.2 * s,
                };
                let fill = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + 4.4 * s,
                        top: y + 9.2 * s,
                        right: x + 15.2 * s,
                        bottom: y + 14.8 * s,
                    },
                    radiusX: 1.0 * s,
                    radiusY: 1.0 * s,
                };
                unsafe {
                    d2d.DrawRoundedRectangle(&body, brush, wb, &self.stroke);
                    d2d.FillRoundedRectangle(&fill, brush);
                }
                line_w((21.6, 10.2), (21.6, 13.8), wb);
            }
            IconKind::TextLines => {
                line((4.0, 6.5), (20.0, 6.5));
                line((4.0, 12.0), (20.0, 12.0));
                line((4.0, 17.5), (14.0, 17.5));
            }
            IconKind::Link => {
                let wl = (1.9 * s).max(1.2);
                self.draw_arc(d2d, brush, x + 15.0 * s, y + 9.0 * s, 4.2 * s, -135.0, 180.0, wl);
                self.draw_arc(d2d, brush, x + 9.0 * s, y + 15.0 * s, 4.2 * s, 45.0, 180.0, wl);
                line_w((9.2, 14.8), (14.8, 9.2), wl);
            }
            IconKind::Code => {
                poly(&[(8.5, 6.5), (3.2, 12.0), (8.5, 17.5)], false);
                poly(&[(15.5, 6.5), (20.8, 12.0), (15.5, 17.5)], false);
            }
            IconKind::Phone => {
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + 6.8 * s,
                        top: y + 2.5 * s,
                        right: x + 17.2 * s,
                        bottom: y + 21.5 * s,
                    },
                    radiusX: 2.6 * s,
                    radiusY: 2.6 * s,
                };
                unsafe {
                    d2d.DrawRoundedRectangle(&rr, brush, sw, &self.stroke);
                }
                line((10.5, 18.4), (13.5, 18.4));
            }
            IconKind::Desktop => {
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + 2.6 * s,
                        top: y + 4.0 * s,
                        right: x + 21.4 * s,
                        bottom: y + 16.4 * s,
                    },
                    radiusX: 2.2 * s,
                    radiusY: 2.2 * s,
                };
                unsafe {
                    d2d.DrawRoundedRectangle(&rr, brush, sw, &self.stroke);
                }
                line((12.0, 16.4), (12.0, 20.4));
                line((8.2, 20.4), (15.8, 20.4));
            }
            IconKind::Tray => {
                poly(
                    &[
                        (3.2, 13.5),
                        (5.8, 5.5),
                        (18.2, 5.5),
                        (20.8, 13.5),
                        (20.8, 18.8),
                        (3.2, 18.8),
                    ],
                    true,
                );
                poly(
                    &[(3.2, 13.5), (8.4, 13.5), (9.9, 16.2), (14.1, 16.2), (15.6, 13.5), (20.8, 13.5)],
                    false,
                );
            }
            IconKind::Plus => {
                line((12.0, 5.0), (12.0, 19.0));
                line((5.0, 12.0), (19.0, 12.0));
            }
        }
    }
}
