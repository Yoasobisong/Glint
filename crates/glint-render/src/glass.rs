use glint_core::Color4;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BLEND_DESC, D3D11_BUFFER_DESC, D3D11_COLOR_WRITE_ENABLE_ALL,
    D3D11_COMPARISON_NEVER, D3D11_CPU_ACCESS_WRITE, D3D11_CULL_NONE, D3D11_FILL_SOLID,
    D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_MAP_WRITE_DISCARD, D3D11_MAPPED_SUBRESOURCE,
    D3D11_RASTERIZER_DESC, D3D11_RENDER_TARGET_BLEND_DESC, D3D11_SAMPLER_DESC,
    D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_DYNAMIC, D3D11_VIEWPORT, ID3D11BlendState,
    ID3D11Buffer, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader, ID3D11RasterizerState,
    ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11VertexShader,
};

const VS_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/liquid_glass_vs.cso"));
const PS_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/liquid_glass_ps.cso"));

#[repr(C)]
#[derive(Clone, Copy)]
struct GlassUniforms {
    canvas: [f32; 4],      // (canvas_w_px, canvas_h_px, dpi_scale, tall_factor)
    rect: [f32; 4],        // (left_px, top_px, width_px, height_px)
    radii: [f32; 4],       // (r_top_px, r_bot_px, refraction_mix, has_backdrop)
    flags: [f32; 4],       // (is_glass, is_light, shadow_opacity, time_sec)
    surface_top: [f32; 4], // RGBA
    surface_bot: [f32; 4], // RGBA
    rim_color: [f32; 4],   // RGBA
    ripple0: [f32; 4],     // (origin_u, origin_v, front, amp)
    ripple1: [f32; 4],
    orbs: [[f32; 4]; 3],      // (cx_px, cy_px, radius_px, alpha)
    orb_cols: [[f32; 4]; 3],  // (r, g, b, pulse)
    shape: [f32; 4],          // (shoulder_px, 0, 0, 0)
    effects: [f32; 4],        // (rim DIP, shadow blur DIP, shadow depth DIP, scanline alpha)
    shadow_color: [f32; 4],
    pattern: [f32; 4],         // (pixel DIP, texture alpha, 0, 0)
    texture_ink: [f32; 4],
    orb_liquid: [[f32; 4]; 3], // (sx, sy, k_cubic_px, rim_glow)
    transfer: [f32; 4],        // (phase 0..4, progress 0..1, alpha 0..1, sheen 0..1)
}

#[derive(Clone, Copy, Default)]
pub struct DropletOrbUniform {
    pub cx_px: f32,
    pub cy_px: f32,
    pub radius_px: f32,
    pub alpha: f32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub pulse: f32,
}

pub struct GlassDrawParams {
    pub canvas_w_px: f32,
    pub canvas_h_px: f32,
    pub dpi_scale: f32,
    pub tall_factor: f32,
    pub time_sec: f32,
    pub rect_left_px: f32,
    pub rect_top_px: f32,
    pub rect_w_px: f32,
    pub rect_h_px: f32,
    pub radius_top_px: f32,
    pub radius_bot_px: f32,
    pub shoulder_px: f32,
    pub refraction_mix: f32,
    pub is_glass: bool,
    pub is_light: bool,
    pub shadow_opacity: f32,
    pub surface_top: Color4,
    pub surface_bot: Color4,
    pub rim_color: Color4,
    pub ripples: [[f32; 4]; 2],
    pub orbs: [DropletOrbUniform; 3],
    pub effects: GlassEffects,
}

#[derive(Clone, Copy)]
pub struct GlassEffects {
    pub edge: glint_core::ScreenEdge,
    pub rim_width: f32,
    pub shadow_blur: f32,
    pub shadow_depth: f32,
    pub scanlines: f32,
    pub surface_opacity: f32,
    pub shadow_color: Color4,
    pub pixel: f32,
    pub texture: f32,
    pub texture_ink: Color4,
    /// Per-orb liquid C2-SDF bridge parameters: `[sx, sy, k_cubic_px, rim_glow]`.
    pub orb_liquid: [[f32; 4]; 3],
    /// LocalSend GPU liquid conduit parameters: `[phase 0..4, progress 0..1, alpha 0..1, sheen 0..1]`.
    pub transfer: [f32; 4],
}
impl GlassEffects {
    pub fn from_palette(p: glint_core::ThemePalette, edge: glint_core::ScreenEdge, glass: bool) -> Self {
        Self { edge, rim_width: p.rim_width, shadow_blur: p.shadow_blur, shadow_depth: p.shadow_depth,
            scanlines: p.scanlines, surface_opacity: if glass {(p.surface_top.a/0.96).clamp(0.0,1.0)}else{1.0}, shadow_color:p.shadow,
            pixel:p.pixel,texture:p.texture,texture_ink:p.text_primary,
            orb_liquid: [[1.0, 1.0, 0.0, 0.0]; 3],
            transfer: [0.0; 4] }
    }
}
impl Default for GlassEffects {
    fn default() -> Self { Self::from_palette(glint_core::ThemeKind::Dark.palette(), glint_core::ScreenEdge::Top, false) }
}

pub struct GlassPipeline {
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    cb: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    rasterizer: ID3D11RasterizerState,
    blend: ID3D11BlendState,
}

impl GlassPipeline {
    pub fn new(device: &ID3D11Device) -> windows::core::Result<Self> {
        unsafe {
            let mut vs = None;
            device.CreateVertexShader(VS_BYTES, None, Some(&mut vs))?;
            let mut ps = None;
            device.CreatePixelShader(PS_BYTES, None, Some(&mut ps))?;

            let cb_desc = D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of::<GlassUniforms>() as u32,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                ..Default::default()
            };
            let mut cb = None;
            device.CreateBuffer(&cb_desc, None, Some(&mut cb))?;

            let samp_desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            let mut sampler = None;
            device.CreateSamplerState(&samp_desc, Some(&mut sampler))?;

            let rs_desc = D3D11_RASTERIZER_DESC {
                FillMode: D3D11_FILL_SOLID,
                CullMode: D3D11_CULL_NONE,
                DepthClipEnable: false.into(),
                ScissorEnable: true.into(),
                ..Default::default()
            };
            let mut rasterizer = None;
            device.CreateRasterizerState(&rs_desc, Some(&mut rasterizer))?;

            let mut blend_desc = D3D11_BLEND_DESC::default();
            blend_desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: false.into(),
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
                ..Default::default()
            };
            let mut blend = None;
            device.CreateBlendState(&blend_desc, Some(&mut blend))?;

            Ok(Self {
                vs: vs.unwrap(),
                ps: ps.unwrap(),
                cb: cb.unwrap(),
                sampler: sampler.unwrap(),
                rasterizer: rasterizer.unwrap(),
                blend: blend.unwrap(),
            })
        }
    }

    pub fn draw(
        &self,
        context: &ID3D11DeviceContext,
        rtv: &ID3D11RenderTargetView,
        backdrop_srv: Option<&ID3D11ShaderResourceView>,
        params: &GlassDrawParams,
    ) {
        let uniforms = GlassUniforms {
            canvas: [
                params.canvas_w_px,
                params.canvas_h_px,
                params.dpi_scale,
                params.tall_factor,
            ],
            rect: [
                params.rect_left_px,
                params.rect_top_px,
                params.rect_w_px,
                params.rect_h_px,
            ],
            radii: [
                params.radius_top_px,
                params.radius_bot_px,
                params.refraction_mix,
                if backdrop_srv.is_some() { 1.0 } else { 0.0 },
            ],
            flags: [
                if params.is_glass { 1.0 } else { 0.0 },
                if params.is_light { 1.0 } else { 0.0 },
                params.shadow_opacity,
                params.time_sec,
            ],
            surface_top: params.surface_top.to_array(),
            surface_bot: params.surface_bot.to_array(),
            rim_color: params.rim_color.to_array(),
            ripple0: params.ripples[0],
            ripple1: params.ripples[1],
            orbs: [
                [params.orbs[0].cx_px, params.orbs[0].cy_px, params.orbs[0].radius_px, params.orbs[0].alpha],
                [params.orbs[1].cx_px, params.orbs[1].cy_px, params.orbs[1].radius_px, params.orbs[1].alpha],
                [params.orbs[2].cx_px, params.orbs[2].cy_px, params.orbs[2].radius_px, params.orbs[2].alpha],
            ],
            orb_cols: [
                [params.orbs[0].r, params.orbs[0].g, params.orbs[0].b, params.orbs[0].pulse],
                [params.orbs[1].r, params.orbs[1].g, params.orbs[1].b, params.orbs[1].pulse],
                [params.orbs[2].r, params.orbs[2].g, params.orbs[2].b, params.orbs[2].pulse],
            ],
            shape: [params.shoulder_px, params.effects.edge as u32 as f32, params.effects.surface_opacity, 0.0],
            effects: [params.effects.rim_width, params.effects.shadow_blur, params.effects.shadow_depth, params.effects.scanlines],
            shadow_color: params.effects.shadow_color.to_array(),
            pattern: [params.effects.pixel,params.effects.texture,0.0,0.0],
            texture_ink: params.effects.texture_ink.to_array(),
            orb_liquid: params.effects.orb_liquid,
            transfer: params.effects.transfer,
        };

        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if context
                .Map(&self.cb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
                .is_ok()
            {
                std::ptr::copy_nonoverlapping(
                    &uniforms as *const GlassUniforms as *const u8,
                    mapped.pData as *mut u8,
                    std::mem::size_of::<GlassUniforms>(),
                );
                context.Unmap(&self.cb, 0);
            }

            let clear = [0.0_f32; 4];
            context.ClearRenderTargetView(rtv, &clear);
            context.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            context.OMSetBlendState(&self.blend, None, 0xFFFF_FFFF);
            context.OMSetDepthStencilState(None, 0);
            context.RSSetState(&self.rasterizer);
            // Scissor the pixel shader tightly around the live island (+ shadow & shoulders) and
            // any active agent orbs so empty transparent canvas pixels incur zero shader cost.
            let scale = params.dpi_scale.max(0.5);
            let blur_px = if params.shadow_opacity > 0.001 {
                (params.effects.shadow_blur * scale).max(4.0) + 6.0
            } else {
                6.0
            };
            let depth_px = if params.shadow_opacity > 0.001 {
                (params.effects.shadow_depth.abs() * scale) + 4.0
            } else {
                0.0
            };
            let mut sx0 = params.rect_left_px - blur_px;
            let mut sy0 = params.rect_top_px - blur_px;
            let mut sx1 = params.rect_left_px + params.rect_w_px + blur_px;
            let mut sy1 = params.rect_top_px + params.rect_h_px + blur_px + depth_px;
            for (orb, liq) in params.orbs.iter().zip(params.effects.orb_liquid.iter()) {
                if (orb.alpha > 0.005 || liq[2] > 0.04) && orb.radius_px > 0.8 {
                    let stretch = liq[0].abs().max(liq[1].abs()).max(1.0);
                    let pad = orb.radius_px * stretch + liq[2].max(0.0) * 4.0 + 30.0 * scale;
                    sx0 = sx0.min(orb.cx_px - pad);
                    sy0 = sy0.min(orb.cy_px - pad);
                    sx1 = sx1.max(orb.cx_px + pad);
                    sy1 = sy1.max(orb.cy_px + pad);
                }
            }
            let cw = params.canvas_w_px.ceil() as i32;
            let ch = params.canvas_h_px.ceil() as i32;
            let scissor = RECT {
                left: (sx0.floor() as i32).clamp(0, cw),
                top: (sy0.floor() as i32).clamp(0, ch),
                right: (sx1.ceil() as i32).clamp(0, cw),
                bottom: (sy1.ceil() as i32).clamp(0, ch),
            };
            context.RSSetScissorRects(Some(&[scissor]));
            let vp = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: params.canvas_w_px,
                Height: params.canvas_h_px,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            context.RSSetViewports(Some(&[vp]));
            context.IASetInputLayout(None);
            context.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(&self.vs, None);
            context.GSSetShader(None, None);
            context.HSSetShader(None, None);
            context.DSSetShader(None, None);
            context.PSSetShader(&self.ps, None);
            context.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            context.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            if let Some(srv) = backdrop_srv {
                context.PSSetShaderResources(0, Some(&[Some(srv.clone())]));
            } else {
                context.PSSetShaderResources(0, Some(&[None]));
            }
            context.Draw(3, 0);
            context.RSSetScissorRects(None);
            context.PSSetShaderResources(0, Some(&[None]));
            context.OMSetRenderTargets(None, None);
        }
    }
}
