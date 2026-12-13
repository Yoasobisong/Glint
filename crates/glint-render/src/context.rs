use glint_core::Color4;
use glint_platform::GpuBackdropCapture;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_POINT_2F, D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F,
    D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_NONE,
    D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1, D2D1_BUFFER_PRECISION_8BPC_UNORM,
    D2D1_COLOR_INTERPOLATION_MODE_STRAIGHT, D2D1_COLOR_SPACE_SRGB,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_EXTEND_MODE_CLAMP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_LAYER_PARAMETERS1,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
    D2D1CreateFactory, ID2D1Bitmap1, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1, ID2D1Geometry,
    ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
    ID3D11RenderTargetView, ID3D11Texture2D,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP, DWRITE_TEXT_RANGE, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1,
};
use windows::core::Interface;

use crate::charts::{draw_bipolar_chart, draw_chart_path, draw_core_columns, draw_progress_ring, draw_sparkline};
use crate::droplet::draw_liquid_droplet;
use crate::glass::{GlassDrawParams, GlassPipeline};
use crate::icons::{IconKind, IconPainter};
use crate::text_layout::wrapped_layout;

#[derive(Debug, Clone, Copy)]
pub enum TextAlign { Left, Right, Center }

#[derive(Debug, Clone, Copy)]
pub enum TextStyle {
    /// Page-local CSS/DIP typography, without changing another page's presets.
    Sized { dip: f32, semibold: bool, align: TextAlign },
    ClockCenter,
    PillTitle,
    TabLabel,
    PageHeading,
    DisplayHero,
    MetricBig,
    MetricMid,
    Body,
    BodyBold,
    BodyCenter,
    BodyRight,
    Caption,
    CaptionRight,
    CaptionCenter,
    WrapCaption,
    Micro,
    MicroRight,
    MicroCenter,
}

/// Complete native Windows 11 GPU renderer:
/// D3D11 (HLSL Liquid Glass) + Direct2D/DirectWrite (Vector UI & crisp text) +
/// DirectComposition (Premultiplied Alpha SwapChain) + DXGI GPU-to-GPU Backdrop Capture.
pub struct RenderContext {
    device: ID3D11Device,
    d3d_ctx: ID3D11DeviceContext,
    swap_chain: IDXGISwapChain1,
    rtv: Option<ID3D11RenderTargetView>,

    d2d_factory: ID2D1Factory1,
    _d2d_device: ID2D1Device,
    d2d_ctx: ID2D1DeviceContext,
    d2d_target: Option<ID2D1Bitmap1>,
    dwrite: IDWriteFactory,

    dcomp_device: IDCompositionDevice,
    _dcomp_target: IDCompositionTarget,
    dcomp_visual: IDCompositionVisual,
    dcomp_dirty: bool,
    visual_opacity: f32,

    glass: GlassPipeline,
    backdrop: GpuBackdropCapture,
    brush_cache: ID2D1SolidColorBrush,
    icons: IconPainter,
    bitmaps: crate::bitmap_cache::BitmapCache,
    music_wave:crate::music_wave::MusicWavePaint,
    organic_fluid:crate::organic_fluid::OrganicFluidPaint,

    fmt_clock: IDWriteTextFormat,
    fmt_pill: IDWriteTextFormat,
    fmt_tab: IDWriteTextFormat,
    fmt_heading: IDWriteTextFormat,
    fmt_display_hero: IDWriteTextFormat,
    fmt_metric_big: IDWriteTextFormat,
    fmt_metric_mid: IDWriteTextFormat,
    fmt_body: IDWriteTextFormat,
    fmt_body_bold: IDWriteTextFormat,
    fmt_body_center: IDWriteTextFormat,
    fmt_body_right: IDWriteTextFormat,
    fmt_caption: IDWriteTextFormat,
    fmt_caption_right: IDWriteTextFormat,
    fmt_caption_center: IDWriteTextFormat,
    fmt_wrap_caption: IDWriteTextFormat,
    fmt_micro: IDWriteTextFormat,
    fmt_micro_right: IDWriteTextFormat,
    fmt_micro_center: IDWriteTextFormat,

    width_px: u32,
    height_px: u32,
    dpi: f32,
    ui_font_key: Option<(String, String)>,
}

impl RenderContext {
    pub fn set_ui_font(&mut self,preferred:&str,locale:&str)->windows::core::Result<()> {
        if self.ui_font_key.as_ref().is_some_and(|key|key.0==preferred&&key.1==locale) {return Ok(());}
        let family=glint_platform::fonts::ui_family(&self.dwrite,preferred,"Segoe UI Variable Text");
        self.fmt_clock=make_text_format_with_family(&self.dwrite,12.0,DWRITE_FONT_WEIGHT_NORMAL,DWRITE_TEXT_ALIGNMENT_CENTER,true,false,&family,locale)?;
        self.fmt_pill=make_text_format_with_family(&self.dwrite,12.5,DWRITE_FONT_WEIGHT_SEMI_BOLD,DWRITE_TEXT_ALIGNMENT_LEADING,true,false,&family,locale)?;
        self.fmt_tab=make_text_format_with_family(&self.dwrite,11.5,DWRITE_FONT_WEIGHT_SEMI_BOLD,DWRITE_TEXT_ALIGNMENT_CENTER,true,false,&family,locale)?;
        self.fmt_heading=make_text_format_with_family(&self.dwrite,15.0,DWRITE_FONT_WEIGHT_SEMI_BOLD,DWRITE_TEXT_ALIGNMENT_LEADING,false,false,&family,locale)?;
        self.fmt_display_hero=make_text_format_with_family(&self.dwrite,27.0,DWRITE_FONT_WEIGHT_BOLD,DWRITE_TEXT_ALIGNMENT_LEADING,false,false,&family,locale)?;
        self.fmt_metric_big=make_text_format_with_family(&self.dwrite,22.0,DWRITE_FONT_WEIGHT_BOLD,DWRITE_TEXT_ALIGNMENT_LEADING,false,false,&family,locale)?;
        self.fmt_metric_mid=make_text_format_with_family(&self.dwrite,17.0,DWRITE_FONT_WEIGHT_SEMI_BOLD,DWRITE_TEXT_ALIGNMENT_LEADING,false,false,&family,locale)?;
        self.fmt_body=make_text_format_with_family(&self.dwrite,12.0,DWRITE_FONT_WEIGHT_NORMAL,DWRITE_TEXT_ALIGNMENT_LEADING,true,false,&family,locale)?;
        self.fmt_body_bold=make_text_format_with_family(&self.dwrite,12.0,DWRITE_FONT_WEIGHT_SEMI_BOLD,DWRITE_TEXT_ALIGNMENT_LEADING,true,false,&family,locale)?;
        self.fmt_body_center=make_text_format_with_family(&self.dwrite,12.0,DWRITE_FONT_WEIGHT_NORMAL,DWRITE_TEXT_ALIGNMENT_CENTER,true,false,&family,locale)?;
        self.fmt_body_right=make_text_format_with_family(&self.dwrite,12.0,DWRITE_FONT_WEIGHT_NORMAL,DWRITE_TEXT_ALIGNMENT_TRAILING,true,false,&family,locale)?;
        self.fmt_caption=make_text_format_with_family(&self.dwrite,10.5,DWRITE_FONT_WEIGHT_NORMAL,DWRITE_TEXT_ALIGNMENT_LEADING,true,false,&family,locale)?;
        self.fmt_caption_right=make_text_format_with_family(&self.dwrite,10.5,DWRITE_FONT_WEIGHT_NORMAL,DWRITE_TEXT_ALIGNMENT_TRAILING,true,false,&family,locale)?;
        self.fmt_caption_center=make_text_format_with_family(&self.dwrite,10.5,DWRITE_FONT_WEIGHT_NORMAL,DWRITE_TEXT_ALIGNMENT_CENTER,true,false,&family,locale)?;
        self.fmt_wrap_caption=make_text_format_with_family(&self.dwrite,11.0,DWRITE_FONT_WEIGHT_NORMAL,DWRITE_TEXT_ALIGNMENT_LEADING,false,true,&family,locale)?;
        self.fmt_micro=make_text_format_with_family(&self.dwrite,9.0,DWRITE_FONT_WEIGHT_NORMAL,DWRITE_TEXT_ALIGNMENT_LEADING,true,false,&family,locale)?;
        self.fmt_micro_right=make_text_format_with_family(&self.dwrite,9.0,DWRITE_FONT_WEIGHT_NORMAL,DWRITE_TEXT_ALIGNMENT_TRAILING,true,false,&family,locale)?;
        self.fmt_micro_center=make_text_format_with_family(&self.dwrite,9.5,DWRITE_FONT_WEIGHT_SEMI_BOLD,DWRITE_TEXT_ALIGNMENT_CENTER,true,false,&family,locale)?;
        self.ui_font_key=Some((preferred.into(),locale.into()));
        Ok(())
    }

    pub fn new(hwnd: HWND, width_px: u32, height_px: u32, dpi: u32) -> windows::core::Result<Self> {
        unsafe {
            let feature_levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
            let mut device = None;
            let mut d3d_ctx = None;
            let adapter=glint_platform::capture::adapter_for_window(hwnd);
            D3D11CreateDevice(
                adapter.as_ref(),
                if adapter.is_some(){D3D_DRIVER_TYPE_UNKNOWN}else{D3D_DRIVER_TYPE_HARDWARE},
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut d3d_ctx),
            )?;
            let device = device.unwrap();
            let d3d_ctx = d3d_ctx.unwrap();

            let dxgi_device: IDXGIDevice = device.cast()?;
            if let Ok(low_latency)=dxgi_device.cast::<windows::Win32::Graphics::Dxgi::IDXGIDevice1>() {let _=low_latency.SetMaximumFrameLatency(1);}
            let dxgi_adapter = dxgi_device.GetAdapter()?;
            let dxgi_factory: IDXGIFactory2 = dxgi_adapter.GetParent()?;

            let w = width_px.max(64);
            let h = height_px.max(32);
            let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w,
                Height: h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: 0,
            };
            let swap_chain = dxgi_factory.CreateSwapChainForComposition(&device, &sc_desc, None)?;

            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d_device = d2d_factory.CreateDevice(&dxgi_device)?;
            let d2d_ctx = d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            d2d_ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            d2d_ctx.SetDpi(dpi as f32, dpi as f32);

            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;

            let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
            let dcomp_target = dcomp_device.CreateTargetForHwnd(hwnd, true)?;
            let dcomp_visual = dcomp_device.CreateVisual()?;
            dcomp_visual.SetContent(&swap_chain)?;
            dcomp_target.SetRoot(&dcomp_visual)?;
            dcomp_device.Commit()?;

            let glass = GlassPipeline::new(&device)?;
            let backdrop = GpuBackdropCapture::for_window(&device, w, h, hwnd);
            let brush_cache = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                },
                None,
            )?;
            let icons = IconPainter::new(&d2d_factory)?;

            let fmt_clock = make_text_format(
                &dwrite,
                12.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                true,
                false,
            )?;
            let fmt_pill = make_text_format(
                &dwrite,
                12.5,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                true,
                false,
            )?;
            let fmt_tab = make_text_format(
                &dwrite,
                11.5,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                true,
                false,
            )?;
            let fmt_heading = make_text_format(
                &dwrite,
                15.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
                false,
            )?;
            let fmt_display_hero = make_text_format(
                &dwrite,
                27.0,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
                false,
            )?;
            let fmt_metric_big = make_text_format(
                &dwrite,
                22.0,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
                false,
            )?;
            let fmt_metric_mid = make_text_format(
                &dwrite,
                17.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
                false,
            )?;
            let fmt_body = make_text_format(
                &dwrite,
                12.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                true,
                false,
            )?;
            let fmt_body_bold = make_text_format(
                &dwrite,
                12.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                true,
                false,
            )?;
            let fmt_body_center = make_text_format(
                &dwrite,
                12.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                true,
                false,
            )?;
            let fmt_body_right = make_text_format(
                &dwrite,
                12.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                true,
                false,
            )?;
            let fmt_caption = make_text_format(
                &dwrite,
                10.5,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                true,
                false,
            )?;
            let fmt_caption_right = make_text_format(
                &dwrite,
                10.5,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                true,
                false,
            )?;
            let fmt_caption_center = make_text_format(
                &dwrite,
                10.5,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                true,
                false,
            )?;
            let fmt_wrap_caption = make_text_format(
                &dwrite,
                11.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
                true,
            )?;
            let fmt_micro = make_text_format(
                &dwrite,
                9.5,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                true,
                false,
            )?;
            let fmt_micro_right = make_text_format(
                &dwrite,
                9.5,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                true,
                false,
            )?;
            let fmt_micro_center = make_text_format(
                &dwrite,
                9.5,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                true,
                false,
            )?;

            let mut me = Self {
                device,
                d3d_ctx,
                swap_chain,
                rtv: None,
                d2d_factory,
                _d2d_device: d2d_device,
                d2d_ctx,
                d2d_target: None,
                dwrite,
                dcomp_device,
                _dcomp_target: dcomp_target,
                dcomp_visual,
                dcomp_dirty: true,
                visual_opacity: 1.0,
                glass,
                backdrop,
                brush_cache,
                icons,
                bitmaps: Default::default(),
                music_wave:Default::default(),
                organic_fluid:Default::default(),
                fmt_clock,
                fmt_pill,
                fmt_tab,
                fmt_heading,
                fmt_display_hero,
                fmt_metric_big,
                fmt_metric_mid,
                fmt_body,
                fmt_body_bold,
                fmt_body_center,
                fmt_body_right,
                fmt_caption,
                fmt_caption_right,
                fmt_caption_center,
                fmt_wrap_caption,
                fmt_micro,
                fmt_micro_right,
                fmt_micro_center,
                width_px: w,
                height_px: h,
                dpi: dpi as f32,
                ui_font_key:None,
            };
            me.bind_back_buffer()?;
            Ok(me)
        }
    }

    pub fn resize(&mut self, width_px: u32, height_px: u32, dpi: u32) -> windows::core::Result<()> {
        let w = width_px.max(64);
        let h = height_px.max(32);
        self.dpi = dpi as f32;
        unsafe {
            self.d2d_ctx.SetDpi(self.dpi, self.dpi);
        }
        if self.width_px == w && self.height_px == h {
            return Ok(());
        }
        self.width_px = w;
        self.height_px = h;
        self.rtv = None;
        self.d2d_target = None;
        unsafe {
            self.d2d_ctx.SetTarget(None);
            self.d3d_ctx.Flush();
            self.swap_chain.ResizeBuffers(
                3,
                w,
                h,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                windows::Win32::Graphics::Dxgi::DXGI_SWAP_CHAIN_FLAG(0),
            )?;
        }
        self.bind_back_buffer()?;
        self.dcomp_dirty = true;
        Ok(())
    }

    fn bind_back_buffer(&mut self) -> windows::core::Result<()> {
        unsafe {
            let back_tex: ID3D11Texture2D = self.swap_chain.GetBuffer(0)?;
            let mut rtv = None;
            self.device
                .CreateRenderTargetView(&back_tex, None, Some(&mut rtv))?;
            self.rtv = rtv;

            let surface: IDXGISurface = self.swap_chain.GetBuffer(0)?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: self.dpi,
                dpiY: self.dpi,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let target = self
                .d2d_ctx
                .CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
            self.d2d_ctx.SetTarget(&target);
            self.d2d_target = Some(target);
            Ok(())
        }
    }

    pub fn refresh_backdrop(&mut self, screen_x: i32, screen_y: i32, active: bool) -> bool {
        if !active {
            if self.backdrop.allocated_texture_bytes()>0 {self.backdrop.release();}
            return false;
        }
        self.backdrop.refresh_region(
            &self.device,
            &self.d3d_ctx,
            screen_x,
            screen_y,
            self.width_px,
            self.height_px,
        )
    }

    pub fn has_live_backdrop(&self) -> bool {
        self.backdrop.has_valid_frame()
    }

    pub fn invalidate_backdrop(&mut self) {
        self.backdrop.invalidate();
    }
    pub fn release_backdrop(&mut self) {self.backdrop.release();}

    /// Shifts the DirectComposition visual inside a tightly-cropped HWND so transparent
    /// screen regions outside the pill/panel remain 100% click-through to all other apps.
    pub fn set_visual_offset(&mut self, ox_px: f32, oy_px: f32) {
        unsafe {
            let _ = self.dcomp_visual.SetOffsetX2(ox_px);
            let _ = self.dcomp_visual.SetOffsetY2(oy_px);
        }
        self.dcomp_dirty = true;
    }

    pub fn set_visual_opacity(&mut self,opacity:f32) {
        let opacity=opacity.clamp(0.0,1.0);
        if (opacity-self.visual_opacity).abs()<0.0001{return;}
        if let Ok(visual)=self.dcomp_visual.cast::<windows::Win32::Graphics::DirectComposition::IDCompositionVisual3>() {
            unsafe{let _=visual.SetOpacity2(opacity);}
            self.visual_opacity=opacity;self.dcomp_dirty=true;
        }
    }

    pub fn render_frame<F>(
        &mut self,
        glass_params: &GlassDrawParams,
        draw_ui: F,
    ) -> (windows::core::Result<()>, windows::core::Result<()>)
    where
        F: FnOnce(&ID2D1Factory1, &ID2D1DeviceContext, &mut UiPainter<'_>),
    {
        self.render_frame_paced(glass_params, 1, draw_ui)
    }

    pub fn render_frame_paced<F>(
        &mut self,
        glass_params: &GlassDrawParams,
        sync_interval: u32,
        draw_ui: F,
    ) -> (windows::core::Result<()>, windows::core::Result<()>)
    where
        F: FnOnce(&ID2D1Factory1, &ID2D1DeviceContext, &mut UiPainter<'_>),
    {
        if let Some(rtv) = self.rtv.as_ref() {
            let srv = if glass_params.is_glass && glass_params.refraction_mix > 0.005 {
                self.backdrop.srv()
            } else {
                None
            };
            self.glass.draw(&self.d3d_ctx, rtv, srv, glass_params);
        }

        unsafe {
            self.d2d_ctx.BeginDraw();
            let mut painter = UiPainter {
                locale: "zh-CN".into(),
                factory: &self.d2d_factory,
                d2d: &self.d2d_ctx,
                dwrite: &self.dwrite,
                brush: &self.brush_cache,
                icons: &self.icons,
                bitmaps: &self.bitmaps,
                music_wave:&self.music_wave,
                organic_fluid:&self.organic_fluid,
                fmt_clock: &self.fmt_clock,
                fmt_pill: &self.fmt_pill,
                fmt_tab: &self.fmt_tab,
                fmt_heading: &self.fmt_heading,
                fmt_display_hero: &self.fmt_display_hero,
                fmt_metric_big: &self.fmt_metric_big,
                fmt_metric_mid: &self.fmt_metric_mid,
                fmt_body: &self.fmt_body,
                fmt_body_bold: &self.fmt_body_bold,
                fmt_body_center: &self.fmt_body_center,
                fmt_body_right: &self.fmt_body_right,
                fmt_caption: &self.fmt_caption,
                fmt_caption_right: &self.fmt_caption_right,
                fmt_caption_center: &self.fmt_caption_center,
                fmt_wrap_caption: &self.fmt_wrap_caption,
                fmt_micro: &self.fmt_micro,
                fmt_micro_right: &self.fmt_micro_right,
                fmt_micro_center: &self.fmt_micro_center,
            };
            draw_ui(&self.d2d_factory, &self.d2d_ctx, &mut painter);
            let end_res = self.d2d_ctx.EndDraw(None, None);
            let pres_res = self
                .swap_chain
                .Present(sync_interval, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0))
                .ok();
            if self.dcomp_dirty {
                let _ = self.dcomp_device.Commit();
                self.dcomp_dirty = false;
            }
            (end_res, pres_res)
        }
    }

    pub fn dwrite_factory(&self) -> &IDWriteFactory {
        &self.dwrite
    }
}

pub struct UiPainter<'a> {
    locale: String,
    factory: &'a ID2D1Factory1,
    d2d: &'a ID2D1DeviceContext,
    dwrite: &'a IDWriteFactory,
    brush: &'a ID2D1SolidColorBrush,
    icons: &'a IconPainter,
    bitmaps: &'a crate::bitmap_cache::BitmapCache,
    music_wave:&'a crate::music_wave::MusicWavePaint,
    organic_fluid:&'a crate::organic_fluid::OrganicFluidPaint,
    fmt_clock: &'a IDWriteTextFormat,
    fmt_pill: &'a IDWriteTextFormat,
    fmt_tab: &'a IDWriteTextFormat,
    fmt_heading: &'a IDWriteTextFormat,
    fmt_display_hero: &'a IDWriteTextFormat,
    fmt_metric_big: &'a IDWriteTextFormat,
    fmt_metric_mid: &'a IDWriteTextFormat,
    fmt_body: &'a IDWriteTextFormat,
    fmt_body_bold: &'a IDWriteTextFormat,
    fmt_body_center: &'a IDWriteTextFormat,
    fmt_body_right: &'a IDWriteTextFormat,
    fmt_caption: &'a IDWriteTextFormat,
    fmt_caption_right: &'a IDWriteTextFormat,
    fmt_caption_center: &'a IDWriteTextFormat,
    fmt_wrap_caption: &'a IDWriteTextFormat,
    fmt_micro: &'a IDWriteTextFormat,
    fmt_micro_right: &'a IDWriteTextFormat,
    fmt_micro_center: &'a IDWriteTextFormat,
}

impl<'a> UiPainter<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn draw_agent_fluid(&self,x:f32,y:f32,size:f32,phase:glint_core::AgentPhase,
        accent:Color4,light:bool,time:f32,motion:bool)->bool {
        self.organic_fluid.agent(self.d2d,x,y,size,phase,accent,light,time,motion)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn draw_agent_fluid_glass(&self,x:f32,y:f32,size:f32,phase:glint_core::AgentPhase,
        accent:Color4,light:bool,time:f32,motion:bool)->bool {
        self.organic_fluid.agent_with_mode(self.d2d,x,y,size,phase,accent,light,true,time,motion)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn draw_transfer_fluid(&self,x:f32,y:f32,w:f32,h:f32,radius:f32,
        phase:glint_core::TransferPhase,progress:f32,incoming:bool,edge:glint_core::ScreenEdge,
        light:bool,time:f32,motion:bool,alpha:f32) {
        self.organic_fluid.transfer(self.d2d,x,y,w,h,radius,phase,progress,incoming,edge,light,time,motion,alpha);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_music_wave(&self,x:f32,y:f32,w:f32,h:f32,radius:f32,wave:&glint_core::WaveDissolveState,accent:Color4,edge:glint_core::ScreenEdge){
        self.music_wave.draw(self.factory,self.d2d,x,y,w,h,radius,wave,accent,edge);
    }
    pub fn set_locale(&mut self,locale:&str) {self.locale=locale.into();}
    pub fn locale(&self)->&str {&self.locale}
    pub fn with_scale_at(&mut self,x:f32,y:f32,scale:f32,draw:impl FnOnce(&mut Self)) {
        use windows::Foundation::Numerics::Matrix3x2;
        let mut old=Matrix3x2::default();unsafe{self.d2d.GetTransform(&mut old);}
        let matrix=Matrix3x2{M11:old.M11*scale,M12:old.M12*scale,M21:old.M21*scale,M22:old.M22*scale,
            M31:old.M31+x*old.M11+y*old.M21,M32:old.M32+x*old.M12+y*old.M22};
        unsafe{self.d2d.SetTransform(&matrix);}draw(self);unsafe{self.d2d.SetTransform(&old);}
    }
    /// Area-preserving bubble squash. It transforms pigment and shape together.
    pub fn with_stretch_at(&mut self,cx:f32,cy:f32,sx:f32,sy:f32,draw:impl FnOnce(&mut Self)) {
        use windows::Foundation::Numerics::Matrix3x2;
        let mut old=Matrix3x2::default();unsafe{self.d2d.GetTransform(&mut old);}
        let tx=cx*(1.0-sx);let ty=cy*(1.0-sy);
        let matrix=Matrix3x2{M11:old.M11*sx,M12:old.M12*sx,M21:old.M21*sy,M22:old.M22*sy,
            M31:old.M31+tx*old.M11+ty*old.M21,M32:old.M32+tx*old.M12+ty*old.M22};
        unsafe{self.d2d.SetTransform(&matrix);}draw(self);unsafe{self.d2d.SetTransform(&old);}
    }
    #[allow(clippy::too_many_arguments)]
    pub fn draw_bubble_neck(&mut self,x0:f32,y0:f32,x1:f32,y1:f32,root:f32,tip:f32,
        surface:Color4,accent:Color4,light:bool) {
        use windows::Win32::Graphics::Direct2D::*;
        use windows::Win32::Graphics::Direct2D::Common::{D2D1_BEZIER_SEGMENT,D2D1_FIGURE_BEGIN_FILLED,D2D1_FIGURE_END_CLOSED};
        if root<0.05||tip<0.05||accent.a<0.001{return;}
        let colors=crate::agent_palette::AgentPalette::new(accent);
        let neutral=if light{[0.93,0.94,0.96]}else{[0.035,0.045,0.07]};
        let base: [f32;3]=std::array::from_fn(|i|neutral[i]+(colors.primary[i]-neutral[i])*if light{0.10}else{0.12});
        let body=Color4::new(base[0],base[1],base[2],accent.a);
        // Opaque liquid with a pigmented core, not a glass outline or outer glow.
        for (width,start,end) in [(1.0,surface.with_alpha(accent.a),body),
            (0.25,body.with_alpha(accent.a*0.45),accent.with_alpha(accent.a*0.40))] {
            unsafe{
                let Ok(geo)=self.factory.CreatePathGeometry()else{return;};
                let Ok(sink)=geo.Open()else{return;};let dx=x1-x0;
                sink.BeginFigure(D2D_POINT_2F{x:x0,y:y0-root*width},D2D1_FIGURE_BEGIN_FILLED);
                sink.AddBezier(&D2D1_BEZIER_SEGMENT{point1:D2D_POINT_2F{x:x0+dx*0.55,y:y0-root*width*0.12},
                    point2:D2D_POINT_2F{x:x1-dx*0.55,y:y1-tip*width*0.12},point3:D2D_POINT_2F{x:x1,y:y1-tip*width}});
                sink.AddLine(D2D_POINT_2F{x:x1,y:y1+tip*width});
                sink.AddBezier(&D2D1_BEZIER_SEGMENT{point1:D2D_POINT_2F{x:x1-dx*0.55,y:y1+tip*width*0.12},
                    point2:D2D_POINT_2F{x:x0+dx*0.55,y:y0+root*width*0.12},point3:D2D_POINT_2F{x:x0,y:y0+root*width}});
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);if sink.Close().is_err(){return;}
                let stops=[D2D1_GRADIENT_STOP{position:0.0,color:to_d2d_color(start)},D2D1_GRADIENT_STOP{position:1.0,color:to_d2d_color(end)}];
                let Ok(stops)=self.d2d.CreateGradientStopCollection(&stops,D2D1_COLOR_SPACE_SRGB,D2D1_COLOR_SPACE_SRGB,
                    D2D1_BUFFER_PRECISION_8BPC_UNORM,D2D1_EXTEND_MODE_CLAMP,D2D1_COLOR_INTERPOLATION_MODE_STRAIGHT)else{return;};
                let Ok(brush)=self.d2d.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES{
                    startPoint:D2D_POINT_2F{x:x0,y:y0},endPoint:D2D_POINT_2F{x:x1,y:y1}},None,&stops)else{return;};
                self.d2d.FillGeometry(&geo,&brush,None);
            }
        }
    }
    pub fn draw_clock(&mut self,face:&glint_core::clock_face::ClockFace,x:f32,y:f32,scale:f32,colors:&[Color4],alpha:f32,preferred:&str) {
        use glint_core::clock_face::{ClockMark,clock_gradient};
        for mark in &face.marks {match mark {
            ClockMark::Text{text,font,size,bold,italic,x:dx,y:dy,w,h,opacity}=>{
                let color=clock_gradient(colors,(*dx+*w*0.5)/face.width).with_alpha(alpha*opacity);
                if let Ok(fmt)=glint_platform::fonts::clock_format(self.dwrite,font,size*scale,*bold,*italic,preferred) {
                    self.set_color(color);let wide:Vec<u16>=text.encode_utf16().collect();
                    let rect=D2D_RECT_F{left:x+dx*scale,top:y+dy*scale,right:x+(dx+w)*scale,bottom:y+(dy+h)*scale};
                    unsafe{self.d2d.DrawText(&wide,&fmt,&rect,self.brush,D2D1_DRAW_TEXT_OPTIONS_CLIP,windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL);}
                }
            },
            ClockMark::Dot{x:dx,y:dy,r,square,opacity}=>{
                let color=clock_gradient(colors,*dx/face.width).with_alpha(alpha*opacity);
                if *square {self.fill_round_rect(x+(dx-r)*scale,y+(dy-r)*scale,r*2.0*scale,r*2.0*scale,0.0,color);}
                else {self.fill_circle(x+dx*scale,y+dy*scale,r*scale,color);}
            },
            ClockMark::Line{x1,y1,x2,y2,width,opacity}=>{
                let color=clock_gradient(colors,*x1/face.width).with_alpha(alpha*opacity);
                if face.glow {self.draw_line(x+x1*scale,y+y1*scale,x+x2*scale,y+y2*scale,width*scale*2.6,color.with_alpha(alpha*opacity*0.13));}
                self.draw_line(x+x1*scale,y+y1*scale,x+x2*scale,y+y2*scale,width*scale,color);
            },
        }}
    }

    fn set_color(&mut self, c: Color4) {
        unsafe {
            self.brush.SetColor(&D2D1_COLOR_F {
                r: c.r,
                g: c.g,
                b: c.b,
                a: c.a,
            });
        }
    }

    pub fn fill_round_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: Color4) {
        if color.a <= 0.001 || w <= 0.0 || h <= 0.0 {
            return;
        }
        self.set_color(color);
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.d2d.FillRoundedRectangle(&rr, self.brush);
        }
    }

    pub fn stroke_round_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        stroke_w: f32,
        color: Color4,
    ) {
        if color.a <= 0.001 || w <= 0.0 || h <= 0.0 {
            return;
        }
        self.set_color(color);
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.d2d
                .DrawRoundedRectangle(&rr, self.brush, stroke_w, None);
        }
    }

    pub fn draw_line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, stroke_w: f32, color: Color4) {
        if color.a <= 0.001 {
            return;
        }
        self.set_color(color);
        unsafe {
            self.d2d.DrawLine(
                D2D_POINT_2F { x: x1, y: y1 },
                D2D_POINT_2F { x: x2, y: y2 },
                self.brush,
                stroke_w,
                None,
            );
        }
    }

    pub fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, color: Color4) {
        if color.a <= 0.001 || r <= 0.0 {
            return;
        }
        self.set_color(color);
        let ell = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.d2d.FillEllipse(&ell, self.brush);
        }
    }

    pub fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, stroke_w: f32, color: Color4) {
        if color.a <= 0.001 || r <= 0.0 {
            return;
        }
        self.set_color(color);
        let ell = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.d2d.DrawEllipse(&ell, self.brush, stroke_w, None);
        }
    }

    pub fn fill_circle_gradient(
        &mut self,
        cx: f32,
        cy: f32,
        r: f32,
        start_col: Color4,
        end_col: Color4,
        diagonal: bool,
    ) {
        if r <= 0.5 || (start_col.a <= 0.001 && end_col.a <= 0.001) {
            return;
        }
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: to_d2d_color(start_col),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: to_d2d_color(end_col),
            },
        ];
        unsafe {
            if let Ok(col) = self.d2d.CreateGradientStopCollection(
                &stops,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_BUFFER_PRECISION_8BPC_UNORM,
                D2D1_EXTEND_MODE_CLAMP,
                D2D1_COLOR_INTERPOLATION_MODE_STRAIGHT,
            ) {
                let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F {
                        x: if diagonal { cx - r * 0.7 } else { cx },
                        y: cy - r,
                    },
                    endPoint: D2D_POINT_2F {
                        x: if diagonal { cx + r * 0.7 } else { cx },
                        y: cy + r,
                    },
                };
                if let Ok(grad) = self.d2d.CreateLinearGradientBrush(&props, None, &col) {
                    let ell = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: cx, y: cy },
                        radiusX: r,
                        radiusY: r,
                    };
                    self.d2d.FillEllipse(&ell, &grad);
                }
            }
        }
    }

    /// Draws BrimDeck's circular glass switch disc (`SwitchTile.Round` / `SwitchTile.Pill` inactive disc & `Music.Output`):
    /// dark frosted glass body, top specular sheen, and 45° diagonal dual-catchlight rim.
    pub fn draw_glass_disc(
        &mut self,
        cx: f32,
        cy: f32,
        r: f32,
        is_glass: bool,
        is_light: bool,
        hovered: bool,
        alpha: f32,
    ) {
        if r <= 1.0 || alpha <= 0.002 {
            return;
        }
        let (top_body, bot_body) = if is_light {
            (
                Color4::new(
                    0.95,
                    0.95,
                    0.97,
                    (if is_glass { 0.48 } else { 0.94 }) * alpha,
                ),
                Color4::new(
                    0.89,
                    0.90,
                    0.93,
                    (if is_glass { 0.38 } else { 0.94 }) * alpha,
                ),
            )
        } else if is_glass {
            (
                Color4::new(0.20, 0.21, 0.24, 0.56 * alpha),
                Color4::new(0.11, 0.12, 0.14, 0.48 * alpha),
            )
        } else {
            (
                Color4::new(0.16, 0.17, 0.19, 0.96 * alpha),
                Color4::new(0.09, 0.095, 0.11, 0.96 * alpha),
            )
        };
        self.fill_circle_gradient(cx, cy, r, top_body, bot_body, false);
        if hovered {
            self.fill_circle(
                cx,
                cy,
                r,
                Color4::new(1.0, 1.0, 1.0, (if is_light { 0.22 } else { 0.10 }) * alpha),
            );
        }
        let (c0, c1, c2, c3) = if is_light {
            (
                Color4::new(0.0, 0.0, 0.0, 0.12 * alpha),
                Color4::new(0.0, 0.0, 0.0, 0.06 * alpha),
                Color4::new(0.0, 0.0, 0.0, 0.06 * alpha),
                Color4::new(0.0, 0.0, 0.0, 0.10 * alpha),
            )
        } else {
            (
                Color4::new(1.0, 1.0, 1.0, (if is_glass { 0.34 } else { 0.20 }) * alpha),
                Color4::new(1.0, 1.0, 1.0, 0.05 * alpha),
                Color4::new(1.0, 1.0, 1.0, 0.06 * alpha),
                Color4::new(1.0, 1.0, 1.0, (if is_glass { 0.22 } else { 0.12 }) * alpha),
            )
        };
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: to_d2d_color(c0),
            },
            D2D1_GRADIENT_STOP {
                position: 0.36,
                color: to_d2d_color(c1),
            },
            D2D1_GRADIENT_STOP {
                position: 0.68,
                color: to_d2d_color(c2),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: to_d2d_color(c3),
            },
        ];
        unsafe {
            if let Ok(col) = self.d2d.CreateGradientStopCollection(
                &stops,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_BUFFER_PRECISION_8BPC_UNORM,
                D2D1_EXTEND_MODE_CLAMP,
                D2D1_COLOR_INTERPOLATION_MODE_STRAIGHT,
            ) {
                let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F {
                        x: cx - r,
                        y: cy - r,
                    },
                    endPoint: D2D_POINT_2F {
                        x: cx + r,
                        y: cy + r,
                    },
                };
                if let Ok(grad) = self.d2d.CreateLinearGradientBrush(&props, None, &col) {
                    let ell = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: cx, y: cy },
                        radiusX: (r - 0.5).max(0.5),
                        radiusY: (r - 0.5).max(0.5),
                    };
                    self.d2d.DrawEllipse(&ell, &grad, 1.0, None);
                }
            }
        }
    }

    /// Draws BrimDeck's stacked dual chevron `⌃` / `⌄` (`ControlTiles.DrawDualChevron`).
    pub fn draw_dual_chevron(&mut self, x: f32, cy: f32, color: Color4) {
        self.icons
            .draw_dual_chevron(self.d2d, self.brush, x, cy, color);
    }

    pub fn draw_icon(&mut self, kind: IconKind, x: f32, y: f32, size: f32, color: Color4) {
        self.icons
            .draw(self.d2d, self.brush, kind, x, y, size, color);
    }

    pub fn draw_device_glyph(&mut self,glyph:crate::DeviceGlyph,x:f32,y:f32,size:f32,color:Color4) {
        self.icons.draw_device(self.d2d,self.brush,glyph,x,y,size,color);
    }

    /// Places compact readings on the original row baseline, without mutating shared formats.
    pub fn draw_compact_figure(&mut self,text:&str,x:f32,baseline:f32,width:f32,size:f32,color:Color4) {
        use windows::Win32::Graphics::DirectWrite::{DWRITE_LINE_METRICS,IDWriteInlineObject};
        if text.is_empty()||color.a<=0.002{return;}
        let wide:Vec<u16>=text.encode_utf16().collect();
        unsafe {
            let Ok(layout)=crate::text_layout::single_layout(self.dwrite,self.fmt_body,text,width.max(1.0),100.0,Some((size,false)),true)else{return;};
            let range=DWRITE_TEXT_RANGE{startPosition:0,length:wide.len() as u32};
            let _=layout.SetFontSize(size,range);let _=layout.SetFontWeight(DWRITE_FONT_WEIGHT_NORMAL,range);
            let _=layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            let _=layout.SetTrimming(&DWRITE_TRIMMING::default(),None::<&IDWriteInlineObject>);
            let mut line=[DWRITE_LINE_METRICS::default()];let mut count=0;
            if layout.GetLineMetrics(Some(&mut line),&mut count).is_err(){return;}
            self.set_color(color);
            self.d2d.DrawTextLayout(D2D_POINT_2F{x,y:baseline-line[0].baseline},&layout,self.brush,D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        }
    }

    pub fn draw_chart_path(&mut self, points: &[(f32, f32)], baseline: f32, color: Color4, fill_alpha: f32, stroke_width: f32) {
        draw_chart_path(self.factory, self.d2d, self.brush, points, baseline, color, fill_alpha, stroke_width);
    }

    pub fn draw_sparkline(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        samples: &[f32],
        color: Color4,
        fill_alpha: f32,
        stroke_w: f32,
    ) {
        draw_sparkline(
            self.factory,
            self.d2d,
            self.brush,
            x,
            y,
            w,
            h,
            samples,
            color,
            fill_alpha,
            stroke_w,
        );
    }

    pub fn draw_bipolar_chart(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        down: &[f32],
        up: &[f32],
        down_col: Color4,
        up_col: Color4,
        mid_line: Color4,
    ) {
        draw_bipolar_chart(
            self.factory,
            self.d2d,
            self.brush,
            x,
            y,
            w,
            h,
            down,
            up,
            down_col,
            up_col,
            mid_line,
        );
    }

    pub fn draw_core_columns(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        cores: &[f32],
        base: Color4,
        warn: Color4,
        crit: Color4,
        track: Color4,
    ) {
        draw_core_columns(
            self.d2d, self.brush, x, y, w, h, cores, base, warn, crit, track,
        );
    }

    pub fn draw_ring(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        stroke_w: f32,
        fraction: f32,
        track: Color4,
        fill: Color4,
    ) {
        draw_progress_ring(
            self.factory,
            self.d2d,
            self.brush,
            cx,
            cy,
            radius,
            stroke_w,
            fraction,
            track,
            fill,
        );
    }

    pub fn draw_droplet(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        accent: Color4,
        pulse: f32,
        alpha: f32,
    ) {
        draw_liquid_droplet(self.d2d, self.brush, cx, cy, radius, accent, pulse, alpha);
    }

    fn format_for(&self, style: TextStyle) -> &'a IDWriteTextFormat {
        match style {
            TextStyle::Sized { align: TextAlign::Right, .. } => self.fmt_body_right,
            TextStyle::Sized { align: TextAlign::Center, .. } => self.fmt_body_center,
            TextStyle::Sized { semibold: true, .. } => self.fmt_body_bold,
            TextStyle::Sized { .. } => self.fmt_body,
            TextStyle::ClockCenter => self.fmt_clock,
            TextStyle::PillTitle => self.fmt_pill,
            TextStyle::TabLabel => self.fmt_tab,
            TextStyle::PageHeading => self.fmt_heading,
            TextStyle::DisplayHero => self.fmt_display_hero,
            TextStyle::MetricBig => self.fmt_metric_big,
            TextStyle::MetricMid => self.fmt_metric_mid,
            TextStyle::Body => self.fmt_body,
            TextStyle::BodyBold => self.fmt_body_bold,
            TextStyle::BodyCenter => self.fmt_body_center,
            TextStyle::BodyRight => self.fmt_body_right,
            TextStyle::Caption => self.fmt_caption,
            TextStyle::CaptionRight => self.fmt_caption_right,
            TextStyle::CaptionCenter => self.fmt_caption_center,
            TextStyle::WrapCaption => self.fmt_wrap_caption,
            TextStyle::Micro => self.fmt_micro,
            TextStyle::MicroRight => self.fmt_micro_right,
            TextStyle::MicroCenter => self.fmt_micro_center,
        }
    }

    /// Measures exact rendered text width in DIPs using DirectWrite layout metrics.
    pub fn measure_text_width(&self, text: &str, style: TextStyle) -> f32 {
        self.measure_text_size(text, style).0
    }

    /// Both tooltip padding and its placement follow the selected font's real height.
    pub fn measure_text_size(&self, text: &str, style: TextStyle) -> (f32, f32) {
        if text.is_empty() {
            return (0.0, 0.0);
        }
        let text = glint_core::locale::label(text,&self.locale);
        let wide: Vec<u16> = text.encode_utf16().collect();
        let fmt = self.format_for(style);
        unsafe {
            let sizing=if let TextStyle::Sized{dip,semibold,..}=style{Some((dip.clamp(6.0,96.0),semibold))}else{None};
            if let Ok(layout) = crate::text_layout::single_layout(self.dwrite,fmt,&text,2000.0,100.0,sizing,false) {
                if let TextStyle::Sized { dip, semibold, .. } = style {
                    let range = DWRITE_TEXT_RANGE { startPosition: 0, length: wide.len() as u32 };
                    let size = if dip.is_finite() { dip.clamp(6.0,96.0) } else { 12.0 };
                    let _ = layout.SetFontSize(size, range);
                    let _ = layout.SetFontWeight(if semibold {DWRITE_FONT_WEIGHT_SEMI_BOLD}else{DWRITE_FONT_WEIGHT_NORMAL}, range);
                }
                let mut m = Default::default();
                if layout.GetMetrics(&mut m).is_ok() {
                    return (m.widthIncludingTrailingWhitespace, m.height);
                }
            }
        }
        (text.chars().count() as f32 * 8.0, 15.0)
    }

    /// Measures the same wrapping and font that draw_text_wrapped will use.
    pub fn measure_wrapped_text_size(&self, text: &str, style: TextStyle, width: f32) -> (f32, f32) {
        if text.is_empty() || width <= 0.0 { return (0.0, 0.0); }
        let text = glint_core::locale::label(text, &self.locale);
        let sizing = if let TextStyle::Sized { dip, semibold, .. } = style { Some((dip, semibold)) } else { None };
        if let Ok(layout) = wrapped_layout(self.dwrite, self.format_for(style), &text, width, 4096.0, sizing) {
            unsafe {
                let mut metrics = Default::default();
                if layout.GetMetrics(&mut metrics).is_ok() { return (metrics.widthIncludingTrailingWhitespace, metrics.height); }
            }
        }
        let (w, h) = self.measure_text_size(&text, style);
        (w.min(width), h * (w / width).ceil().max(1.0))
    }

    /// Wrapped labels use a private layout, with no ellipsis or changes to other pages.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_wrapped(&mut self, text: &str, x: f32, y: f32, w: f32, h: f32, style: TextStyle, color: Color4) {
        if color.a <= 0.001 || text.is_empty() || w <= 0.0 || h <= 0.0 { return; }
        let text = glint_core::locale::label(text, &self.locale);
        let sizing = if let TextStyle::Sized { dip, semibold, .. } = style { Some((dip, semibold)) } else { None };
        if let Ok(layout) = wrapped_layout(self.dwrite, self.format_for(style), &text, w, h, sizing) {
            self.set_color(color);
            unsafe { self.d2d.DrawTextLayout(D2D_POINT_2F { x, y }, &layout, self.brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP); }
        }
    }

    pub fn draw_text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        style: TextStyle,
        color: Color4,
    ) {
        let text = glint_core::locale::label(text,&self.locale);
        self.draw_text_literal(&text,x,y,w,h,style,color);
    }

    /// Device, process and file names are data, not interface labels.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_literal(&mut self,text:&str,x:f32,y:f32,w:f32,h:f32,style:TextStyle,color:Color4) {
        if color.a <= 0.001 || text.is_empty() {
            return;
        }
        self.set_color(color);
        let fmt = self.format_for(style);
        let wide: Vec<u16> = text.encode_utf16().collect();
        let rect = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        unsafe {
            if let TextStyle::Sized { dip, semibold, .. } = style {
                if let Ok(layout) = crate::text_layout::single_layout(self.dwrite,fmt,text,w,h,Some((dip.clamp(6.0,96.0),semibold)),false) {
                    let range=DWRITE_TEXT_RANGE {startPosition:0,length:wide.len() as u32};
                    let size=if dip.is_finite(){dip.clamp(6.0,96.0)}else{12.0};
                    let _=layout.SetFontSize(size,range);
                    let _=layout.SetFontWeight(if semibold{DWRITE_FONT_WEIGHT_SEMI_BOLD}else{DWRITE_FONT_WEIGHT_NORMAL},range);
                    self.d2d.DrawTextLayout(D2D_POINT_2F{x,y},&layout,self.brush,D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT|D2D1_DRAW_TEXT_OPTIONS_CLIP);
                }
                return;
            }
            self.d2d.DrawText(
                &wide,
                fmt,
                &rect,
                self.brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    /// Draws an iOS 26 / BrimDeck `ControlTile.Glass()` surface:
    /// sheer luminous frosted body, subtle top-edge sheen, and 45° diagonal dual-catchlight glass rim.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_glass_tile(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        is_glass: bool,
        is_light: bool,
        hovered: bool,
        alpha: f32,
    ) {
        if w <= 1.0 || h <= 1.0 || alpha <= 0.002 {
            return;
        }
        if is_light {
            let body = if is_glass {
                Color4::new(1.0, 1.0, 1.0, 0.38 * alpha)
            } else {
                Color4::new(0.93, 0.93, 0.95, 0.95 * alpha)
            };
            self.fill_round_rect(x, y, w, h, r, body);
        } else {
            let (top_col, bot_col) = if is_glass {
                (
                    Color4::new(0.20, 0.21, 0.24, 0.56 * alpha),
                    Color4::new(0.10, 0.11, 0.13, 0.46 * alpha),
                )
            } else {
                (
                    Color4::new(0.165, 0.17, 0.19, 0.96 * alpha),
                    Color4::new(0.082, 0.085, 0.098, 0.96 * alpha),
                )
            };
            self.fill_round_rect_gradient(x, y, w, h, r, top_col, bot_col, true);
        }

        if h > 16.0 {
            let sheen_top = if is_light {
                Color4::new(1.0, 1.0, 1.0, (if is_glass { 0.30 } else { 0.16 }) * alpha)
            } else {
                Color4::new(1.0, 1.0, 1.0, (if is_glass { 0.09 } else { 0.045 }) * alpha)
            };
            self.fill_round_rect_gradient(
                x,
                y,
                w,
                h * 0.46,
                r,
                sheen_top,
                Color4::new(1.0, 1.0, 1.0, 0.0),
                false,
            );
        }

        if hovered {
            let hov = if is_light {
                Color4::new(1.0, 1.0, 1.0, 0.22 * alpha)
            } else {
                Color4::new(1.0, 1.0, 1.0, 0.08 * alpha)
            };
            self.fill_round_rect(x, y, w, h, r, hov);
        }

        // Signature 45° diagonal dual-catchlight glass rim (bright top-left + counter bottom-right)
        let (c0, c1, c2, c3) = if is_glass {
            if is_light {
                (
                    Color4::new(1.0, 1.0, 1.0, 0.85 * alpha),
                    Color4::new(1.0, 1.0, 1.0, 0.18 * alpha),
                    Color4::new(1.0, 1.0, 1.0, 0.20 * alpha),
                    Color4::new(1.0, 1.0, 1.0, 0.65 * alpha),
                )
            } else {
                (
                    Color4::new(1.0, 1.0, 1.0, 0.38 * alpha),
                    Color4::new(1.0, 1.0, 1.0, 0.06 * alpha),
                    Color4::new(1.0, 1.0, 1.0, 0.08 * alpha),
                    Color4::new(1.0, 1.0, 1.0, 0.24 * alpha),
                )
            }
        } else if is_light {
            (
                Color4::new(0.0, 0.0, 0.0, 0.10 * alpha),
                Color4::new(0.0, 0.0, 0.0, 0.06 * alpha),
                Color4::new(0.0, 0.0, 0.0, 0.06 * alpha),
                Color4::new(0.0, 0.0, 0.0, 0.10 * alpha),
            )
        } else {
            (
                Color4::new(1.0, 1.0, 1.0, 0.26 * alpha),
                Color4::new(1.0, 1.0, 1.0, 0.05 * alpha),
                Color4::new(1.0, 1.0, 1.0, 0.06 * alpha),
                Color4::new(1.0, 1.0, 1.0, 0.16 * alpha),
            )
        };
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: to_d2d_color(c0),
            },
            D2D1_GRADIENT_STOP {
                position: 0.35,
                color: to_d2d_color(c1),
            },
            D2D1_GRADIENT_STOP {
                position: 0.68,
                color: to_d2d_color(c2),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: to_d2d_color(c3),
            },
        ];
        unsafe {
            if let Ok(col) = self.d2d.CreateGradientStopCollection(
                &stops,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_BUFFER_PRECISION_8BPC_UNORM,
                D2D1_EXTEND_MODE_CLAMP,
                D2D1_COLOR_INTERPOLATION_MODE_STRAIGHT,
            ) {
                let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F { x, y },
                    endPoint: D2D_POINT_2F { x: x + w, y: y + h },
                };
                if let Ok(grad) = self.d2d.CreateLinearGradientBrush(&props, None, &col) {
                    let rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: x + 0.5,
                            top: y + 0.5,
                            right: x + w - 0.5,
                            bottom: y + h - 0.5,
                        },
                        radiusX: (r - 0.5).max(0.0),
                        radiusY: (r - 0.5).max(0.0),
                    };
                    self.d2d.DrawRoundedRectangle(&rr, &grad, 1.0, None);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn fill_round_rect_gradient(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        start_col: Color4,
        end_col: Color4,
        diagonal: bool,
    ) {
        if w <= 0.5 || h <= 0.5 || (start_col.a <= 0.001 && end_col.a <= 0.001) {
            return;
        }
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: to_d2d_color(start_col),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: to_d2d_color(end_col),
            },
        ];
        unsafe {
            if let Ok(col) = self.d2d.CreateGradientStopCollection(
                &stops,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_BUFFER_PRECISION_8BPC_UNORM,
                D2D1_EXTEND_MODE_CLAMP,
                D2D1_COLOR_INTERPOLATION_MODE_STRAIGHT,
            ) {
                let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F { x, y },
                    endPoint: D2D_POINT_2F {
                        x: if diagonal { x + w } else { x },
                        y: y + h,
                    },
                };
                if let Ok(grad) = self.d2d.CreateLinearGradientBrush(&props, None, &col) {
                    let rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: x,
                            top: y,
                            right: x + w,
                            bottom: y + h,
                        },
                        radiusX: r,
                        radiusY: r,
                    };
                    self.d2d.FillRoundedRectangle(&rr, &grad);
                }
            }
        }
    }

    /// Pushes a rounded-rectangle clip layer (must be paired with `pop_round_clip`).
    pub fn push_round_clip(&self, x: f32, y: f32, w: f32, h: f32, r: f32) -> bool {
        self.push_round_clip_opacity(x, y, w, h, r, 1.0)
    }

    /// Pushes a rounded-rectangle clip layer with atomic group opacity (must be paired with `pop_round_clip`).
    pub fn push_round_clip_opacity(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        opacity: f32,
    ) -> bool {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            if let Ok(geo) = self.factory.CreateRoundedRectangleGeometry(&rr) {
                let mask: ID2D1Geometry = geo.into();
                let params = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: rr.rect,
                    geometricMask: std::mem::ManuallyDrop::new(Some(mask)),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: windows::Foundation::Numerics::Matrix3x2::identity(),
                    opacity: opacity.clamp(0.0, 1.0),
                    opacityBrush: std::mem::ManuallyDrop::new(None),
                    layerOptions: Default::default(),
                };
                self.d2d.PushLayer(&params, None);
                // Drop geometricMask after PushLayer copied its reference
                let mut params = params;
                std::mem::ManuallyDrop::drop(&mut params.geometricMask);
                return true;
            }
        }
        false
    }

    /// Pushes an island-shaped clip layer supporting independent attached/free edge corner radii
    /// (flat top in Notch mode, rounded all around in Capsule mode) plus atomic group opacity so
    /// expanded controls fade cleanly as one layer with zero internal double-blending.
    #[allow(clippy::too_many_arguments)]
    pub fn push_island_clip_opacity(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r_top: f32,
        r_bot: f32,
        edge: glint_core::ScreenEdge,
        opacity: f32,
    ) -> bool {
        use windows::Win32::Graphics::Direct2D::Common::{
            D2D_SIZE_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
        };
        use windows::Win32::Graphics::Direct2D::{
            D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL, D2D1_SWEEP_DIRECTION_CLOCKWISE,
        };
        let max_r = (w * 0.5).min(h * 0.5).max(0.0);
        let rt = r_top.clamp(0.0, max_r);
        let rb = r_bot.clamp(0.0, max_r);
        if (rt - rb).abs() < 0.5 {
            return self.push_round_clip_opacity(x, y, w, h, rb, opacity);
        }
        let (tl, tr, br, bl) = match edge {
            glint_core::ScreenEdge::Top => (rt, rt, rb, rb),
            glint_core::ScreenEdge::Bottom => (rb, rb, rt, rt),
            glint_core::ScreenEdge::Left => (rt, rb, rb, rt),
            glint_core::ScreenEdge::Right => (rb, rt, rt, rb),
        };
        unsafe {
            let Ok(path) = self.factory.CreatePathGeometry() else {
                return self.push_round_clip_opacity(x, y, w, h, rb, opacity);
            };
            let Ok(sink) = path.Open() else {
                return self.push_round_clip_opacity(x, y, w, h, rb, opacity);
            };
            let x2 = x + w;
            let y2 = y + h;
            sink.BeginFigure(D2D_POINT_2F { x: x + tl, y }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(D2D_POINT_2F { x: x2 - tr, y });
            if tr > 0.2 {
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: D2D_POINT_2F { x: x2, y: y + tr },
                    size: D2D_SIZE_F { width: tr, height: tr },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
            }
            sink.AddLine(D2D_POINT_2F { x: x2, y: y2 - br });
            if br > 0.2 {
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: D2D_POINT_2F { x: x2 - br, y: y2 },
                    size: D2D_SIZE_F { width: br, height: br },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
            }
            sink.AddLine(D2D_POINT_2F { x: x + bl, y: y2 });
            if bl > 0.2 {
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: D2D_POINT_2F { x, y: y2 - bl },
                    size: D2D_SIZE_F { width: bl, height: bl },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
            }
            sink.AddLine(D2D_POINT_2F { x, y: y + tl });
            if tl > 0.2 {
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: D2D_POINT_2F { x: x + tl, y },
                    size: D2D_SIZE_F { width: tl, height: tl },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            if sink.Close().is_err() {
                return self.push_round_clip_opacity(x, y, w, h, rb, opacity);
            }
            let mask: ID2D1Geometry = path.into();
            let params = D2D1_LAYER_PARAMETERS1 {
                contentBounds: D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x2,
                    bottom: y2,
                },
                geometricMask: std::mem::ManuallyDrop::new(Some(mask)),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: windows::Foundation::Numerics::Matrix3x2::identity(),
                opacity: opacity.clamp(0.0, 1.0),
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: Default::default(),
            };
            self.d2d.PushLayer(&params, None);
            let mut params = params;
            std::mem::ManuallyDrop::drop(&mut params.geometricMask);
            true
        }
    }

    pub fn pop_round_clip(&self) {
        unsafe {
            self.d2d.PopLayer();
        }
    }

    /// Draws an in-memory BGRA32 image clipped smoothly inside a rounded rectangle (aspect-fill cover).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_bgra_bitmap(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        img_w: u32,
        img_h: u32,
        bgra: &[u8],
        alpha: f32,
    ) {
        if img_w == 0 || img_h == 0 || bgra.len() < (img_w * img_h * 4) as usize || alpha <= 0.01 {
            return;
        }
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            ..Default::default()
        };
        unsafe {
            let Ok(bmp) = self.bitmaps.bitmap(self.d2d,img_w,img_h,bgra,&props) else {
                return;
            };
            let clipped = self.push_round_clip(x, y, w, h, r);
            // Aspect-fill center crop
            let src_ar = img_w as f32 / img_h as f32;
            let dst_ar = w / h.max(1.0);
            let (sx, sy, sw, sh) = if src_ar > dst_ar {
                let keep_w = img_h as f32 * dst_ar;
                ((img_w as f32 - keep_w) * 0.5, 0.0, keep_w, img_h as f32)
            } else {
                let keep_h = img_w as f32 / dst_ar;
                (0.0, (img_h as f32 - keep_h) * 0.5, img_w as f32, keep_h)
            };
            let dst_rect = D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            };
            let src_rect = D2D_RECT_F {
                left: sx,
                top: sy,
                right: sx + sw,
                bottom: sy + sh,
            };
            self.d2d.DrawBitmap(
                &bmp,
                Some(&dst_rect),
                alpha,
                D2D1_INTERPOLATION_MODE_LINEAR,
                Some(&src_rect),
                None,
            );
            if clipped {
                self.pop_round_clip();
            }
        }
    }

    pub fn push_clip(&self, x: f32, y: f32, w: f32, h: f32) {
        let rect = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        unsafe {
            self.d2d
                .PushAxisAlignedClip(&rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
    }

    pub fn pop_clip(&self) {
        unsafe {
            self.d2d.PopAxisAlignedClip();
        }
    }
}

fn to_d2d_color(c: Color4) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

/// Renders one exact Glint frame (HLSL GlassPipeline + Direct2D/DirectWrite UiPainter)
/// offscreen to a BGRA32 byte buffer for pixel-exact visual inspection and regression testing.
pub fn render_ui_offscreen<F>(
    width_px: u32,
    height_px: u32,
    dpi: u32,
    glass_params: &GlassDrawParams,
    draw_ui: F,
) -> windows::core::Result<Vec<u8>>
where
    F: FnOnce(&ID2D1Factory1, &ID2D1DeviceContext, &mut UiPainter<'_>),
{
    unsafe {
        let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
        let mut device = None;
        let mut d3d_ctx = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            None,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut d3d_ctx),
        )?;
        let device = device.unwrap();
        let d3d_ctx = d3d_ctx.unwrap();

        let desc = D3D11_TEXTURE2D_DESC {
            Width: width_px,
            Height: height_px,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..Default::default()
        };
        let mut rt_tex = None;
        device.CreateTexture2D(&desc, None, Some(&mut rt_tex))?;
        let rt_tex = rt_tex.unwrap();
        let mut rtv = None;
        device.CreateRenderTargetView(&rt_tex, None, Some(&mut rtv))?;
        let rtv = rtv.unwrap();

        let glass = GlassPipeline::new(&device)?;
        glass.draw(&d3d_ctx, &rtv, None, glass_params);

        let dxgi_device: IDXGIDevice = device.cast()?;
        let d2d_factory: ID2D1Factory1 =
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let d2d_device = d2d_factory.CreateDevice(&dxgi_device)?;
        let d2d_ctx = d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        d2d_ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        d2d_ctx.SetDpi(dpi as f32, dpi as f32);

        let surface: IDXGISurface = rt_tex.cast()?;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi as f32,
            dpiY: dpi as f32,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        let target = d2d_ctx.CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
        d2d_ctx.SetTarget(&target);

        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let brush = d2d_ctx.CreateSolidColorBrush(
            &D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            },
            None,
        )?;
        let icons = IconPainter::new(&d2d_factory)?;

        let fmt_clock = make_text_format(
            &dwrite,
            12.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            true,
            false,
        )?;
        let fmt_pill = make_text_format(
            &dwrite,
            12.5,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            true,
            false,
        )?;
        let fmt_tab = make_text_format(
            &dwrite,
            11.5,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            true,
            false,
        )?;
        let fmt_heading = make_text_format(
            &dwrite,
            15.0,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
            false,
        )?;
        let fmt_display_hero = make_text_format(
            &dwrite,
            27.0,
            DWRITE_FONT_WEIGHT_BOLD,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
            false,
        )?;
        let fmt_metric_big = make_text_format(
            &dwrite,
            22.0,
            DWRITE_FONT_WEIGHT_BOLD,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
            false,
        )?;
        let fmt_metric_mid = make_text_format(
            &dwrite,
            17.0,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
            false,
        )?;
        let fmt_body = make_text_format(
            &dwrite,
            12.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            true,
            false,
        )?;
        let fmt_body_bold = make_text_format(
            &dwrite,
            12.0,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            true,
            false,
        )?;
        let fmt_body_center = make_text_format(
            &dwrite,
            12.0,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            true,
            false,
        )?;
        let fmt_body_right = make_text_format(
            &dwrite,
            12.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            true,
            false,
        )?;
        let fmt_caption = make_text_format(
            &dwrite,
            10.5,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            true,
            false,
        )?;
        let fmt_caption_right = make_text_format(
            &dwrite,
            10.5,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            true,
            false,
        )?;
        let fmt_caption_center = make_text_format(
            &dwrite,
            10.5,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            true,
            false,
        )?;
        let fmt_wrap_caption = make_text_format(
            &dwrite,
            11.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
            true,
        )?;
        let fmt_micro = make_text_format(
            &dwrite,
            9.5,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            true,
            false,
        )?;
        let fmt_micro_right = make_text_format(
            &dwrite,
            9.5,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            true,
            false,
        )?;
        let fmt_micro_center = make_text_format(
            &dwrite,
            9.5,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            true,
            false,
        )?;

        d2d_ctx.BeginDraw();
        let bitmaps=crate::bitmap_cache::BitmapCache::default();
        let music_wave=crate::music_wave::MusicWavePaint::default();
        let organic_fluid=crate::organic_fluid::OrganicFluidPaint::default();
        let mut painter = UiPainter {
            locale: "zh-CN".into(),
            factory: &d2d_factory,
            d2d: &d2d_ctx,
            dwrite: &dwrite,
            brush: &brush,
            icons: &icons,
            bitmaps: &bitmaps,
            music_wave:&music_wave,
            organic_fluid:&organic_fluid,
            fmt_clock: &fmt_clock,
            fmt_pill: &fmt_pill,
            fmt_tab: &fmt_tab,
            fmt_heading: &fmt_heading,
            fmt_display_hero: &fmt_display_hero,
            fmt_metric_big: &fmt_metric_big,
            fmt_metric_mid: &fmt_metric_mid,
            fmt_body: &fmt_body,
            fmt_body_bold: &fmt_body_bold,
            fmt_body_center: &fmt_body_center,
            fmt_body_right: &fmt_body_right,
            fmt_caption: &fmt_caption,
            fmt_caption_right: &fmt_caption_right,
            fmt_caption_center: &fmt_caption_center,
            fmt_wrap_caption: &fmt_wrap_caption,
            fmt_micro: &fmt_micro,
            fmt_micro_right: &fmt_micro_right,
            fmt_micro_center: &fmt_micro_center,
        };
        draw_ui(&d2d_factory, &d2d_ctx, &mut painter);
        let _ = d2d_ctx.EndDraw(None, None);
        d2d_ctx.SetTarget(None);

        let mut stg_desc = desc;
        stg_desc.Usage = D3D11_USAGE_STAGING;
        stg_desc.BindFlags = 0;
        stg_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut stg = None;
        device.CreateTexture2D(&stg_desc, None, Some(&mut stg))?;
        let stg = stg.unwrap();
        d3d_ctx.CopyResource(&stg, &rt_tex);

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        d3d_ctx.Map(&stg, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        let row_bytes = (width_px * 4) as usize;
        let mut out = vec![0u8; row_bytes * height_px as usize];
        let src = mapped.pData as *const u8;
        for y in 0..height_px as usize {
            std::ptr::copy_nonoverlapping(
                src.add(y * mapped.RowPitch as usize),
                out.as_mut_ptr().add(y * row_bytes),
                row_bytes,
            );
        }
        d3d_ctx.Unmap(&stg, 0);
        Ok(out)
    }
}

fn make_text_format(
    dwrite: &IDWriteFactory,
    size: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    align: DWRITE_TEXT_ALIGNMENT,
    center_v: bool,
    wrap: bool,
) -> windows::core::Result<IDWriteTextFormat> {
    make_text_format_with_family(dwrite,size,weight,align,center_v,wrap,"Segoe UI Variable Text","zh-CN")
}
#[allow(clippy::too_many_arguments)]
fn make_text_format_with_family(dwrite:&IDWriteFactory,size:f32,weight:windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    align:DWRITE_TEXT_ALIGNMENT,center_v:bool,wrap:bool,family:&str,locale:&str)->windows::core::Result<IDWriteTextFormat> {
    let name:Vec<u16>=family.encode_utf16().chain(Some(0)).collect();let lang:Vec<u16>=locale.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let fmt = dwrite.CreateTextFormat(
            windows::core::PCWSTR(name.as_ptr()),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            windows::core::PCWSTR(lang.as_ptr()),
        )?;
        let _ = fmt.SetTextAlignment(align);
        let _ = fmt.SetParagraphAlignment(if center_v {
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER
        } else {
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR
        });
        let _ = fmt.SetWordWrapping(if wrap {
            DWRITE_WORD_WRAPPING_WRAP
        } else {
            DWRITE_WORD_WRAPPING_NO_WRAP
        });
        if !wrap {
            let sign = dwrite.CreateEllipsisTrimmingSign(&fmt)?;
            let _ = fmt.SetTrimming(
                &DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                },
                &sign,
            );
        }
        Ok(fmt)
    }
}
