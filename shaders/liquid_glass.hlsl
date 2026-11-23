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
    float4 u_shape;         // (shoulder_px, 0, 0, 0)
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

float brimdeckSmoke(float y, float tall)
{
    float yy = saturate(y);
    float topA = 0.96 - 0.01 * tall;
    float startY = 0.22 + 0.18 * tall;
    float footA = 0.16 - 0.08 * tall;
    float feather = pow(saturate((yy - startY) / max(1.0 - startY, 0.01)), 1.65 - 0.05 * tall);
    return topA + (footA - topA) * feather;
}

// Evaluates a single independent circular 3D water-droplet glass orb with real GPU refraction + RGB dispersion
float4 evalDropletOrb(float2 px, float2 canvas, float scale, float4 orb, float4 orbCol, float refraction_mix, float has_backdrop, float is_glass)
{
    if (orb.z <= 1.0 || orb.w <= 0.005)
        return float4(0.0, 0.0, 0.0, 0.0);

    float2 q = px - orb.xy;
    float dist = length(q);
    float r = orb.z;
    float sd = dist - r;

    // Soft ambient halo outside sphere
    if (sd > 0.85)
    {
        float halo = exp(-sd / (4.5 * scale)) * (0.20 + 0.12 * orbCol.w) * orb.w;
        if (halo < 0.002)
            return float4(0.0, 0.0, 0.0, 0.0);
        return float4(orbCol.rgb * halo, halo);
    }

    float cov = saturate((0.75 - sd) * 0.85) * orb.w;
    if (cov <= 0.001)
        return float4(0.0, 0.0, 0.0, 0.0);

    float2 n2 = (dist > 0.001) ? (q / dist) : float2(0.0, -1.0);
    float ny = saturate((q.y + r) / max(2.0 * r, 1.0));
    float radial = saturate(dist / max(r, 1.0));

    // Silky continuous smoky-slate-to-crystal gradient (BrimDeck smoothed LiquidLightPaint: 228/255 -> 42/255)
    float bodyA = lerp(0.86, 0.17, pow(ny, 1.15));
    float3 slateCol = lerp(float3(0.086, 0.118, 0.173), float3(0.149, 0.212, 0.298), ny);

    float3 out_rgb = slateCol;
    float out_a = bodyA;

    if (is_glass > 0.5 && has_backdrop > 0.5 && refraction_mix > 0.005)
    {
        // Spherical convex lens refraction + real Snell RGB prism dispersion
        float t = radial;
        float t2 = t * t;
        float bendMag = t2 * (0.55 + 1.95 * t2) * (9.5 * scale) * refraction_mix;
        float2 invCanvas = 1.0 / canvas;
        float2 uvG = (px - q * (0.14 * refraction_mix) - n2 * bendMag) * invCanvas;
        float2 dispUv = (-n2 * (bendMag * 0.22)) * invCanvas;

        float rC = u_backdrop.SampleLevel(u_sampler, clamp(uvG - dispUv, 0.001, 0.999), 0).r;
        float gC = u_backdrop.SampleLevel(u_sampler, clamp(uvG,          0.001, 0.999), 0).g;
        float bC = u_backdrop.SampleLevel(u_sampler, clamp(uvG + dispUv, 0.001, 0.999), 0).b;
        float3 refracted = float3(rC, gC, bC);

        float lum = dot(refracted, float3(0.299, 0.587, 0.114));
        refracted = saturate(lerp(float3(lum, lum, lum), refracted, 1.22));
        float rimBounce = t2 * t * saturate(n2.y + 0.35) * 0.32 * refraction_mix;
        refracted = saturate(refracted + (refracted * 0.85 + 0.35) * rimBounce);

        out_rgb = lerp(refracted, slateCol, bodyA);
        out_a = lerp(bodyA, 0.995, refraction_mix);
    }
    else
    {
        out_a = max(bodyA, lerp(0.90, 0.58, ny));
    }

    // Living internal agent state glow
    float coreDist = length((q - float2(0.0, r * 0.12)) / max(r * 0.78, 1.0));
    float coreGlow = saturate(1.0 - coreDist) * saturate(1.0 - coreDist) * (0.42 + 0.24 * orbCol.w);
    out_rgb = saturate(out_rgb + orbCol.rgb * coreGlow);

    // Upper-left dome specular glint
    float2 sp = (q - float2(-r * 0.28, -r * 0.34)) / float2(r * 0.32, r * 0.22);
    float spec = pow(saturate(1.0 - dot(sp, sp)), 2.2) * 0.42;
    out_rgb = saturate(out_rgb + float3(0.96, 0.98, 1.0) * spec);

    // Lower meniscus crystal bounce
    float2 bp = (q - float2(0.0, r * 0.68)) / float2(r * 0.50, r * 0.20);
    float bounce = saturate(1.0 - dot(bp, bp)) * 0.28;
    out_rgb = saturate(out_rgb + float3(0.88, 0.96, 1.0) * bounce);

    // Subtle 360-degree glass rim (crisp on white wallpapers, luminous along bottom lip)
    float rimMask = 1.0 - smoothstep(0.0, 1.3 * scale, max(0.0, -sd));
    float rimA = lerp(0.22, 0.66, pow(ny, 1.8)) * rimMask;
    out_rgb = lerp(out_rgb, float3(0.96, 0.99, 1.0), rimA);
    out_a = max(out_a, rimA);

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
    float shoulder_px = u_shape.x;

    float2 n2;
    float sd = evalIslandSdf(p_local, rect_size, u_radii.x, u_radii.y, shoulder_px, n2);

    float is_glass = u_flags.x;
    float refraction_mix = saturate(u_radii.z);
    float has_backdrop = u_radii.w;

    // Outside the main island silhouette: check independent spherical Agent orbs first, then drop shadow
    if (sd > 0.85)
    {
        float4 o0 = evalDropletOrb(px, canvas, scale, u_orb0, u_orb_col0, refraction_mix, has_backdrop, is_glass);
        if (o0.a > 0.002) return o0;
        float4 o1 = evalDropletOrb(px, canvas, scale, u_orb1, u_orb_col1, refraction_mix, has_backdrop, is_glass);
        if (o1.a > 0.002) return o1;
        float4 o2 = evalDropletOrb(px, canvas, scale, u_orb2, u_orb_col2, refraction_mix, has_backdrop, is_glass);
        if (o2.a > 0.002) return o2;

        if (u_flags.z <= 0.001)
            discard;
        float2 dummyN;
        float sds = evalIslandSdf(p_local - float2(0.0, 4.0 * scale), rect_size, u_radii.x, u_radii.y, shoulder_px, dummyN);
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

    float3 out_rgb;
    float out_a;

    if (is_glass > 0.5)
    {
        float bevelW = min(lerp(18.0, 34.0, tall) * scale, min(half_size.x, half_size.y) * 0.82);
        float t = saturate(1.0 + sd / max(bevelW, 1.0));
        float t2 = t * t;
        float refractGain = lerp(9.0, 14.5, tall) * scale * refraction_mix;
        float bendMag = t2 * (0.45 + 1.85 * t2) * refractGain;
        float magStrength = lerp(0.035, 0.022, tall) * refraction_mix;

        float smokeA = brimdeckSmoke(ny, tall);
        float3 tintRgb = u_surface_top.rgb;

        if (has_backdrop > 0.5 && refraction_mix > 0.005)
        {
            float2 invCanvas = 1.0 / canvas;
            float2 ripOffset = (rip_vec * (0.018 * scale)) / float2(aspect, 1.0);
            float2 uvG = (px - q * magStrength - n2 * bendMag) * invCanvas + ripOffset;
            float2 dispUv = (-n2 * (bendMag * 0.19)) * invCanvas + ripOffset * 0.25;

            float rC = u_backdrop.SampleLevel(u_sampler, clamp(uvG - dispUv, 0.001, 0.999), 0).r;
            float gC = u_backdrop.SampleLevel(u_sampler, clamp(uvG,          0.001, 0.999), 0).g;
            float bC = u_backdrop.SampleLevel(u_sampler, clamp(uvG + dispUv, 0.001, 0.999), 0).b;
            float3 refracted = float3(rC, gC, bC);

            float lum = dot(refracted, float3(0.299, 0.587, 0.114));
            refracted = saturate(lerp(float3(lum, lum, lum), refracted, 1.16));

            float lipBounce = t2 * t * saturate(n2.y) * 0.24 * refraction_mix;
            refracted = saturate(refracted + (refracted * 0.85 + 0.35) * lipBounce);

            out_rgb = lerp(refracted, tintRgb, smokeA);
            out_a = lerp(smokeA, 0.995, refraction_mix);
        }
        else
        {
            out_rgb = tintRgb;
            out_a = max(smokeA, lerp(0.86, 0.56, ny));
        }

        float botBounce = smoothstep(0.76, 1.0, ny);
        out_rgb = saturate(out_rgb + float3(0.92, 0.96, 1.0) * (botBounce * 0.11));

        float rimDist = max(0.0, -sd);
        float rimMask = 1.0 - smoothstep(0.0, 1.35 * scale, rimDist);
        if (tall > 0.12)
        {
            float dispMask = smoothstep(0.80, 1.0, ny) * rimMask * (0.4 + 0.6 * tall);
            float3 prismLip = lerp(float3(0.45, 0.78, 1.0), float3(0.99, 0.79, 0.86), local_uv.x);
            out_rgb = lerp(out_rgb, prismLip, dispMask * 0.22);
        }

        float rimGrad = smoothstep(0.60, 0.88, ny) * 0.22 + smoothstep(0.86, 1.0, ny) * 0.34;
        float rimAlpha = rimMask * rimGrad;
        out_rgb = lerp(out_rgb, float3(0.97, 0.99, 1.0), rimAlpha);
        out_a = max(out_a, rimAlpha);
    }
    else
    {
        out_rgb = lerp(u_surface_top.rgb, u_surface_bot.rgb, ny);
        out_a = lerp(u_surface_top.a, u_surface_bot.a, ny);
        float rimMask = 1.0 - smoothstep(0.0, 1.0 * scale, max(0.0, -sd));
        out_rgb = lerp(out_rgb, u_rim_color.rgb, rimMask * u_rim_color.a);
    }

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
