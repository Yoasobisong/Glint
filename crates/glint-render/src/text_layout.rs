//! Per-layout wrapping; never mutate the shared one-line formats used by other pages.
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_RANGE, DWRITE_TRIMMING, DWRITE_WORD_WRAPPING_WRAP, IDWriteFactory,
    IDWriteInlineObject, IDWriteTextFormat, IDWriteTextLayout,
};

/// Exact one-line compact figure metrics, cached by the same UI family/locale/size as rendering.
/// Unlike a character-count estimate this keeps the device strip stable at "100%" width.
#[derive(Debug,Clone,Copy)]
pub struct CompactFigureMetrics { pub width:f32, pub baseline:f32 }
pub fn compact_figure_metrics(preferred:&str,locale:&str,size:f32)->CompactFigureMetrics {
    compact_text_metrics(preferred,locale,size,"100%")
}
pub fn compact_text_metrics(preferred:&str,locale:&str,size:f32,text:&str)->CompactFigureMetrics {
    use std::{cell::RefCell,collections::BTreeMap};
    use windows::Win32::Graphics::DirectWrite::{DWRITE_FACTORY_TYPE_SHARED,DWriteCreateFactory,DWRITE_FONT_STYLE_NORMAL,DWRITE_FONT_STRETCH_NORMAL,DWRITE_WORD_WRAPPING_NO_WRAP,DWRITE_LINE_METRICS};
    use windows::core::PCWSTR;
    thread_local! {static METRICS:RefCell<BTreeMap<(String,String,u32,String),CompactFigureMetrics>>=const{RefCell::new(BTreeMap::new())};}
    let key=(preferred.into(),locale.into(),size.to_bits(),text.into());
    METRICS.with(|cache| {
        if let Some(value)=cache.borrow().get(&key){return *value;}
        let measured=(||unsafe {
            let factory:IDWriteFactory=DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let family=glint_platform::fonts::ui_family(&factory,preferred,"Segoe UI Variable Text");
            let family:Vec<u16>=family.encode_utf16().chain(Some(0)).collect();
            let locale:Vec<u16>=locale.encode_utf16().chain(Some(0)).collect();
            let format=factory.CreateTextFormat(PCWSTR(family.as_ptr()),None,DWRITE_FONT_WEIGHT_NORMAL,DWRITE_FONT_STYLE_NORMAL,DWRITE_FONT_STRETCH_NORMAL,size,PCWSTR(locale.as_ptr())).ok()?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP).ok()?;
            let wide:Vec<_>=text.encode_utf16().collect();let layout=factory.CreateTextLayout(&wide,&format,1000.0,100.0).ok()?;
            let mut metrics=Default::default();layout.GetMetrics(&mut metrics).ok()?;
            let mut lines=[DWRITE_LINE_METRICS::default()];let mut count=0;
            layout.GetLineMetrics(Some(&mut lines),&mut count).ok()?;
            Some(CompactFigureMetrics{width:metrics.widthIncludingTrailingWhitespace,baseline:lines[0].baseline})
        })().unwrap_or(CompactFigureMetrics{width:size*2.45,baseline:size});
        let mut cache=cache.borrow_mut();if cache.len()>=128{cache.clear();}cache.insert(key,measured);measured
    })
}

/// Keep shaped one-line text while its format, dimensions and sizing stay the same.
/// Holding the format alongside the key prevents COM pointer reuse after a renderer closes.
pub(crate) fn single_layout(factory:&IDWriteFactory,format:&IDWriteTextFormat,text:&str,width:f32,height:f32,sizing:Option<(f32,bool)>,baseline:bool)->windows::core::Result<IDWriteTextLayout> {
    use std::cell::RefCell;
    use windows::core::Interface;
    type Key=(usize,String,u32,u32,u32,bool,bool);
    thread_local!{static LINES:RefCell<Vec<(Key,IDWriteTextFormat,IDWriteTextLayout)>>=const{RefCell::new(Vec::new())};}
    let sizing=sizing.map(|(size,bold)|(if size.is_finite(){size.clamp(6.0,96.0)}else{12.0},bold));
    let key=(format.as_raw() as usize,text.into(),width.to_bits(),height.to_bits(),sizing.map_or(0,|s|s.0.to_bits()),sizing.is_some_and(|s|s.1),baseline);
    if let Some(layout)=LINES.with(|c|c.borrow().iter().find(|e|e.0==key).map(|e|e.2.clone())){return Ok(layout);}
    let wide:Vec<u16>=text.encode_utf16().collect();
    let layout=unsafe{factory.CreateTextLayout(&wide,format,width.max(1.0),height.max(1.0))}?;
    unsafe {
        if let Some((size,bold))=sizing{let range=DWRITE_TEXT_RANGE{startPosition:0,length:wide.len() as u32};layout.SetFontSize(size,range)?;layout.SetFontWeight(if bold{DWRITE_FONT_WEIGHT_SEMI_BOLD}else{DWRITE_FONT_WEIGHT_NORMAL},range)?;}
        if baseline{layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;layout.SetTextAlignment(windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_LEADING)?;layout.SetTrimming(&DWRITE_TRIMMING::default(),None::<&IDWriteInlineObject>)?;}
    }
    LINES.with(|c|{let mut c=c.borrow_mut();if c.len()>=256{c.clear();}c.push((key,format.clone(),layout.clone()));});
    Ok(layout)
}

pub(crate) fn wrapped_layout(
    factory: &IDWriteFactory,
    format: &IDWriteTextFormat,
    text: &str,
    width: f32,
    height: f32,
    sizing: Option<(f32, bool)>,
) -> windows::core::Result<IDWriteTextLayout> {
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        let layout = factory.CreateTextLayout(&wide, format, width.max(1.0), height.max(1.0))?;
        if let Some((dip, semibold)) = sizing {
            let range = DWRITE_TEXT_RANGE {
                startPosition: 0,
                length: wide.len() as u32,
            };
            layout.SetFontSize(
                if dip.is_finite() {
                    dip.clamp(6.0, 96.0)
                } else {
                    12.0
                },
                range,
            )?;
            layout.SetFontWeight(
                if semibold {
                    DWRITE_FONT_WEIGHT_SEMI_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                },
                range,
            )?;
        }
        layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
        layout.SetTrimming(&DWRITE_TRIMMING::default(), None::<&IDWriteInlineObject>)?;
        layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
        Ok(layout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
        DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
        DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory,
    };
    use windows::core::w;

    fn format() -> (IDWriteFactory, IDWriteTextFormat) {
        unsafe {
            let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap();
            let format = factory
                .CreateTextFormat(
                    w!("Microsoft YaHei UI"),
                    None,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    10.5,
                    w!("zh-CN"),
                )
                .unwrap();
            format
                .SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)
                .unwrap();
            let ellipsis = factory.CreateEllipsisTrimmingSign(&format).unwrap();
            format
                .SetTrimming(
                    &DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        ..Default::default()
                    },
                    &ellipsis,
                )
                .unwrap();
            (factory, format)
        }
    }
    #[test]
    fn repeated_single_lines_reuse_the_layout_but_keep_fonts_sizes_and_baselines_separate(){
        use windows::core::Interface;
        let (factory,fmt)=format();
        let a=single_layout(&factory,&fmt,"36%",40.0,24.0,Some((11.5,false)),true).unwrap();
        let b=single_layout(&factory,&fmt,"36%",40.0,24.0,Some((11.5,false)),true).unwrap();assert_eq!(a.as_raw(),b.as_raw());
        let changed=single_layout(&factory,&fmt,"36%",40.0,24.0,Some((8.5,false)),true).unwrap();assert_ne!(a.as_raw(),changed.as_raw());
        let normal=single_layout(&factory,&fmt,"36%",40.0,24.0,Some((11.5,false)),false).unwrap();assert_ne!(a.as_raw(),normal.as_raw());
        let (_,other)=format();let other=single_layout(&factory,&other,"36%",40.0,24.0,Some((11.5,false)),true).unwrap();assert_ne!(a.as_raw(),other.as_raw());
        unsafe{assert_eq!(fmt.GetWordWrapping(),DWRITE_WORD_WRAPPING_NO_WRAP);assert_eq!(a.GetTextAlignment(),windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_LEADING);}
    }
    #[test]
    fn narrow_chinese_and_english_notes_wrap_without_ellipsis() {
        let (factory, format) = format();
        for text in ["4.22 GHz · 16 个逻辑处理器", "Waiting for the next reading"] {
            let layout =
                wrapped_layout(&factory, &format, text, 118.0, 100.0, Some((10.5, false))).unwrap();
            unsafe {
                let mut metrics = DWRITE_TEXT_METRICS::default();
                layout.GetMetrics(&mut metrics).unwrap();
                assert!(metrics.lineCount >= 2, "{text} was forced onto one line");
                assert!(metrics.width <= 118.1 && metrics.height > 14.0);
                let mut trimming = DWRITE_TRIMMING::default();
                let mut sign = None;
                layout.GetTrimming(&mut trimming, &mut sign).unwrap();
                assert_eq!(trimming.granularity.0, 0);
                assert!(sign.is_none());
            }
        }
    }
    #[test]
    fn wrapping_does_not_change_the_other_pages_shared_format() {
        let (factory, format) = format();
        let _ =
            wrapped_layout(&factory, &format, "正在等待下一次读数", 118.0, 100.0, None).unwrap();
        unsafe {
            assert_eq!(format.GetWordWrapping(), DWRITE_WORD_WRAPPING_NO_WRAP);
            let mut trimming = DWRITE_TRIMMING::default();
            let mut sign = None;
            format.GetTrimming(&mut trimming, &mut sign).unwrap();
            assert_eq!(trimming.granularity, DWRITE_TRIMMING_GRANULARITY_CHARACTER);
            assert!(sign.is_some());
        }
    }
    #[test]
    fn wrapped_size_and_alignment_follow_the_requested_font() {
        let (factory, format) = format();
        unsafe {
            format
                .SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)
                .unwrap();
        }
        let layout = wrapped_layout(
            &factory,
            &format,
            "Battery 100% · Charging",
            80.0,
            100.0,
            Some((12.0, true)),
        )
        .unwrap();
        unsafe {
            assert_eq!(layout.GetTextAlignment(), DWRITE_TEXT_ALIGNMENT_TRAILING);
            let mut size = 0.0;
            layout.GetFontSize(0, &mut size, None).unwrap();
            assert_eq!(size, 12.0);
        }
    }
}
