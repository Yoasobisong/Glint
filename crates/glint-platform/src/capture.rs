use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BOX, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    ID3D11Device, ID3D11DeviceContext, ID3D11RenderTargetView, ID3D11ShaderResourceView, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, IDXGIAdapter,
    CreateDXGIFactory1, IDXGIFactory1, IDXGIDevice, IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{HMONITOR,MONITOR_DEFAULTTONEAREST,MonitorFromWindow};
use windows::core::Interface;

/// Topology only: select the GPU owning this window's monitor, without reading pixels.
pub fn adapter_for_window(hwnd:HWND)->Option<IDXGIAdapter> {
    unsafe{let monitor=MonitorFromWindow(hwnd,MONITOR_DEFAULTTONEAREST);let factory:IDXGIFactory1=CreateDXGIFactory1().ok()?;
        for i in 0..32{let Ok(adapter)=factory.EnumAdapters1(i)else{break;};
            for j in 0..32{let Ok(output)=adapter.EnumOutputs(j)else{break;};
                if output.GetDesc().is_ok_and(|d|d.AttachedToDesktop.as_bool()&&d.Monitor==monitor){return adapter.cast().ok();}
            }
        }None
    }
}
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
struct CopyRegion {left:u32,top:u32,dst_x:u32,dst_y:u32,width:u32,height:u32}
fn clip_region(x:i32,y:i32,size:(u32,u32),output:(i32,i32,u32,u32))->Option<CopyRegion> {
    let rel_x=x-output.0;let rel_y=y-output.1;let left=rel_x.max(0) as u32;let top=rel_y.max(0) as u32;
    let dst_x=(-rel_x).max(0) as u32;let dst_y=(-rel_y).max(0) as u32;
    let width=size.0.saturating_sub(dst_x).min(output.2.saturating_sub(left));let height=size.1.saturating_sub(dst_y).min(output.3.saturating_sub(top));
    (width>0&&height>0).then_some(CopyRegion{left,top,dst_x,dst_y,width,height})
}
fn desktop_dimensions_match(texture:(u32,u32),output:(u32,u32))->bool {texture==output&&texture.0>0&&texture.1>0}

/// Pure GPU-to-GPU desktop backdrop capture using DXGI Desktop Duplication.
/// Zero CPU readbacks, zero GDI BitBlt calls, <0.1 ms sub-region VRAM copy.
pub struct GpuBackdropCapture {
    monitor:Option<HMONITOR>,
    duplication: Option<IDXGIOutputDuplication>,
    output_left: i32,
    output_top: i32,
    output_width: u32,
    output_height: u32,

    backdrop_tex: Option<ID3D11Texture2D>,
    backdrop_srv: Option<ID3D11ShaderResourceView>,
    backdrop_rtv:Option<ID3D11RenderTargetView>,
    desktop_cache:Option<ID3D11Texture2D>,
    last_region:Option<(i32,i32,u32,u32)>,
    tex_width: u32,
    tex_height: u32,

    has_valid_frame: bool,
    last_init_attempt: Option<Instant>,
}

impl GpuBackdropCapture {
    pub fn new(_device: &ID3D11Device, _canvas_w: u32, _canvas_h: u32) -> Self {
        // Solid themes and hidden windows never need a backdrop texture.
        Self {
            monitor:None,
            duplication: None,
            output_left: 0,
            output_top: 0,
            output_width: 0,
            output_height: 0,
            backdrop_tex: None,
            backdrop_srv: None,
            backdrop_rtv:None,desktop_cache:None,last_region:None,
            tex_width: 0,
            tex_height: 0,
            has_valid_frame: false,
            last_init_attempt: None,
        }
    }
    pub fn for_window(device:&ID3D11Device,width:u32,height:u32,hwnd:HWND)->Self {
        let mut capture=Self::new(device,width,height);capture.monitor=Some(unsafe{MonitorFromWindow(hwnd,MONITOR_DEFAULTTONEAREST)});capture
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
    pub fn allocated_texture_bytes(&self)->u64 {self.tex_width as u64*self.tex_height as u64*4}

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
            BindFlags: (D3D11_BIND_SHADER_RESOURCE|D3D11_BIND_RENDER_TARGET).0 as u32,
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
        let mut rtv=None;unsafe{device.CreateRenderTargetView(&tex,None,Some(&mut rtv))?;}
        self.backdrop_tex = Some(tex);
        self.backdrop_srv = srv;
        self.backdrop_rtv=rtv;
        self.tex_width = w;
        self.tex_height = h;
        self.has_valid_frame = false;
        self.last_region=None;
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
        self.desktop_cache=None;self.last_region=None;self.has_valid_frame=false;

        unsafe {
            let Ok(dxgi_device): windows::core::Result<IDXGIDevice> = device.cast() else {
                return;
            };
            let Ok(adapter): windows::core::Result<IDXGIAdapter> = dxgi_device.GetAdapter() else {
                return;
            };
            let mut chosen=None;
            for i in 0..32{let Ok(output)=adapter.EnumOutputs(i)else{break;};
                if output.GetDesc().is_ok_and(|d|d.AttachedToDesktop.as_bool()&&self.monitor.is_none_or(|m|d.Monitor==m)){chosen=Some(output);break;}}
            let Some(output)=chosen else{return;};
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
        let Some(dup) = self.duplication.clone() else {
            return false;
        };

        unsafe {
            let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource: Option<IDXGIResource> = None;
            // Timeout = 0: strictly non-blocking so UI thread never stalls!
            match dup.AcquireNextFrame(0, &mut frame_info, &mut resource) {
                Ok(()) => {
                    let cached = if let Some(res) = resource {
                        if let Ok(desktop_tex) = res.cast::<ID3D11Texture2D>() {
                            let mut desc=D3D11_TEXTURE2D_DESC::default();desktop_tex.GetDesc(&mut desc);
                            if !desktop_dimensions_match((desc.Width,desc.Height),(self.output_width,self.output_height)) {
                                // Duplication exposes an unrotated texture for some portrait outputs.
                                // Use the material fallback rather than issuing an out-of-bounds copy.
                                self.desktop_cache=None;self.last_region=None;self.has_valid_frame=false;
                                let _=dup.ReleaseFrame();return false;
                            }
                            let needs=self.desktop_cache.as_ref().is_none_or(|cache|{let mut old=D3D11_TEXTURE2D_DESC::default();cache.GetDesc(&mut old);old.Width!=desc.Width||old.Height!=desc.Height||old.Format!=desc.Format});
                            if needs{desc.BindFlags=0;desc.CPUAccessFlags=0;desc.MiscFlags=0;desc.Usage=D3D11_USAGE_DEFAULT;
                                let mut cache=None;if device.CreateTexture2D(&desc,None,Some(&mut cache)).is_ok(){self.desktop_cache=cache;}}
                            if let Some(cache)=self.desktop_cache.as_ref(){context.CopyResource(cache,&desktop_tex);true}else{false}
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    let _ = dup.ReleaseFrame();
                    cached&&self.crop_cached(context,screen_x,screen_y,width,height)
                }
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                    // A static desktop has no new frame. Moving/resizing still recrops
                    // the last GPU frame instead of refracting the previous position.
                    if self.last_region!=Some((screen_x,screen_y,width,height)){self.crop_cached(context,screen_x,screen_y,width,height)}else{false}
                },
                Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => {
                    self.duplication = None;
                    self.has_valid_frame = false;
                    self.desktop_cache=None;self.last_region=None;
                    false
                }
                Err(_) => {
                    self.duplication = None;
                    self.has_valid_frame = false;
                    self.desktop_cache=None;self.last_region=None;
                    false
                }
            }
        }
    }

    fn crop_cached(&mut self,context:&ID3D11DeviceContext,x:i32,y:i32,width:u32,height:u32)->bool {
        let (Some(src),Some(dst),Some(rtv))=(&self.desktop_cache,&self.backdrop_tex,&self.backdrop_rtv)else{return false;};
        let mut desc=D3D11_TEXTURE2D_DESC::default();unsafe{src.GetDesc(&mut desc);}
        if !desktop_dimensions_match((desc.Width,desc.Height),(self.output_width,self.output_height)){self.has_valid_frame=false;self.last_region=None;return false;}
        let Some(copy)=clip_region(x,y,(width,height),(self.output_left,self.output_top,self.output_width,self.output_height))else{self.has_valid_frame=false;return false;};
        unsafe{context.ClearRenderTargetView(rtv,&[0.02,0.025,0.03,1.0]);
            let src_box=D3D11_BOX{left:copy.left,top:copy.top,front:0,right:copy.left+copy.width,bottom:copy.top+copy.height,back:1};
            context.CopySubresourceRegion(dst,0,copy.dst_x,copy.dst_y,0,src,0,Some(&src_box));}
        self.has_valid_frame=true;self.last_region=Some((x,y,width,height));true
    }

    pub fn invalidate(&mut self) {
        self.duplication = None;
        self.has_valid_frame = false;
        self.desktop_cache=None;self.last_region=None;self.last_init_attempt=None;
    }
    pub fn release(&mut self){self.invalidate();self.backdrop_tex=None;self.backdrop_srv=None;self.backdrop_rtv=None;self.tex_width=0;self.tex_height=0;}
}

#[cfg(test)]mod tests{
    use super::*;
    #[test]fn backdrop_texture_is_lazy_and_released_without_capturing_the_desktop(){
        use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
        use windows::Win32::Graphics::Direct3D11::{D3D11CreateDevice,D3D11_CREATE_DEVICE_BGRA_SUPPORT,D3D11_SDK_VERSION};
        let mut device=None;
        unsafe{D3D11CreateDevice(None,D3D_DRIVER_TYPE_WARP,None,D3D11_CREATE_DEVICE_BGRA_SUPPORT,None,D3D11_SDK_VERSION,Some(&mut device),None,None).unwrap();}
        let device=device.unwrap();let mut capture=GpuBackdropCapture::new(&device,1200,800);
        assert_eq!(capture.allocated_texture_bytes(),0);assert!(!capture.has_valid_frame());
        capture.ensure_texture(&device,1200,800).unwrap();assert_eq!(capture.allocated_texture_bytes(),3_840_000);
        capture.release();assert_eq!(capture.allocated_texture_bytes(),0);
        capture.ensure_texture(&device,640,480).unwrap();assert_eq!(capture.allocated_texture_bytes(),1_228_800);
        println!("Solid 1200 x 800 canvas: avoids 3,840,000 bytes of backdrop pixels; live glass can allocate again on demand");
    }
    #[test]fn rotated_or_stale_output_dimensions_cannot_issue_an_invalid_gpu_copy(){
        assert!(desktop_dimensions_match((1920,1080),(1920,1080)));
        assert!(!desktop_dimensions_match((1920,1080),(1080,1920)));
        assert!(!desktop_dimensions_match((2560,1440),(1920,1080)));
        assert!(!desktop_dimensions_match((0,0),(0,0)));
    }
    #[test]fn secondary_and_negative_monitor_origins_are_not_primary_crops(){
        let a=clip_region(2100,64,(300,200),(1920,0,2560,1440)).unwrap();assert_eq!((a.left,a.top,a.dst_x,a.width),(180,64,0,300));
        let b=clip_region(-2000,-100,(400,300),(-1920,0,1920,1080)).unwrap();assert_eq!((b.left,b.top,b.dst_x,b.dst_y,b.width,b.height),(0,0,80,100,320,200));
    }
    #[test]fn outside_regions_are_rejected_instead_of_copying_another_screen(){
        assert!(clip_region(100,100,(300,200),(1920,0,1920,1080)).is_none());
        let a=clip_region(3790,1040,(300,200),(1920,0,1920,1080)).unwrap();assert_eq!((a.width,a.height),(50,40));
    }
}
