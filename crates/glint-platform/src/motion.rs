//! Read Windows accessibility preferences without changing them.
pub fn system_motion_enabled()->bool {
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::UI::Accessibility::{HIGHCONTRASTW,HCF_HIGHCONTRASTON};
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW,SPI_GETCLIENTAREAANIMATION,SPI_GETHIGHCONTRAST};
    let mut animation=BOOL(1);let mut contrast=HIGHCONTRASTW{cbSize:std::mem::size_of::<HIGHCONTRASTW>() as u32,..Default::default()};
    unsafe{let _=SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION,0,Some(&mut animation as *mut _ as *mut _),Default::default());
        let _=SystemParametersInfoW(SPI_GETHIGHCONTRAST,contrast.cbSize,Some(&mut contrast as *mut _ as *mut _),Default::default());}
    animation.as_bool()&&contrast.dwFlags&HCF_HIGHCONTRASTON!=HCF_HIGHCONTRASTON
}
