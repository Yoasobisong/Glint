use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_SHADER_RESOURCE, D3D11_BOX, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    ID3D11Device, ID3D11DeviceContext, ID3D11ShaderResourceView, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, IDXGIAdapter,
    IDXGIDevice, IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource,
};
use windows::core::Interface;

/// Pure GPU-to-GPU desktop backdrop capture using DXGI Desktop Duplication.
/// Zero CPU readbacks, zero GDI BitBlt calls, <0.1 ms sub-region VRAM copy.
pub struct GpuBackdropCapture {
    duplication: Option<IDXGIOutputDuplication>,
    output_left: i32,
    output_top: i32,
    output_width: u32,
    output_height: u32,

    backdrop_tex: Option<ID3D11Texture2D>,
    backdrop_srv: Option<ID3D11ShaderResourceView>,
    tex_width: u32,
    tex_height: u32,

    has_valid_frame: bool,
    last_init_attempt: Option<Instant>,
}

impl GpuBackdropCapture {
    pub fn new(device: &ID3D11Device, canvas_w: u32, canvas_h: u32) -> Self {
        let mut me = Self {
            duplication: None,
            output_left: 0,
            output_top: 0,
            output_width: 0,
            output_height: 0,
            backdrop_tex: None,
            backdrop_srv: None,
            tex_width: 0,
            tex_height: 0,
            has_valid_frame: false,
            last_init_attempt: None,
        };
        let _ = me.ensure_texture(device, canvas_w, canvas_h);
        me.try_init_duplication(device);
        me
    }

    pub fn srv(&self) -> Option<&ID3D11ShaderResourceView> {
        if self.has_valid_frame {
            self.backdrop_srv.as_ref()
        } else {
            None
        }
    }

    pub fn has_valid_frame(&self) -> bool {
        self.has_valid_frame && self.backdrop_srv.is_some()
    }

    pub fn ensure_texture(
        &mut self,
        device: &ID3D11Device,
        width: u32,
        height: u32,
    ) -> windows::core::Result<()> {
        let w = width.max(16);
        let h = height.max(16);
        if self.tex_width == w && self.tex_height == h && self.backdrop_tex.is_some() {
            return Ok(());
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut tex = None;
        unsafe {
            device.CreateTexture2D(&desc, None, Some(&mut tex))?;
        }
        let tex = tex.unwrap();
        let mut srv = None;
        unsafe {
            device.CreateShaderResourceView(&tex, None, Some(&mut srv))?;
        }
        self.backdrop_tex = Some(tex);
        self.backdrop_srv = srv;
        self.tex_width = w;
        self.tex_height = h;
        self.has_valid_frame = false;
        Ok(())
    }

    fn try_init_duplication(&mut self, device: &ID3D11Device) {
        if let Some(last) = self.last_init_attempt {
            if last.elapsed() < Duration::from_millis(600) {
                return;
            }
        }
        self.last_init_attempt = Some(Instant::now());
        self.duplication = None;

        unsafe {
            let Ok(dxgi_device): windows::core::Result<IDXGIDevice> = device.cast() else {
                return;
            };
            let Ok(adapter): windows::core::Result<IDXGIAdapter> = dxgi_device.GetAdapter() else {
                return;
            };
            let Ok(output) = adapter.EnumOutputs(0) else {
                return;
            };
            let Ok(desc) = output.GetDesc() else {
                return;
            };
            let Ok(output1): windows::core::Result<IDXGIOutput1> = output.cast() else {
                return;
            };
            let Ok(dup) = output1.DuplicateOutput(device) else {
                return;
            };
            self.output_left = desc.DesktopCoordinates.left;
            self.output_top = desc.DesktopCoordinates.top;
            self.output_width =
                (desc.DesktopCoordinates.right - desc.DesktopCoordinates.left).max(1) as u32;
            self.output_height =
                (desc.DesktopCoordinates.bottom - desc.DesktopCoordinates.top).max(1) as u32;
            self.duplication = Some(dup);
        }
    }

    /// Non-blocking refresh of the island bounding region from the live GPU desktop surface.
    /// Returns `true` if a fresh desktop frame was copied into VRAM.
    pub fn refresh_region(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        screen_x: i32,
        screen_y: i32,
        width: u32,
        height: u32,
    ) -> bool {
        if self.ensure_texture(device, width, height).is_err() {
            return false;
        }
        if self.duplication.is_none() {
            self.try_init_duplication(device);
        }
        let Some(dup) = self.duplication.as_ref() else {
            return false;
        };
        let Some(dst_tex) = self.backdrop_tex.as_ref() else {
            return false;
        };

        unsafe {
            let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource: Option<IDXGIResource> = None;
            // Timeout = 0: strictly non-blocking so UI thread never stalls!
            match dup.AcquireNextFrame(0, &mut frame_info, &mut resource) {
                Ok(()) => {
                    let copied = if let Some(res) = resource {
                        if let Ok(desktop_tex) = res.cast::<ID3D11Texture2D>() {
                            let rel_x = screen_x - self.output_left;
                            let rel_y = screen_y - self.output_top;
                            let src_left = rel_x.max(0) as u32;
                            let src_top = rel_y.max(0) as u32;
                            let dst_x = (-rel_x).max(0) as u32;
                            let dst_y = (-rel_y).max(0) as u32;
                            let copy_w = width
                                .saturating_sub(dst_x)
                                .min(self.output_width.saturating_sub(src_left));
                            let copy_h = height
                                .saturating_sub(dst_y)
                                .min(self.output_height.saturating_sub(src_top));
                            if copy_w > 0 && copy_h > 0 {
                                let src_box = D3D11_BOX {
                                    left: src_left,
                                    top: src_top,
                                    front: 0,
                                    right: src_left + copy_w,
                                    bottom: src_top + copy_h,
                                    back: 1,
                                };
                                context.CopySubresourceRegion(
                                    dst_tex,
                                    0,
                                    dst_x,
                                    dst_y,
                                    0,
                                    &desktop_tex,
                                    0,
                                    Some(&src_box),
                                );
                                self.has_valid_frame = true;
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    let _ = dup.ReleaseFrame();
                    copied
                }
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => false,
                Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => {
                    self.duplication = None;
                    self.has_valid_frame = false;
                    false
                }
                Err(_) => {
                    self.duplication = None;
                    self.has_valid_frame = false;
                    false
                }
            }
        }
    }

    pub fn invalidate(&mut self) {
        self.duplication = None;
        self.has_valid_frame = false;
    }
}
