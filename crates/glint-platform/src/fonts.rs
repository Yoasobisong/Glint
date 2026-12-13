//! The five clock families are private DirectWrite resources, not installed in Windows.
use windows::Win32::Graphics::DirectWrite::{IDWriteFactory,IDWriteFactory3,IDWriteFontCollection,IDWriteTextFormat,DWRITE_FONT_SIMULATIONS_NONE,
    DWRITE_FONT_WEIGHT_NORMAL,DWRITE_FONT_WEIGHT_SEMI_BOLD,DWRITE_FONT_STYLE_NORMAL,DWRITE_FONT_STYLE_ITALIC,DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_TEXT_ALIGNMENT_CENTER,DWRITE_PARAGRAPH_ALIGNMENT_CENTER,DWRITE_WORD_WRAPPING_NO_WRAP};
use windows::core::{Interface,PCWSTR};
use std::cell::RefCell;
mod clock;
pub use clock::{measured_clock_face,clock_reserved_width};
thread_local! {static CLOCK_FONTS:RefCell<Option<IDWriteFontCollection>>=const {RefCell::new(None)};}
thread_local! {static CLOCK_FORMATS:RefCell<std::collections::BTreeMap<String,IDWriteTextFormat>>=const {RefCell::new(std::collections::BTreeMap::new())};}
pub fn clock_format(factory:&IDWriteFactory,font:&str,size:f32,bold:bool,italic:bool,preferred:&str)->windows::core::Result<IDWriteTextFormat> {
    let key=format!("{font}:{preferred}:{}:{bold}:{italic}",size.to_bits());
    if let Some(format)=CLOCK_FORMATS.with(|cache|cache.borrow().get(&key).cloned()){return Ok(format);}
    let family=if font.is_empty(){ui_family(factory,preferred,"Segoe UI Variable Text")}else{font.into()};
    let collection=if font.is_empty(){None}else{clock_collection(factory).ok()};
    let name:Vec<u16>=family.encode_utf16().chain(Some(0)).collect();let locale:Vec<u16>="zh-CN\0".encode_utf16().collect();
    let format=unsafe{factory.CreateTextFormat(PCWSTR(name.as_ptr()),collection.as_ref(),
        if bold{DWRITE_FONT_WEIGHT_SEMI_BOLD}else{DWRITE_FONT_WEIGHT_NORMAL},if italic{DWRITE_FONT_STYLE_ITALIC}else{DWRITE_FONT_STYLE_NORMAL},
        DWRITE_FONT_STRETCH_NORMAL,size,PCWSTR(locale.as_ptr()))}?;
    unsafe{let _=format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);let _=format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);let _=format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);}
    CLOCK_FORMATS.with(|cache|{cache.borrow_mut().insert(key,format.clone());});Ok(format)
}
pub fn ui_family(factory:&IDWriteFactory,preferred:&str,default:&str)->String {
    if preferred.is_empty(){return default.into();}
    let wide:Vec<u16>=preferred.encode_utf16().chain(Some(0)).collect();
    let mut collection=None;let mut index=0;let mut exists=false.into();
    let found=unsafe{factory.GetSystemFontCollection(&mut collection,false)}.is_ok()
        && collection.is_some_and(|c|unsafe{c.FindFamilyName(PCWSTR(wide.as_ptr()),&mut index,&mut exists)}.is_ok()&&exists.as_bool());
    if found {preferred.into()}else{default.into()}
}
pub fn clock_collection(factory:&IDWriteFactory)->windows::core::Result<IDWriteFontCollection> {
    if let Some(collection)=CLOCK_FONTS.with(|c|c.borrow().clone()){return Ok(collection);}
    let f3:IDWriteFactory3=factory.cast()?;
    let builder=unsafe{f3.CreateFontSetBuilder()}?;
    let folder=std::env::temp_dir().join("Glint").join("clock-fonts-v1");
    let _=std::fs::create_dir_all(&folder);
    for (name,bytes) in [
        ("Orbitron-SemiBold.ttf",include_bytes!("../assets/fonts/Orbitron-SemiBold.ttf").as_slice()),
        ("InstrumentSerif-Italic.ttf",include_bytes!("../assets/fonts/InstrumentSerif-Italic.ttf").as_slice()),
        ("Unbounded-SemiBold.ttf",include_bytes!("../assets/fonts/Unbounded-SemiBold.ttf").as_slice()),
        ("BebasNeue-Regular.ttf",include_bytes!("../assets/fonts/BebasNeue-Regular.ttf").as_slice()),
        ("Fredoka-SemiBold.ttf",include_bytes!("../assets/fonts/Fredoka-SemiBold.ttf").as_slice()),
    ] {
        let path=folder.join(name);
        if std::fs::metadata(&path).map_or(true,|m|m.len()!=bytes.len() as u64) {let _=std::fs::write(&path,bytes);}
        let wide:Vec<u16>=path.as_os_str().to_string_lossy().encode_utf16().chain(Some(0)).collect();
        let face=unsafe{f3.CreateFontFaceReference2(PCWSTR(wide.as_ptr()),None,0,DWRITE_FONT_SIMULATIONS_NONE)}?;
        unsafe{builder.AddFontFaceReference2(&face)}?;
    }
    let set=unsafe{builder.CreateFontSet()}?;
    let collection:IDWriteFontCollection=unsafe{f3.CreateFontCollectionFromFontSet(&set)}?.cast()?;
    CLOCK_FONTS.with(|cache|*cache.borrow_mut()=Some(collection.clone()));Ok(collection)
}
