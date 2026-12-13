//! ClockFace.Run spacing/cells from BrimDeck; measured in the actual bundled face.
use glint_core::{ClockStyle,clock_face::{ClockFace,ClockMark}};
use windows::Win32::Graphics::DirectWrite::{IDWriteFactory,DWriteCreateFactory,DWRITE_FACTORY_TYPE_SHARED};
use std::{cell::RefCell,collections::BTreeMap};
#[derive(Clone,Copy)]
struct Run {font:&'static str,size:f32,bold:bool,italic:bool,spacing:f32,opacity:f32,cells:bool}
#[derive(Clone,Copy)]
struct Metric {width:f32,center_offset:f32}
thread_local! {
    static FACTORY:RefCell<Option<IDWriteFactory>>=const{RefCell::new(None)};
    static METRICS:RefCell<BTreeMap<String,Metric>>=const{RefCell::new(BTreeMap::new())};
    static WIDTHS:RefCell<BTreeMap<String,f32>>=const{RefCell::new(BTreeMap::new())};
}
fn factory()->windows::core::Result<IDWriteFactory> {
    FACTORY.with(|c|{if let Some(f)=c.borrow().as_ref(){return Ok(f.clone());}
        let f:IDWriteFactory=unsafe{DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)}?;*c.borrow_mut()=Some(f.clone());Ok(f)})
}
fn measure(run:Run,text:&str,preferred:&str)->Metric {
    let key=format!("{}:{}:{}:{}:{}:{text}",run.font,run.size.to_bits(),run.bold,run.italic,preferred);
    METRICS.with(|cache| {
        if let Some(m)=cache.borrow().get(&key){return *m;}
        let m=(||unsafe {
            let f=factory().ok()?;let fmt=super::clock_format(&f,run.font,run.size,run.bold,run.italic,preferred).ok()?;
            let wide:Vec<_>=text.encode_utf16().collect();let layout=f.CreateTextLayout(&wide,&fmt,1000.0,24.0).ok()?;
            let mut metrics=Default::default();layout.GetMetrics(&mut metrics).ok()?;
            let ink=layout.GetOverhangMetrics().ok()?;
            Some(Metric{width:metrics.widthIncludingTrailingWhitespace,center_offset:12.0-(-ink.top+24.0+ink.bottom)*0.5})
        })().unwrap_or(Metric{width:text.chars().count() as f32*run.size*0.55,center_offset:0.0});
        let mut cache=cache.borrow_mut();if cache.len()>=256{cache.clear();}cache.insert(key,m);m
    })
}
fn plain(size:f32,bold:bool)->Run {Run{font:"",size,bold,italic:false,spacing:0.0,opacity:1.0,cells:true}}
fn main_run(style:ClockStyle)->Run {
    let (font,size,bold,italic,spacing)=match style {
        ClockStyle::Neon=>("Orbitron",11.5,true,false,0.06),ClockStyle::Serif=>("Instrument Serif",19.0,false,true,0.01),
        ClockStyle::Wide=>("Unbounded",11.5,true,false,0.01),ClockStyle::Condensed=>("Bebas Neue",19.0,false,false,0.05),
        ClockStyle::Rounded=>("Fredoka",11.5,true,false,0.02),_=>("",12.5,true,false,0.0),
    };Run{font,size,bold,italic,spacing,opacity:1.0,cells:true}
}
fn run_width(run:Run,text:&str,preferred:&str)->f32 {
    if !run.cells&&run.spacing==0.0{return measure(run,text,preferred).width;}
    let digit=(0..10).map(|n|measure(run,&n.to_string(),preferred).width).fold(0.0,f32::max);
    text.chars().map(|ch|if run.cells&&ch.is_ascii_digit(){digit}else{measure(run,&ch.to_string(),preferred).width}).sum::<f32>()
        +text.chars().count().saturating_sub(1) as f32*run.spacing*run.size
}
fn draw_run(face:&mut ClockFace,run:Run,text:&str,mut x:f32,middle:f32,preferred:&str)->f32 {
    let y=middle-12.0+measure(run,"0",preferred).center_offset;
    let mut mark=|text:String,x:f32,w:f32|face.marks.push(ClockMark::Text{text,font:run.font,size:run.size,bold:run.bold,italic:run.italic,x,y,w,h:24.0,opacity:run.opacity});
    if !run.cells&&run.spacing==0.0 {let w=measure(run,text,preferred).width;mark(text.into(),x,w);return x+w;}
    let digit=(0..10).map(|n|measure(run,&n.to_string(),preferred).width).fold(0.0,f32::max);
    for (i,ch) in text.chars().enumerate(){let actual=measure(run,&ch.to_string(),preferred).width;
        let w=if run.cells&&ch.is_ascii_digit(){digit}else{actual};mark(ch.to_string(),x+(w-actual)*0.5,actual);
        x+=w;if i+1<text.chars().count(){x+=run.spacing*run.size;}}
    x
}
fn layout(style:ClockStyle,h24:bool,seconds:bool,time:&str,date:&str,preferred:&str)->ClockFace {
    let mut face=glint_core::clock_face::clock_face(style,h24,seconds,time,date);
    if matches!(style,ClockStyle::Dots|ClockStyle::Pixel|ClockStyle::Segment){return face;}
    face.marks.clear();let nums:Vec<u32>=time.split(':').filter_map(|s|s.parse().ok()).collect();let hour=nums.first().copied().unwrap_or(14).min(23);
    let hh=if h24{format!("{hour:02}")}else{match hour%12{0=>12,h=>h}.to_string()};
    let minute=format!("{:02}",nums.get(1).copied().unwrap_or(32).min(59));let sec=format!("{:02}",nums.get(2).copied().unwrap_or(8).min(59));
    let text=format!("{hh}:{minute}{}",if seconds{format!(":{sec}")}else{String::new()});let period=if hour<12{"AM"}else{"PM"};
    if style==ClockStyle::Digits {
        let run=Run{spacing:-0.02,..plain(11.0,true)};let hours=format!("{:0>2}",hh);let width=run_width(run,&hours,preferred).max(run_width(run,&minute,preferred));
        draw_run(&mut face,run,&hours,(width-run_width(run,&hours,preferred))*0.5,6.25,preferred);
        draw_run(&mut face,Run{opacity:0.55,..run},&minute,(width-run_width(run,&minute,preferred))*0.5,17.75,preferred);
        face.width=if seconds{draw_run(&mut face,Run{opacity:0.55,..plain(8.5,true)},&sec,width+2.5,12.0,preferred)}else{width};return face;
    }
    if style==ClockStyle::Stacked {
        let main=plain(11.5,true);let label=Run{opacity:0.62,cells:false,..plain(9.5,false)};let date_run=Run{opacity:0.62,cells:false,..plain(9.0,false)};
        let first=run_width(main,&text,preferred)+if h24{0.0}else{3.0+run_width(label,period,preferred)};
        let second=run_width(date_run,date,preferred);face.width=first.max(second);
        let start=(face.width-first)*0.5;let end=draw_run(&mut face,main,&text,start,6.5,preferred);
        if !h24{draw_run(&mut face,label,period,end+3.0,6.5,preferred);}
        let x=(face.width-second)*0.5;draw_run(&mut face,date_run,date,x,18.5,preferred);return face;
    }
    let main=main_run(style);let mut label=Run{cells:false,opacity:0.7,..plain(10.0,false)};
    match style{ClockStyle::Neon=>label=Run{font:"Orbitron",size:8.0,bold:true,spacing:0.04,..label},
        ClockStyle::Rounded=>label=Run{font:"Fredoka",size:8.5,bold:true,spacing:0.03,opacity:0.8,..label},ClockStyle::Minimal=>label.opacity=0.62,_=>{}}
    let end=draw_run(&mut face,main,&text,0.0,12.0,preferred);
    face.width=if h24{end}else{draw_run(&mut face,label,period,end+3.0,12.0,preferred)};face
}
pub fn clock_reserved_width(style:ClockStyle,h24:bool,seconds:bool,preferred:&str)->f32 {
    let key=format!("{style:?}:{h24}:{seconds}:{preferred}");
    WIDTHS.with(|cache|{if let Some(w)=cache.borrow().get(&key){return *w;}
        let w=["12/28 周日","12/28 周一","12/28 周二","12/28 周三","12/28 周四","12/28 周五","12/28 周六","Wed 12/28","Mon 12/28"]
            .iter().flat_map(|date|["10:00:00","22:00:00"].map(|time|layout(style,h24,seconds,time,date,preferred).width)).fold(0.0,f32::max);
        let mut cache=cache.borrow_mut();if cache.len()>=64{cache.clear();}cache.insert(key,w);w})
}
pub fn measured_clock_face(style:ClockStyle,h24:bool,seconds:bool,time:&str,date:&str,preferred:&str)->ClockFace {
    let mut face=layout(style,h24,seconds,time,date,preferred);let reserved=clock_reserved_width(style,h24,seconds,preferred);
    let shift=(reserved-face.width)*0.5;
    for mark in &mut face.marks{match mark{ClockMark::Text{x,..}|ClockMark::Dot{x,..}=>*x+=shift,ClockMark::Line{x1,x2,..}=>{*x1+=shift;*x2+=shift;}}}
    face.width=reserved;face
}
#[cfg(test)]mod tests {
    use super::*;
    #[test]fn measured_cells_follow_bundled_faces_and_colons_do_not_get_digit_width(){
        let f=measured_clock_face(ClockStyle::Neon,true,true,"11:45:08","11/25 周三","");
        assert!(f.width<72.0,"Old 9-DIP fixed cells remain: {}",f.width);
        let widths:Vec<_>=f.marks.iter().filter_map(|m|if let ClockMark::Text{text,w,..}=m{Some((text.as_str(),*w))}else{None}).collect();
        assert!(widths.iter().filter(|m|m.0==":").all(|m|m.1<widths.iter().find(|m|m.0=="8").unwrap().1));
        for style in ClockStyle::ALL {let a=measured_clock_face(style,false,true,"01:01:01","11/25 周三","");let b=measured_clock_face(style,false,true,"12:59:59","12/28 周日","");assert_eq!(a.width,b.width);}
    }
    #[test]fn serif_and_condensed_use_the_original_regular_weight(){for style in [ClockStyle::Serif,ClockStyle::Condensed]{let f=measured_clock_face(style,true,false,"12:45:08","11/25 周三","");assert!(f.marks.iter().all(|m|matches!(m,ClockMark::Text{size:19.0,bold:false,..})));}}
}
