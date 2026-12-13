//! BrimDeck.Materials/AudioWavePaint.cs (Apache-2.0): two silk ribbons,
//! atmospheric bloom, three soft crests and the luminous bottom meniscus.
//! Brushes belong to a renderer/device and are reused, not recreated per frame.
use glint_core::{Color4,ScreenEdge,WaveDissolveState};
use std::cell::RefCell;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Foundation::Numerics::Matrix3x2;
use windows::core::Result;
fn color(c:Color4)->D2D1_COLOR_F{D2D1_COLOR_F{r:c.r,g:c.g,b:c.b,a:c.a}}
fn mix(a:Color4,b:Color4,t:f32)->Color4{Color4::rgba(a.r+(b.r-a.r)*t,a.g+(b.g-a.g)*t,a.b+(b.b-a.b)*t,1.0)}
fn stops(d:&ID2D1DeviceContext,values:&[(f32,Color4)])->Result<ID2D1GradientStopCollection1>{
    let stops:Vec<_>=values.iter().map(|(position,c)|D2D1_GRADIENT_STOP{position:*position,color:color(*c)}).collect();
    unsafe{d.CreateGradientStopCollection(&stops,D2D1_COLOR_SPACE_SRGB,D2D1_COLOR_SPACE_SRGB,D2D1_BUFFER_PRECISION_8BPC_UNORM,D2D1_EXTEND_MODE_CLAMP,D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED)}
}
fn linear(d:&ID2D1DeviceContext,values:&[(f32,Color4)])->Result<ID2D1LinearGradientBrush>{unsafe{d.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES{startPoint:D2D_POINT_2F{x:0.0,y:0.0},endPoint:D2D_POINT_2F{x:0.0,y:1.0}},None,&stops(d,values)?)}}
struct Palette{key:[u32;3],bloom:ID2D1LinearGradientBrush,back:ID2D1LinearGradientBrush,front:ID2D1LinearGradientBrush,crest:ID2D1LinearGradientBrush,rim:ID2D1LinearGradientBrush,mask:ID2D1LinearGradientBrush,halo:ID2D1RadialGradientBrush}
impl Palette{
    fn new(d:&ID2D1DeviceContext,a:Color4)->Result<Self>{
        let deep=mix(a,Color4::from_hex(0x0A1222,1.0),0.32);let bright=mix(a,Color4::from_hex(0xFFFFFF,1.0),0.54);let core=mix(a,Color4::from_hex(0xFFFFFF,1.0),0.84);
        let bloom=linear(d,&[(0.0,deep.with_alpha(0.0)),(0.36,deep.with_alpha(0.0)),(0.62,deep.with_alpha(0.14)),(0.85,a.with_alpha(0.36)),(1.0,bright.with_alpha(0.56))])?;
        let back=linear(d,&[(0.0,a.with_alpha(0.46)),(0.58,deep.with_alpha(0.26)),(1.0,deep.with_alpha(0.08))])?;
        let front=linear(d,&[(0.0,core.with_alpha(0.76)),(0.28,bright.with_alpha(0.52)),(0.70,a.with_alpha(0.28)),(1.0,deep.with_alpha(0.08))])?;
        let crest=linear(d,&[(0.0,a.with_alpha(0.0)),(0.16,bright.with_alpha(0.62)),(0.5,core.with_alpha(0.94)),(0.84,bright.with_alpha(0.62)),(1.0,a.with_alpha(0.0))])?;
        let rim=linear(d,&[(0.0,a.with_alpha(0.14)),(0.2,bright.with_alpha(0.76)),(0.5,core.with_alpha(0.98)),(0.8,bright.with_alpha(0.76)),(1.0,a.with_alpha(0.14))])?;
        let white=Color4::from_hex(0xFFFFFF,1.0);let mask=linear(d,&[(0.0,white.with_alpha(0.0)),(0.54,white.with_alpha(0.0)),(0.76,white.with_alpha(44.0/255.0)),(0.92,white.with_alpha(172.0/255.0)),(1.0,white)])?;
        let halo=unsafe{d.CreateRadialGradientBrush(&D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES{center:D2D_POINT_2F{x:0.0,y:0.0},gradientOriginOffset:D2D_POINT_2F{x:0.0,y:0.0},radiusX:1.0,radiusY:1.0},None,&stops(d,&[(0.0,core.with_alpha(0.86)),(0.34,bright.with_alpha(0.62)),(0.68,a.with_alpha(0.22)),(1.0,deep.with_alpha(0.0))])?)}?;
        Ok(Self{key:[a.r.to_bits(),a.g.to_bits(),a.b.to_bits()],bloom,back,front,crest,rim,mask,halo})
    }
}
#[derive(Default)]pub(crate) struct MusicWavePaint{palettes:RefCell<Vec<Palette>>}
pub(crate) fn sample_band(levels:&[f32;6],u:f32)->f32 {
    let position=u.clamp(0.0,1.0)*5.0;let first=position.floor() as usize;let last=(first+1).min(5);let mu=(1.0-((position-first as f32)*std::f32::consts::PI).cos())*0.5;
    let safe=|v:f32|if v.is_finite(){v.clamp(0.0,1.0)}else{0.0};let a=safe(levels[first]);a+(safe(levels[last])-a)*mu
}
fn ribbon_height(height:f32,levels:&[f32;6],u:f32,phase:f32,offset:f32,amp:f32)->f32 {
    let envelope=(u*std::f32::consts::PI).sin().max(0.0).powf(0.55);let band=sample_band(levels,u);
    let ripple=0.55+0.28*(u*std::f32::consts::PI*3.5+phase+offset).sin()+0.17*(u*std::f32::consts::PI*6.0-phase*1.35+offset*2.1).sin();
    height-amp*envelope*((0.10+band*0.92)*ripple).clamp(0.04,1.05)
}
impl MusicWavePaint {
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self,f:&ID2D1Factory1,d:&ID2D1DeviceContext,left:f32,top:f32,width:f32,height:f32,radius:f32,wave:&WaveDissolveState,accent:Color4,edge:ScreenEdge){
        if !wave.is_visible()||width<12.0||height<12.0{return;}
        let key=[accent.r.to_bits(),accent.g.to_bits(),accent.b.to_bits()];let mut cache=self.palettes.borrow_mut();
        if !cache.iter().any(|p|p.key==key){let Ok(p)=Palette::new(d,accent)else{return;};if cache.len()>=32{cache.remove(0);}cache.push(p);}
        let p=cache.iter().find(|p|p.key==key).unwrap();
        let (a,b,c,e,tx,ty,w,h)=match edge{ScreenEdge::Top=>(1.0,0.0,0.0,1.0,left,top,width,height),ScreenEdge::Bottom=>(1.0,0.0,0.0,-1.0,left,top+height,width,height),ScreenEdge::Left=>(0.0,1.0,1.0,0.0,left,top,height,width),ScreenEdge::Right=>(0.0,1.0,-1.0,0.0,left+width,top,height,width)};
        unsafe{
            let mut old=Matrix3x2::default();d.GetTransform(&mut old);let transform=Matrix3x2{M11:a*old.M11+b*old.M21,M12:a*old.M12+b*old.M22,M21:c*old.M11+e*old.M21,M22:c*old.M12+e*old.M22,M31:tx*old.M11+ty*old.M21+old.M31,M32:tx*old.M12+ty*old.M22+old.M32};
            let rr=D2D1_ROUNDED_RECT{rect:D2D_RECT_F{left:0.0,top:0.0,right:w,bottom:h},radiusX:radius,radiusY:radius};
            let Ok(outline)=f.CreateRoundedRectangleGeometry(&rr)else{return;};
            d.SetTransform(&transform);let layer=D2D1_LAYER_PARAMETERS1{contentBounds:rr.rect,geometricMask:std::mem::ManuallyDrop::new(Some(outline.clone().into())),maskAntialiasMode:D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,maskTransform:Matrix3x2::identity(),opacity:wave.opacity.clamp(0.0,1.0),opacityBrush:std::mem::ManuallyDrop::new(None),layerOptions:D2D1_LAYER_OPTIONS1_NONE};
            d.PushLayer(&layer,None);let _=std::mem::ManuallyDrop::into_inner(layer.geometricMask);
            let energy=wave.energy.clamp(0.0,1.0);let t=if wave.phase.is_finite(){wave.phase}else{0.0};
            p.bloom.SetStartPoint(D2D_POINT_2F{x:0.0,y:0.0});p.bloom.SetEndPoint(D2D_POINT_2F{x:0.0,y:h});p.bloom.SetOpacity((0.20+0.78*energy).clamp(0.14,1.0));d.FillRectangle(&rr.rect,&p.bloom);
            let amp=(h*0.42).clamp(11.0,20.0);
            for front in [false,true]{let phase=t*if front{2.85}else{1.9};let offset=if front{0.0}else{1.4};let max_amp=amp*if front{1.0}else{0.88};
                let Ok(geo)=f.CreatePathGeometry()else{continue;};let Ok(sink)=geo.Open()else{continue;};
                let Ok(crest_geo)=f.CreatePathGeometry()else{continue;};let Ok(crest_sink)=crest_geo.Open()else{continue;};
                sink.BeginFigure(D2D_POINT_2F{x:0.0,y:h+1.0},D2D1_FIGURE_BEGIN_FILLED);
                for i in 0..=20{let u=i as f32/20.0;let pt=D2D_POINT_2F{x:u*w,y:ribbon_height(h,&wave.levels,u,phase,offset,max_amp)};sink.AddLine(pt);if i==0{crest_sink.BeginFigure(pt,D2D1_FIGURE_BEGIN_HOLLOW);}else{crest_sink.AddLine(pt);}}
                sink.AddLine(D2D_POINT_2F{x:w,y:h+1.0});sink.EndFigure(D2D1_FIGURE_END_CLOSED);if sink.Close().is_err(){continue;}crest_sink.EndFigure(D2D1_FIGURE_END_OPEN);if crest_sink.Close().is_err(){continue;}
                let brush=if front{&p.front}else{&p.back};brush.SetStartPoint(D2D_POINT_2F{x:0.0,y:h-max_amp});brush.SetEndPoint(D2D_POINT_2F{x:0.0,y:h+1.0});d.FillGeometry(&geo,brush,None);
                if front{p.crest.SetStartPoint(D2D_POINT_2F{x:0.0,y:h});p.crest.SetEndPoint(D2D_POINT_2F{x:w,y:h});d.DrawGeometry(&crest_geo,&p.crest,1.35,None);}
            }
            for i in 0..3 {let u=(i as f32+0.5)/3.0;let drift=(t*(1.7+i as f32*0.45)+i as f32*1.9).sin()*0.045;let band=sample_band(&wave.levels,u);
                let x=w*(u+drift).clamp(0.12,0.88);let rx=(w*0.15*(0.75+0.45*band)).max(18.0);let ry=(h*0.36).clamp(10.0,18.0)*(0.45+0.75*band);
                let center=D2D_POINT_2F{x,y:h+1.0};p.halo.SetCenter(center);p.halo.SetRadiusX(rx);p.halo.SetRadiusY(ry);p.halo.SetOpacity((0.18+band*0.85).clamp(0.0,1.0));d.FillEllipse(&D2D1_ELLIPSE{point:center,radiusX:rx,radiusY:ry},&p.halo);
            }
            p.mask.SetStartPoint(D2D_POINT_2F{x:0.0,y:0.0});p.mask.SetEndPoint(D2D_POINT_2F{x:0.0,y:h});p.rim.SetStartPoint(D2D_POINT_2F{x:0.0,y:h});p.rim.SetEndPoint(D2D_POINT_2F{x:w,y:h});p.rim.SetOpacity((0.40+0.60*energy).clamp(0.28,1.0));
            let mask=D2D1_LAYER_PARAMETERS1{contentBounds:rr.rect,geometricMask:std::mem::ManuallyDrop::new(None),maskAntialiasMode:D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,maskTransform:Matrix3x2::identity(),opacity:1.0,opacityBrush:std::mem::ManuallyDrop::new(Some(p.mask.clone().into())),layerOptions:D2D1_LAYER_OPTIONS1_NONE};
            d.PushLayer(&mask,None);let _=std::mem::ManuallyDrop::into_inner(mask.opacityBrush);d.DrawGeometry(&outline,&p.rim,2.4,None);d.PopLayer();d.PopLayer();d.SetTransform(&old);
        }
    }
}
#[cfg(test)]mod tests{use super::*;
    #[test]fn ribbons_keep_the_upper_text_region_clear_and_react_to_the_audio(){for t in [0.0,0.5,1.0,2.0]{for i in 0..=20{let u=i as f32/20.0;let y=ribbon_height(32.0,&[1.0;6],u,t,0.0,13.44);assert!(y>=17.8&&y<=32.0);}}assert!(sample_band(&[f32::NAN;6],0.5).is_finite());assert_eq!(sample_band(&[0.0,0.2,0.4,0.6,0.8,1.0],0.5),0.5);}
}
