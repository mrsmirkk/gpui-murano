// Glass: blurs, bends and tints what is drawn beneath it.
//
// Glass that doesn't overlap is drawn from one copy of the frame, but its shadows can overlap. So
// the shadows of all of it are blended over the frame first. Then each glass, which is the lens,
// the face, the edge and the glow, replaces what it covers. It isn't blended over that because it
// has already read it, which keeps transparent windows transparent beneath the glass. Its edge
// and opacity need two draws: `glass_cutout_fragment` takes away as much of the frame as the glass
// covers, and `glass_fragment` adds the glass.
//
// The way the lens and the light are computed is a port of rust-glass 0.4.0, Copyright (c) 2026
// Mohammad Amara, used under the MIT license (see LICENSE-rust-glass-MIT).
//
// This is `glass.wgsl` of gpui_renderer_wgpu written in HLSL. Change the two alike.
//
// All colors read from and written to the frame are premultiplied by their alpha.

// Matches `gpui::GlassInstance`.
cbuffer Glass: register(b0) {
    float4 glass_bounds;
    float4 glass_clip;
    float2 glass_center;
    float2 glass_half_size;
    float4 glass_radii;
    float4 glass_tint;
    float3 glass_color_shift;
    float glass_edge_blur;
    float glass_power;
    float glass_scale;
    float glass_darkness;
    float glass_tint_follow;
    float glass_inner_amount;
    float glass_inner_height;
    float glass_outer_amount;
    float glass_outer_height;
    float glass_dispersion;
    float glass_blur;
    float glass_magnify;
    float glass_opacity;
    float glass_range_low;
    float glass_range_high;
    float glass_saturation;
    float glass_brightness;
    float glass_rim;
    float glass_rim_width;
    float glass_rim_base;
    float glass_dark_edge;
    float glass_light_spill;
    float glass_inner_glow;
    float glass_inner_shadow;
    float glass_edge_shade;
    float glass_shadow_strength;
    float glass_shadow_radius;
    float glass_shadow_offset;
    float glass_shadow_tint;
    float glass_glow;
    float glass_glow_radius;
    float2 glass_glow_position;
    float2 glass_light;
    float2 glass_viewport_size;
    float2 glass_padded_size;
    float2 glass_pad;
};

// The frame so far, and the same picture blurred: level n is 1 / 2^(n + 1) of its size.
Texture2D<float4> t_glass_scene: register(t0);
Texture2D<float4> t_glass_blurred: register(t1);
SamplerState s_glass: register(s0);

static const float GLASS_MAX_LEVEL = 7.0;

// A rectangle with these left, top, right and bottom edges, as far as it isn't clipped.
float4 glass_rectangle(uint vertex_id, float4 edges) {
    float2 low = max(edges.xy, glass_clip.xy);
    float2 high = max(min(edges.zw, glass_clip.zw), low);
    float2 unit_vertex = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
    float2 position = lerp(low, high, unit_vertex) / glass_viewport_size;
    return float4(position.x * 2.0 - 1.0, 1.0 - position.y * 2.0, 0.0, 1.0);
}

float4 glass_shadow_vertex(uint vertex_id: SV_VertexID): SV_Position {
    return glass_rectangle(vertex_id, glass_bounds);
}

float4 glass_vertex(uint vertex_id: SV_VertexID): SV_Position {
    // One pixel is for the antialiased edge.
    float2 reach = glass_half_size + 1.0;
    return glass_rectangle(vertex_id, float4(glass_center - reach, glass_center + reach));
}

float4 glass_cutout_vertex(uint vertex_id: SV_VertexID): SV_Position {
    return glass_vertex(vertex_id);
}

// Signed distance and outward normal of a rounded rectangle whose corners are superellipses.
float3 glass_shape(float2 p) {
    float n = glass_power;
    bool left = p.x < 0.0;
    bool top = p.y < 0.0;
    float upper = left ? glass_radii.x : glass_radii.y;
    float lower = left ? glass_radii.w : glass_radii.z;
    float radius = top ? upper : lower;
    float2 r = max(min(float2(radius, radius), glass_half_size), 0.001);
    float2 s = float2(left ? -1.0 : 1.0, top ? -1.0 : 1.0);
    float2 q = abs(p) - (glass_half_size - r);
    if (q.x > 0.0 && q.y > 0.0) {
        float2 u = max(q / r, 1e-5);
        float l = pow(pow(u.x, n) + pow(u.y, n), 1.0 / n);
        float k = pow(max(l, 1e-5), 1.0 - n);
        float2 g = float2(pow(u.x, n - 1.0), pow(u.y, n - 1.0)) * k / r;
        float gl = max(length(g), 1e-5);
        return float3((l - 1.0) / gl, s * g / gl);
    }
    float2 e = q - r;
    return e.x > e.y ? float3(e.x, s.x, 0.0) : float3(e.y, 0.0, s.y);
}

float glass_luma(float3 c) {
    return dot(c, float3(0.299, 0.587, 0.114));
}

float3 glass_vibrance(float3 c, float strength) {
    return max(lerp(glass_luma(c).xxx, c, strength), 0.0);
}

// Lays an opaque color over `c`, as strong as `amount`.
float4 glass_over(float4 c, float3 color, float amount) {
    return lerp(c, float4(color, 1.0), amount);
}

// Profile of a quarter circle bevel: 1 at the rim, falling steeply to 0 at the end of the curved
// part.
float glass_bevel(float t) {
    float u = 1.0 - saturate(t);
    return 1.0 - sqrt(max(1.0 - u * u, 0.0));
}

// Displacement along the outward normal, `depth` pixels inside the outline.
float glass_lens(float depth) {
    return glass_outer_amount * glass_bevel(depth / max(glass_outer_height, 0.5))
        - glass_inner_amount * glass_bevel(depth / max(glass_inner_height, 0.5));
}

float glass_gauss(float x) {
    return exp(-x * x);
}

// The frame at pixel `p` for level 0, and the blurred picture for higher levels.
float4 glass_tap(float2 p, float level) {
    if (level < 0.5) {
        return t_glass_scene.SampleLevel(s_glass, p / glass_viewport_size, 0.0);
    }
    return t_glass_blurred.SampleLevel(s_glass, p / glass_padded_size, level - 1.0);
}

float4 glass_bicubic(float2 p, float level) {
    float texel = exp2(level);
    float2 x = p / texel - 0.5;
    float2 f = frac(x);
    float2 i = floor(x);
    float2 w0 = (1.0 - f) * (1.0 - f) * (1.0 - f) / 6.0;
    float2 w1 = (4.0 - 6.0 * f * f + 3.0 * f * f * f) / 6.0;
    float2 w3 = f * f * f / 6.0;
    float2 w2 = 1.0 - w0 - w1 - w3;
    float2 g0 = w0 + w1;
    float2 g1 = w2 + w3;
    float2 h0 = (i - 0.5 + w1 / g0) * texel;
    float2 h1 = (i + 1.5 + w3 / g1) * texel;
    float4 a = glass_tap(float2(h0.x, h0.y), level);
    float4 b = glass_tap(float2(h1.x, h0.y), level);
    float4 c = glass_tap(float2(h0.x, h1.y), level);
    float4 d = glass_tap(float2(h1.x, h1.y), level);
    return lerp(lerp(d, c, g0.x), lerp(b, a, g0.x), g0.y);
}

float2 glass_inside(float2 p) {
    return clamp(p, 0.5, glass_viewport_size - 0.5);
}

// What is behind the glass at pixel `p`, blurred with a radius of about `radius` pixels.
float4 glass_backdrop(float2 p, float radius) {
    float2 q = glass_inside(p);
    if (radius < 0.35) {
        return glass_tap(q, 0.0);
    }
    float level = clamp(log2(1.0 + radius * 0.75), 0.0, GLASS_MAX_LEVEL);
    float whole = floor(level);
    float4 first;
    if (whole < 0.5) {
        first = glass_tap(q, 0.0);
    } else {
        first = glass_bicubic(q, whole);
    }
    if (level - whole < 0.02) {
        return first;
    }
    return lerp(first, glass_bicubic(q, min(whole + 1.0, GLASS_MAX_LEVEL)), level - whole);
}

// Cheaper version for very soft lookups: one level only.
float4 glass_backdrop_wide(float2 p, float radius) {
    float level = clamp(round(log2(1.0 + radius * 0.75)), 1.0, GLASS_MAX_LEVEL);
    return glass_bicubic(glass_inside(p), level);
}

// The shadow, tinted by the light that passed through the glass.
float4 glass_shadow(float2 p, float d, float2 n, float half_min) {
    float ds = glass_shape(p - float2(0.0, glass_shadow_offset) - glass_center).x;
    float soft = 1.0 / (1.0 + exp(clamp(ds / (glass_shadow_radius * 0.38), -40.0, 40.0)));
    float contact = exp(-max(d, 0.0) / (1.2 * glass_scale)) * min(glass_dark_edge, 0.3) * 0.30;
    float a = saturate(glass_shadow_strength * soft + contact);
    float3 rgb = 0.0;
    if (glass_shadow_tint > 0.0 && a > 0.004) {
        // Light that crossed the body: from the middle, widely spread.
        float2 q = p - n * (max(d, 0.0) + half_min * 0.95);
        float spread = max(half_min * 1.6, 10.0 * glass_scale);
        float3 through = glass_vibrance(
            glass_backdrop_wide(lerp(q, glass_center, 0.55), spread).rgb, 2.4);
        rgb = min(through * through * 1.05, 1.0) * glass_shadow_tint;
    }
    return float4(rgb * a, a);
}

float4 glass_body(float2 p, float d, float2 n, float half_min) {
    float depth = max(-d, 0.0);
    float facing = dot(n, glass_light);
    float near_side = max(facing, 0.0);
    float far_side = max(-facing, 0.0);

    // Lens. Dispersion flips on the far side, where light leaves the body.
    float dispersion = glass_dispersion * lerp(1.0, -0.55, smoothstep(0.0, 0.5, far_side));
    float2 base = glass_center + (p - glass_center) / glass_magnify;
    float shift = glass_lens(depth);
    // How many pixels behind the glass one pixel covers along the normal.
    float foot = abs(1.0 - glass_lens(depth + 0.5) + glass_lens(max(depth - 0.5, 0.0)));
    // The rim of real glass stays clearer than its body.
    float blur = glass_blur
        * lerp(glass_edge_blur, 1.0, smoothstep(0.0, max(glass_inner_height, 1.0), depth));

    float4 c;
    float spread = abs(shift * dispersion);
    [branch] if (blur < 3.0 && (spread > 0.35 || foot > 1.3)) {
        float3 sum = 0.0;
        float3 weights = 0.0;
        float alpha = 0.0;
        float radius = max(blur < 1.2 ? 0.0 : blur, min(foot * 0.09, 2.0));
        [loop] for (int i = 0; i < 8; i++) {
            float t = (float(i) + 0.5) / 8.0;
            // Wavelength and sub pixel depth run through different orders.
            float sub = (float(uint(i * 5 + 2) % 8u) + 0.5) / 8.0 - 0.5;
            float3 w = max(1.0 - abs(t - float3(0.0, 0.5, 1.0)) * 1.9, 0.0);
            float hue = 1.0 - 2.0 * t;
            float k = glass_lens(max(depth + sub, 0.0)) * (1.0 + dispersion * hue) - sub;
            float4 sampled = glass_backdrop(base + n * k, radius);
            sum += sampled.rgb * w;
            alpha += sampled.a / 8.0;
            weights += w;
        }
        c = float4(sum / weights, alpha);
    } else {
        blur = max(blur, min((foot - 1.0) * 0.4, 6.0));
        c = glass_backdrop(base + n * shift, blur);
        [branch] if (spread > 0.35) {
            c.r = glass_backdrop(base + n * shift * (1.0 + dispersion), blur).r;
            c.b = glass_backdrop(base + n * shift * (1.0 - dispersion), blur).b;
        }
    }

    // Light from the wider surroundings spills onto the edge.
    [branch] if (glass_light_spill > 0.0) {
        float e = glass_light_spill * (1.0 - 0.5 * glass_darkness)
            * exp(-depth / max(glass_inner_height * 0.8, 1.0));
        [branch] if (e > 0.008) {
            float2 q = p + n * (glass_inner_height * 0.8 + 6.0 * glass_scale);
            float4 wide = glass_backdrop_wide(q, 14.0 * glass_scale);
            c = lerp(c, float4(glass_vibrance(wide.rgb, 1.5), wide.a), e);
        }
    }

    // Face: vibrancy, range compression, tint. Compressing the range is the same as laying a
    // translucent veil over what is behind the glass, so it makes the glass less transparent.
    float3 face = glass_vibrance(c.rgb, glass_saturation);
    float luma = glass_luma(face);
    float range = glass_range_high - glass_range_low;
    c = float4(
        saturate(glass_range_low + face * range + glass_color_shift),
        1.0 - (1.0 - c.a) * saturate(range));
    if (glass_tint.a > 0.0) {
        // Colored glass keeps its hue but follows the brightness behind it.
        float3 toned = glass_tint.rgb * (0.86 + 0.26 * luma) + 0.05 * luma;
        c = glass_over(c, lerp(glass_tint.rgb, toned, glass_tint_follow), glass_tint.a);
    }

    // Directional light. The near side gets a soft shade, the far side the light that was
    // focused through the body.
    float body = max(min(half_min * 0.95, 34.0 * glass_scale), 1.0);
    float e = 1.0 - smoothstep(0.0, body, depth);
    c = glass_over(c, 0.0, saturate(glass_inner_shadow * e * e * near_side));
    c = glass_over(c, 1.0, saturate(glass_inner_glow * e * e * far_side));

    // Dark line just inside the outline.
    float edge = glass_gauss(max(depth - 0.18 * glass_scale, 0.0) / max(0.40 * glass_scale, 0.7));
    [branch] if (glass_dark_edge > 0.0 && edge > 0.01) {
        float2 q = lerp(p - n * half_min, glass_center, 0.8);
        float4 wide = glass_backdrop_wide(q, max(half_min * 0.85, 6.0 * glass_scale));
        float k = glass_dark_edge * edge * (1.0 - 0.92 * smoothstep(0.1, 0.8, far_side));
        c = glass_over(c, min(glass_vibrance(wide.rgb, 10.0) * 0.5, 1.0), k);
    }

    // The end of the glass: a soft band where the surface curves away.
    float band_width = max(min(glass_inner_height * 0.55, half_min * 0.5), 2.0 * glass_scale);
    float band = 1.0 - smoothstep(0.0, band_width, depth);
    c = glass_over(c, 0.0, band * band * glass_edge_shade);

    // The specular rim: a fine line that fades softly into the body.
    float rim_width = max(glass_rim_width, 0.9);
    float fine_line = glass_gauss((depth - rim_width * 0.55) / (rim_width * 0.68));
    float soft = exp(-depth / (rim_width * 3.2));
    float profile = 0.55 * fine_line + 0.45 * soft * (1.0 - 0.5 * glass_darkness);
    float halo = exp(-depth / max(2.0 * glass_scale, 0.8)) * min(glass_inner_glow * 2.4, 0.6)
        * smoothstep(0.0, 0.5, far_side);
    float direct = (1.0 - 0.9 * glass_dark_edge) * pow(near_side, 1.6) + pow(far_side, 1.2);
    float key = glass_rim_base + (1.0 - glass_rim_base) * min(direct, 1.0);
    float3 rim_color = lerp(1.0, min(glass_vibrance(c.rgb, 1.4) * 1.5 + 0.15, 1.0), 0.25);
    c = glass_over(c, rim_color, saturate(glass_rim * (key * profile + direct * halo)));

    c = glass_over(c, 1.0, glass_brightness);

    // Press light: spreads from the touch through the body and catches the rim nearby.
    [branch] if (glass_glow > 0.001) {
        float2 q = (p - glass_glow_position) / glass_glow_radius;
        float w = glass_glow * exp(-dot(q, q) * 1.6);
        c = glass_over(c, 1.0, saturate(w * lerp(0.42, 0.30, glass_darkness) + w * profile * 0.6));
    }
    return c;
}

// How much of a pixel at this distance from the outline is glass.
float glass_coverage(float d) {
    return (1.0 - smoothstep(-0.72, 0.72, d)) * glass_opacity;
}

float2 glass_normal(float3 field) {
    return field.yz / max(length(field.yz), 1e-4);
}

// Blended over the frame.
float4 glass_shadow_fragment(float4 position: SV_Position): SV_Target {
    float2 p = position.xy;
    float3 field = glass_shape(p - glass_center);
    float coverage = glass_coverage(field.x);
    // The part of the pixel that isn't glass is in the shadow. The glass is drawn over that and
    // hides as much as it covers, which this makes up for.
    float strength = (glass_opacity - coverage) / max(1.0 - coverage, 1e-3);
    float4 shadow = 0.0;
    [branch] if (strength > 0.0) {
        float half_min = min(glass_half_size.x, glass_half_size.y);
        shadow = glass_shadow(p, field.x, glass_normal(field), half_min) * strength;
    }
    return shadow;
}

// Multiplies the frame by one minus the alpha of this.
float4 glass_cutout_fragment(float4 position: SV_Position): SV_Target {
    return glass_coverage(glass_shape(position.xy - glass_center).x).xxxx;
}

// Added to the frame.
float4 glass_fragment(float4 position: SV_Position): SV_Target {
    float2 p = position.xy;
    float3 field = glass_shape(p - glass_center);
    float coverage = glass_coverage(field.x);
    float4 body = 0.0;
    [branch] if (coverage > 0.0) {
        float half_min = min(glass_half_size.x, glass_half_size.y);
        body = glass_body(p, field.x, glass_normal(field), half_min);
        // Most windows have 8 bits per channel: a little noise hides the steps in smooth areas.
        float noise = frac(52.9829189 * frac(dot(p, float2(0.06711056, 0.00583715)))) - 0.5;
        body.rgb = clamp(body.rgb + noise / 255.0, 0.0, body.a);
    }
    return body * coverage;
}

// One step of the blur: draws a level from the one above it with a binomial filter.

cbuffer GlassBlur: register(b1) {
    // The size of the texture that is read, and of the part of it the window covers.
    float2 glass_blur_source_size;
    float2 glass_blur_covered_size;
};

// A triangle that covers the whole viewport.
float4 glass_blur_vertex(uint vertex_id: SV_VertexID): SV_Position {
    float2 corner = float2(float((vertex_id << 1) & 2u), float(vertex_id & 2u));
    return float4(corner * 2.0 - 1.0, 0.0, 1.0);
}

// Beyond the window there is nothing to read, so the outermost pixels repeat.
float4 glass_blur_tap(float2 p) {
    float2 q = clamp(p, 0.5, max(glass_blur_covered_size - 0.5, 0.5));
    return t_glass_scene.SampleLevel(s_glass, q / glass_blur_source_size, 0.0);
}

float4 glass_blur_fragment(float4 position: SV_Position): SV_Target {
    float2 p = position.xy * 2.0;
    // The binomial filter 1 5 10 10 5 1 in both directions, read as three pairs of pixels. A
    // narrower one would make the blur flicker while the picture moves beneath it.
    float far_pair = 5.0 / 3.0;
    float4 c = glass_blur_tap(p) * 100.0;
    c += glass_blur_tap(p + float2(-far_pair, 0.0)) * 30.0;
    c += glass_blur_tap(p + float2(far_pair, 0.0)) * 30.0;
    c += glass_blur_tap(p + float2(0.0, -far_pair)) * 30.0;
    c += glass_blur_tap(p + float2(0.0, far_pair)) * 30.0;
    c += glass_blur_tap(p + float2(-far_pair, -far_pair)) * 9.0;
    c += glass_blur_tap(p + float2(far_pair, -far_pair)) * 9.0;
    c += glass_blur_tap(p + float2(-far_pair, far_pair)) * 9.0;
    c += glass_blur_tap(p + float2(far_pair, far_pair)) * 9.0;
    return c / 256.0;
}
