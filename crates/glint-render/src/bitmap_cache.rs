//! Per-renderer immutable image cache. Reusing covers/icons avoids GPU uploads
//! on every frame of an expand/collapse animation.
use std::{cell::RefCell,hash::{Hash,Hasher},collections::hash_map::DefaultHasher};
use windows::Win32::Graphics::{Direct2D::{ID2D1DeviceContext,ID2D1Bitmap1,D2D1_BITMAP_PROPERTIES1},Direct2D::Common::D2D_SIZE_U};

struct Entry {size:(u32,u32),hash:u64,bytes:Vec<u8>,bitmap:ID2D1Bitmap1}
#[derive(Default)]
pub(crate) struct BitmapCache {entries:RefCell<Vec<Entry>>}
impl BitmapCache {
    pub fn bitmap(&self,d2d:&ID2D1DeviceContext,w:u32,h:u32,bytes:&[u8],props:&D2D1_BITMAP_PROPERTIES1)->windows::core::Result<ID2D1Bitmap1> {
        let mut hasher=DefaultHasher::new();bytes.hash(&mut hasher);let hash=hasher.finish();
        if let Some(entry)=self.entries.borrow().iter().find(|e|e.size==(w,h)&&e.hash==hash&&e.bytes==bytes){return Ok(entry.bitmap.clone());}
        let bitmap=unsafe{d2d.CreateBitmap(D2D_SIZE_U{width:w,height:h},Some(bytes.as_ptr().cast()),w*4,props)}?;
        if bytes.len()<=4*1024*1024 {
            let mut entries=self.entries.borrow_mut();
            while !entries.is_empty()&&(entries.len()>=16||entries.iter().map(|e|e.bytes.len()).sum::<usize>()+bytes.len()>4*1024*1024){entries.remove(0);}
            entries.push(Entry{size:(w,h),hash,bytes:bytes.to_vec(),bitmap:bitmap.clone()});
        }
        Ok(bitmap)
    }
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn immutable_pixels_reuse_the_bitmap_but_changed_pixels_get_a_new_one(){
        use windows::core::Interface;
        use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_PREMULTIPLIED,D2D1_PIXEL_FORMAT};
        let pal=glint_core::ThemeKind::Dark.palette();
        let params=crate::GlassDrawParams{canvas_w_px:64.0,canvas_h_px:64.0,dpi_scale:1.0,tall_factor:0.0,time_sec:0.0,rect_left_px:8.0,rect_top_px:8.0,rect_w_px:48.0,rect_h_px:32.0,radius_top_px:16.0,radius_bot_px:16.0,shoulder_px:0.0,refraction_mix:0.0,is_glass:false,is_light:false,shadow_opacity:0.0,surface_top:pal.surface_top,surface_bot:pal.surface_bottom,rim_color:pal.rim,ripples:[[0.0;4];2],orbs:[crate::DropletOrbUniform::default();3],effects:crate::GlassEffects::from_palette(pal,glint_core::ScreenEdge::Top,false)};
        crate::render_ui_offscreen(64,64,96,&params,|_,d,_|{
            let cache=BitmapCache::default();let props=D2D1_BITMAP_PROPERTIES1{pixelFormat:D2D1_PIXEL_FORMAT{format:windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,alphaMode:D2D1_ALPHA_MODE_PREMULTIPLIED},dpiX:96.0,dpiY:96.0,..Default::default()};
            let mut pixels=vec![255;16*16*4];let a=cache.bitmap(d,16,16,&pixels,&props).unwrap();let b=cache.bitmap(d,16,16,&pixels,&props).unwrap();assert_eq!(a.as_raw(),b.as_raw());
            pixels[0]=0;let c=cache.bitmap(d,16,16,&pixels,&props).unwrap();assert_ne!(a.as_raw(),c.as_raw());assert_eq!(cache.entries.borrow().len(),2);
        }).unwrap();
    }
}
