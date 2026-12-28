// Glass: blurs, bends and tints what is drawn beneath it.
//
// Glass that doesn't overlap is drawn from one copy of the frame, but its shadows can overlap. So
// the shadows of all of it are blended over the frame first. Then each glass, which is the lens,
// the face, the edge and the glow, replaces what it covers. It isn't blended over that because it
// has already read it, which keeps transparent windows transparent beneath the glass. Its edge
// and opacity need two draws: `fs_glass_cutout` takes away as much of the frame as the glass
// covers, and `fs_glass` adds the glass.
//
// The way the lens and the light are computed is a port of rust-glass 0.4.0, Copyright (c) 2026
// Mohammad Amara, used under the MIT license (see LICENSE-rust-glass-MIT).
//
// `glass.metal` of gpui_renderer_metal is generated from this file. After changing it, run
// `UPDATE_GLASS_METAL=1 cargo test -p gpui_renderer_wgpu glass_metal`. `glass.hlsl` of
// gpui_renderer_d3d11 is written by hand and has to be changed alike.
//
// All colors read from and written to the frame are premultiplied by their alpha.

// Matches `gpui::GlassInstance`.
struct GlassInstance {
    bounds: vec4<f32>,
    clip: vec4<f32>,
    center: vec2<f32>,
    half_size: vec2<f32>,
    radii: vec4<f32>,
    tint: vec4<f32>,
    color_shift: vec3<f32>,
    edge_blur: f32,
    power: f32,
    scale: f32,
    darkness: f32,
    tint_follow: f32,
    inner_amount: f32,
    inner_height: f32,
    outer_amount: f32,
    outer_height: f32,
    dispersion: f32,
    blur: f32,
    magnify: f32,
    opacity: f32,
    range_low: f32,
    range_high: f32,
    saturation: f32,
    brightness: f32,
    rim: f32,
    rim_width: f32,
    rim_base: f32,
    dark_edge: f32,
    light_spill: f32,
    inner_glow: f32,
    inner_shadow: f32,
    edge_shade: f32,
    shadow: f32,
    shadow_radius: f32,
    shadow_offset: f32,
    shadow_tint: f32,
    glow: f32,
    glow_radius: f32,
    glow_position: vec2<f32>,
    light: vec2<f32>,
    viewport_size: vec2<f32>,
    padded_size: vec2<f32>,
    pad: vec2<f32>,
}

@group(0) @binding(0) var<uniform> glass: GlassInstance;
// The frame so far, and the same picture blurred: level n is 1 / 2^(n + 1) of its size.
@group(0) @binding(1) var t_glass_scene: texture_2d<f32>;
@group(0) @binding(2) var t_glass_blurred: texture_2d<f32>;
@group(0) @binding(3) var s_glass: sampler;

const GLASS_MAX_LEVEL: f32 = 7.0;

struct GlassVarying {
    @builtin(position) position: vec4<f32>,
}

// A rectangle with these left, top, right and bottom edges, as far as it isn't clipped.
fn glass_rectangle(vertex_id: u32, edges: vec4<f32>) -> GlassVarying {
    let low = max(edges.xy, glass.clip.xy);
    let high = max(min(edges.zw, glass.clip.zw), low);
    let unit_vertex = vec2<f32>(f32(vertex_id & 1u), 0.5 * f32(vertex_id & 2u));
    let position = mix(low, high, unit_vertex) / glass.viewport_size;
    var out: GlassVarying;
    out.position = vec4<f32>(position.x * 2.0 - 1.0, 1.0 - position.y * 2.0, 0.0, 1.0);
    return out;
}

@vertex
fn vs_glass_shadow(@builtin(vertex_index) vertex_id: u32) -> GlassVarying {
    return glass_rectangle(vertex_id, glass.bounds);
}

@vertex
fn vs_glass(@builtin(vertex_index) vertex_id: u32) -> GlassVarying {
    // One pixel is for the antialiased edge.
    let reach = glass.half_size + 1.0;
    return glass_rectangle(vertex_id, vec4<f32>(glass.center - reach, glass.center + reach));
}

// Signed distance and outward normal of a rounded rectangle whose corners are superellipses.
fn glass_shape(p: vec2<f32>) -> vec3<f32> {
    let n = glass.power;
    let left = p.x < 0.0;
    let top = p.y < 0.0;
    let upper = select(glass.radii.y, glass.radii.x, left);
    let lower = select(glass.radii.z, glass.radii.w, left);
    let radius = select(lower, upper, top);
    let r = max(min(vec2<f32>(radius), glass.half_size), vec2<f32>(0.001));
    let s = vec2<f32>(select(1.0, -1.0, left), select(1.0, -1.0, top));
    let q = abs(p) - (glass.half_size - r);
    if (q.x > 0.0 && q.y > 0.0) {
        let u = max(q / r, vec2<f32>(1e-5));
        let l = pow(pow(u.x, n) + pow(u.y, n), 1.0 / n);
        let k = pow(max(l, 1e-5), 1.0 - n);
        let g = vec2<f32>(pow(u.x, n - 1.0), pow(u.y, n - 1.0)) * k / r;
        let gl = max(length(g), 1e-5);
        return vec3<f32>((l - 1.0) / gl, s * g / gl);
    }
    let e = q - r;
    if (e.x > e.y) {
        return vec3<f32>(e.x, s.x, 0.0);
    }
    return vec3<f32>(e.y, 0.0, s.y);
}

fn glass_luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

fn glass_vibrance(c: vec3<f32>, strength: f32) -> vec3<f32> {
    return max(mix(vec3<f32>(glass_luma(c)), c, strength), vec3<f32>(0.0));
}

// Lays an opaque color over `c`, as strong as `amount`.
fn glass_over(c: vec4<f32>, color: vec3<f32>, amount: f32) -> vec4<f32> {
    return mix(c, vec4<f32>(color, 1.0), amount);
}

// Profile of a quarter circle bevel: 1 at the rim, falling steeply to 0 at the end of the curved
// part.
fn glass_bevel(t: f32) -> f32 {
    let u = 1.0 - saturate(t);
    return 1.0 - sqrt(max(1.0 - u * u, 0.0));
}

// Displacement along the outward normal, `depth` pixels inside the outline.
fn glass_lens(depth: f32) -> f32 {
    return glass.outer_amount * glass_bevel(depth / max(glass.outer_height, 0.5))
        - glass.inner_amount * glass_bevel(depth / max(glass.inner_height, 0.5));
}

fn glass_gauss(x: f32) -> f32 {
    return exp(-x * x);
}

// The frame at pixel `p` for level 0, and the blurred picture for higher levels.
fn glass_tap(p: vec2<f32>, level: f32) -> vec4<f32> {
    if (level < 0.5) {
        return textureSampleLevel(t_glass_scene, s_glass, p / glass.viewport_size, 0.0);
    }
    return textureSampleLevel(t_glass_blurred, s_glass, p / glass.padded_size, level - 1.0);
}

fn glass_bicubic(p: vec2<f32>, level: f32) -> vec4<f32> {
    let texel = exp2(level);
    let x = p / texel - 0.5;
    let f = fract(x);
    let i = floor(x);
    let w0 = (1.0 - f) * (1.0 - f) * (1.0 - f) / 6.0;
    let w1 = (4.0 - 6.0 * f * f + 3.0 * f * f * f) / 6.0;
    let w3 = f * f * f / 6.0;
    let w2 = 1.0 - w0 - w1 - w3;
    let g0 = w0 + w1;
    let g1 = w2 + w3;
    let h0 = (i - 0.5 + w1 / g0) * texel;
    let h1 = (i + 1.5 + w3 / g1) * texel;
    let a = glass_tap(vec2<f32>(h0.x, h0.y), level);
    let b = glass_tap(vec2<f32>(h1.x, h0.y), level);
    let c = glass_tap(vec2<f32>(h0.x, h1.y), level);
    let d = glass_tap(vec2<f32>(h1.x, h1.y), level);
    return mix(mix(d, c, g0.x), mix(b, a, g0.x), g0.y);
}

fn glass_inside(p: vec2<f32>) -> vec2<f32> {
    return clamp(p, vec2<f32>(0.5), glass.viewport_size - 0.5);
}

// What is behind the glass at pixel `p`, blurred with a radius of about `radius` pixels.
fn glass_backdrop(p: vec2<f32>, radius: f32) -> vec4<f32> {
    let q = glass_inside(p);
    if (radius < 0.35) {
        return glass_tap(q, 0.0);
    }
    let level = clamp(log2(1.0 + radius * 0.75), 0.0, GLASS_MAX_LEVEL);
    let whole = floor(level);
    var first: vec4<f32>;
    if (whole < 0.5) {
        first = glass_tap(q, 0.0);
    } else {
        first = glass_bicubic(q, whole);
    }
    if (level - whole < 0.02) {
        return first;
    }
    return mix(first, glass_bicubic(q, min(whole + 1.0, GLASS_MAX_LEVEL)), level - whole);
}

// Cheaper version for very soft lookups: one level only.
fn glass_backdrop_wide(p: vec2<f32>, radius: f32) -> vec4<f32> {
    let level = clamp(round(log2(1.0 + radius * 0.75)), 1.0, GLASS_MAX_LEVEL);
    return glass_bicubic(glass_inside(p), level);
}

// The shadow, tinted by the light that passed through the glass.
fn glass_shadow(p: vec2<f32>, d: f32, n: vec2<f32>, half_min: f32) -> vec4<f32> {
    let ds = glass_shape(p - vec2<f32>(0.0, glass.shadow_offset) - glass.center).x;
    let soft = 1.0 / (1.0 + exp(clamp(ds / (glass.shadow_radius * 0.38), -40.0, 40.0)));
    let contact = exp(-max(d, 0.0) / (1.2 * glass.scale)) * min(glass.dark_edge, 0.3) * 0.30;
    let a = saturate(glass.shadow * soft + contact);
    var rgb = vec3<f32>(0.0);
    if (glass.shadow_tint > 0.0 && a > 0.004) {
        // Light that crossed the body: from the middle, widely spread.
        let q = p - n * (max(d, 0.0) + half_min * 0.95);
        let spread = max(half_min * 1.6, 10.0 * glass.scale);
        let through = glass_vibrance(
            glass_backdrop_wide(mix(q, glass.center, 0.55), spread).rgb, 2.4);
        rgb = min(through * through * 1.05, vec3<f32>(1.0)) * glass.shadow_tint;
    }
    return vec4<f32>(rgb * a, a);
}

fn glass_body(p: vec2<f32>, d: f32, n: vec2<f32>, half_min: f32) -> vec4<f32> {
    let depth = max(-d, 0.0);
    let facing = dot(n, glass.light);
    let near_side = max(facing, 0.0);
    let far_side = max(-facing, 0.0);

    // Lens. Dispersion flips on the far side, where light leaves the body.
    let dispersion = glass.dispersion * mix(1.0, -0.55, smoothstep(0.0, 0.5, far_side));
    let base = glass.center + (p - glass.center) / glass.magnify;
    let shift = glass_lens(depth);
    // How many pixels behind the glass one pixel covers along the normal.
    let foot = abs(1.0 - glass_lens(depth + 0.5) + glass_lens(max(depth - 0.5, 0.0)));
    // The rim of real glass stays clearer than its body.
    var blur = glass.blur
        * mix(glass.edge_blur, 1.0, smoothstep(0.0, max(glass.inner_height, 1.0), depth));

    var c: vec4<f32>;
    let spread = abs(shift * dispersion);
    if (blur < 3.0 && (spread > 0.35 || foot > 1.3)) {
        var sum = vec3<f32>(0.0);
        var weights = vec3<f32>(0.0);
        var alpha = 0.0;
        var least = blur;
        if (blur < 1.2) {
            least = 0.0;
        }
        let radius = max(least, min(foot * 0.09, 2.0));
        for (var i = 0; i < 8; i++) {
            let t = (f32(i) + 0.5) / 8.0;
            // Wavelength and sub pixel depth run through different orders.
            let sub = (f32((i * 5 + 2) % 8) + 0.5) / 8.0 - 0.5;
            let w = max(1.0 - abs(vec3<f32>(t) - vec3<f32>(0.0, 0.5, 1.0)) * 1.9, vec3<f32>(0.0));
            let hue = 1.0 - 2.0 * t;
            let k = glass_lens(max(depth + sub, 0.0)) * (1.0 + dispersion * hue) - sub;
            let sampled = glass_backdrop(base + n * k, radius);
            sum += sampled.rgb * w;
            alpha += sampled.a / 8.0;
            weights += w;
        }
        c = vec4<f32>(sum / weights, alpha);
    } else {
        blur = max(blur, min((foot - 1.0) * 0.4, 6.0));
        c = glass_backdrop(base + n * shift, blur);
        if (spread > 0.35) {
            c.r = glass_backdrop(base + n * shift * (1.0 + dispersion), blur).r;
            c.b = glass_backdrop(base + n * shift * (1.0 - dispersion), blur).b;
        }
    }

    // Light from the wider surroundings spills onto the edge.
    if (glass.light_spill > 0.0) {
        let e = glass.light_spill * (1.0 - 0.5 * glass.darkness)
            * exp(-depth / max(glass.inner_height * 0.8, 1.0));
        if (e > 0.008) {
            let q = p + n * (glass.inner_height * 0.8 + 6.0 * glass.scale);
            let wide = glass_backdrop_wide(q, 14.0 * glass.scale);
            c = mix(c, vec4<f32>(glass_vibrance(wide.rgb, 1.5), wide.a), e);
        }
    }

    // Face: vibrancy, range compression, tint. Compressing the range is the same as laying a
    // translucent veil over what is behind the glass, so it makes the glass less transparent.
    let face = glass_vibrance(c.rgb, glass.saturation);
    let luma = glass_luma(face);
    let range = glass.range_high - glass.range_low;
    c = vec4<f32>(
        saturate(glass.range_low + face * range + glass.color_shift),
        1.0 - (1.0 - c.a) * saturate(range));
    if (glass.tint.a > 0.0) {
        // Colored glass keeps its hue but follows the brightness behind it.
        let toned = glass.tint.rgb * (0.86 + 0.26 * luma) + 0.05 * luma;
        c = glass_over(c, mix(glass.tint.rgb, toned, glass.tint_follow), glass.tint.a);
    }

    // Directional light. The near side gets a soft shade, the far side the light that was
    // focused through the body.
    let body = max(min(half_min * 0.95, 34.0 * glass.scale), 1.0);
    let e = 1.0 - smoothstep(0.0, body, depth);
    c = glass_over(c, vec3<f32>(0.0), saturate(glass.inner_shadow * e * e * near_side));
    c = glass_over(c, vec3<f32>(1.0), saturate(glass.inner_glow * e * e * far_side));

    // Dark line just inside the outline.
    let edge = glass_gauss(max(depth - 0.18 * glass.scale, 0.0) / max(0.40 * glass.scale, 0.7));
    if (glass.dark_edge > 0.0 && edge > 0.01) {
        let q = mix(p - n * half_min, glass.center, 0.8);
        let wide = glass_backdrop_wide(q, max(half_min * 0.85, 6.0 * glass.scale));
        let k = glass.dark_edge * edge * (1.0 - 0.92 * smoothstep(0.1, 0.8, far_side));
        c = glass_over(c, min(glass_vibrance(wide.rgb, 10.0) * 0.5, vec3<f32>(1.0)), k);
    }

    // The end of the glass: a soft band where the surface curves away.
    let band_width = max(min(glass.inner_height * 0.55, half_min * 0.5), 2.0 * glass.scale);
    let band = 1.0 - smoothstep(0.0, band_width, depth);
    c = glass_over(c, vec3<f32>(0.0), band * band * glass.edge_shade);

    // The specular rim: a fine line that fades softly into the body.
    let rim_width = max(glass.rim_width, 0.9);
    let line = glass_gauss((depth - rim_width * 0.55) / (rim_width * 0.68));
    let soft = exp(-depth / (rim_width * 3.2));
    let profile = 0.55 * line + 0.45 * soft * (1.0 - 0.5 * glass.darkness);
    let halo = exp(-depth / max(2.0 * glass.scale, 0.8)) * min(glass.inner_glow * 2.4, 0.6)
        * smoothstep(0.0, 0.5, far_side);
    let direct = (1.0 - 0.9 * glass.dark_edge) * pow(near_side, 1.6) + pow(far_side, 1.2);
    let key = glass.rim_base + (1.0 - glass.rim_base) * min(direct, 1.0);
    let rim_color = mix(vec3<f32>(1.0),
        min(glass_vibrance(c.rgb, 1.4) * 1.5 + 0.15, vec3<f32>(1.0)), 0.25);
    c = glass_over(c, rim_color, saturate(glass.rim * (key * profile + direct * halo)));

    c = glass_over(c, vec3<f32>(1.0), glass.brightness);

    // Press light: spreads from the touch through the body and catches the rim nearby.
    if (glass.glow > 0.001) {
        let q = (p - glass.glow_position) / glass.glow_radius;
        let w = glass.glow * exp(-dot(q, q) * 1.6);
        c = glass_over(c, vec3<f32>(1.0),
            saturate(w * mix(0.42, 0.30, glass.darkness) + w * profile * 0.6));
    }
    return c;
}

// How much of a pixel at this distance from the outline is glass.
fn glass_coverage(d: f32) -> f32 {
    return (1.0 - smoothstep(-0.72, 0.72, d)) * glass.opacity;
}

fn glass_normal(field: vec3<f32>) -> vec2<f32> {
    return field.yz / max(length(field.yz), 1e-4);
}

// Blended over the frame.
@fragment
fn fs_glass_shadow(input: GlassVarying) -> @location(0) vec4<f32> {
    let p = input.position.xy;
    let field = glass_shape(p - glass.center);
    let coverage = glass_coverage(field.x);
    // The part of the pixel that isn't glass is in the shadow. The glass is drawn over that and
    // hides as much as it covers, which this makes up for.
    let strength = (glass.opacity - coverage) / max(1.0 - coverage, 1e-3);
    if (strength <= 0.0) {
        return vec4<f32>(0.0);
    }
    let half_min = min(glass.half_size.x, glass.half_size.y);
    return glass_shadow(p, field.x, glass_normal(field), half_min) * strength;
}

// Multiplies the frame by one minus the alpha of this.
@fragment
fn fs_glass_cutout(input: GlassVarying) -> @location(0) vec4<f32> {
    return vec4<f32>(glass_coverage(glass_shape(input.position.xy - glass.center).x));
}

// Added to the frame.
@fragment
fn fs_glass(input: GlassVarying) -> @location(0) vec4<f32> {
    let p = input.position.xy;
    let field = glass_shape(p - glass.center);
    let coverage = glass_coverage(field.x);
    if (coverage <= 0.0) {
        return vec4<f32>(0.0);
    }
    let half_min = min(glass.half_size.x, glass.half_size.y);
    let body = glass_body(p, field.x, glass_normal(field), half_min);
    // Most windows have 8 bits per channel: a little noise hides the steps in smooth areas.
    let noise = fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
    let rgb = clamp(body.rgb + noise / 255.0, vec3<f32>(0.0), vec3<f32>(body.a));
    return vec4<f32>(rgb, body.a) * coverage;
}

// One step of the blur: draws a level from the one above it with a binomial filter.

struct GlassBlur {
    // The size of the texture that is read, and of the part of it the window covers.
    source_size: vec2<f32>,
    covered_size: vec2<f32>,
}

@group(0) @binding(0) var<uniform> glass_blur: GlassBlur;

// A triangle that covers the whole viewport.
@vertex
fn vs_glass_fill(@builtin(vertex_index) vertex_id: u32) -> GlassVarying {
    let corner = vec2<f32>(f32((vertex_id << 1u) & 2u), f32(vertex_id & 2u));
    var out: GlassVarying;
    out.position = vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
    return out;
}

// Beyond the window there is nothing to read, so the outermost pixels repeat.
fn glass_blur_tap(p: vec2<f32>) -> vec4<f32> {
    let q = clamp(p, vec2<f32>(0.5), max(glass_blur.covered_size - 0.5, vec2<f32>(0.5)));
    return textureSampleLevel(t_glass_scene, s_glass, q / glass_blur.source_size, 0.0);
}

@fragment
fn fs_glass_blur(input: GlassVarying) -> @location(0) vec4<f32> {
    let p = input.position.xy * 2.0;
    // The binomial filter 1 5 10 10 5 1 in both directions, read as three pairs of pixels. A
    // narrower one would make the blur flicker while the picture moves beneath it.
    let far = 5.0 / 3.0;
    var c = glass_blur_tap(p) * 100.0;
    c += glass_blur_tap(p + vec2<f32>(-far, 0.0)) * 30.0;
    c += glass_blur_tap(p + vec2<f32>(far, 0.0)) * 30.0;
    c += glass_blur_tap(p + vec2<f32>(0.0, -far)) * 30.0;
    c += glass_blur_tap(p + vec2<f32>(0.0, far)) * 30.0;
    c += glass_blur_tap(p + vec2<f32>(-far, -far)) * 9.0;
    c += glass_blur_tap(p + vec2<f32>(far, -far)) * 9.0;
    c += glass_blur_tap(p + vec2<f32>(-far, far)) * 9.0;
    c += glass_blur_tap(p + vec2<f32>(far, far)) * 9.0;
    return c / 256.0;
}

// Copies a finished frame to the window.
@fragment
fn fs_glass_copy(input: GlassVarying) -> @location(0) vec4<f32> {
    return textureLoad(t_glass_scene, vec2<i32>(input.position.xy), 0);
}
