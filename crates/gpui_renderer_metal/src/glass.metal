// Generated from `glass.wgsl` of gpui_renderer_wgpu, which says how to do it again. Don't edit.
//
// Contains a port of rust-glass 0.4.0, Copyright (c) 2026 Mohammad Amara, used under the
// MIT license (see LICENSE-rust-glass-MIT).

// language: metal2.4
#include <metal_stdlib>
#include <simd/simd.h>

using metal::uint;

struct GlassInstance {
    metal::float4 bounds;
    metal::float4 clip;
    metal::float2 center;
    metal::float2 half_size;
    metal::float4 radii;
    metal::float4 tint;
    metal::packed_float3 color_shift;
    float edge_blur;
    float power;
    float scale;
    float darkness;
    float tint_follow;
    float inner_amount;
    float inner_height;
    float outer_amount;
    float outer_height;
    float dispersion;
    float blur;
    float magnify;
    float opacity;
    float range_low;
    float range_high;
    float saturation;
    float brightness;
    float rim;
    float rim_width;
    float rim_base;
    float dark_edge;
    float light_spill;
    float inner_glow;
    float inner_shadow;
    float edge_shade;
    float shadow;
    float shadow_radius;
    float shadow_offset;
    float shadow_tint;
    float glow;
    float glow_radius;
    metal::float2 glow_position;
    metal::float2 light;
    metal::float2 viewport_size;
    metal::float2 padded_size;
    metal::float2 pad;
};
struct GlassVarying {
    metal::float4 position;
};
struct GlassBlur {
    metal::float2 source_size;
    metal::float2 covered_size;
};
constant float GLASS_MAX_LEVEL = 7.0;

GlassVarying glass_rectangle(
    uint vertex_id_3,
    metal::float4 edges,
    constant GlassInstance& glass
) {
    GlassVarying out_1 = {};
    metal::float4 _e5 = glass.clip;
    metal::float2 low = metal::max(edges.xy, _e5.xy);
    metal::float4 _e11 = glass.clip;
    metal::float2 high = metal::max(metal::min(edges.zw, _e11.zw), low);
    metal::float2 unit_vertex = metal::float2(static_cast<float>(vertex_id_3 & 1u), 0.5 * static_cast<float>(vertex_id_3 & 2u));
    metal::float2 _e27 = glass.viewport_size;
    metal::float2 position = metal::mix(low, high, unit_vertex) / _e27;
    out_1.position = metal::float4((position.x * 2.0) - 1.0, 1.0 - (position.y * 2.0), 0.0, 1.0);
    GlassVarying _e44 = out_1;
    return _e44;
}

metal::float3 glass_shape(
    metal::float2 p,
    constant GlassInstance& glass
) {
    bool local = {};
    float n_2 = glass.power;
    bool left = p.x < 0.0;
    bool top = p.y < 0.0;
    float _e13 = glass.radii.y;
    float _e17 = glass.radii.x;
    float upper = left ? _e17 : _e13;
    float _e22 = glass.radii.z;
    float _e26 = glass.radii.w;
    float lower = left ? _e26 : _e22;
    float radius_2 = top ? upper : lower;
    metal::float2 _e32 = glass.half_size;
    metal::float2 r = metal::max(metal::min(metal::float2(radius_2), _e32), metal::float2(0.001));
    metal::float2 s = metal::float2(left ? -1.0 : 1.0, top ? -1.0 : 1.0);
    metal::float2 _e47 = glass.half_size;
    metal::float2 q = metal::abs(p) - (_e47 - r);
    if (q.x > 0.0) {
        local = q.y > 0.0;
    } else {
        local = false;
    }
    bool _e59 = local;
    if (_e59) {
        metal::float2 u = metal::max(q / r, metal::float2(0.00001));
        float l = metal::pow(metal::pow(u.x, n_2) + metal::pow(u.y, n_2), 1.0 / n_2);
        float k = metal::pow(metal::max(l, 0.00001), 1.0 - n_2);
        metal::float2 g = (metal::float2(metal::pow(u.x, n_2 - 1.0), metal::pow(u.y, n_2 - 1.0)) * k) / r;
        float gl = metal::max(metal::length(g), 0.00001);
        return metal::float3((l - 1.0) / gl, (s * g) / metal::float2(gl));
    }
    metal::float2 e = q - r;
    if (e.x > e.y) {
        return metal::float3(e.x, s.x, 0.0);
    }
    return metal::float3(e.y, 0.0, s.y);
}

float glass_luma(
    metal::float3 c_1
) {
    return metal::dot(c_1, metal::float3(0.299, 0.587, 0.114));
}

metal::float3 glass_vibrance(
    metal::float3 c_2,
    float strength
) {
    float _e2 = glass_luma(c_2);
    return metal::max(metal::mix(metal::float3(_e2), c_2, strength), metal::float3(0.0));
}

metal::float4 glass_over(
    metal::float4 c_3,
    metal::float3 color,
    float amount
) {
    return metal::mix(c_3, metal::float4(color, 1.0), amount);
}

float glass_bevel(
    float t
) {
    float u_1 = 1.0 - metal::saturate(t);
    return 1.0 - metal::sqrt(metal::max(1.0 - (u_1 * u_1), 0.0));
}

float glass_lens(
    float depth,
    constant GlassInstance& glass
) {
    float _e3 = glass.outer_amount;
    float _e6 = glass.outer_height;
    float _e10 = glass_bevel(depth / metal::max(_e6, 0.5));
    float _e14 = glass.inner_amount;
    float _e17 = glass.inner_height;
    float _e21 = glass_bevel(depth / metal::max(_e17, 0.5));
    return (_e3 * _e10) - (_e14 * _e21);
}

float glass_gauss(
    float x
) {
    return metal::exp(-(x) * x);
}

metal::float4 glass_tap(
    metal::float2 p_1,
    float level,
    constant GlassInstance& glass,
    metal::texture2d<float, metal::access::sample> t_glass_scene,
    metal::texture2d<float, metal::access::sample> t_glass_blurred,
    metal::sampler s_glass
) {
    if (level < 0.5) {
        metal::float2 _e8 = glass.viewport_size;
        metal::float4 _e11 = t_glass_scene.sample(s_glass, p_1 / _e8, metal::level(0.0));
        return _e11;
    }
    metal::float2 _e16 = glass.padded_size;
    metal::float4 _e20 = t_glass_blurred.sample(s_glass, p_1 / _e16, metal::level(level - 1.0));
    return _e20;
}

metal::float4 glass_bicubic(
    metal::float2 p_2,
    float level_1,
    constant GlassInstance& glass,
    metal::texture2d<float, metal::access::sample> t_glass_scene,
    metal::texture2d<float, metal::access::sample> t_glass_blurred,
    metal::sampler s_glass
) {
    float texel = metal::exp2(level_1);
    metal::float2 x_1 = (p_2 / metal::float2(texel)) - metal::float2(0.5);
    metal::float2 f = metal::fract(x_1);
    metal::float2 i_1 = metal::floor(x_1);
    metal::float2 w0_ = (((metal::float2(1.0) - f) * (metal::float2(1.0) - f)) * (metal::float2(1.0) - f)) / metal::float2(6.0);
    metal::float2 w1_ = ((metal::float2(4.0) - ((6.0 * f) * f)) + (((3.0 * f) * f) * f)) / metal::float2(6.0);
    metal::float2 w3_ = ((f * f) * f) / metal::float2(6.0);
    metal::float2 w2_ = ((metal::float2(1.0) - w0_) - w1_) - w3_;
    metal::float2 g0_ = w0_ + w1_;
    metal::float2 g1_ = w2_ + w3_;
    metal::float2 h0_ = ((i_1 - metal::float2(0.5)) + (w1_ / g0_)) * texel;
    metal::float2 h1_ = ((i_1 + metal::float2(1.5)) + (w3_ / g1_)) * texel;
    metal::float4 _e65 = glass_tap(metal::float2(h0_.x, h0_.y), level_1, glass, t_glass_scene, t_glass_blurred, s_glass);
    metal::float4 _e69 = glass_tap(metal::float2(h1_.x, h0_.y), level_1, glass, t_glass_scene, t_glass_blurred, s_glass);
    metal::float4 _e73 = glass_tap(metal::float2(h0_.x, h1_.y), level_1, glass, t_glass_scene, t_glass_blurred, s_glass);
    metal::float4 _e77 = glass_tap(metal::float2(h1_.x, h1_.y), level_1, glass, t_glass_scene, t_glass_blurred, s_glass);
    return metal::mix(metal::mix(_e77, _e73, g0_.x), metal::mix(_e69, _e65, g0_.x), g0_.y);
}

metal::float2 glass_inside(
    metal::float2 p_3,
    constant GlassInstance& glass
) {
    metal::float2 _e5 = glass.viewport_size;
    return metal::clamp(p_3, metal::float2(0.5), _e5 - metal::float2(0.5));
}

metal::float4 glass_backdrop(
    metal::float2 p_4,
    float radius,
    constant GlassInstance& glass,
    metal::texture2d<float, metal::access::sample> t_glass_scene,
    metal::texture2d<float, metal::access::sample> t_glass_blurred,
    metal::sampler s_glass
) {
    metal::float4 first = {};
    metal::float2 _e2 = glass_inside(p_4, glass);
    if (radius < 0.35) {
        metal::float4 _e6 = glass_tap(_e2, 0.0, glass, t_glass_scene, t_glass_blurred, s_glass);
        return _e6;
    }
    float level_2 = metal::clamp(metal::log2(1.0 + (radius * 0.75)), 0.0, GLASS_MAX_LEVEL);
    float whole = metal::floor(level_2);
    if (whole < 0.5) {
        metal::float4 _e20 = glass_tap(_e2, 0.0, glass, t_glass_scene, t_glass_blurred, s_glass);
        first = _e20;
    } else {
        metal::float4 _e21 = glass_bicubic(_e2, whole, glass, t_glass_scene, t_glass_blurred, s_glass);
        first = _e21;
    }
    if ((level_2 - whole) < 0.02) {
        metal::float4 _e25 = first;
        return _e25;
    }
    metal::float4 _e26 = first;
    metal::float4 _e31 = glass_bicubic(_e2, metal::min(whole + 1.0, GLASS_MAX_LEVEL), glass, t_glass_scene, t_glass_blurred, s_glass);
    return metal::mix(_e26, _e31, level_2 - whole);
}

metal::float4 glass_backdrop_wide(
    metal::float2 p_5,
    float radius_1,
    constant GlassInstance& glass,
    metal::texture2d<float, metal::access::sample> t_glass_scene,
    metal::texture2d<float, metal::access::sample> t_glass_blurred,
    metal::sampler s_glass
) {
    float level_3 = metal::clamp(metal::rint(metal::log2(1.0 + (radius_1 * 0.75))), 1.0, GLASS_MAX_LEVEL);
    metal::float2 _e11 = glass_inside(p_5, glass);
    metal::float4 _e12 = glass_bicubic(_e11, level_3, glass, t_glass_scene, t_glass_blurred, s_glass);
    return _e12;
}

metal::float4 glass_shadow(
    metal::float2 p_6,
    float d,
    metal::float2 n,
    float half_min,
    constant GlassInstance& glass,
    metal::texture2d<float, metal::access::sample> t_glass_scene,
    metal::texture2d<float, metal::access::sample> t_glass_blurred,
    metal::sampler s_glass
) {
    metal::float3 rgb = metal::float3(0.0);
    bool local_1 = {};
    float _e6 = glass.shadow_offset;
    metal::float2 _e12 = glass.center;
    metal::float3 _e14 = glass_shape((p_6 - metal::float2(0.0, _e6)) - _e12, glass);
    float ds = _e14.x;
    float _e18 = glass.shadow_radius;
    float soft = 1.0 / (1.0 + metal::exp(metal::clamp(ds / (_e18 * 0.38), -40.0, 40.0)));
    float _e35 = glass.scale;
    float _e42 = glass.dark_edge;
    float contact = (metal::exp(-(metal::max(d, 0.0)) / (1.2 * _e35)) * metal::min(_e42, 0.3)) * 0.3;
    float _e50 = glass.shadow;
    float a = metal::saturate((_e50 * soft) + contact);
    float _e59 = glass.shadow_tint;
    if (_e59 > 0.0) {
        local_1 = a > 0.004;
    } else {
        local_1 = false;
    }
    bool _e67 = local_1;
    if (_e67) {
        metal::float2 q_1 = p_6 - (n * (metal::max(d, 0.0) + (half_min * 0.95)));
        float _e79 = glass.scale;
        float spread = metal::max(half_min * 1.6, 10.0 * _e79);
        metal::float2 _e85 = glass.center;
        metal::float4 _e88 = glass_backdrop_wide(metal::mix(q_1, _e85, 0.55), spread, glass, t_glass_scene, t_glass_blurred, s_glass);
        metal::float3 _e91 = glass_vibrance(_e88.xyz, 2.4);
        float _e100 = glass.shadow_tint;
        rgb = metal::min((_e91 * _e91) * 1.05, metal::float3(1.0)) * _e100;
    }
    metal::float3 _e102 = rgb;
    return metal::float4(_e102 * a, a);
}

int naga_mod(int lhs, int rhs) {
    int divisor = metal::select(rhs, 1, (lhs == (-2147483647 - 1) & rhs == -1) | (rhs == 0));
    return lhs - (lhs / divisor) * divisor;
}

metal::float4 glass_body(
    metal::float2 p_7,
    float d_1,
    metal::float2 n_1,
    float half_min_1,
    constant GlassInstance& glass,
    metal::texture2d<float, metal::access::sample> t_glass_scene,
    metal::texture2d<float, metal::access::sample> t_glass_blurred,
    metal::sampler s_glass
) {
    float blur = {};
    metal::float4 c_4 = {};
    bool local_2 = {};
    bool local_3 = {};
    metal::float3 sum = metal::float3(0.0);
    metal::float3 weights = metal::float3(0.0);
    float alpha = 0.0;
    float least = {};
    int i = 0;
    bool local_4 = {};
    float depth_1 = metal::max(-(d_1), 0.0);
    metal::float2 _e9 = glass.light;
    float facing = metal::dot(n_1, _e9);
    float near_side = metal::max(facing, 0.0);
    float far_side = metal::max(-(facing), 0.0);
    float _e18 = glass.dispersion;
    float dispersion = _e18 * metal::mix(1.0, -0.55, metal::smoothstep(0.0, 0.5, far_side));
    metal::float2 _e28 = glass.center;
    metal::float2 _e31 = glass.center;
    float _e35 = glass.magnify;
    metal::float2 base = _e28 + ((p_7 - _e31) / metal::float2(_e35));
    float _e39 = glass_lens(depth_1, glass);
    float _e42 = glass_lens(depth_1 + 0.5, glass);
    float _e49 = glass_lens(metal::max(depth_1 - 0.5, 0.0), glass);
    float foot = metal::abs((1.0 - _e42) + _e49);
    float _e54 = glass.blur;
    float _e57 = glass.edge_blur;
    float _e60 = glass.inner_height;
    blur = _e54 * metal::mix(_e57, 1.0, metal::smoothstep(0.0, metal::max(_e60, 1.0), depth_1));
    float spread_1 = metal::abs(_e39 * dispersion);
    float _e72 = blur;
    if (_e72 < 3.0) {
        if (!((spread_1 > 0.35))) {
            local_3 = foot > 1.3;
        } else {
            local_3 = true;
        }
        bool _e85 = local_3;
        local_2 = _e85;
    } else {
        local_2 = false;
    }
    bool _e87 = local_2;
    if (_e87) {
        float _e96 = blur;
        least = _e96;
        float _e98 = blur;
        if (_e98 < 1.2) {
            least = 0.0;
        }
        float _e102 = least;
        float radius_3 = metal::max(_e102, metal::min(foot * 0.09, 2.0));
        bool loop_init = true;
        while(true) {
            if (!loop_init) {
                int _e176 = i;
                i = as_type<int>(as_type<uint>(_e176) + as_type<uint>(1));
            }
            loop_init = false;
            int _e110 = i;
            if (_e110 < 8) {
            } else {
                break;
            }
            {
                int _e113 = i;
                float t_1 = (static_cast<float>(_e113) + 0.5) / 8.0;
                int _e119 = i;
                float sub = ((static_cast<float>(naga_mod(as_type<int>(as_type<uint>(as_type<int>(as_type<uint>(_e119) * as_type<uint>(5))) + as_type<uint>(2)), 8)) + 0.5) / 8.0) - 0.5;
                metal::float3 w = metal::max(metal::float3(1.0) - (metal::abs(metal::float3(t_1) - metal::float3(0.0, 0.5, 1.0)) * 1.9), metal::float3(0.0));
                float hue = 1.0 - (2.0 * t_1);
                float _e155 = glass_lens(metal::max(depth_1 + sub, 0.0), glass);
                float k_1 = (_e155 * (1.0 + (dispersion * hue))) - sub;
                metal::float4 _e163 = glass_backdrop(base + (n_1 * k_1), radius_3, glass, t_glass_scene, t_glass_blurred, s_glass);
                metal::float3 _e164 = sum;
                sum = _e164 + (_e163.xyz * w);
                float _e168 = alpha;
                alpha = _e168 + (_e163.w / 8.0);
                metal::float3 _e173 = weights;
                weights = _e173 + w;
            }
        }
        metal::float3 _e178 = sum;
        metal::float3 _e179 = weights;
        float _e181 = alpha;
        c_4 = metal::float4(_e178 / _e179, _e181);
    } else {
        float _e183 = blur;
        blur = metal::max(_e183, metal::min((foot - 1.0) * 0.4, 6.0));
        float _e193 = blur;
        metal::float4 _e194 = glass_backdrop(base + (n_1 * _e39), _e193, glass, t_glass_scene, t_glass_blurred, s_glass);
        c_4 = _e194;
        if (spread_1 > 0.35) {
            float _e203 = blur;
            metal::float4 _e204 = glass_backdrop(base + ((n_1 * _e39) * (1.0 + dispersion)), _e203, glass, t_glass_scene, t_glass_blurred, s_glass);
            c_4.x = _e204.x;
            float _e212 = blur;
            metal::float4 _e213 = glass_backdrop(base + ((n_1 * _e39) * (1.0 - dispersion)), _e212, glass, t_glass_scene, t_glass_blurred, s_glass);
            c_4.z = _e213.z;
        }
    }
    float _e217 = glass.light_spill;
    if (_e217 > 0.0) {
        float _e222 = glass.light_spill;
        float _e225 = glass.darkness;
        float _e234 = glass.inner_height;
        float e_1 = (_e222 * (1.0 - (0.5 * _e225))) * metal::exp(-(depth_1) / metal::max(_e234 * 0.8, 1.0));
        if (e_1 > 0.008) {
            float _e246 = glass.inner_height;
            float _e251 = glass.scale;
            metal::float2 q_2 = p_7 + (n_1 * ((_e246 * 0.8) + (6.0 * _e251)));
            float _e259 = glass.scale;
            metal::float4 _e262 = glass_backdrop_wide(q_2, 14.0 * _e259, glass, t_glass_scene, t_glass_blurred, s_glass);
            metal::float4 _e263 = c_4;
            metal::float3 _e266 = glass_vibrance(_e262.xyz, 1.5);
            c_4 = metal::mix(_e263, metal::float4(_e266, _e262.w), e_1);
        }
    }
    metal::float4 _e270 = c_4;
    float _e274 = glass.saturation;
    metal::float3 _e275 = glass_vibrance(_e270.xyz, _e274);
    float _e276 = glass_luma(_e275);
    float _e279 = glass.range_high;
    float _e282 = glass.range_low;
    float range = _e279 - _e282;
    float _e286 = glass.range_low;
    metal::float3 _e292 = glass.color_shift;
    float _e296 = c_4.w;
    c_4 = metal::float4(metal::saturate((metal::float3(_e286) + (_e275 * range)) + _e292), 1.0 - ((1.0 - _e296) * metal::saturate(range)));
    float _e307 = glass.tint.w;
    if (_e307 > 0.0) {
        metal::float4 _e312 = glass.tint;
        metal::float3 toned = (_e312.xyz * (0.86 + (0.26 * _e276))) + metal::float3(0.05 * _e276);
        metal::float4 _e323 = c_4;
        metal::float4 _e326 = glass.tint;
        float _e330 = glass.tint_follow;
        float _e335 = glass.tint.w;
        metal::float4 _e336 = glass_over(_e323, metal::mix(_e326.xyz, toned, _e330), _e335);
        c_4 = _e336;
    }
    float _e341 = glass.scale;
    float body = metal::max(metal::min(half_min_1 * 0.95, 34.0 * _e341), 1.0);
    float e_2 = 1.0 - metal::smoothstep(0.0, body, depth_1);
    metal::float4 _e351 = c_4;
    float _e356 = glass.inner_shadow;
    metal::float4 _e361 = glass_over(_e351, metal::float3(0.0), metal::saturate(((_e356 * e_2) * e_2) * near_side));
    c_4 = _e361;
    metal::float4 _e362 = c_4;
    float _e367 = glass.inner_glow;
    metal::float4 _e372 = glass_over(_e362, metal::float3(1.0), metal::saturate(((_e367 * e_2) * e_2) * far_side));
    c_4 = _e372;
    float _e375 = glass.scale;
    float _e383 = glass.scale;
    float _e389 = glass_gauss(metal::max(depth_1 - (0.18 * _e375), 0.0) / metal::max(0.4 * _e383, 0.7));
    float _e392 = glass.dark_edge;
    if (_e392 > 0.0) {
        local_4 = _e389 > 0.01;
    } else {
        local_4 = false;
    }
    bool _e400 = local_4;
    if (_e400) {
        metal::float2 _e405 = glass.center;
        metal::float2 q_3 = metal::mix(p_7 - (n_1 * half_min_1), _e405, 0.8);
        float _e412 = glass.scale;
        metal::float4 _e416 = glass_backdrop_wide(q_3, metal::max(half_min_1 * 0.85, 6.0 * _e412), glass, t_glass_scene, t_glass_blurred, s_glass);
        float _e419 = glass.dark_edge;
        float k_2 = (_e419 * _e389) * (1.0 - (0.92 * metal::smoothstep(0.1, 0.8, far_side)));
        metal::float4 _e429 = c_4;
        metal::float3 _e432 = glass_vibrance(_e416.xyz, 10.0);
        metal::float4 _e438 = glass_over(_e429, metal::min(_e432 * 0.5, metal::float3(1.0)), k_2);
        c_4 = _e438;
    }
    float _e441 = glass.inner_height;
    float _e449 = glass.scale;
    float band_width = metal::max(metal::min(_e441 * 0.55, half_min_1 * 0.5), 2.0 * _e449);
    float band = 1.0 - metal::smoothstep(0.0, band_width, depth_1);
    metal::float4 _e457 = c_4;
    float _e463 = glass.edge_shade;
    metal::float4 _e465 = glass_over(_e457, metal::float3(0.0), (band * band) * _e463);
    c_4 = _e465;
    float _e468 = glass.rim_width;
    float rim_width = metal::max(_e468, 0.9);
    float _e477 = glass_gauss((depth_1 - (rim_width * 0.55)) / (rim_width * 0.68));
    float soft_1 = metal::exp(-(depth_1) / (rim_width * 3.2));
    float _e489 = glass.darkness;
    float profile = (0.55 * _e477) + ((0.45 * soft_1) * (1.0 - (0.5 * _e489)));
    float _e499 = glass.scale;
    float _e508 = glass.inner_glow;
    float halo = (metal::exp(-(depth_1) / metal::max(2.0 * _e499, 0.8)) * metal::min(_e508 * 2.4, 0.6)) * metal::smoothstep(0.0, 0.5, far_side);
    float _e520 = glass.dark_edge;
    float direct = ((1.0 - (0.9 * _e520)) * metal::pow(near_side, 1.6)) + metal::pow(far_side, 1.2);
    float _e533 = glass.rim_base;
    float _e536 = glass.rim_base;
    float key = _e533 + ((1.0 - _e536) * metal::min(direct, 1.0));
    metal::float4 _e545 = c_4;
    metal::float3 _e548 = glass_vibrance(_e545.xyz, 1.4);
    metal::float3 rim_color = metal::mix(metal::float3(1.0), metal::min((_e548 * 1.5) + metal::float3(0.15), metal::float3(1.0)), 0.25);
    metal::float4 _e559 = c_4;
    float _e562 = glass.rim;
    metal::float4 _e568 = glass_over(_e559, rim_color, metal::saturate(_e562 * ((key * profile) + (direct * halo))));
    c_4 = _e568;
    metal::float4 _e569 = c_4;
    float _e574 = glass.brightness;
    metal::float4 _e575 = glass_over(_e569, metal::float3(1.0), _e574);
    c_4 = _e575;
    float _e578 = glass.glow;
    if (_e578 > 0.001) {
        metal::float2 _e583 = glass.glow_position;
        float _e587 = glass.glow_radius;
        metal::float2 q_4 = (p_7 - _e583) / metal::float2(_e587);
        float _e592 = glass.glow;
        float w_1 = _e592 * metal::exp(-(metal::dot(q_4, q_4)) * 1.6);
        metal::float4 _e599 = c_4;
        float _e604 = glass.darkness;
        metal::float4 _e614 = glass_over(_e599, metal::float3(1.0), metal::saturate((w_1 * metal::mix(0.42, 0.3, _e604)) + ((w_1 * profile) * 0.6)));
        c_4 = _e614;
    }
    metal::float4 _e615 = c_4;
    return _e615;
}

float glass_coverage(
    float d_2,
    constant GlassInstance& glass
) {
    float _e8 = glass.opacity;
    return (1.0 - metal::smoothstep(-0.72, 0.72, d_2)) * _e8;
}

metal::float2 glass_normal(
    metal::float3 field
) {
    return field.yz / metal::float2(metal::max(metal::length(field.yz), 0.0001));
}

metal::float4 glass_blur_tap(
    metal::float2 p_8,
    metal::texture2d<float, metal::access::sample> t_glass_scene,
    metal::sampler s_glass,
    constant GlassBlur& glass_blur
) {
    metal::float2 _e5 = glass_blur.covered_size;
    metal::float2 q_5 = metal::clamp(p_8, metal::float2(0.5), metal::max(_e5 - metal::float2(0.5), metal::float2(0.5)));
    metal::float2 _e17 = glass_blur.source_size;
    metal::float4 _e20 = t_glass_scene.sample(s_glass, q_5 / _e17, metal::level(0.0));
    return _e20;
}

struct vs_glass_shadowInput {
};
struct vs_glass_shadowOutput {
    metal::float4 position [[position]];
};
vertex vs_glass_shadowOutput vs_glass_shadow(
  uint vertex_id [[vertex_id]]
, constant GlassInstance& glass [[buffer(0)]]
) {
    metal::float4 _e3 = glass.bounds;
    GlassVarying _e4 = glass_rectangle(vertex_id, _e3, glass);
    const auto _tmp = _e4;
    return vs_glass_shadowOutput { _tmp.position };
}


struct vs_glassInput {
};
struct vs_glassOutput {
    metal::float4 position [[position]];
};
vertex vs_glassOutput vs_glass(
  uint vertex_id_1 [[vertex_id]]
, constant GlassInstance& glass [[buffer(0)]]
) {
    metal::float2 _e3 = glass.half_size;
    metal::float2 reach = _e3 + metal::float2(1.0);
    metal::float2 _e9 = glass.center;
    metal::float2 _e13 = glass.center;
    GlassVarying _e16 = glass_rectangle(vertex_id_1, metal::float4(_e9 - reach, _e13 + reach), glass);
    const auto _tmp_1 = _e16;
    return vs_glassOutput { _tmp_1.position };
}


struct fs_glass_shadowInput {
};
struct fs_glass_shadowOutput {
    metal::float4 member_2 [[color(0)]];
};
fragment fs_glass_shadowOutput fs_glass_shadow(
  metal::float4 position_1 [[position]]
, constant GlassInstance& glass [[buffer(0)]]
, metal::texture2d<float, metal::access::sample> t_glass_scene [[texture(0)]]
, metal::texture2d<float, metal::access::sample> t_glass_blurred [[texture(1)]]
, metal::sampler s_glass [[sampler(0)]]
) {
    const GlassVarying input = { position_1 };
    metal::float2 p_9 = input.position.xy;
    metal::float2 _e5 = glass.center;
    metal::float3 _e7 = glass_shape(p_9 - _e5, glass);
    float _e9 = glass_coverage(_e7.x, glass);
    float _e12 = glass.opacity;
    float strength_1 = (_e12 - _e9) / metal::max(1.0 - _e9, 0.001);
    if (strength_1 <= 0.0) {
        return fs_glass_shadowOutput { metal::float4(0.0) };
    }
    float _e26 = glass.half_size.x;
    float _e30 = glass.half_size.y;
    float half_min_2 = metal::min(_e26, _e30);
    metal::float2 _e33 = glass_normal(_e7);
    metal::float4 _e34 = glass_shadow(p_9, _e7.x, _e33, half_min_2, glass, t_glass_scene, t_glass_blurred, s_glass);
    return fs_glass_shadowOutput { _e34 * strength_1 };
}


struct fs_glass_cutoutInput {
};
struct fs_glass_cutoutOutput {
    metal::float4 member_3 [[color(0)]];
};
fragment fs_glass_cutoutOutput fs_glass_cutout(
  metal::float4 position_2 [[position]]
, constant GlassInstance& glass [[buffer(0)]]
) {
    const GlassVarying input_1 = { position_2 };
    metal::float2 _e5 = glass.center;
    metal::float3 _e7 = glass_shape(input_1.position.xy - _e5, glass);
    float _e9 = glass_coverage(_e7.x, glass);
    return fs_glass_cutoutOutput { metal::float4(_e9) };
}


struct fs_glassInput {
};
struct fs_glassOutput {
    metal::float4 member_4 [[color(0)]];
};
fragment fs_glassOutput fs_glass(
  metal::float4 position_3 [[position]]
, constant GlassInstance& glass [[buffer(0)]]
, metal::texture2d<float, metal::access::sample> t_glass_scene [[texture(0)]]
, metal::texture2d<float, metal::access::sample> t_glass_blurred [[texture(1)]]
, metal::sampler s_glass [[sampler(0)]]
) {
    const GlassVarying input_2 = { position_3 };
    metal::float2 p_10 = input_2.position.xy;
    metal::float2 _e5 = glass.center;
    metal::float3 _e7 = glass_shape(p_10 - _e5, glass);
    float _e9 = glass_coverage(_e7.x, glass);
    if (_e9 <= 0.0) {
        return fs_glassOutput { metal::float4(0.0) };
    }
    float _e17 = glass.half_size.x;
    float _e21 = glass.half_size.y;
    float half_min_3 = metal::min(_e17, _e21);
    metal::float2 _e24 = glass_normal(_e7);
    metal::float4 _e25 = glass_body(p_10, _e7.x, _e24, half_min_3, glass, t_glass_scene, t_glass_blurred, s_glass);
    float noise = metal::fract(52.982918 * metal::fract(metal::dot(p_10, metal::float2(0.06711056, 0.00583715)))) - 0.5;
    metal::float3 rgb_1 = metal::clamp(_e25.xyz + metal::float3(noise / 255.0), metal::float3(0.0), metal::float3(_e25.w));
    return fs_glassOutput { metal::float4(rgb_1, _e25.w) * _e9 };
}


struct vs_glass_fillInput {
};
struct vs_glass_fillOutput {
    metal::float4 position [[position]];
};
vertex vs_glass_fillOutput vs_glass_fill(
  uint vertex_id_2 [[vertex_id]]
) {
    GlassVarying out = {};
    metal::float2 corner = metal::float2(static_cast<float>((vertex_id_2 << 1u) & 2u), static_cast<float>(vertex_id_2 & 2u));
    out.position = metal::float4((corner * 2.0) - metal::float2(1.0), 0.0, 1.0);
    GlassVarying _e20 = out;
    const auto _tmp_2 = _e20;
    return vs_glass_fillOutput { _tmp_2.position };
}


struct fs_glass_blurInput {
};
struct fs_glass_blurOutput {
    metal::float4 member_6 [[color(0)]];
};
fragment fs_glass_blurOutput fs_glass_blur(
  metal::float4 position_4 [[position]]
, metal::texture2d<float, metal::access::sample> t_glass_scene [[texture(0)]]
, metal::sampler s_glass [[sampler(0)]]
, constant GlassBlur& glass_blur [[buffer(0)]]
) {
    const GlassVarying input_3 = { position_4 };
    metal::float4 c = {};
    metal::float2 p_11 = input_3.position.xy * 2.0;
    metal::float4 _e6 = glass_blur_tap(p_11, t_glass_scene, s_glass, glass_blur);
    c = _e6 * 100.0;
    metal::float4 _e10 = c;
    metal::float4 _e15 = glass_blur_tap(p_11 + metal::float2(-(1.6666666), 0.0), t_glass_scene, s_glass, glass_blur);
    c = _e10 + (_e15 * 30.0);
    metal::float4 _e19 = c;
    metal::float4 _e23 = glass_blur_tap(p_11 + metal::float2(1.6666666, 0.0), t_glass_scene, s_glass, glass_blur);
    c = _e19 + (_e23 * 30.0);
    metal::float4 _e27 = c;
    metal::float4 _e32 = glass_blur_tap(p_11 + metal::float2(0.0, -(1.6666666)), t_glass_scene, s_glass, glass_blur);
    c = _e27 + (_e32 * 30.0);
    metal::float4 _e36 = c;
    metal::float4 _e40 = glass_blur_tap(p_11 + metal::float2(0.0, 1.6666666), t_glass_scene, s_glass, glass_blur);
    c = _e36 + (_e40 * 30.0);
    metal::float4 _e44 = c;
    metal::float4 _e49 = glass_blur_tap(p_11 + metal::float2(-(1.6666666), -(1.6666666)), t_glass_scene, s_glass, glass_blur);
    c = _e44 + (_e49 * 9.0);
    metal::float4 _e53 = c;
    metal::float4 _e57 = glass_blur_tap(p_11 + metal::float2(1.6666666, -(1.6666666)), t_glass_scene, s_glass, glass_blur);
    c = _e53 + (_e57 * 9.0);
    metal::float4 _e61 = c;
    metal::float4 _e65 = glass_blur_tap(p_11 + metal::float2(-(1.6666666), 1.6666666), t_glass_scene, s_glass, glass_blur);
    c = _e61 + (_e65 * 9.0);
    metal::float4 _e69 = c;
    metal::float4 _e72 = glass_blur_tap(p_11 + metal::float2(1.6666666, 1.6666666), t_glass_scene, s_glass, glass_blur);
    c = _e69 + (_e72 * 9.0);
    metal::float4 _e76 = c;
    return fs_glass_blurOutput { _e76 / metal::float4(256.0) };
}

metal::int2 naga_f2i32(metal::float2 value) {
    return static_cast<metal::int2>(metal::clamp(value, -2147483600.0, 2147483500.0));
}


struct fs_glass_copyInput {
};
struct fs_glass_copyOutput {
    metal::float4 member_7 [[color(0)]];
};
fragment fs_glass_copyOutput fs_glass_copy(
  metal::float4 position_5 [[position]]
, metal::texture2d<float, metal::access::sample> t_glass_scene [[texture(0)]]
) {
    const GlassVarying input_4 = { position_5 };
    metal::float4 _e6 = t_glass_scene.read(metal::uint2(naga_f2i32(input_4.position.xy)), 0);
    return fs_glass_copyOutput { _e6 };
}
