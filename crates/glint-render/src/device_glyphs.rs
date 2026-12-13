//! Device-only vectors ported from BrimDeck ControlGlyphs.cs / DevicesView.cs (Apache-2.0).
//! Kept separate from control-center icons: no minimum stroke inflation at a 9 DIP glyph size.
use std::{cell::RefCell, collections::HashMap};
use glint_core::Color4;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{D2D_POINT_2F,D2D_SIZE_F,D2D1_BEZIER_SEGMENT,D2D1_COLOR_F,D2D1_FIGURE_BEGIN_FILLED,D2D1_FIGURE_BEGIN_HOLLOW,D2D1_FIGURE_END_CLOSED,D2D1_FIGURE_END_OPEN};
use windows::Win32::Graphics::Direct2D::{D2D1_QUADRATIC_BEZIER_SEGMENT,ID2D1Factory1,ID2D1DeviceContext,ID2D1SolidColorBrush,ID2D1StrokeStyle,ID2D1PathGeometry,D2D1_ARC_SEGMENT,D2D1_ARC_SIZE_LARGE,D2D1_ARC_SIZE_SMALL,D2D1_SWEEP_DIRECTION_CLOCKWISE,D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE};

#[derive(Debug,Clone,Copy,PartialEq,Eq,Hash)]
pub enum DeviceGlyph { Mouse, Keyboard, Headphones, Earbuds, Controller, Pen, Output, Battery, Phone, Bolt }
#[derive(Clone,Copy,Debug)]
enum Op { M(f32,f32), L(f32,f32), C(f32,f32,f32,f32,f32,f32), Q(f32,f32,f32,f32), A(f32,f32,f32,bool,bool,f32,f32), Z }
struct Symbol { fill: &'static [Op], line: &'static [Op], stroke: f32 }
use Op::*;

fn symbol(glyph:DeviceGlyph)->Symbol {
    match glyph {
        DeviceGlyph::Mouse => Symbol { fill: &[], line: &[
        M(12.0, 2.5),
        C(8.0, 2.5, 6.0, 5.0, 6.0, 8.0),
        L(6.0, 16.0),
        C(6.0, 23.0, 18.0, 23.0, 18.0, 16.0),
        L(18.0, 8.0),
        C(18.0, 5.0, 16.0, 2.5, 12.0, 2.5),
        Z,
        M(12.0, 3.0),
        L(12.0, 9.0),
        M(6.0, 10.0),
        L(18.0, 10.0)
    ], stroke: 2.2 },
        DeviceGlyph::Keyboard => Symbol { fill: &[], line: &[
        M(3.0, 5.5),
        L(21.0, 5.5),
        Q(22.0, 5.5, 22.0, 6.5),
        L(22.0, 18.0),
        Q(22.0, 19.0, 21.0, 19.0),
        L(3.0, 19.0),
        Q(2.0, 19.0, 2.0, 18.0),
        L(2.0, 6.5),
        Q(2.0, 5.5, 3.0, 5.5),
        Z,
        M(5.0, 9.0),
        L(5.1, 9.0),
        M(9.0, 9.0),
        L(9.1, 9.0),
        M(13.0, 9.0),
        L(13.1, 9.0),
        M(17.0, 9.0),
        L(17.1, 9.0),
        M(19.0, 12.0),
        L(19.1, 12.0),
        M(5.0, 12.0),
        L(5.1, 12.0),
        M(9.0, 12.0),
        L(9.1, 12.0),
        M(13.0, 12.0),
        L(13.1, 12.0),
        M(6.0, 16.0),
        L(18.0, 16.0)
    ], stroke: 2.2 },
        DeviceGlyph::Headphones => Symbol { fill: &[
        M(4.0, 12.0),
        L(5.6, 12.0),
        Q(7.6, 12.0, 7.6, 14.0),
        L(7.6, 18.0),
        Q(7.6, 20.0, 5.6, 20.0),
        L(4.0, 20.0),
        Q(2.0, 20.0, 2.0, 18.0),
        L(2.0, 14.0),
        Q(2.0, 12.0, 4.0, 12.0),
        Z,
        M(20.0, 12.0),
        L(18.4, 12.0),
        Q(16.4, 12.0, 16.4, 14.0),
        L(16.4, 18.0),
        Q(16.4, 20.0, 18.4, 20.0),
        L(20.0, 20.0),
        Q(22.0, 20.0, 22.0, 18.0),
        L(22.0, 14.0),
        Q(22.0, 12.0, 20.0, 12.0),
        Z
    ], line: &[
        M(4.0, 12.0),
        L(4.0, 10.5),
        A(8.0, 8.0, 0.0, false, true, 20.0, 10.5),
        L(20.0, 12.0)
    ], stroke: 2.35 },
        DeviceGlyph::Earbuds => Symbol { fill: &[
        M(6.0, 3.3),
        C(1.0, 3.3, 1.0, 10.2, 6.0, 10.2),
        L(7.0, 10.2),
        L(7.0, 19.5),
        Q(7.0, 21.0, 8.5, 21.0),
        Q(10.0, 21.0, 10.0, 19.5),
        L(10.0, 7.2),
        Q(10.0, 3.3, 6.0, 3.3),
        Z,
        M(18.0, 3.3),
        C(23.0, 3.3, 23.0, 10.2, 18.0, 10.2),
        L(17.0, 10.2),
        L(17.0, 19.5),
        Q(17.0, 21.0, 15.5, 21.0),
        Q(14.0, 21.0, 14.0, 19.5),
        L(14.0, 7.2),
        Q(14.0, 3.3, 18.0, 3.3),
        Z
    ], line: &[], stroke: 2.4 },
        DeviceGlyph::Controller => Symbol { fill: &[], line: &[
        M(7.0, 6.0),
        L(17.0, 6.0),
        C(21.0, 6.0, 22.0, 13.0, 22.0, 17.0),
        C(22.0, 20.0, 19.0, 21.0, 17.0, 17.0),
        L(15.5, 15.0),
        L(8.5, 15.0),
        L(7.0, 17.0),
        C(5.0, 21.0, 2.0, 20.0, 2.0, 17.0),
        C(2.0, 13.0, 3.0, 6.0, 7.0, 6.0),
        Z,
        M(5.0, 11.0),
        L(9.0, 11.0),
        M(7.0, 9.0),
        L(7.0, 13.0),
        M(16.0, 10.0),
        L(16.1, 10.0),
        M(19.0, 12.0),
        L(19.1, 12.0)
    ], stroke: 2.2 },
        DeviceGlyph::Pen => Symbol { fill: &[], line: &[
        M(4.0, 16.0),
        L(16.5, 3.5),
        Q(18.0, 2.0, 20.0, 4.0),
        Q(22.0, 6.0, 20.5, 7.5),
        L(8.0, 20.0),
        L(3.0, 21.0),
        Z,
        M(14.0, 6.0),
        L(18.0, 10.0),
        M(4.0, 16.0),
        L(8.0, 20.0)
    ], stroke: 2.2 },
        DeviceGlyph::Output => Symbol { fill: &[
        M(12.0, 13.8),
        L(17.8, 20.6),
        Q(18.4, 21.3, 17.5, 21.3),
        L(6.5, 21.3),
        Q(5.6, 21.3, 6.2, 20.6),
        Z,
        M(12.0, 10.4),
        A(1.5, 1.5, 0.0, true, true, 12.0, 13.4),
        A(1.5, 1.5, 0.0, true, true, 12.0, 10.4),
        Z
    ], line: &[
        M(4.6, 16.4),
        A(8.9, 8.9, 0.0, true, true, 19.4, 16.4),
        M(7.6, 13.8),
        A(5.2, 5.2, 0.0, true, true, 16.4, 13.8)
    ], stroke: 2.15 },
        DeviceGlyph::Battery => Symbol { fill: &[
        M(4.8, 9.2),
        L(14.8, 9.2),
        Q(15.6, 9.2, 15.6, 10.0),
        L(15.6, 14.0),
        Q(15.6, 14.8, 14.8, 14.8),
        L(4.8, 14.8),
        Q(4.0, 14.8, 4.0, 14.0),
        L(4.0, 10.0),
        Q(4.0, 9.2, 4.8, 9.2),
        Z
    ], line: &[
        M(3.8, 6.4),
        L(17.6, 6.4),
        Q(19.6, 6.4, 19.6, 8.4),
        L(19.6, 15.6),
        Q(19.6, 17.6, 17.6, 17.6),
        L(3.8, 17.6),
        Q(1.8, 17.6, 1.8, 15.6),
        L(1.8, 8.4),
        Q(1.8, 6.4, 3.8, 6.4),
        Z,
        M(22.0, 10.2),
        L(22.0, 13.8)
    ], stroke: 2.2 },
        DeviceGlyph::Phone => Symbol { fill: &[], line: &[
        M(7.0, 2.0),
        L(17.0, 2.0),
        Q(19.0, 2.0, 19.0, 4.0),
        L(19.0, 20.0),
        Q(19.0, 22.0, 17.0, 22.0),
        L(7.0, 22.0),
        Q(5.0, 22.0, 5.0, 20.0),
        L(5.0, 4.0),
        Q(5.0, 2.0, 7.0, 2.0),
        Z,
        M(10.0, 5.0),
        L(14.0, 5.0),
        M(10.0, 19.0),
        L(14.0, 19.0)
    ], stroke: 2.2 },
        DeviceGlyph::Bolt => Symbol { fill: &[
        M(9.0, 15.0),
        L(5.425, 15.0),
        Q(4.975, 15.0, 4.7625, 14.6),
        Q(4.55, 14.2, 4.825, 13.825),
        L(13.275, 1.625),
        Q(13.475, 1.35, 13.775, 1.25),
        Q(14.075, 1.15, 14.375, 1.275),
        Q(14.675, 1.4, 14.85, 1.675),
        Q(15.025, 1.95, 14.975, 2.275),
        L(14.0, 10.0),
        L(18.4, 10.0),
        Q(18.875, 10.0, 19.075, 10.425),
        Q(19.275, 10.85, 18.975, 11.225),
        L(9.7, 22.35),
        Q(9.5, 22.6, 9.1875, 22.675),
        Q(8.875, 22.75, 8.6, 22.625),
        Q(8.325, 22.5, 8.1625, 22.225),
        Q(8.0, 21.95, 8.05, 21.625),
        L(9.0, 15.0),
        Z
    ], line: &[], stroke: 0.0 },
    }
}

struct Paths { fill: Option<ID2D1PathGeometry>, line: Option<ID2D1PathGeometry>, stroke: f32 }
#[derive(Default)]
pub(crate) struct DeviceGlyphCache(RefCell<HashMap<DeviceGlyph,Paths>>);

fn geometry(factory:&ID2D1Factory1,ops:&[Op],filled:bool)->windows::core::Result<Option<ID2D1PathGeometry>> {
    if ops.is_empty(){return Ok(None);}
    let pt=|x,y|D2D_POINT_2F{x,y};
    unsafe {
        let path=factory.CreatePathGeometry()?;let sink=path.Open()?;let mut open=false;
        for &op in ops {match op {
            M(x,y)=>{if open{sink.EndFigure(D2D1_FIGURE_END_OPEN);}
                sink.BeginFigure(pt(x,y),if filled{D2D1_FIGURE_BEGIN_FILLED}else{D2D1_FIGURE_BEGIN_HOLLOW});open=true;},
            L(x,y)=>sink.AddLine(pt(x,y)),
            C(a,b,c,d,x,y)=>sink.AddBezier(&D2D1_BEZIER_SEGMENT{point1:pt(a,b),point2:pt(c,d),point3:pt(x,y)}),
            Q(a,b,x,y)=>sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT{point1:pt(a,b),point2:pt(x,y)}),
            A(rx,ry,rot,large,clockwise,x,y)=>sink.AddArc(&D2D1_ARC_SEGMENT{point:pt(x,y),size:D2D_SIZE_F{width:rx,height:ry},rotationAngle:rot,
                sweepDirection:if clockwise{D2D1_SWEEP_DIRECTION_CLOCKWISE}else{D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE},arcSize:if large{D2D1_ARC_SIZE_LARGE}else{D2D1_ARC_SIZE_SMALL}}),
            Z=>{sink.EndFigure(D2D1_FIGURE_END_CLOSED);open=false;},
        }}
        if open{sink.EndFigure(D2D1_FIGURE_END_OPEN);}sink.Close()?;Ok(Some(path.into()))
    }
}
impl DeviceGlyphCache {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw(&self,factory:&ID2D1Factory1,d2d:&ID2D1DeviceContext,brush:&ID2D1SolidColorBrush,stroke:&ID2D1StrokeStyle,
        glyph:DeviceGlyph,x:f32,y:f32,size:f32,color:Color4) {
        if color.a<=0.002||!size.is_finite()||size<=0.0{return;}
        let mut cache=self.0.borrow_mut();
        if let std::collections::hash_map::Entry::Vacant(e)=cache.entry(glyph){
            let s=symbol(glyph);let (Ok(fill),Ok(line))=(geometry(factory,s.fill,true),geometry(factory,s.line,false))else{return;};
            e.insert(Paths{fill,line,stroke:s.stroke});
        }
        let paths=&cache[&glyph];let scale=size/24.0;
        unsafe {
            brush.SetColor(&D2D1_COLOR_F{r:color.r,g:color.g,b:color.b,a:color.a});
            let mut old=Matrix3x2::default();d2d.GetTransform(&mut old);
            let placed=Matrix3x2{M11:old.M11*scale,M12:old.M12*scale,M21:old.M21*scale,M22:old.M22*scale,
                M31:old.M31+x*old.M11+y*old.M21,M32:old.M32+x*old.M12+y*old.M22};
            d2d.SetTransform(&placed);
            if let Some(fill)=&paths.fill{d2d.FillGeometry(fill,brush,None);}
            if let Some(line)=&paths.line{d2d.DrawGeometry(line,brush,paths.stroke,stroke);}
            d2d.SetTransform(&old);
        }
    }
}
#[cfg(test)] mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct2D::{D2D1CreateFactory,D2D1_FACTORY_TYPE_SINGLE_THREADED};
    #[test]fn original_device_paths_compile_and_keep_their_solid_parts(){
        let factory:ID2D1Factory1=unsafe{D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED,None)}.unwrap();
        for glyph in [DeviceGlyph::Mouse,DeviceGlyph::Keyboard,DeviceGlyph::Headphones,DeviceGlyph::Earbuds,DeviceGlyph::Controller,DeviceGlyph::Pen,DeviceGlyph::Output,DeviceGlyph::Battery,DeviceGlyph::Phone,DeviceGlyph::Bolt]{
            let s=symbol(glyph);assert!(!s.fill.is_empty()||!s.line.is_empty());
            geometry(&factory,s.fill,true).unwrap();geometry(&factory,s.line,false).unwrap();
        }
        assert!(symbol(DeviceGlyph::Mouse).fill.is_empty());
        assert!(!symbol(DeviceGlyph::Headphones).fill.is_empty());
        assert!(!symbol(DeviceGlyph::Earbuds).fill.is_empty());
        assert!(!symbol(DeviceGlyph::Battery).fill.is_empty());
        assert_eq!(symbol(DeviceGlyph::Phone).stroke,2.2);
        assert_eq!(symbol(DeviceGlyph::Headphones).stroke,2.35);
        assert_eq!(symbol(DeviceGlyph::Output).stroke,2.15);
        assert!(matches!(symbol(DeviceGlyph::Bolt).fill[0],M(9.0,15.0)));
    }
}
