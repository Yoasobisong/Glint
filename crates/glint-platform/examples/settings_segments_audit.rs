//! The real settings painter on an offscreen bitmap: no window or desktop control.
//! This stays independently usable while another page is being changed concurrently.
use std::path::Path;
use glint_core::{ControlSnapshot, GlintConfig};
use glint_platform::{render_settings_preview_with_options, SettingsPreviewOptions, SettingsPreviewReport};
use windows::Win32::Foundation::GENERIC_WRITE;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT};
use windows::Win32::Graphics::Direct2D::{
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES, D2D1CreateFactory, ID2D1Factory1,
};
use windows::Win32::Graphics::DirectWrite::{DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppPBGRA,
    IWICImagingFactory, WICBitmapCacheOnLoad, WICBitmapEncoderNoCache,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::core::PCWSTR;

#[allow(clippy::too_many_arguments)]
fn render(path: &Path, cfg: &GlintConfig, tab: usize, scroll: f32, dpi: u32, width: f32, height: f32) -> windows::core::Result<SettingsPreviewReport> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bitmap = wic.CreateBitmap((width * dpi as f32 / 96.0).round() as u32,
            (height * dpi as f32 / 96.0).round() as u32, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
        let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: dpi as f32, dpiY: dpi as f32, ..Default::default()
        };
        let rt = factory.CreateWicBitmapRenderTarget(&bitmap, &props)?;
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let report = render_settings_preview_with_options(&rt, &dwrite, cfg, &ControlSnapshot::default(), tab,
            scroll, width, height, &SettingsPreviewOptions { show_window_rules: true, ..Default::default() })?;
        let stream = wic.CreateStream()?;
        let path_w: Vec<u16> = path.to_string_lossy().encode_utf16().chain(Some(0)).collect();
        stream.InitializeFromFilename(PCWSTR(path_w.as_ptr()), GENERIC_WRITE.0)?;
        let encoder = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.unwrap();
        frame.Initialize(None)?;
        frame.SetSize((width * dpi as f32 / 96.0).round() as u32, (height * dpi as f32 / 96.0).round() as u32)?;
        frame.SetResolution(dpi as f64, dpi as f64)?;
        let mut format = GUID_WICPixelFormat32bppPBGRA;
        frame.SetPixelFormat(&mut format)?;
        frame.WriteSource(&bitmap, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()?;
        Ok(report)
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args_os().nth(1).map(std::path::PathBuf::from).ok_or("An output directory is required")?;
    std::fs::create_dir_all(&out)?;
    let mut reports = Vec::new();
    for (tag, locale, theme, dpi, width) in [
        ("dark_120", "zh-CN", 2, 115, 960.0),
        ("light_120", "zh-CN", 1, 115, 960.0),
        ("english_120", "en-US", 2, 115, 960.0),
        ("english_narrow", "en-US", 1, 144, 720.0),
    ] {
        let mut cfg = GlintConfig::default(); cfg.language = locale.into(); cfg.ui_theme_mode = theme;
        cfg.ui_font = "Microsoft YaHei UI".into(); cfg.on_maximized = 2;
        for (page, tab, scroll) in [("general", 0, 0.0), ("monitor", 6, 560.0), ("expanded", 2, 0.0)] {
            let name = format!("settings_segments_{page}_{tag}");
            let report = render(&out.join(format!("{name}.png")), &cfg, tab, scroll, dpi, width, 780.0)?;
            reports.push(serde_json::json!({"case":name,"dpi":dpi,"controls":report.interactive_controls,"maxScroll":report.max_scroll}));
            if report.max_scroll > 0.0 {
                render(&out.join(format!("{name}_end.png")), &cfg, tab, report.max_scroll, dpi, width, 780.0)?;
            }
        }
    }
    std::fs::write(out.join("settings-audit.json"), serde_json::to_vec_pretty(&reports)?)?;
    println!("Offscreen settings audit complete: {}", out.display());
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?; }
    let result = run();
    unsafe { CoUninitialize(); }
    result
}
