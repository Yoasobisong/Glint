//! Shared clock glyph layout for the island and the settings cards.
use crate::{ClockStyle,Color4};
#[derive(Debug,Clone)]
pub enum ClockMark {
    Text {text:String,font:&'static str,size:f32,bold:bool,italic:bool,x:f32,y:f32,w:f32,h:f32,opacity:f32},
    Dot {x:f32,y:f32,r:f32,square:bool,opacity:f32},
    Line {x1:f32,y1:f32,x2:f32,y2:f32,width:f32,opacity:f32},
}
#[derive(Debug,Clone)]
pub struct ClockFace {pub width:f32,pub height:f32,pub glow:bool,pub marks:Vec<ClockMark>}
pub fn clock_width(style:ClockStyle,seconds:bool,h24:bool)->f32 {
    let chars:f32=if seconds{8.0}else{5.0};
    let width=match style {
        ClockStyle::Digits=>if seconds{35.0}else{18.0},ClockStyle::Stacked=>(chars*7.5).max(70.0),
        ClockStyle::Dots|ClockStyle::Pixel=>chars*8.5-2.0,ClockStyle::Segment=>chars*8.4-2.0,
        ClockStyle::Neon=>chars*9.0,ClockStyle::Serif=>chars*8.5,ClockStyle::Wide=>chars*10.6,
        ClockStyle::Condensed=>chars*6.6,ClockStyle::Rounded=>chars*7.7,ClockStyle::Minimal=>chars*7.5,
    };
    width+if !h24 && !matches!(style,ClockStyle::Dots|ClockStyle::Pixel|ClockStyle::Segment|ClockStyle::Digits){19.0}else{0.0}
}
pub fn clock_face(style:ClockStyle,h24:bool,seconds:bool,time:&str,date:&str)->ClockFace {
    let nums:Vec<u32>=time.split(':').filter_map(|s|s.parse::<u32>().ok()).collect();
    let hour=nums.first().copied().unwrap_or(14).min(23);let minute=nums.get(1).copied().unwrap_or(32).min(59);let sec=nums.get(2).copied().unwrap_or(8).min(59);
    let shown=if h24{hour}else{match hour%12{0=>12,h=>h}};
    let text=format!("{shown:02}:{minute:02}{}",if seconds{format!(":{sec:02}")}else{String::new()});
    let mut face=ClockFace{width:clock_width(style,seconds,h24),height:24.0,glow:matches!(style,ClockStyle::Neon|ClockStyle::Segment),marks:Vec::new()};
    let mut text_run=|text:String,font,size,bold,italic,x,y,w,h,opacity|face.marks.push(ClockMark::Text{text,font,size,bold,italic,x,y,w,h,opacity});
    if style==ClockStyle::Digits {
        text_run(format!("{shown:02}"),"",11.0,true,false,0.0,0.5,18.0,11.5,1.0);
        text_run(format!("{minute:02}"),"",11.0,true,false,0.0,12.0,18.0,11.5,0.55);
        if seconds{text_run(format!("{sec:02}"),"",8.5,true,false,21.0,5.5,14.0,14.0,0.55);}
        return face;
    }
    if style==ClockStyle::Stacked {
        text_run(text.clone(),"",11.5,true,false,0.0,0.0,face.width,12.0,1.0);
        text_run(date.into(),"",9.0,false,false,0.0,12.0,face.width,12.0,0.62);
        if !h24 {text_run(if hour<12{"AM"}else{"PM"}.into(),"",8.0,false,false,face.width-17.0,0.0,17.0,12.0,0.62);}
        return face;
    }
    if matches!(style,ClockStyle::Dots|ClockStyle::Pixel) {
        const DIGITS:[[u8;7];10]=[[14,17,19,21,25,17,14],[4,12,4,4,4,4,14],[14,17,1,2,4,8,31],[30,1,1,14,1,1,30],
            [2,6,10,18,31,2,2],[31,16,16,30,1,1,30],[14,16,16,30,17,17,14],[31,1,2,4,8,8,8],[14,17,17,14,17,17,14],[14,17,17,15,1,1,14]];
        let step=1.55;let cell=8.5;
        for (i,ch) in text.chars().enumerate(){
            if ch==':' {for row in [2,4]{face.marks.push(ClockMark::Dot{x:i as f32*cell+2.8,y:6.5+row as f32*step,r:0.62,square:style==ClockStyle::Pixel,opacity:1.0});}continue;}
            let d=ch.to_digit(10).unwrap_or(0) as usize;
            for row in 0..7 {for col in 0..5{if DIGITS[d][row]&(1<<(4-col))!=0 {face.marks.push(ClockMark::Dot{x:i as f32*cell+col as f32*step,y:6.5+row as f32*step,r:0.62,square:style==ClockStyle::Pixel,opacity:1.0});}}}
        }
        return face;
    }
    if style==ClockStyle::Segment {
        const MASK:[u8;10]=[0x3F,0x06,0x5B,0x4F,0x66,0x6D,0x7D,0x07,0x7F,0x6F];
        for (i,ch) in text.chars().enumerate(){let x=i as f32*8.4;
            if ch==':' {for y in [8.0,15.0]{face.marks.push(ClockMark::Dot{x:x+3.1,y,r:0.75,square:false,opacity:1.0});}continue;}
            let mask=MASK[ch.to_digit(10).unwrap_or(0) as usize];
            for (n,(x1,y1,x2,y2)) in [(1.1,4.5,5.8,4.5),(6.4,5.6,6.4,10.7),(6.4,13.0,6.4,18.2),(1.1,19.2,5.8,19.2),
                (0.4,13.0,0.4,18.2),(0.4,5.6,0.4,10.7),(1.1,11.9,5.8,11.9)].into_iter().enumerate(){
                face.marks.push(ClockMark::Line{x1:x+x1,y1,x2:x+x2,y2,width:1.1,opacity:if mask&(1<<n)!=0{1.0}else{0.09}});
            }
        }
        return face;
    }
    let (font,size,cell,italic)=match style {
        ClockStyle::Neon=>("Orbitron",11.5,9.0,false),ClockStyle::Serif=>("Instrument Serif",19.0,8.5,true),
        ClockStyle::Wide=>("Unbounded",11.5,10.6,false),ClockStyle::Condensed=>("Bebas Neue",19.0,6.6,false),
        ClockStyle::Rounded=>("Fredoka",11.5,7.7,false),_=>("",12.5,7.5,false),
    };
    let bold=!matches!(style,ClockStyle::Serif|ClockStyle::Condensed);
    for (i,ch) in text.chars().enumerate(){text_run(ch.to_string(),font,size,bold,italic,i as f32*cell,0.0,cell+1.0,24.0,1.0);}
    if !h24{text_run(if hour<12{"AM"}else{"PM"}.into(),"",8.5,false,false,face.width-17.0,0.0,17.0,24.0,0.62);}
    face
}
pub fn clock_gradient(colors:&[Color4],fraction:f32)->Color4 {
    if colors.is_empty(){return Color4::from_hex(0xF5F5F7,1.0);}
    let p=fraction.clamp(0.0,1.0)*(colors.len()-1) as f32;let i=p.floor() as usize;
    let a=colors[i];let b=colors[(i+1).min(colors.len()-1)];let t=p-i as f32;
    Color4::new(a.r+(b.r-a.r)*t,a.g+(b.g-a.g)*t,a.b+(b.b-a.b)*t,a.a+(b.a-a.a)*t)
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn eleven_styles_have_distinct_glyph_layouts_with_stable_widths(){
        let faces:Vec<_>=ClockStyle::ALL.into_iter().map(|s|clock_face(s,true,false,"14:32:08","11/24 周二")).collect();
        assert_eq!(faces.len(),11);assert_ne!(faces[0].marks.len(),faces[1].marks.len());
        assert!(faces[3].marks.iter().all(|m|matches!(m,ClockMark::Dot{..})));
        assert!(faces[4].marks.iter().any(|m|matches!(m,ClockMark::Line{..})));
        for style in ClockStyle::ALL {assert_eq!(clock_face(style,false,true,"01:01:01","11/24 周二").width,clock_face(style,false,true,"12:59:59","11/24 周二").width);}
    }
}

