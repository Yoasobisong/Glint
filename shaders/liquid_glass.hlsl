// Glint Optical Liquid Glass + Physical 2-Wave Capillary Ripple Shader (D3D11 SM 5.0)
// Faithfully ports BrimDeck's LiquidRefraction.hlsl + WaterRipple.hlsl + GlassPaint.cs
// onto zero-CPU-copy GPU-to-GPU DXGI Desktop Duplication + DirectComposition.

cbuffer GlassUniforms : register(b0)
{
    float4 u_canvas;        // (canvas_w_px, canvas_h_px, dpi_scale, tall_factor 0..1)
    float4 u_rect;          // (left_px, top_px, width_px, height_px)
    float4 u_radii;         // (r_top_px, r_bot_px, refraction_mix, has_backdrop)
    float4 u_flags;         // (is_glass, is_light, shadow_opacity, time_sec)
    float4 u_surface_top;   // RGBA tint
    float4 u_surface_bot;   // RGBA tint
    float4 u_rim_color;     // Solid/light rim RGBA
    float4 u_ripple0;       // (origin_u, origin_v, front, amp)
    float4 u_ripple1;       // (origin_u, origin_v, front, amp)
};

Texture2D u_backdrop : register(t0);
SamplerState u_sampler : register(s0);

struct VSOut
{
    float4 pos : SV_Position;
    float2 uv  : TEXCOORD0;
};

// Clockwise full-screen triangle in D3D11 NDC (zero vertex buffer)
VSOut VSMain(uint vid : SV_VertexID)
{
    VSOut o;
    float2 pos = float2((vid == 1) ? 3.0 : -1.0, (vid == 2) ? -3.0 : 1.0);
    o.pos = float4(pos, 0.0, 1.0);
    o.uv = float2(pos.x * 0.5 + 0.5, 0.5 - pos.y * 0.5);
    return o;
}

// BrimDeck exact Smoke(y, tall) curve:
// - Compact (tall=0): 0.96 velvety obsidian -> 0.16 crystal-clear transparent glass at bottom
// - Expanded (tall=1): 0.95 obsidian top 40% -> 0.08 crystal-clear transparent glass at bottom
float brimdeckSmoke(float y, float tall)
{
    float yy = saturate(y);
    float topA = 0.96 - 0.01 * tall;
    float startY = 0.22 + 0.18 * tall;
    float footA = 0.16 - 0.08 * tall;
    float feather = pow(saturate((yy - startY) / max(1.0 - startY, 0.01)), 1.65 - 0.05 * tall);
    return topA + (footA - topA) * feather;
}

float4 PSMain(VSOut i) : SV_Target
{
    float2 canvas = max(u_canvas.xy, float2(1.0, 1.0));
    float scale = max(u_canvas.z, 1.0);
    float tall = saturate(u_canvas.w);
    float2 px = i.uv * canvas;

    float2 rect_pos = u_rect.xy;
    float2 rect_size = max(u_rect.zw, float2(2.0, 2.0));
    float2 half_size = rect_size * 0.5;
    float2 p_local = px - rect_pos;
    float2 q = p_local - half_size;

    // Asymmetric top/bottom corner radius (supports both floating capsule & top-edge notch)
    float rad = (q.y > 0.0) ? u_radii.y : u_radii.x;
    rad = clamp(rad, 0.0, min(half_size.x, half_size.y));

    float2 d = abs(q) - (half_size - rad);
    float2 posD = max(d, 0.0);
    float outLen = length(posD);
    float sd = min(max(d.x, d.y), 0.0) + outLen - rad;

    // Soft ambient drop shadow outside the shell (matches BrimDeck shadowBlur=20, shadowDepth=5)
    if (sd > 0.85)
    {
        if (u_flags.z <= 0.001)
            discard;
        float2 qs = q - float2(0.0, 4.0 * scale);
        float rads = (qs.y > 0.0) ? u_radii.y : u_radii.x;
        rads = clamp(rads, 0.0, min(half_size.x, half_size.y));
        float2 ds = abs(qs) - (half_size - rads);
        float sds = min(max(ds.x, ds.y), 0.0) + length(max(ds, 0.0)) - rads;
        float shadow_a = exp(-max(0.0, sds) / (11.0 * scale)) * u_flags.z;
        if (shadow_a < 0.002)
            discard;
        return float4(0.0, 0.0, 0.0, shadow_a);
    }

    float coverage = saturate((0.75 - sd) * 0.85);
    if (coverage <= 0.001)
        discard;

    float2 local_uv = saturate(p_local / rect_size);
    float ny = local_uv.y;
    float aspect = rect_size.x / max(rect_size.y, 1.0);

    // Physical 2-wave Mexican-hat capillary water ripple (click-ONLY!)
    float2 rip_vec = float2(0.0, 0.0);
    float rip_sum = 0.0;
    {
        if (u_ripple0.w > 0.001)
        {
            float2 d1 = (local_uv - u_ripple0.xy) * float2(aspect, 1.0);
            float r1Sq = dot(d1, d1) + 0.0004;
            float invR1 = rsqrt(r1Sq);
            float w1 = (r1Sq * invR1 - u_ripple0.z) * 13.0;
            float w1Sq = w1 * w1;
            float a1 = saturate(1.0 - w1Sq * 0.24);
            float s1 = (1.0 - w1Sq) * (a1 * a1) * u_ripple0.w;
            rip_vec += d1 * (invR1 * s1);
            rip_sum += s1;
        }
        if (u_ripple1.w > 0.001)
        {
            float2 d2 = (local_uv - u_ripple1.xy) * float2(aspect, 1.0);
            float r2Sq = dot(d2, d2) + 0.0004;
            float invR2 = rsqrt(r2Sq);
            float w2 = (r2Sq * invR2 - u_ripple1.z) * 13.0;
            float w2Sq = w2 * w2;
            float a2 = saturate(1.0 - w2Sq * 0.24);
            float s2 = (1.0 - w2Sq) * (a2 * a2) * u_ripple1.w;
            rip_vec += d2 * (invR2 * s2);
            rip_sum += s2;
        }
    }

    float is_glass = u_flags.x;
    float refraction_mix = saturate(u_radii.z);
    float has_backdrop = u_radii.w;

    float3 out_rgb;
    float out_a;

    if (is_glass > 0.5)
    {
        // Exact analytic outward normal (handles capsule, notch, expanded panel)
        float2 edgeN = (d.x > d.y) ? float2(1.0, 0.0) : float2(0.0, 1.0);
        float2 rawN = (outLen > 0.001) ? posD : edgeN;
        float2 sgn = step(0.0, q) * 2.0 - 1.0;
        float2 n2 = normalize(rawN) * sgn;

        // BrimDeck 3D convex bevel + Snell bending magnitude
        float bevelW = min(lerp(18.0, 34.0, tall) * scale, min(half_size.x, half_size.y) * 0.82);
        float t = saturate(1.0 + sd / max(bevelW, 1.0));
        float t2 = t * t;
        float refractGain = lerp(9.0, 14.5, tall) * scale * refraction_mix;
        float bendMag = t2 * (0.45 + 1.85 * t2) * refractGain;
        float magStrength = lerp(0.035, 0.022, tall) * refraction_mix;

        float smokeA = brimdeckSmoke(ny, tall);
        float3 tintRgb = u_surface_top.rgb; // #030508 deep obsidian

        if (has_backdrop > 0.5 && refraction_mix > 0.005)
        {
            float2 invCanvas = 1.0 / canvas;
            float2 ripOffset = (rip_vec * (0.018 * scale)) / float2(aspect, 1.0);
            float2 uvG = (px - q * magStrength - n2 * bendMag) * invCanvas + ripOffset;
            float2 dispUv = (-n2 * (bendMag * 0.19)) * invCanvas + ripOffset * 0.25;

            // Real Snell RGB chromatic prism dispersion (R bends less, G center, B bends more)
            float rC = u_backdrop.SampleLevel(u_sampler, clamp(uvG - dispUv, 0.001, 0.999), 0).r;
            float gC = u_backdrop.SampleLevel(u_sampler, clamp(uvG,          0.001, 0.999), 0).g;
            float bC = u_backdrop.SampleLevel(u_sampler, clamp(uvG + dispUv, 0.001, 0.999), 0).b;
            float3 refracted = float3(rC, gC, bC);

            // Optical crystal vibrancy boost (saturation = 1.16)
            float lum = dot(refracted, float3(0.299, 0.587, 0.114));
            refracted = saturate(lerp(float3(lum, lum, lum), refracted, 1.16));

            // Grazing-angle transmitted crystal lip bounce (bottom edge)
            float lipBounce = t2 * t * saturate(n2.y) * 0.24 * refraction_mix;
            refracted = saturate(refracted + (refracted * 0.85 + 0.35) * lipBounce);

            // Composite velvety obsidian smoke veil over crystal-clear refracted desktop
            out_rgb = lerp(refracted, tintRgb, smokeA);
            out_a = lerp(smokeA, 0.995, refraction_mix);
        }
        else
        {
            // Fallback smooth obsidian glass during window drags (zero black blocks)
            out_rgb = tintRgb;
            out_a = max(smokeA, lerp(0.86, 0.56, ny));
        }

        // Delicate lower crystal bounce strictly hugging the bottom edge (GlassPaint.LowerCrystalBounce)
        float botBounce = smoothstep(0.76, 1.0, ny);
        out_rgb = saturate(out_rgb + float3(0.92, 0.96, 1.0) * (botBounce * 0.11));

        // Subtle optical chromatic dispersion strictly along the bottom curved lip
        float rimDist = max(0.0, -sd);
        float rimMask = 1.0 - smoothstep(0.0, 1.35 * scale, rimDist);
        if (tall > 0.12)
        {
            float dispMask = smoothstep(0.80, 1.0, ny) * rimMask * (0.4 + 0.6 * tall);
            float3 prismLip = lerp(float3(0.45, 0.78, 1.0), float3(0.99, 0.79, 0.86), local_uv.x);
            out_rgb = lerp(out_rgb, prismLip, dispMask * 0.22);
        }

        // Bottom-ONLY grazing Fresnel catchlight (alpha = 0 along top & upper 60% -> ZERO white top ring!)
        float rimGrad = smoothstep(0.60, 0.88, ny) * 0.22 + smoothstep(0.86, 1.0, ny) * 0.34;
        float rimAlpha = rimMask * rimGrad;
        out_rgb = lerp(out_rgb, float3(0.97, 0.99, 1.0), rimAlpha);
        out_a = max(out_a, rimAlpha);
    }
    else
    {
        // Solid Dark (#000000) or Light (#FAFAFC) themes matching BrimDeck dark.json / light.json
        out_rgb = lerp(u_surface_top.rgb, u_surface_bot.rgb, ny);
        out_a = lerp(u_surface_top.a, u_surface_bot.a, ny);
        float rimMask = 1.0 - smoothstep(0.0, 1.0 * scale, max(0.0, -sd));
        out_rgb = lerp(out_rgb, u_rim_color.rgb, rimMask * u_rim_color.a);
    }

    // Physical 3D water surface lighting on click ripples (sunlit crest + soft shadow trough)
    if (abs(rip_sum) > 0.0005 || length(rip_vec) > 0.0005)
    {
        float lit = dot(rip_vec, float2(-0.55, -0.83)) * 0.55 + rip_sum * 0.65;
        float spec = saturate(lit) * 0.22;
        float shade = saturate(-lit) * 0.14;
        out_rgb = saturate(out_rgb * (1.0 - shade) + float3(0.92, 0.97, 1.0) * spec);
    }

    float final_a = saturate(out_a) * coverage;
    return float4(saturate(out_rgb) * final_a, final_a);
}
