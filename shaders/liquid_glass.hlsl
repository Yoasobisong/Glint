// Glint Liquid Glass Pixel & Vertex Shader (D3D11 SM 5.0)
// Premultiplied alpha output for DirectComposition (DXGI_ALPHA_MODE_PREMULTIPLIED).

cbuffer GlassUniforms : register(b0)
{
    float4 u_canvas;        // (canvas_w_px, canvas_h_px, dpi_scale, time_sec)
    float4 u_rect;          // (left_px, top_px, width_px, height_px)
    float4 u_params;        // (radius_px, refraction_mix, has_backdrop, is_glass)
    float4 u_surface_top;   // RGBA
    float4 u_surface_bot;   // RGBA
    float4 u_rim_top;       // RGBA
    float4 u_rim_bot;       // RGBA
    float4 u_ripple0;       // (origin_u, origin_v, progress, strength)
    float4 u_ripple1;
    float4 u_ripple2;
};

Texture2D u_backdrop : register(t0);
SamplerState u_sampler : register(s0);

struct VSOut
{
    float4 pos : SV_Position;
    float2 uv  : TEXCOORD0;
};

// Full-screen triangle (3 vertices, CLOCKWISE in D3D11 NDC, zero vertex buffer)
VSOut VSMain(uint vid : SV_VertexID)
{
    VSOut o;
    float2 pos = float2((vid == 1) ? 3.0 : -1.0, (vid == 2) ? -3.0 : 1.0);
    o.pos = float4(pos, 0.0, 1.0);
    o.uv = float2(pos.x * 0.5 + 0.5, 0.5 - pos.y * 0.5);
    return o;
}

float sdRoundRect(float2 p, float2 half_size, float r)
{
    float2 q = abs(p) - (half_size - float2(r, r));
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

float2 sdRoundRectGrad(float2 p, float2 half_size, float r)
{
    const float eps = 1.0;
    float dx = sdRoundRect(p + float2(eps, 0.0), half_size, r) - sdRoundRect(p - float2(eps, 0.0), half_size, r);
    float dy = sdRoundRect(p + float2(0.0, eps), half_size, r) - sdRoundRect(p - float2(0.0, eps), half_size, r);
    float2 g = float2(dx, dy);
    float len = max(length(g), 1e-4);
    return g / len;
}

void evalRipple(float4 rip, float2 local_uv, float aspect, inout float2 disp, inout float sheen)
{
    if (rip.w <= 0.001 || rip.z <= 0.0 || rip.z >= 1.0)
        return;

    float prog = rip.z;
    float2 d = (local_uv - rip.xy) * float2(aspect, 1.0);
    float dist = length(d);
    float radius = prog * max(aspect, 1.0) * 1.15;
    float ring = dist - radius;
    float env = exp(-ring * ring * 68.0) * (1.0 - prog) * (1.0 - prog) * rip.w;
    float wave = sin(ring * 42.0) * env;
    float2 dir = (dist > 1e-4) ? (d / dist) : float2(0.0, 0.0);
    disp += dir * wave * 0.012;
    sheen += max(0.0, env * (0.65 + 0.35 * cos(ring * 32.0)));
}

float3 sampleFrostedBackdrop(float2 uv, float2 texel, float blur_px)
{
    float2 o = texel * blur_px;
    float3 c = u_backdrop.SampleLevel(u_sampler, uv, 0).rgb * 0.32;
    c += u_backdrop.SampleLevel(u_sampler, uv + float2( o.x,  o.y), 0).rgb * 0.17;
    c += u_backdrop.SampleLevel(u_sampler, uv + float2(-o.x,  o.y), 0).rgb * 0.17;
    c += u_backdrop.SampleLevel(u_sampler, uv + float2( o.x, -o.y), 0).rgb * 0.17;
    c += u_backdrop.SampleLevel(u_sampler, uv + float2(-o.x, -o.y), 0).rgb * 0.17;
    return c;
}

float4 PSMain(VSOut i) : SV_Target
{
    float2 canvas = u_canvas.xy;
    float scale = max(u_canvas.z, 1.0);
    float2 px = i.uv * canvas;

    float2 rect_pos = u_rect.xy;
    float2 rect_size = max(u_rect.zw, float2(2.0, 2.0));
    float2 center = rect_pos + rect_size * 0.5;
    float2 half_size = rect_size * 0.5;
    float radius = clamp(u_params.x, 1.0, min(half_size.x, half_size.y));

    float2 p = px - center;
    float sdf = sdRoundRect(p, half_size, radius);

    // Subtle soft ambient drop shadow outside the glass shell
    if (sdf > 0.75)
    {
        float shadow_dist = max(0.0, sdf - 0.5);
        float y_bias = saturate((p.y + half_size.y) / rect_size.y);
        float shadow_a = exp(-shadow_dist / (9.0 * scale)) * (0.16 + 0.12 * y_bias);
        if (shadow_a < 0.002)
            discard;
        return float4(0.0, 0.0, 0.0, shadow_a);
    }

    float coverage = saturate(0.5 - sdf);
    if (coverage <= 0.001)
        discard;

    float2 local_uv = saturate((px - rect_pos) / rect_size);
    float aspect = rect_size.x / max(rect_size.y, 1.0);
    float ny = local_uv.y;

    // Click-only liquid water ripples (never active during page switch)
    float2 ripple_disp = float2(0.0, 0.0);
    float ripple_sheen = 0.0;
    evalRipple(u_ripple0, local_uv, aspect, ripple_disp, ripple_sheen);
    evalRipple(u_ripple1, local_uv, aspect, ripple_disp, ripple_sheen);
    evalRipple(u_ripple2, local_uv, aspect, ripple_disp, ripple_sheen);

    // Continuous smooth vertical glass/surface tint (monotone smoked top -> crystal bottom)
    float tint_t = smoothstep(0.0, 1.0, ny);
    float4 surf = lerp(u_surface_top, u_surface_bot, tint_t);

    float refraction_mix = saturate(u_params.y);
    float has_backdrop = u_params.z;
    float is_glass = u_params.w;

    float3 out_rgb = surf.rgb;
    float out_a = surf.a;

    if (is_glass > 0.5)
    {
        float edge_depth = max(0.0, -sdf);
        float bevel_w = min(22.0 * scale, min(half_size.x, half_size.y) * 0.65);
        float bevel = 1.0 - saturate(edge_depth / max(bevel_w, 1.0));
        float bevel_curve = bevel * bevel * (3.0 - 2.0 * bevel);
        float2 grad = sdRoundRectGrad(p, half_size, radius);
        float2 texel = 1.0 / max(canvas, float2(1.0, 1.0));

        if (has_backdrop > 0.5 && refraction_mix > 0.005)
        {
            // Real Snell-inspired rim lens bending + subtle RGB chromatic dispersion
            float bend_px = bevel_curve * (11.5 * scale) * refraction_mix;
            float2 base_uv = i.uv - grad * bend_px * texel + ripple_disp * refraction_mix;
            float2 disp_shift = grad * (bevel_curve * 2.1 * scale) * texel * refraction_mix;

            float blur_px = lerp(2.2, 0.85, bevel_curve) * scale;
            float r = sampleFrostedBackdrop(clamp(base_uv + disp_shift, 0.002, 0.998), texel, blur_px).r;
            float g = sampleFrostedBackdrop(clamp(base_uv,              0.002, 0.998), texel, blur_px).g;
            float b = sampleFrostedBackdrop(clamp(base_uv - disp_shift, 0.002, 0.998), texel, blur_px).b;
            float3 refracted = float3(r, g, b);

            // Slight cool crystal clarity boost on the refracted desktop
            refracted = lerp(refracted, refracted * float3(0.97, 0.99, 1.03) + 0.025, 0.35 * refraction_mix);

            // Composite translucent obsidian-to-crystal glass body over refracted backdrop
            float3 glass_rgb = lerp(refracted, surf.rgb, surf.a);
            float glass_a = lerp(surf.a, 0.96, refraction_mix);
            out_rgb = lerp(surf.rgb, glass_rgb, refraction_mix);
            out_a = glass_a;
        }
        else
        {
            // Smooth fallback frosted obsidian when dragging or before first DXGI frame
            out_a = max(surf.a, lerp(0.84, 0.62, tint_t));
        }

        // Top crown soft specular reflection
        float top_sheen = exp(-ny * 5.2) * (0.14 + 0.10 * bevel_curve);
        // Bottom crystal caustic lift
        float bot_caustic = pow(saturate(ny), 3.0) * bevel_curve * 0.10;
        out_rgb += float3(0.90, 0.95, 1.0) * (top_sheen + bot_caustic);
    }

    // Click water ripple specular glint
    out_rgb += float3(0.76, 0.90, 1.0) * (ripple_sheen * 0.24);

    // Crisp 1-DIP inner hairline rim (brighter along top crown, softer at bottom)
    float rim_band = 1.0 - smoothstep(0.0, 1.35 * scale, max(0.0, -sdf));
    float4 rim_col = lerp(u_rim_top, u_rim_bot, tint_t);
    out_rgb = lerp(out_rgb, rim_col.rgb, rim_band * rim_col.a);
    out_a = max(out_a, rim_band * rim_col.a);

    // Premultiplied alpha output
    float final_a = saturate(out_a) * coverage;
    return float4(saturate(out_rgb) * final_a, final_a);
}
