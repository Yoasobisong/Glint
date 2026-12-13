use glint_core::{Color4, ThemeKind};
use glint_render::glass::{DropletOrbUniform, GlassDrawParams, GlassPipeline};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION,
    D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_IMMUTABLE,
    D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
    ID3D11ShaderResourceView, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};

fn create_offscreen_device() -> (ID3D11Device, ID3D11DeviceContext) {
    let levels = [D3D_FEATURE_LEVEL_11_0];
    let mut dev = None;
    let mut ctx = None;
    let res = unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            None,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )
    };
    if res.is_err() {
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                Some(&mut ctx),
            )
            .expect("D3D11 WARP fallback device");
        }
    }
    (dev.unwrap(), ctx.unwrap())
}

fn render_offscreen(
    w: u32,
    h: u32,
    bg_bgra: Option<&[u8]>,
    params: &GlassDrawParams,
) -> Vec<u8> {
    let (device, ctx) = create_offscreen_device();
    let pipeline = GlassPipeline::new(&device).expect("compile/load GlassPipeline");

    let rt_desc = D3D11_TEXTURE2D_DESC {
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
        BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
        ..Default::default()
    };
    let mut rt_tex: Option<ID3D11Texture2D> = None;
    let mut rtv = None;
    unsafe {
        device
            .CreateTexture2D(&rt_desc, None, Some(&mut rt_tex))
            .unwrap();
        let rt_tex = rt_tex.unwrap();
        device
            .CreateRenderTargetView(&rt_tex, None, Some(&mut rtv))
            .unwrap();

        let bg_srv: Option<ID3D11ShaderResourceView> = bg_bgra.map(|bytes| {
            let bg_desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_IMMUTABLE,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                ..Default::default()
            };
            let init = D3D11_SUBRESOURCE_DATA {
                pSysMem: bytes.as_ptr() as *const _,
                SysMemPitch: w * 4,
                SysMemSlicePitch: 0,
            };
            let mut tex = None;
            device
                .CreateTexture2D(&bg_desc, Some(&init), Some(&mut tex))
                .unwrap();
            let mut srv = None;
            device
                .CreateShaderResourceView(&tex.unwrap(), None, Some(&mut srv))
                .unwrap();
            srv.unwrap()
        });

        pipeline.draw(&ctx, rtv.as_ref().unwrap(), bg_srv.as_ref(), params);

        let stg_desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..Default::default()
        };
        let mut stg = None;
        device
            .CreateTexture2D(&stg_desc, None, Some(&mut stg))
            .unwrap();
        let stg = stg.unwrap();
        ctx.CopyResource(&stg, &rt_tex);

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&stg, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            .unwrap();
        let mut out = vec![0u8; (w * h * 4) as usize];
        for row in 0..h as usize {
            let src = std::slice::from_raw_parts(
                (mapped.pData as *const u8).add(row * mapped.RowPitch as usize),
                (w * 4) as usize,
            );
            out[row * (w as usize * 4)..(row + 1) * (w as usize * 4)].copy_from_slice(src);
        }
        ctx.Unmap(&stg, 0);
        out
    }
}

fn px(buf: &[u8], w: u32, x: u32, y: u32) -> (u8, u8, u8, u8) {
    let i = ((y * w + x) * 4) as usize;
    // BGRA -> (R, G, B, A)
    (buf[i + 2], buf[i + 1], buf[i], buf[i + 3])
}

fn default_glass_params(w: u32, h: u32, tall: f32) -> GlassDrawParams {
    let pal = ThemeKind::Glass.palette();
    GlassDrawParams {
        canvas_w_px: w as f32,
        canvas_h_px: h as f32,
        dpi_scale: 1.0,
        tall_factor: tall,
        time_sec: 0.0,
        rect_left_px: 40.0,
        rect_top_px: 30.0,
        rect_w_px: (w - 80) as f32,
        rect_h_px: (h - 60) as f32,
        radius_top_px: 22.0,
        radius_bot_px: 22.0,
        shoulder_px: 0.0,
        refraction_mix: 1.0,
        is_glass: true,
        is_light: false,
        shadow_opacity: 0.0,
        surface_top: pal.surface_top,
        surface_bot: pal.surface_bottom,
        rim_color: pal.rim,
        ripples: [[0.0; 4]; 2],
        orbs: [DropletOrbUniform::default(); 3],
        effects: glint_render::GlassEffects::default(),
    }
}

#[test]
fn glass_shader_clips_cleanly_with_zero_corner_leaks() {
    let (w, h) = (320, 200);
    let white_bg = vec![255u8; (w * h * 4) as usize];
    let params = default_glass_params(w, h, 1.0);
    let out = render_offscreen(w, h, Some(&white_bg), &params);

    // Far outside and right outside the rounded corner must have alpha == 0
    assert_eq!(px(&out, w, 5, 5).3, 0);
    assert_eq!(px(&out, w, 41, 31).3, 0, "rounded top-left corner must not leak");
    assert_eq!(px(&out, w, w - 42, h - 32).3, 0, "rounded bottom-right corner must not leak");
    // Center of glass must be opaque-composited over backdrop
    assert!(px(&out, w, w / 2, h / 2).3 > 240);
}

#[test]
fn glass_shader_smoked_obsidian_top_dissolves_smoothly_to_crystal_bottom() {
    let (w, h) = (320, 260);
    let white_bg = vec![255u8; (w * h * 4) as usize];
    let params = default_glass_params(w, h, 1.0);
    let out = render_offscreen(w, h, Some(&white_bg), &params);

    let cx = w / 2;
    let top_r = px(&out, w, cx, 42).0;
    let mid_r = px(&out, w, cx, 130).0;
    let bot_r = px(&out, w, cx, h - 42).0;
    assert!(top_r < 35, "upper obsidian zone must stay dark, got {top_r}");
    assert!(bot_r > 180, "lower crystal zone must let white desktop shine through, got {bot_r}");
    assert!(top_r <= mid_r && mid_r <= bot_r, "smoke transition must be monotone: {top_r} <= {mid_r} <= {bot_r}");
}

#[test]
fn glass_shader_bends_monochrome_stripes_with_real_rgb_chromatic_dispersion() {
    let (w, h) = (320, 220);
    let mut stripes = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let v = if (x / 10) % 2 == 0 { 255u8 } else { 0u8 };
            let i = ((y * w + x) * 4) as usize;
            stripes[i] = v;
            stripes[i + 1] = v;
            stripes[i + 2] = v;
            stripes[i + 3] = 255;
        }
    }
    let params = default_glass_params(w, h, 1.0);
    let out = render_offscreen(w, h, Some(&stripes), &params);

    // Inspect curved lower bevel region for real chromatic prism separation |R - B|
    let mut max_chroma_sep: i32 = 0;
    for y in (h - 60)..(h - 32) {
        for x in 46..(w - 46) {
            let (r, _g, b, a) = px(&out, w, x, y);
            if a > 200 {
                max_chroma_sep = max_chroma_sep.max((r as i32 - b as i32).abs());
            }
        }
    }
    assert!(
        max_chroma_sep >= 18,
        "expected real RGB chromatic dispersion along bevel, got max |R-B| = {max_chroma_sep}"
    );
}

#[test]
fn glass_shader_bottom_only_fresnel_rim_has_zero_top_white_ring() {
    let (w, h) = (320, 220);
    let dark_bg = vec![0u8; (w * h * 4) as usize];
    let params = default_glass_params(w, h, 1.0);
    let out = render_offscreen(w, h, Some(&dark_bg), &params);

    let cx = w / 2;
    let top_edge = px(&out, w, cx, 30);
    let bot_edge = px(&out, w, cx, h - 31);
    assert!(
        top_edge.0 < 20,
        "top edge must have ZERO white wireframe ring, got R={}",
        top_edge.0
    );
    assert!(
        bot_edge.0 > 60,
        "bottom curved lip must show grazing crystal Fresnel catchlight, got R={}",
        bot_edge.0
    );
}

#[test]
fn glass_shader_click_ripple_distorts_surface_without_leaking_corners() {
    let (w, h) = (320, 220);
    let mut stripes = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let v = if ((x + y) / 12) % 2 == 0 { 240u8 } else { 20u8 };
            let i = ((y * w + x) * 4) as usize;
            stripes[i] = v;
            stripes[i + 1] = v;
            stripes[i + 2] = v;
            stripes[i + 3] = 255;
        }
    }
    let calm_params = default_glass_params(w, h, 1.0);
    let calm = render_offscreen(w, h, Some(&stripes), &calm_params);

    let mut rip_params = default_glass_params(w, h, 1.0);
    rip_params.ripples[0] = [0.5, 0.55, 0.28, 0.85];
    let rippled = render_offscreen(w, h, Some(&stripes), &rip_params);

    // Corners still zero leak
    assert_eq!(px(&rippled, w, 41, 31).3, 0);
    // Interior pixels visibly displaced by physical Mexican-hat wave
    let mut diff_pixels = 0usize;
    for y in 50..(h - 40) {
        for x in 60..(w - 60) {
            let a = px(&calm, w, x, y);
            let b = px(&rippled, w, x, y);
            if (a.0 as i32 - b.0 as i32).abs() >= 10 {
                diff_pixels += 1;
            }
        }
    }
    assert!(
        diff_pixels > 400,
        "click ripple must visibly refract glass interior, only {diff_pixels} pixels changed"
    );
}

#[test]
fn solid_dark_and_light_themes_render_clean_surfaces() {
    let (w, h) = (260, 140);
    let dark_pal = ThemeKind::Dark.palette();
    let dark_params = GlassDrawParams {
        canvas_w_px: w as f32,
        canvas_h_px: h as f32,
        dpi_scale: 1.0,
        tall_factor: 0.0,
        time_sec: 0.0,
        rect_left_px: 20.0,
        rect_top_px: 20.0,
        rect_w_px: 220.0,
        rect_h_px: 100.0,
        radius_top_px: 18.0,
        radius_bot_px: 18.0,
        shoulder_px: 0.0,
        refraction_mix: 0.0,
        is_glass: false,
        is_light: false,
        shadow_opacity: 0.0,
        surface_top: dark_pal.surface_top,
        surface_bot: dark_pal.surface_bottom,
        rim_color: dark_pal.rim,
        ripples: [[0.0; 4]; 2],
        orbs: [DropletOrbUniform::default(); 3],
        effects: glint_render::GlassEffects::default(),
    };
    let dark = render_offscreen(w, h, None, &dark_params);
    let dc = px(&dark, w, w / 2, h / 2);
    assert!(dc.0 < 10 && dc.3 > 240);

    let light_pal = ThemeKind::Light.palette();
    let mut light_params = dark_params;
    light_params.is_light = true;
    light_params.surface_top = light_pal.surface_top;
    light_params.surface_bot = light_pal.surface_bottom;
    light_params.rim_color = Color4::rgba(0.0, 0.0, 0.0, 0.12);
    let light = render_offscreen(w, h, None, &light_params);
    let lc = px(&light, w, w / 2, h / 2);
    assert!(lc.0 > 220 && lc.3 > 235);
}

#[test]
fn independent_spherical_agent_orbs_refract_with_rgb_dispersion_and_clear_gap() {
    let (w, h) = (360, 120);
    let mut stripes = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let v = if (x / 6) % 2 == 0 { 255u8 } else { 0u8 };
            let i = ((y * w + x) * 4) as usize;
            stripes[i] = v;
            stripes[i + 1] = v;
            stripes[i + 2] = v;
            stripes[i + 3] = 255;
        }
    }
    let pal = ThemeKind::Glass.palette();
    let mut params = GlassDrawParams {
        canvas_w_px: w as f32,
        canvas_h_px: h as f32,
        dpi_scale: 1.0,
        tall_factor: 0.0,
        time_sec: 0.0,
        rect_left_px: 20.0,
        rect_top_px: 40.0,
        rect_w_px: 180.0,
        rect_h_px: 34.0,
        radius_top_px: 17.0,
        radius_bot_px: 17.0,
        shoulder_px: 0.0,
        refraction_mix: 1.0,
        is_glass: true,
        is_light: false,
        shadow_opacity: 0.0,
        surface_top: pal.surface_top,
        surface_bot: pal.surface_bottom,
        rim_color: pal.rim,
        ripples: [[0.0; 4]; 2],
        orbs: [DropletOrbUniform::default(); 3],
        effects: glint_render::GlassEffects::default(),
    };
    // Two independent circular orbs spaced 41px apart (radius 16.5 -> 8px clear gap)
    params.orbs[0] = DropletOrbUniform {
        cx_px: 225.0,
        cy_px: 57.0,
        radius_px: 16.5,
        alpha: 1.0,
        r: 0.35,
        g: 0.65,
        b: 1.0,
        pulse: 0.5,
    };
    params.orbs[1] = DropletOrbUniform {
        cx_px: 266.0,
        cy_px: 57.0,
        radius_px: 16.5,
        alpha: 1.0,
        r: 0.60,
        g: 0.85,
        b: 0.68,
        pulse: 0.5,
    };
    let out = render_offscreen(w, h, Some(&stripes), &params);

    // Center of both orbs must be rendered
    assert!(px(&out, w, 225, 57).3 > 220);
    assert!(px(&out, w, 266, 57).3 > 220);

    // Midpoint gap between orb 0 and orb 1 (x = 245, y = 57) must NOT have solid stadium backing
    assert!(
        px(&out, w, 245, 57).3 < 65,
        "independent orbs must stay separated without a solid stadium plate"
    );

    // Check real RGB chromatic dispersion inside orb 0's lower curved crystal hemisphere
    let mut max_sep = 0i32;
    for y in 57..73 {
        for x in 210..240 {
            let (r, _g, b, a) = px(&out, w, x, y);
            if a > 200 {
                max_sep = max_sep.max((r as i32 - b as i32).abs());
            }
        }
    }
    assert!(
        max_sep >= 14,
        "expected spherical RGB dispersion inside Agent droplet orb, got max |R-B| = {max_sep}"
    );
}

#[test]
fn concave_notch_shoulders_flare_outward_at_top_bezel() {
    let (w, h) = (320, 120);
    let dark_pal = ThemeKind::Dark.palette();
    let params = GlassDrawParams {
        canvas_w_px: w as f32,
        canvas_h_px: h as f32,
        dpi_scale: 1.0,
        tall_factor: 0.0,
        time_sec: 0.0,
        rect_left_px: 40.0,
        rect_top_px: 0.0,
        rect_w_px: 240.0,
        rect_h_px: 48.0,
        radius_top_px: 0.0,
        radius_bot_px: 14.0,
        shoulder_px: 16.0,
        refraction_mix: 0.0,
        is_glass: false,
        is_light: false,
        shadow_opacity: 0.0,
        surface_top: dark_pal.surface_top,
        surface_bot: dark_pal.surface_bottom,
        rim_color: dark_pal.rim,
        ripples: [[0.0; 4]; 2],
        orbs: [DropletOrbUniform::default(); 3],
        effects: glint_render::GlassEffects::default(),
    };
    let out = render_offscreen(w, h, None, &params);
    // Inside top-left outward-flaring shoulder (x = 52 < inner_left 56, y = 1) must be FILLED
    assert!(
        px(&out, w, 52, 1).3 > 180,
        "concave top-left shoulder spandrel must flare outward along y=0 bezel"
    );
    // Directly underneath that concave shoulder (x = 52, y = 24) must be OUTSIDE (alpha == 0)
    assert_eq!(
        px(&out, w, 52, 24).3,
        0,
        "region beneath concave shoulder must remain transparent"
    );
    // Main inner body (x = 70, y = 24) must be FILLED
    assert!(px(&out, w, 70, 24).3 > 220);
}

fn pattern_fixture()->GlassDrawParams {
    let c=Color4::from_hex(0x445566,1.0);
    GlassDrawParams{canvas_w_px:180.0,canvas_h_px:120.0,dpi_scale:1.0,tall_factor:0.0,time_sec:0.0,
        rect_left_px:20.0,rect_top_px:20.0,rect_w_px:140.0,rect_h_px:80.0,radius_top_px:20.0,radius_bot_px:20.0,
        shoulder_px:0.0,refraction_mix:0.0,is_glass:false,is_light:false,shadow_opacity:0.0,surface_top:c,surface_bot:c,
        rim_color:Color4::from_hex(0,0.0),ripples:[[0.0;4];2],orbs:[DropletOrbUniform::default();3],effects:glint_render::GlassEffects::default()}
}
#[test]
fn texture_is_inert_without_pixel_blocks() {
    let mut params=pattern_fixture();let baseline=render_offscreen(180,120,None,&params);
    params.effects.texture=0.12;assert_eq!(baseline,render_offscreen(180,120,None,&params));
}
#[test]
fn pixel_texture_is_clipped_and_stable_within_each_block() {
    let mut params=pattern_fixture();params.effects.pixel=4.0;params.effects.texture=0.12;
    let out=render_offscreen(180,120,None,&params);
    assert_eq!(px(&out,180,20,20).3,0);assert_eq!(px(&out,180,60,52).3,255);
    let cell=px(&out,180,60,52);for x in 61..64{assert_eq!(cell,px(&out,180,x,52));}
    let unique:std::collections::BTreeSet<_>=(48..124).step_by(4).map(|x|px(&out,180,x,52)).collect();assert!(unique.len()>4);
    for y in 0..120 {for x in 0..20 {assert_eq!(px(&out,180,x,y).3,0);}}
}

#[test]
fn liquid_sdf_merges_island_and_tethered_orb_into_smooth_concave_bridge() {
    let (w, h) = (320, 100);
    let dark_pal = ThemeKind::Dark.palette();
    let mut effects = glint_render::GlassEffects::from_palette(dark_pal, glint_core::ScreenEdge::Top, false);
    // Pill right edge = 20 + 186 = 206, cy = 50, pill R = 18.
    // Orb at cx = 223, r = 13 -> gap between pill cap (206) and orb left rim (210) is 4px (midpoint x = 208).
    effects.orb_liquid[0] = [1.08, 1.0 / 1.08, 3.6, 0.75];
    let mut params = GlassDrawParams {
        canvas_w_px: w as f32,
        canvas_h_px: h as f32,
        dpi_scale: 1.0,
        tall_factor: 0.0,
        time_sec: 0.25,
        rect_left_px: 20.0,
        rect_top_px: 32.0,
        rect_w_px: 186.0,
        rect_h_px: 36.0,
        radius_top_px: 18.0,
        radius_bot_px: 18.0,
        shoulder_px: 0.0,
        refraction_mix: 0.0,
        is_glass: false,
        is_light: false,
        shadow_opacity: 0.0,
        surface_top: dark_pal.surface_top,
        surface_bot: dark_pal.surface_bottom,
        rim_color: dark_pal.rim,
        ripples: [[0.0; 4]; 2],
        orbs: [DropletOrbUniform::default(); 3],
        effects,
    };
    params.orbs[0] = DropletOrbUniform {
        cx_px: 223.0,
        cy_px: 50.0,
        radius_px: 13.0,
        alpha: 1.0,
        r: 0.22,
        g: 0.60,
        b: 1.0,
        pulse: 0.0,
    };
    let fused = render_offscreen(w, h, None, &params);
    // Midpoint bridge (x = 208, y = 50) MUST be fused solidly by C2 sminCubic!
    assert!(
        px(&fused, w, 208, 50).3 > 200,
        "expected solid C2 liquid bridge at gap midpoint, got alpha={}",
        px(&fused, w, 208, 50).3
    );
    // Concave waist: above the neck at y = 50 - 12 = 38 must be transparent (waist < orb radius 13!)
    assert_eq!(
        px(&fused, w, 208, 38).3,
        0,
        "liquid bridge waist must stay concave and narrower than the orb"
    );
    // Orb center itself is filled and tinted with the agent accent
    assert!(px(&fused, w, 223, 50).3 > 220);

    // Dropping k_cubic to 0 snaps the liquid bridge cleanly!
    params.effects.orb_liquid[0][2] = 0.0;
    params.orbs[0].alpha = 0.0;
    let snapped = render_offscreen(w, h, None, &params);
    assert_eq!(px(&snapped, w, 208, 50).3, 0);
}
