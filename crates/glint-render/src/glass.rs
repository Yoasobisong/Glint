use glint_core::Color4;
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
    canvas: [f32; 4],
    rect: [f32; 4],
    params: [f32; 4],
    surface_top: [f32; 4],
    surface_bot: [f32; 4],
    rim_top: [f32; 4],
    rim_bot: [f32; 4],
    ripples: [[f32; 4]; 3],
}

pub struct GlassDrawParams {
    pub canvas_w_px: f32,
    pub canvas_h_px: f32,
    pub dpi_scale: f32,
    pub time_sec: f32,
    pub rect_left_px: f32,
    pub rect_top_px: f32,
    pub rect_w_px: f32,
    pub rect_h_px: f32,
    pub radius_px: f32,
    pub refraction_mix: f32,
    pub is_glass: bool,
    pub surface_top: Color4,
    pub surface_bot: Color4,
    pub rim_top: Color4,
    pub rim_bot: Color4,
    pub ripples: [[f32; 4]; 3],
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
                ScissorEnable: false.into(),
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
                params.time_sec,
            ],
            rect: [
                params.rect_left_px,
                params.rect_top_px,
                params.rect_w_px,
                params.rect_h_px,
            ],
            params: [
                params.radius_px,
                params.refraction_mix,
                if backdrop_srv.is_some() { 1.0 } else { 0.0 },
                if params.is_glass { 1.0 } else { 0.0 },
            ],
            surface_top: params.surface_top.to_array(),
            surface_bot: params.surface_bot.to_array(),
            rim_top: params.rim_top.to_array(),
            rim_bot: params.rim_bot.to_array(),
            ripples: params.ripples,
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

            // Reset all D3D11 pipeline state cleanly (Direct2D mutates shared device context state!)
            let clear = [0.0_f32; 4];
            context.ClearRenderTargetView(rtv, &clear);
            context.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            context.OMSetBlendState(&self.blend, None, 0xFFFF_FFFF);
            context.OMSetDepthStencilState(None, 0);
            context.RSSetState(&self.rasterizer);
            context.RSSetScissorRects(None);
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
            // Unbind SRV & RTV cleanly before Direct2D draws on the same back buffer
            context.PSSetShaderResources(0, Some(&[None]));
            context.OMSetRenderTargets(None, None);
        }
    }
}
