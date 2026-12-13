// Glint Optical Liquid Glass + Independent Spherical Droplet Refraction + 2-Wave Water Ripple (D3D11 SM 5.0)
// Faithfully ports BrimDeck's LiquidRefraction.hlsl + WaterRipple.hlsl + GlassPaint.cs + LiquidLightPaint.cs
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
    float4 u_orb0;          // (cx_px, cy_px, radius_px, alpha)
    float4 u_orb1;
    float4 u_orb2;
    float4 u_orb_col0;      // (r, g, b, pulse)
    float4 u_orb_col1;
    float4 u_orb_col2;
    float4 u_shape;         // (shoulder_px, screen edge 0..3, glass body opacity, 0)
    float4 u_effects;       // (rim DIP, shadow blur DIP, shadow depth DIP, scanline alpha)
    float4 u_shadow_color;
    float4 u_pattern;       // (pixel DIP, texture alpha, 0, 0)
    float4 u_texture_ink;
    float4 u_orb_liq0;      // (sx, sy, k_cubic_px, rim_glow)
    float4 u_orb_liq1;
    float4 u_orb_liq2;
    float4 u_transfer;      // (phase 0..4, progress 0..1, alpha 0..1, sheen 0..1)
};

Texture2D u_backdrop : register(t0);
SamplerState u_sampler : register(s0);

struct VSOut
{
    float4 pos : SV_Position;
    float2 uv  : TEXCOORD0;
};

VSOut VSMain(uint vid : SV_VertexID)
{
    VSOut o;
    float2 pos = float2((vid == 1) ? 3.0 : -1.0, (vid == 2) ? -3.0 : 1.0);
    o.pos = float4(pos, 0.0, 1.0);
    o.uv = float2(pos.x * 0.5 + 0.5, 0.5 - pos.y * 0.5);
    return o;
}

// Smooth 5-tap micro-frost optical backdrop sampler (ported from brimdeck-liquid-glass-v6.html)
float3 sampleGlassBackdrop(float2 uv, float2 invCanvas, float frostPx)
{
    float3 c = u_backdrop.SampleLevel(u_sampler, clamp(uv, 0.001, 0.999), 0).rgb;
    if (frostPx <= 0.08)
        return c;
    float2 d = invCanvas * frostPx;
    float3 s = c * 0.44;
    s += u_backdrop.SampleLevel(u_sampler, clamp(uv + float2( d.x,  d.y), 0.001, 0.999), 0).rgb * 0.14;
    s += u_backdrop.SampleLevel(u_sampler, clamp(uv + float2(-d.x,  d.y), 0.001, 0.999), 0).rgb * 0.14;
    s += u_backdrop.SampleLevel(u_sampler, clamp(uv + float2( d.x, -d.y), 0.001, 0.999), 0).rgb * 0.14;
    s += u_backdrop.SampleLevel(u_sampler, clamp(uv + float2(-d.x, -d.y), 0.001, 0.999), 0).rgb * 0.14;
    return s;
}

// Long silky arched obsidian-to-crystal feather (ported from brimdeck-liquid-glass-v6.html)
float v6IslandSmoke(float y, float across, float tall, float bevelT)
{
    float yy = saturate(y);
    float archOffset = 0.035 * cos((saturate(across) - 0.5) * 3.14159265) * tall;
    float startY = lerp(0.24, 0.44, tall) + archOffset;
    float normY = saturate((yy - startY) / max(0.01, 1.0 - startY));
    float feather = pow(normY, lerp(1.90, 1.75, tall));
    float minBottomSmoke = lerp(0.42, 0.04, tall);
    float smoke = lerp(0.95, minBottomSmoke, feather);
    // Subtle extra crystal clarity right on the lower curved 3D bevel
    float lowerBevel = smoothstep(0.55, 0.98, yy) * pow(saturate(bevelT), 2.4) * lerp(0.14, 0.24, tall);
    return clamp(smoke * (1.0 - lowerBevel), minBottomSmoke * 0.65, 0.96);
}

// Evaluates a single independent circular 3D water-droplet glass orb (brimdeck-liquid-glass-v6.html)
float4 evalDropletOrb(float2 px, float2 canvas, float scale, float4 orb, float4 orbCol, float refraction_mix, float has_backdrop, float is_glass)
{
    if (orb.z <= 1.0 || orb.w <= 0.005)
        return float4(0.0, 0.0, 0.0, 0.0);

    float2 q = px - orb.xy;
    float dist = length(q);
    float r = orb.z;
    float sd = dist - r;

    if (sd > 0.85)
        return float4(0.0, 0.0, 0.0, 0.0);

    float cov = saturate((0.75 - sd) * 0.85) * orb.w;
    if (cov <= 0.001)
        return float4(0.0, 0.0, 0.0, 0.0);

    float2 n2 = (dist > 0.001) ? (q / dist) : float2(0.0, -1.0);
    float2 dRel = q / max(r, 1.0);
    float depth = max(0.0, -sd);

    // True 3D spherical quarter-circle bevel + Snell's law RGB dispersion (brimdeck-liquid-glass-v6.html)
    float bevelW = max(r * 0.96, 15.0 * scale);
    float t = 1.0 - saturate(depth / bevelW);
    float h = sqrt(max(0.002, 1.0 - t * t));
    float bevelSlope = (t / sqrt(max(0.055, 1.0 - t * t))) * 1.24;
    float3 N = normalize(float3(n2 * bevelSlope, 1.0));
    float3 I = float3(0.0, 0.0, -1.0);
    float disp = 0.052;
    float3 Rr = refract(I, N, 1.0 / (1.50 - disp));
    float3 Rg = refract(I, N, 1.0 / 1.50);
    float3 Rb = refract(I, N, 1.0 / (1.50 + disp));

    // Smoked upper obsidian dome -> clear lower crystal lens
    float waveAmt = 0.035 * sin(dRel.x * 3.6 + u_flags.w * 2.1) + 0.018 * cos(dRel.x * 6.2 - u_flags.w * 1.4);
    float hY = -0.05 + 0.14 * (dRel.x * dRel.x) + waveAmt;
    float dropSmoke = (1.0 - smoothstep(hY - 0.17, hY + 0.13, dRel.y)) * 0.92 + 0.03;
    float3 obsidian = u_surface_top.rgb;
    float3 refracted = obsidian;

    float3 out_rgb = obsidian;
    float out_a = dropSmoke;

    if (is_glass > 0.5 && has_backdrop > 0.5 && refraction_mix > 0.005)
    {
        float2 invCanvas = 1.0 / canvas;
        float thickness = (0.35 + h * 0.85) * 34.0 * scale * refraction_mix;
        float2 offR = (Rr.xy / max(0.28, -Rr.z)) * thickness;
        float2 offG = (Rg.xy / max(0.28, -Rg.z)) * thickness;
        float2 offB = (Rb.xy / max(0.28, -Rb.z)) * thickness;
        float2 baseMag = -q * (0.15 * refraction_mix);
        float frostPx = 0.18 * scale;

        float rC = sampleGlassBackdrop((px + offR + baseMag) * invCanvas, invCanvas, frostPx).r;
        float gC = sampleGlassBackdrop((px + offG + baseMag) * invCanvas, invCanvas, frostPx).g;
        float bC = sampleGlassBackdrop((px + offB + baseMag) * invCanvas, invCanvas, frostPx).b;
        refracted = float3(rC, gC, bC);

        float lum = dot(refracted, float3(0.299, 0.587, 0.114));
        refracted = saturate(lerp(float3(lum, lum, lum), refracted, 1.18));

        out_rgb = lerp(refracted, obsidian, dropSmoke);
        out_a = lerp(dropSmoke, 0.995, refraction_mix);
    }
    else
    {
        out_a = max(dropSmoke, lerp(0.90, 0.54, saturate((dRel.y + 1.0) * 0.5)));
    }

    // Upper-left dome specular glint (clean crystal droplet without muddy radial fog)
    float2 sp = (q - float2(-r * 0.28, -r * 0.34)) / float2(r * 0.30, r * 0.20);
    float spec = pow(saturate(1.0 - dot(sp, sp)), 2.2) * 0.34;
    out_rgb = saturate(out_rgb + float3(0.96, 0.98, 1.0) * spec);

    // Transmitted-color lower meniscus catchlight + grazing Fresnel
    float fresnel = pow(1.0 - max(0.0, N.z), 5.5);
    float3 transmittedTint = lerp(refracted * 1.38, float3(0.95, 0.98, 1.0), 0.36);
    float rimHair = exp(-depth / (1.35 * scale));
    float lowerMask = smoothstep(-0.15, 0.90, n2.y);
    out_rgb = saturate(out_rgb + transmittedTint * rimHair * (lowerMask * 0.52));
    out_rgb = saturate(out_rgb + transmittedTint * fresnel * 0.18);
    out_a = max(out_a, rimHair * lowerMask * 0.60);

    float fa = saturate(out_a) * cov;
    return float4(saturate(out_rgb) * fa, fa);
}

// Evaluates exact BrimDeck IslandBorder SDF:
// - When shoulder <= 0.5: smooth Capsule rounded rectangle (top radius u_radii.x, bottom u_radii.y)
// - When shoulder > 0.5: signature top-edge Notch with concave outward-flaring shoulders (depth = shoulder * 7/16)
float evalIslandSdf(float2 p_local, float2 rect_size, float r_top, float r_bot, float shoulder, out float2 out_normal)
{
    float2 half_size = rect_size * 0.5;
    float2 q = p_local - half_size;
    float s = clamp(shoulder, 0.0, min(rect_size.x * 0.25, rect_size.y * 0.5));

    if (s <= 0.5)
    {
        float rad = (q.y > 0.0) ? r_bot : r_top;
        rad = clamp(rad, 0.0, min(half_size.x, half_size.y));
        float2 d = abs(q) - (half_size - rad);
        float2 posD = max(d, 0.0);
        float outLen = length(posD);
        float sd = min(max(d.x, d.y), 0.0) + outLen - rad;
        float2 edgeN = (d.x > d.y) ? float2(1.0, 0.0) : float2(0.0, 1.0);
        float2 rawN = (outLen > 0.001) ? posD : edgeN;
        float2 sgn = step(0.0, q) * 2.0 - 1.0;
        out_normal = normalize(rawN) * sgn;
        return sd;
    }

    // Concave notch: inner body width = rect_size.x - 2*s, flat top edge at y=0, bottom radius r_bot
    float s_depth = s * (7.0 / 16.0);
    float inner_half = max(half_size.x - s, 1.0);
    float rb = clamp(r_bot, 0.0, min(inner_half, min(rect_size.y - s_depth, half_size.y)));
    float rad = (q.y > 0.0) ? rb : 0.0;
    float2 inner_half_sz = float2(inner_half, half_size.y);
    float2 d = abs(q) - (inner_half_sz - rad);
    float2 posD = max(d, 0.0);
    float outLen = length(posD);
    float sd_body = min(max(d.x, d.y), 0.0) + outLen - rad;
    float2 edgeN = (d.x > d.y) ? float2(1.0, 0.0) : float2(0.0, 1.0);
    float2 rawN = (outLen > 0.001) ? posD : edgeN;
    float2 sgn = step(0.0, q) * 2.0 - 1.0;
    out_normal = normalize(rawN) * sgn;

    // Outward-flaring concave shoulders at top-left & top-right (0 <= y <= s_depth, inner_half <= |q.x| <= half_size.x)
    float ax = abs(q.x);
    if (p_local.y <= s_depth + 2.0 && ax >= inner_half - 1.0)
    {
        float cx = half_size.x;
        float cy = s_depth;
        float dx = max((cx - ax) / max(s, 0.001), 0.0);
        float dy = max((cy - p_local.y) / max(s_depth, 0.001), 0.0);
        float ell = length(float2(dx, dy));
        float sd_curve = (1.0 - ell) * min(s, s_depth);
        float sd_box = max(max(ax - half_size.x, -p_local.y), p_local.y - s_depth);
        float sd_shoulder = max(sd_curve, sd_box);
        if (sd_shoulder < sd_body)
        {
            sd_body = sd_shoulder;
            float2 cn = float2(sgn.x * dx / max(s, 0.001), dy / max(s_depth, 0.001));
            float cl = length(cn);
            out_normal = (cl > 0.0001) ? (cn / cl) : float2(0.0, 1.0);
        }
    }
    return sd_body;
}

float evalOrientedIslandSdf(float2 p, float2 size, float rt, float rb, float shoulder, out float2 normal)
{
    uint edge=(uint)u_shape.y;
    float2 cp=p, cs=size;
    if (edge==1) cp.y=size.y-p.y;
    else if (edge==2) { cp=p.yx; cs=size.yx; }
    else if (edge==3) { cp=float2(p.y,size.x-p.x); cs=size.yx; }
    // C1-smooth LocalSend liquid wave bulge along the outer contour (brimdeck-liquid-glass-v6.html)
    if (u_transfer.x > 1.5 && u_transfer.x < 2.5 && u_transfer.z > 0.01)
    {
        float ix = saturate(cp.x / max(1.0, cs.x));
        float vGate = smoothstep(0.5, 0.92, cp.y / max(1.0, cs.y));
        float cornerTaper = smoothstep(0.02, 0.16, ix) * smoothstep(0.98, 0.84, ix);
        float bulge = exp(-pow((ix - saturate(u_transfer.y)) * 10.0, 2.0)) * 2.6 * u_canvas.z * vGate * cornerTaper * saturate(u_transfer.z);
        cp.y -= bulge;
    }
    float2 cn;
    float sd=evalIslandSdf(cp,cs,rt,rb,shoulder,cn);
    normal=cn;
    if (edge==1) normal.y=-cn.y;
    else if (edge==2) normal=cn.yx;
    else if (edge==3) normal=float2(-cn.y,cn.x);
    return sd;
}

// C2 curvature-continuous cubic polynomial smooth-minimum (max fillet depth = k px at a == b).
float2 sminCubic(float a, float b, float k)
{
    if (k <= 0.04)
        return (a < b) ? float2(a, 0.0) : float2(b, 1.0);
    float k6 = k * 6.0;
    float h = max(k6 - abs(a - b), 0.0) / k6;
    float m = h * h * h * 0.5;
    float s = m * k6 * (1.0 / 3.0);
    return (a < b) ? float2(a - s, m) : float2(b - s, 1.0 - m);
}

float sdLiquidOrb(float2 px, float4 orb, float4 liq)
{
    if (orb.z <= 0.8 || orb.w <= 0.005 || liq.z <= 0.04)
        return 99999.0;
    float2 sc = float2(liq.x > 0.05 ? liq.x : 1.0, liq.y > 0.05 ? liq.y : 1.0);
    float2 q = (px - orb.xy) / sc;
    return (length(q) - orb.z) * min(sc.x, sc.y);
}

bool hasActiveLiquidOrbs()
{
    return (u_orb_liq0.z > 0.04 && u_orb0.z > 0.8 && u_orb0.w > 0.005)
        || (u_orb_liq1.z > 0.04 && u_orb1.z > 0.8 && u_orb1.w > 0.005)
        || (u_orb_liq2.z > 0.04 && u_orb2.z > 0.8 && u_orb2.w > 0.005);
}

float evalMergedSdfOnly(float2 px, float2 rect_pos, float2 rect_size, float rt, float rb, float shoulder)
{
    float2 dummyN;
    float d = evalOrientedIslandSdf(px - rect_pos, rect_size, rt, rb, shoulder, dummyN);
    float d0 = sdLiquidOrb(px, u_orb0, u_orb_liq0);
    if (d0 < 9000.0) d = sminCubic(d, d0, u_orb_liq0.z).x;
    float d1 = sdLiquidOrb(px, u_orb1, u_orb_liq1);
    if (d1 < 9000.0) d = sminCubic(d, d1, u_orb_liq1.z).x;
    float d2 = sdLiquidOrb(px, u_orb2, u_orb_liq2);
    if (d2 < 9000.0) d = sminCubic(d, d2, u_orb_liq2.z).x;
    return d;
}

float evalMergedScene(
    float2 px, float2 rect_pos, float2 rect_size, float rt, float rb, float shoulder,
    out float orb_w, out float3 orb_col, out float2 orb_center, out float orb_r, out float tip_glow, out float3 tip_col)
{
    float2 dummyN;
    float d = evalOrientedIslandSdf(px - rect_pos, rect_size, rt, rb, shoulder, dummyN);
    orb_w = 0.0;
    orb_col = float3(0.0, 0.0, 0.0);
    orb_center = px;
    orb_r = 16.0;
    tip_glow = 0.0;
    tip_col = float3(0.0, 0.0, 0.0);

    float d0 = sdLiquidOrb(px, u_orb0, u_orb_liq0);
    if (d0 < 9000.0)
    {
        float2 m = sminCubic(d, d0, u_orb_liq0.z);
        d = m.x;
        if (m.y > orb_w) { orb_w = m.y; orb_col = u_orb_col0.rgb; orb_center = u_orb0.xy; orb_r = max(u_orb0.z, 2.0); }
        if (u_orb_liq0.w > tip_glow) { tip_glow = u_orb_liq0.w; tip_col = u_orb_col0.rgb; }
    }
    float d1 = sdLiquidOrb(px, u_orb1, u_orb_liq1);
    if (d1 < 9000.0)
    {
        float2 m = sminCubic(d, d1, u_orb_liq1.z);
        d = m.x;
        if (m.y > orb_w) { orb_w = m.y; orb_col = u_orb_col1.rgb; orb_center = u_orb1.xy; orb_r = max(u_orb1.z, 2.0); }
        if (u_orb_liq1.w > tip_glow) { tip_glow = u_orb_liq1.w; tip_col = u_orb_col1.rgb; }
    }
    float d2 = sdLiquidOrb(px, u_orb2, u_orb_liq2);
    if (d2 < 9000.0)
    {
        float2 m = sminCubic(d, d2, u_orb_liq2.z);
        d = m.x;
        if (m.y > orb_w) { orb_w = m.y; orb_col = u_orb_col2.rgb; orb_center = u_orb2.xy; orb_r = max(u_orb2.z, 2.0); }
        if (u_orb_liq2.w > tip_glow) { tip_glow = u_orb_liq2.w; tip_col = u_orb_col2.rgb; }
    }
    return d;
}

float4 PSMain(VSOut i) : SV_Target
{
    float2 canvas = max(u_canvas.xy, float2(1.0, 1.0));
    float scale = max(u_canvas.z, 0.01);
    float tall = saturate(u_canvas.w);
    float2 px = i.uv * canvas;

    float2 rect_pos = u_rect.xy;
    float2 rect_size = max(u_rect.zw, float2(2.0, 2.0));
    float2 half_size = rect_size * 0.5;
    float2 p_local = px - rect_pos;
    float2 q = p_local - half_size;
    float shoulder_px = u_shape.x;

    float pixelStep = u_pattern.x >= 0.5 ? max(1.0, floor(u_pattern.x + 0.5) * scale) : 0.0;
    float2 shapePoint = pixelStep > 0.0 ? (floor(p_local / pixelStep) + 0.5) * pixelStep : p_local;
    float2 n2;
    float orb_w = 0.0;
    float3 orb_col = float3(0.0, 0.0, 0.0);
    float2 orb_center = px;
    float orb_r = 16.0;
    float tip_glow = 0.0;
    float3 tip_col = float3(0.0, 0.0, 0.0);
    bool liquid_active = (pixelStep <= 0.0) && hasActiveLiquidOrbs();
    float sd;
    if (liquid_active)
    {
        sd = evalMergedScene(px, rect_pos, rect_size, u_radii.x, u_radii.y, shoulder_px,
            orb_w, orb_col, orb_center, orb_r, tip_glow, tip_col);
        if (sd <= 1.2)
        {
            float eps = max(0.85, scale);
            float2 grad = float2(
                evalMergedSdfOnly(px + float2(eps, 0.0), rect_pos, rect_size, u_radii.x, u_radii.y, shoulder_px)
                - evalMergedSdfOnly(px - float2(eps, 0.0), rect_pos, rect_size, u_radii.x, u_radii.y, shoulder_px),
                evalMergedSdfOnly(px + float2(0.0, eps), rect_pos, rect_size, u_radii.x, u_radii.y, shoulder_px)
                - evalMergedSdfOnly(px - float2(0.0, eps), rect_pos, rect_size, u_radii.x, u_radii.y, shoulder_px));
            n2 = (length(grad) > 0.0001) ? normalize(grad) : float2(0.0, -1.0);
        }
        else
        {
            n2 = float2(0.0, -1.0);
        }
    }
    else
    {
        sd = evalOrientedIslandSdf(shapePoint, rect_size, u_radii.x, u_radii.y, shoulder_px, n2);
    }

    float is_glass = pixelStep > 0.0 ? 0.0 : u_flags.x;
    float refraction_mix = saturate(u_radii.z);
    float has_backdrop = u_radii.w;

    // Outside the main island silhouette: composite all independent detached spherical Agent orbs cleanly
    if (sd > 0.85)
    {
        float4 orbOut = float4(0.0, 0.0, 0.0, 0.0);
        if (u_orb_liq0.z <= 0.04)
        {
            float4 o0 = evalDropletOrb(px, canvas, scale, u_orb0, u_orb_col0, refraction_mix, has_backdrop, is_glass);
            orbOut = o0 + orbOut * (1.0 - o0.a);
        }
        if (u_orb_liq1.z <= 0.04)
        {
            float4 o1 = evalDropletOrb(px, canvas, scale, u_orb1, u_orb_col1, refraction_mix, has_backdrop, is_glass);
            orbOut = o1 + orbOut * (1.0 - o1.a);
        }
        if (u_orb_liq2.z <= 0.04)
        {
            float4 o2 = evalDropletOrb(px, canvas, scale, u_orb2, u_orb_col2, refraction_mix, has_backdrop, is_glass);
            orbOut = o2 + orbOut * (1.0 - o2.a);
        }
        if (orbOut.a > 0.002)
            return orbOut;

        if (u_flags.z <= 0.001)
            discard;
        float sds;
        if (liquid_active)
        {
            sds = evalMergedSdfOnly(px - float2(0.0, u_effects.z * scale), rect_pos, rect_size, u_radii.x, u_radii.y, shoulder_px);
        }
        else
        {
            float2 dummyN;
            sds = evalOrientedIslandSdf(p_local - float2(0.0, u_effects.z * scale), rect_size, u_radii.x, u_radii.y, shoulder_px, dummyN);
        }
        float d_out = max(0.0, sds);
        float blur=max(u_effects.y*scale,0.65);
        float sigma=max(blur/2.6,0.5);
        float fade_zero = 1.0-smoothstep(blur*0.72,blur,d_out);
        float shadow_a = exp(-(d_out * d_out) / (2.0*sigma*sigma)) * fade_zero * u_flags.z * u_shadow_color.a;
        if (shadow_a < 0.003)
            discard;
        return float4(u_shadow_color.rgb*shadow_a, shadow_a);
    }

    float coverage = pixelStep > 0.0 ? step(sd, 0.0) : saturate((0.75 - sd) * 0.85);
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

    float3 out_rgb;
    float out_a;

    if (is_glass > 0.5)
    {
        uint edge = (uint)u_shape.y;
        float lipCoord = (edge == 1) ? (1.0 - ny) : (edge == 2) ? local_uv.x : (edge == 3) ? (1.0 - local_uv.x) : ny;
        float acrossCoord = (edge == 2 || edge == 3) ? ny : local_uv.x;
        float lipNormal = (edge == 1) ? -n2.y : (edge == 2) ? n2.x : (edge == 3) ? -n2.x : n2.y;

        // True 3D quarter-circle bevel geometry + Snell's law RGB chromatic dispersion (brimdeck-liquid-glass-v6.html)
        float bevelW = min(lerp(22.0, 36.0, tall) * scale, min(half_size.x, half_size.y) * 0.90);
        float depth = max(0.0, -sd);
        float t = 1.0 - saturate(depth / max(bevelW, 1.0));
        float h = sqrt(max(0.002, 1.0 - t * t));
        float bevelSlope = (t / sqrt(max(0.055, 1.0 - t * t))) * 1.05;

        float3 N = normalize(float3(n2 * bevelSlope + rip_vec * 0.30, 1.0));
        float3 I = float3(0.0, 0.0, -1.0);
        float disp = 0.052;
        float3 Rr = refract(I, N, 1.0 / (1.50 - disp));
        float3 Rg = refract(I, N, 1.0 / 1.50);
        float3 Rb = refract(I, N, 1.0 / (1.50 + disp));

        float smokeA = v6IslandSmoke(lipCoord, acrossCoord, tall, t);
        float3 obsidianCol = u_surface_top.rgb;
        float3 refracted = obsidianCol;

        if (has_backdrop > 0.5 && refraction_mix > 0.005)
        {
            float2 invCanvas = 1.0 / canvas;
            float thickness = (0.35 + h * 0.85) * lerp(26.0, 56.0, tall) * scale * refraction_mix;
            float2 offR = (Rr.xy / max(0.28, -Rr.z)) * thickness;
            float2 offG = (Rg.xy / max(0.28, -Rg.z)) * thickness;
            float2 offB = (Rb.xy / max(0.28, -Rb.z)) * thickness;
            float2 baseMag = -q * (0.028 * refraction_mix);
            float frostPx = 0.42 * scale;

            float rC = sampleGlassBackdrop((px + offR + baseMag) * invCanvas, invCanvas, frostPx).r;
            float gC = sampleGlassBackdrop((px + offG + baseMag) * invCanvas, invCanvas, frostPx).g;
            float bC = sampleGlassBackdrop((px + offB + baseMag) * invCanvas, invCanvas, frostPx).b;
            refracted = float3(rC, gC, bC);

            float lum = dot(refracted, float3(0.299, 0.587, 0.114));
            refracted = saturate(lerp(float3(lum, lum, lum), refracted, 1.18));

            out_rgb = lerp(refracted, obsidianCol, smokeA);
            out_a = lerp(smokeA, 0.995, refraction_mix);
        }
        else
        {
            out_rgb = obsidianCol;
            out_a = max(smokeA, lerp(0.86, 0.52, lipCoord));
        }

        // Edge-only grazing Fresnel meniscus catchlight inheriting transmitted wallpaper color (zero milky tube bar)
        float fresnel = pow(1.0 - max(0.0, N.z), 5.5);
        float bottomMask = smoothstep(0.35, 0.96, lipNormal);
        float3 transmittedTint = lerp(refracted * 1.38, float3(0.95, 0.98, 1.0), 0.36);
        float rimHair = exp(-depth / (1.35 * scale));
        out_rgb = saturate(out_rgb + transmittedTint * rimHair * (bottomMask * lerp(0.32, 0.56, tall)));
        out_rgb = saturate(out_rgb + transmittedTint * fresnel * (0.16 * bottomMask * tall));

        // Crystalline contour hairline (preserves readability on bright wallpapers and honors transparency setting)
        float rimMask = u_effects.x <= 0.001 ? 0.0 : 1.0 - smoothstep(0.0, max(0.25, u_effects.x) * scale, depth);
        float rimGrad = smoothstep(0.55, 0.88, lipCoord) * 0.20 + smoothstep(0.86, 1.0, lipCoord) * 0.32;
        out_a *= saturate(u_shape.z);
        float rimAlpha = saturate(rimMask * rimGrad * u_rim_color.a / (38.0 / 255.0));
        out_rgb = lerp(out_rgb, u_rim_color.rgb, rimAlpha);
        out_a = max(out_a, rimAlpha);
    }
    else
    {
        out_rgb = lerp(u_surface_top.rgb, u_surface_bot.rgb, ny);
        out_a = lerp(u_surface_top.a, u_surface_bot.a, ny);
        float rimMask = u_effects.x<=0.001 ? 0.0 : 1.0 - smoothstep(0.0, max(0.25,u_effects.x)*scale, max(0.0, -sd));
        out_rgb = lerp(out_rgb, u_rim_color.rgb, rimMask * u_rim_color.a);
        out_a=max(out_a,rimMask*u_rim_color.a);
    }

    float scanline=1.0-saturate(u_effects.w)*(0.5+0.5*cos(p_local.y*3.14159265/scale));
    out_rgb*=scanline;
    if (pixelStep > 0.0 && u_pattern.y > 0.0)
    {
        float2 cell = floor(p_local / pixelStep);
        float noise = frac(sin(dot(cell, float2(12.9898, 78.233))) * 43758.5453);
        float3 ink = noise > 0.5 ? u_texture_ink.rgb : float3(0.0, 0.0, 0.0);
        out_rgb = lerp(out_rgb, ink, saturate(u_pattern.y) * abs(noise - 0.5) * 2.0);
    }

    if (abs(rip_sum) > 0.0005 || length(rip_vec) > 0.0005)
    {
        float lit = dot(rip_vec, float2(-0.55, -0.83)) * 0.55 + rip_sum * 0.65;
        float spec = saturate(lit) * 0.22;
        float shade = saturate(-lit) * 0.14;
        out_rgb = saturate(out_rgb * (1.0 - shade) + float3(0.92, 0.97, 1.0) * spec);
    }

    // High-impact liquid LocalSend conduit (1:1 port of brimdeck-liquid-glass-v6.html)
    if (u_transfer.x > 0.5 && u_transfer.z > 0.005)
    {
        uint ls_edge = (uint)u_shape.y;
        float ls_nx = saturate(p_local.x / max(1.0, rect_size.x));
        float ls_lip = (ls_edge == 1) ? (1.0 - ny) : (ls_edge == 2) ? ls_nx : (ls_edge == 3) ? (1.0 - ls_nx) : ny;
        float ls_across = (ls_edge == 2 || ls_edge == 3) ? ny : ls_nx;
        float hPx = max(1.0, (ls_edge == 2 || ls_edge == 3) ? rect_size.x : rect_size.y);
        float distBot = max(0.0, (1.0 - ls_lip) * hPx);
        float depth_ls = max(0.0, -sd);
        float vFade = smoothstep(0.05, 0.95, ls_lip);
        float bandW = exp(-distBot / min(hPx * 0.42, 24.0 * scale)) * vFade * vFade;
        float bandM = exp(-distBot / min(hPx * 0.20, 8.5 * scale)) * vFade;
        float bandC = exp(-depth_ls / (2.0 * scale)) * smoothstep(0.58, 0.99, ls_lip);
        float upB = pow(saturate(ls_lip), 3.2);
        float t_ls = u_flags.w;
        float ls_alpha = saturate(u_transfer.z);
        float3 lsAdd = float3(0.0, 0.0, 0.0);

        if (u_transfer.x < 1.5)
        {
            // Phase 1: Waiting / Incoming Offer (converging cyan ripples + pulsing center pool)
            float distC = abs(ls_across - 0.5) * 2.0;
            float w = pow(0.5 + 0.5 * sin(distC * 13.0 + t_ls * 6.0), 2.2);
            float pool = exp(-pow(distC * 4.2, 2.0)) * (0.78 + 0.32 * sin(t_ls * 5.2));
            float3 ac = float3(0.22, 0.76, 1.0);
            lsAdd += ac * (bandW * 0.65 + bandM * 0.95 + upB * 0.24) * (w * 0.85 + pool);
            lsAdd += float3(0.95, 0.99, 1.0) * bandC * (w * 0.85 + pool * 1.4);
        }
        else if (u_transfer.x < 2.5)
        {
            // Phase 2: Running / Transferring (azure->mint liquid wave + incandescent comet head)
            float prog = saturate(u_transfer.y);
            float filled = smoothstep(prog + 0.028, prog - 0.015, ls_across);
            float head = exp(-pow((ls_across - prog) * 12.0, 2.0));
            float surf = 0.74 + 0.26 * sin(ls_across * 28.0 - t_ls * 9.5 + sin(ls_across * 9.0) * 1.5);
            float3 tc = lerp(float3(0.14, 0.68, 1.0), float3(0.22, 0.98, 0.86), ls_across);
            lsAdd += tc * (bandW * 0.72 + bandM * 1.1 + upB * 0.28) * filled * surf;
            lsAdd += float3(0.90, 0.99, 1.0) * bandC * filled * 1.0;
            lsAdd += float3(0.48, 0.96, 1.0) * (bandW * 1.25 + upB * 0.52) * head;
            lsAdd += float3(1.0, 1.0, 1.0) * (bandM * 1.3 + bandC * 1.7) * head;
        }
        else if (u_transfer.x < 3.5)
        {
            // Phase 3: Done (emerald-mint pulse + diagonal crystal sheen sweep)
            float p_done = 0.88 + 0.22 * sin(t_ls * 6.5);
            lsAdd += float3(0.16, 0.92, 0.56) * (bandW * 0.82 + bandM * 1.2 + upB * 0.32) * p_done;
            lsAdd += float3(0.92, 1.0, 0.96) * bandC * 1.2 * p_done;
            if (u_transfer.w > 0.001)
            {
                float sx = lerp(-1.25, 1.25, saturate(u_transfer.w));
                float rx = (ls_across * 2.0 - 1.0) + (ls_lip - 0.5) * 0.22;
                lsAdd += float3(0.78, 1.0, 0.94) * exp(-pow((rx - sx) * 4.0, 2.0)) * 0.44 * sin(saturate(u_transfer.w) * 3.14159265);
            }
        }
        else
        {
            // Phase 4: Failed (coral-red bottom pulse)
            float p_fail = 0.78 + 0.22 * sin(t_ls * 5.0);
            lsAdd += float3(0.96, 0.32, 0.36) * (bandW * 0.70 + bandM * 1.05 + upB * 0.18) * p_fail;
            lsAdd += float3(1.0, 0.86, 0.88) * bandC * 0.95 * p_fail;
        }

        if (u_flags.y > 0.5 && is_glass < 0.5)
        {
            float lum_ls = saturate(max(lsAdd.r, max(lsAdd.g, lsAdd.b)) * 0.72 * ls_alpha);
            out_rgb = lerp(out_rgb, saturate(lsAdd), lum_ls);
        }
        else
        {
            out_rgb = saturate(out_rgb + lsAdd * ls_alpha);
            float lum_ls = saturate(max(lsAdd.r, max(lsAdd.g, lsAdd.b)) * 0.85 * ls_alpha);
            out_a = max(out_a, lum_ls);
        }
    }

    if (liquid_active)
    {
        float is_light = u_flags.y;
        float orb_presence = smoothstep(0.06, 0.82, orb_w);
        if (orb_presence > 0.005)
        {
            float2 rel = (px - orb_center) / max(orb_r, 2.0);
            float radial = saturate(1.0 - dot(rel, rel) * 0.65);
            float a1 = u_flags.w * 2.0 + orb_col.r * 5.0;
            float2 b1 = float2(cos(a1), sin(a1)) * 0.26;
            float g1 = exp(-dot(rel - b1, rel - b1) * 1.7);
            float top_gloss = exp(-dot(rel - float2(-0.22, -0.34), rel - float2(-0.22, -0.34)) * 5.2);
            if (is_light > 0.5)
            {
                float3 orb_fill = lerp(out_rgb, orb_col, 0.34 + 0.30 * g1) + float3(0.24, 0.24, 0.24) * top_gloss;
                out_rgb = lerp(out_rgb, saturate(orb_fill), orb_presence * (0.50 + 0.50 * radial));
            }
            else
            {
                float3 orb_fill = orb_col * (0.24 + 0.52 * g1 + 0.18 * radial) + float3(0.92, 0.97, 1.0) * (top_gloss * 0.22);
                out_rgb = lerp(out_rgb, saturate(out_rgb * 0.52 + orb_fill), orb_presence);
            }
            out_a = max(out_a, orb_presence * (is_light > 0.5 ? 0.94 : 0.96));
        }
        if (tip_glow > 0.005)
        {
            uint edge = (uint)u_shape.y;
            float2 tip_pt = (edge == 3)
                ? float2(rect_pos.x + 10.0 * scale, rect_pos.y + half_size.y)
                : float2(rect_pos.x + rect_size.x - 10.0 * scale, rect_pos.y + half_size.y);
            float2 td = (px - tip_pt) / float2(22.0 * scale, 16.0 * scale);
            float glow = exp(-dot(td, td) * 2.4) * tip_glow * (1.0 - orb_presence * 0.65);
            if (is_light > 0.5)
                out_rgb = lerp(out_rgb, tip_col, glow * 0.14);
            else
                out_rgb = saturate(out_rgb + tip_col * glow * 0.26);
        }
    }

    float final_a = saturate(out_a) * coverage;
    return float4(saturate(out_rgb) * final_a, final_a);
}
