use glint_core::Color4;
use windows::Win32::Graphics::Direct2D::Common::{D2D_POINT_2F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_CAP_STYLE_ROUND, D2D1_ELLIPSE, D2D1_LINE_JOIN_ROUND, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES1, ID2D1DeviceContext, ID2D1Factory1, ID2D1SolidColorBrush,
    ID2D1StrokeStyle,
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
    Settings,
    Refresh,
    Theme,
    Wave,
    Close,
    Wifi,
    Bluetooth,
    Volume,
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
    ChevronRight,
}

/// Renders BrimDeck's exact 24x24 vector icon family with 1.8-unit rounded strokes
/// scaled crisply to any DIP box `(x, y, size)`.
pub struct IconPainter {
    stroke: ID2D1StrokeStyle,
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
            stroke: stroke.into(),
        })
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
        if color.a <= 0.002 {
            return;
        }
        let s = size / 24.0;
        let sw = (1.8 * s).max(1.1);
        let p = |ux: f32, uy: f32| D2D_POINT_2F {
            x: x + ux * s,
            y: y + uy * s,
        };
        let line = |a: (f32, f32), b: (f32, f32)| unsafe {
            d2d.DrawLine(p(a.0, a.1), p(b.0, b.1), brush, sw, &self.stroke);
        };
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
                poly(&[(12.0, 3.0), (21.0, 7.8), (12.0, 12.5), (3.0, 7.8)], true);
                poly(&[(3.0, 12.0), (12.0, 16.8), (21.0, 12.0)], false);
                poly(&[(3.0, 16.3), (12.0, 21.0), (21.0, 16.3)], false);
            }
            // BrimDeck PageIcons.Monitor (ECG heartbeat pulse)
            IconKind::Monitor => {
                poly(
                    &[
                        (2.0, 12.0),
                        (6.0, 12.0),
                        (9.0, 3.0),
                        (13.0, 21.0),
                        (16.0, 12.0),
                        (22.0, 12.0),
                    ],
                    false,
                );
            }
            // BrimDeck PageIcons.Clipboard (中转站)
            IconKind::Hub => {
                let rr = D2D1_ROUNDED_RECT {
                    rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                        left: x + 4.0 * s,
                        top: y + 4.5 * s,
                        right: x + 20.0 * s,
                        bottom: y + 22.0 * s,
                    },
                    radiusX: 2.0 * s,
                    radiusY: 2.0 * s,
                };
                let clip = D2D1_ROUNDED_RECT {
                    rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                        left: x + 9.0 * s,
                        top: y + 2.0 * s,
                        right: x + 15.0 * s,
                        bottom: y + 6.0 * s,
                    },
                    radiusX: 1.0 * s,
                    radiusY: 1.0 * s,
                };
                unsafe {
                    d2d.DrawRoundedRectangle(&rr, brush, sw, &self.stroke);
                    d2d.DrawRoundedRectangle(&clip, brush, sw, &self.stroke);
                }
            }
            // BrimDeck PageIcons.Usage (4 bars + rising arrow)
            IconKind::Usage => {
                line((3.0, 21.0), (3.0, 15.0));
                line((8.0, 21.0), (8.0, 12.0));
                line((13.0, 21.0), (13.0, 15.0));
                line((18.0, 21.0), (18.0, 10.0));
                poly(&[(3.0, 10.0), (8.0, 5.0), (13.0, 10.0), (21.0, 2.0)], false);
                poly(&[(16.0, 2.0), (21.0, 2.0), (21.0, 7.0)], false);
            }
            // BrimDeck PageIcons.Agent (bot head + antenna + eyes)
            IconKind::Agents => {
                let rr = D2D1_ROUNDED_RECT {
                    rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                        left: x + 3.0 * s,
                        top: y + 6.0 * s,
                        right: x + 21.0 * s,
                        bottom: y + 20.0 * s,
                    },
                    radiusX: 2.5 * s,
                    radiusY: 2.5 * s,
                };
                unsafe {
                    d2d.DrawRoundedRectangle(&rr, brush, sw, &self.stroke);
                }
                line((12.0, 6.0), (12.0, 3.0));
                line((9.0, 15.0), (15.0, 15.0));
                line((8.5, 10.5), (8.5, 11.4));
                line((15.5, 10.5), (15.5, 11.4));
            }
            // BrimDeck PageIcons.Assistant (4-point sparkle + twin stars)
            IconKind::Assistant => {
                poly(
                    &[
                        (11.0, 3.0),
                        (13.2, 8.8),
                        (19.0, 11.0),
                        (13.2, 13.2),
                        (11.0, 19.0),
                        (8.8, 13.2),
                        (3.0, 11.0),
                        (8.8, 8.8),
                    ],
                    true,
                );
                line((19.0, 3.0), (19.0, 7.0));
                line((17.0, 5.0), (21.0, 5.0));
                line((19.0, 17.0), (19.0, 21.0));
                line((17.0, 19.0), (21.0, 19.0));
            }
            // BrimDeck PageIcons.Music (eighth note)
            IconKind::Music => {
                poly(&[(10.0, 18.0), (10.0, 3.0), (20.0, 7.0)], false);
                let note = D2D1_ELLIPSE {
                    point: p(6.5, 18.0),
                    radiusX: 3.5 * s,
                    radiusY: 3.2 * s,
                };
                unsafe {
                    d2d.DrawEllipse(&note, brush, sw, &self.stroke);
                }
            }
            IconKind::Settings => {
                let outer = D2D1_ELLIPSE {
                    point: p(12.0, 12.0),
                    radiusX: 6.2 * s,
                    radiusY: 6.2 * s,
                };
                let inner = D2D1_ELLIPSE {
                    point: p(12.0, 12.0),
                    radiusX: 2.6 * s,
                    radiusY: 2.6 * s,
                };
                unsafe {
                    d2d.DrawEllipse(&outer, brush, sw, &self.stroke);
                    d2d.DrawEllipse(&inner, brush, sw, &self.stroke);
                }
                for deg in [0.0_f32, 60.0, 120.0, 180.0, 240.0, 300.0] {
                    let rad = deg.to_radians();
                    let (c, sn) = (rad.cos(), rad.sin());
                    line(
                        (12.0 + c * 6.5, 12.0 + sn * 6.5),
                        (12.0 + c * 9.2, 12.0 + sn * 9.2),
                    );
                }
            }
            IconKind::Refresh => {
                poly(&[(4.5, 10.5), (7.5, 5.5), (14.5, 4.5), (19.5, 8.0)], false);
                poly(&[(19.5, 4.0), (19.5, 8.2), (15.2, 8.2)], false);
                poly(
                    &[(19.5, 13.5), (16.5, 18.5), (9.5, 19.5), (4.5, 16.0)],
                    false,
                );
                poly(&[(4.5, 20.0), (4.5, 15.8), (8.8, 15.8)], false);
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
            IconKind::Wifi => {
                poly(&[(3.5, 9.5), (12.0, 5.5), (20.5, 9.5)], false);
                poly(&[(6.5, 13.5), (12.0, 10.5), (17.5, 13.5)], false);
                let dot = D2D1_ELLIPSE {
                    point: p(12.0, 18.0),
                    radiusX: 1.5 * s,
                    radiusY: 1.5 * s,
                };
                unsafe {
                    d2d.FillEllipse(&dot, brush);
                }
            }
            IconKind::Bluetooth => {
                poly(
                    &[
                        (7.0, 7.5),
                        (17.0, 16.5),
                        (12.0, 21.0),
                        (12.0, 3.0),
                        (17.0, 7.5),
                        (7.0, 16.5),
                    ],
                    false,
                );
            }
            IconKind::Volume => {
                poly(
                    &[
                        (4.0, 9.5),
                        (8.0, 9.5),
                        (13.0, 5.5),
                        (13.0, 18.5),
                        (8.0, 14.5),
                        (4.0, 14.5),
                    ],
                    true,
                );
                poly(&[(16.5, 9.0), (18.0, 12.0), (16.5, 15.0)], false);
                poly(&[(19.2, 6.8), (21.2, 12.0), (19.2, 17.2)], false);
            }
            IconKind::Brightness => {
                let sun = D2D1_ELLIPSE {
                    point: p(12.0, 12.0),
                    radiusX: 4.2 * s,
                    radiusY: 4.2 * s,
                };
                unsafe {
                    d2d.DrawEllipse(&sun, brush, sw, &self.stroke);
                }
                for deg in [0.0_f32, 45.0, 90.0, 135.0, 180.0, 225.0, 270.0, 315.0] {
                    let rad = deg.to_radians();
                    let (c, sn) = (rad.cos(), rad.sin());
                    line(
                        (12.0 + c * 6.8, 12.0 + sn * 6.8),
                        (12.0 + c * 9.0, 12.0 + sn * 9.0),
                    );
                }
            }
            IconKind::Play => {
                poly(&[(7.0, 5.0), (19.0, 12.0), (7.0, 19.0)], true);
            }
            IconKind::Pause => {
                line((8.5, 5.5), (8.5, 18.5));
                line((15.5, 5.5), (15.5, 18.5));
            }
            IconKind::Prev => {
                line((6.0, 6.0), (6.0, 18.0));
                poly(&[(18.0, 6.0), (9.5, 12.0), (18.0, 18.0)], true);
            }
            IconKind::Next => {
                line((18.0, 6.0), (18.0, 18.0));
                poly(&[(6.0, 6.0), (14.5, 12.0), (6.0, 18.0)], true);
            }
            IconKind::LocalSend => {
                poly(&[(4.0, 12.0), (19.5, 4.5), (15.0, 19.5), (11.5, 13.5)], true);
                line((11.5, 13.5), (19.5, 4.5));
            }
            IconKind::Back => {
                poly(&[(15.0, 5.0), (8.0, 12.0), (15.0, 19.0)], false);
            }
            IconKind::Airplane => {
                line((12.0, 3.0), (12.0, 20.5));
                poly(&[(4.0, 13.0), (12.0, 8.5), (20.0, 13.0)], false);
                poly(&[(8.5, 19.5), (12.0, 17.5), (15.5, 19.5)], false);
            }
            IconKind::Hotspot => {
                let c1 = D2D1_ELLIPSE { point: p(9.5, 13.5), radiusX: 4.0 * s, radiusY: 4.0 * s };
                let c2 = D2D1_ELLIPSE { point: p(14.5, 10.5), radiusX: 4.0 * s, radiusY: 4.0 * s };
                unsafe {
                    d2d.DrawEllipse(&c1, brush, sw, &self.stroke);
                    d2d.DrawEllipse(&c2, brush, sw, &self.stroke);
                }
            }
            IconKind::Projection => {
                let rr = D2D1_ROUNDED_RECT {
                    rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                        left: x + 3.5 * s, top: y + 4.5 * s, right: x + 20.5 * s, bottom: y + 16.0 * s,
                    },
                    radiusX: 2.0 * s, radiusY: 2.0 * s,
                };
                unsafe { d2d.DrawRoundedRectangle(&rr, brush, sw, &self.stroke); }
                line((12.0, 16.0), (12.0, 19.5));
                line((7.5, 19.5), (16.5, 19.5));
            }
            IconKind::Moon => {
                poly(
                    &[
                        (15.5, 4.0), (10.5, 5.5), (7.5, 9.5), (7.5, 14.5),
                        (10.5, 18.5), (16.0, 19.5), (19.5, 16.5), (14.5, 15.5),
                        (12.2, 12.0), (13.2, 7.5), (15.5, 4.0),
                    ],
                    true,
                );
            }
            IconKind::Coffee => {
                let cup = D2D1_ROUNDED_RECT {
                    rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                        left: x + 4.5 * s, top: y + 9.0 * s, right: x + 16.5 * s, bottom: y + 19.0 * s,
                    },
                    radiusX: 2.2 * s, radiusY: 2.2 * s,
                };
                unsafe { d2d.DrawRoundedRectangle(&cup, brush, sw, &self.stroke); }
                poly(&[(16.5, 10.5), (20.0, 10.5), (20.0, 15.5), (16.5, 15.5)], false);
                line((8.0, 4.5), (8.0, 6.8));
                line((12.5, 4.5), (12.5, 6.8));
                line((4.5, 21.0), (16.5, 21.0));
            }
            IconKind::Mic => {
                let cap = D2D1_ROUNDED_RECT {
                    rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                        left: x + 9.0 * s, top: y + 3.5 * s, right: x + 15.0 * s, bottom: y + 13.5 * s,
                    },
                    radiusX: 3.0 * s, radiusY: 3.0 * s,
                };
                unsafe { d2d.DrawRoundedRectangle(&cap, brush, sw, &self.stroke); }
                poly(&[(6.0, 11.5), (7.0, 15.5), (12.0, 17.2), (17.0, 15.5), (18.0, 11.5)], false);
                line((12.0, 17.2), (12.0, 20.8));
                line((8.5, 20.8), (15.5, 20.8));
            }
            IconKind::MicOff => {
                let cap = D2D1_ROUNDED_RECT {
                    rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                        left: x + 9.0 * s, top: y + 3.5 * s, right: x + 15.0 * s, bottom: y + 13.5 * s,
                    },
                    radiusX: 3.0 * s, radiusY: 3.0 * s,
                };
                unsafe { d2d.DrawRoundedRectangle(&cap, brush, sw, &self.stroke); }
                line((12.0, 17.2), (12.0, 20.8));
                line((8.5, 20.8), (15.5, 20.8));
                line((4.0, 4.0), (20.0, 20.0));
            }
            IconKind::ScreenTimeout => {
                let rr = D2D1_ROUNDED_RECT {
                    rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                        left: x + 3.5 * s, top: y + 4.5 * s, right: x + 19.5 * s, bottom: y + 16.0 * s,
                    },
                    radiusX: 2.0 * s, radiusY: 2.0 * s,
                };
                unsafe { d2d.DrawRoundedRectangle(&rr, brush, sw, &self.stroke); }
                line((9.0, 19.5), (14.5, 19.5));
                let clk = D2D1_ELLIPSE { point: p(17.5, 15.5), radiusX: 4.0 * s, radiusY: 4.0 * s };
                unsafe { d2d.DrawEllipse(&clk, brush, sw, &self.stroke); }
                line((17.5, 13.2), (17.5, 15.5));
                line((17.5, 15.5), (19.5, 16.5));
            }
            IconKind::AudioOutput => {
                poly(&[(4.5, 12.0), (8.0, 6.2), (16.0, 6.2), (19.5, 12.0)], false);
                poly(&[(7.5, 13.2), (10.0, 9.2), (14.0, 9.2), (16.5, 13.2)], false);
                poly(&[(8.5, 19.5), (12.0, 14.0), (15.5, 19.5)], true);
            }
            IconKind::Repeat => {
                poly(&[(4.5, 9.5), (4.5, 6.5), (19.0, 6.5)], false);
                poly(&[(16.0, 4.0), (19.2, 6.5), (16.0, 9.2)], false);
                poly(&[(19.5, 14.5), (19.5, 17.5), (5.0, 17.5)], false);
                poly(&[(8.0, 14.8), (4.8, 17.5), (8.0, 20.0)], false);
            }
            IconKind::Heart => {
                poly(
                    &[
                        (12.0, 19.5), (4.5, 12.2), (4.5, 8.2), (7.5, 5.5),
                        (10.5, 6.2), (12.0, 8.5), (13.5, 6.2), (16.5, 5.5),
                        (19.5, 8.2), (19.5, 12.2), (12.0, 19.5),
                    ],
                    true,
                );
            }
            IconKind::Mouse => {
                let body = D2D1_ROUNDED_RECT {
                    rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                        left: x + 6.5 * s, top: y + 3.0 * s, right: x + 17.5 * s, bottom: y + 21.0 * s,
                    },
                    radiusX: 5.5 * s, radiusY: 5.5 * s,
                };
                unsafe { d2d.DrawRoundedRectangle(&body, brush, sw, &self.stroke); }
                line((12.0, 7.0), (12.0, 11.0));
            }
            IconKind::Headphones => {
                poly(&[(4.5, 15.0), (5.0, 9.0), (8.5, 5.0), (15.5, 5.0), (19.0, 9.0), (19.5, 15.0)], false);
                let l = D2D1_ROUNDED_RECT {
                    rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                        left: x + 3.5 * s, top: y + 13.0 * s, right: x + 7.5 * s, bottom: y + 19.5 * s,
                    },
                    radiusX: 1.8 * s, radiusY: 1.8 * s,
                };
                let r = D2D1_ROUNDED_RECT {
                    rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                        left: x + 16.5 * s, top: y + 13.0 * s, right: x + 20.5 * s, bottom: y + 19.5 * s,
                    },
                    radiusX: 1.8 * s, radiusY: 1.8 * s,
                };
                unsafe {
                    d2d.DrawRoundedRectangle(&l, brush, sw, &self.stroke);
                    d2d.DrawRoundedRectangle(&r, brush, sw, &self.stroke);
                }
            }
            IconKind::Search => {
                let c = D2D1_ELLIPSE { point: p(10.5, 10.5), radiusX: 6.2 * s, radiusY: 6.2 * s };
                unsafe { d2d.DrawEllipse(&c, brush, sw, &self.stroke); }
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
                        (12.0, 3.5), (14.6, 9.0), (20.5, 9.8), (16.2, 14.0),
                        (17.3, 20.0), (12.0, 17.0), (6.7, 20.0), (7.8, 14.0),
                        (3.5, 9.8), (9.4, 9.0),
                    ],
                    true,
                );
            }
            IconKind::Folder => {
                poly(&[(3.5, 6.0), (9.5, 6.0), (11.5, 8.5), (20.5, 8.5), (20.5, 19.0), (3.5, 19.0)], true);
            }
            IconKind::FileDoc => {
                poly(&[(6.0, 3.5), (14.5, 3.5), (18.5, 7.5), (18.5, 20.5), (6.0, 20.5)], true);
                line((9.0, 11.5), (15.5, 11.5));
                line((9.0, 15.5), (14.0, 15.5));
            }
            IconKind::Image => {
                let rr = D2D1_ROUNDED_RECT {
                    rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                        left: x + 3.5 * s, top: y + 4.5 * s, right: x + 20.5 * s, bottom: y + 19.5 * s,
                    },
                    radiusX: 2.0 * s, radiusY: 2.0 * s,
                };
                unsafe { d2d.DrawRoundedRectangle(&rr, brush, sw, &self.stroke); }
                poly(&[(5.5, 17.0), (10.0, 12.0), (13.5, 15.2), (16.5, 12.5), (19.0, 17.0)], false);
            }
            IconKind::CheckDouble => {
                poly(&[(2.5, 12.5), (6.5, 16.5), (14.0, 7.5)], false);
                poly(&[(9.5, 14.0), (12.5, 17.0), (21.0, 7.5)], false);
            }
            IconKind::PowerGauge => {
                poly(&[(4.5, 16.5), (5.5, 10.0), (10.0, 6.5), (14.0, 6.5), (18.5, 10.0), (19.5, 16.5)], false);
                line((12.0, 15.0), (15.8, 10.2));
            }
            IconKind::ExpandArrows => {
                line((6.0, 6.0), (10.5, 10.5));
                poly(&[(6.0, 10.0), (6.0, 6.0), (10.0, 6.0)], false);
                line((18.0, 18.0), (13.5, 13.5));
                poly(&[(18.0, 14.0), (18.0, 18.0), (14.0, 18.0)], false);
            }
            IconKind::VolumeMuted => {
                poly(
                    &[
                        (4.0, 9.5), (8.0, 9.5), (13.0, 5.5),
                        (13.0, 18.5), (8.0, 14.5), (4.0, 14.5),
                    ],
                    true,
                );
                line((16.0, 9.0), (21.0, 15.0));
                line((21.0, 9.0), (16.0, 15.0));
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
                }
                let sat = D2D1_ELLIPSE {
                    point: p(17.5, 7.5),
                    radiusX: 1.9 * s,
                    radiusY: 1.9 * s,
                };
                unsafe {
                    d2d.FillEllipse(&sat, brush);
                }
            }
            IconKind::ChevronRight => {
                poly(&[(9.5, 6.0), (15.5, 12.0), (9.5, 18.0)], false);
            }
        }
    }
}
