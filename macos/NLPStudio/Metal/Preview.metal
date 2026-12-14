// Editor preview: density -> print curves -> look -> display sRGB.
// 1:1 MSL translation of src/app/preview.wgsl (mirrors
// pipeline::Renderer::positive / output, without sharpening).
// Note WGSL select(falseVal, trueVal, cond) == MSL cond ? trueVal : falseVal.
#include <metal_stdlib>
using namespace metal;
// Part of the negative to draw: u0, v0, u1, v1; then linear MelissaRGB ->
// linear sRGB rows (w: luminance weights); look: strength, saturation,
// has tables, identity; lut: density at entry 0, at the last entry,
// entries, linear output; size: negative w/h, print tone per stop, straighten degrees.
struct PreviewParams {
    float4 uv;
    float4 out0;
    float4 out1;
    float4 out2;
    float4 look;
    float4 lut;
    float4 size;
};
struct PreviewVOut {
    float4 pos [[position]];
    float2 uv;
};
struct OverlayParams {
    float4 uv;
};
// Print tone span of the profile table (curve::PROFILE_XMIN / XMAX).
constant float PROFILE_XMIN = -0.5;
constant float PROFILE_XMAX = 1.5;
constant float GAMUT_KNEE = 0.8;
constant uint HUES = 24;
constant uint SATS = 5;
constant uint VALUES = 8;
static inline float component4(float4 v, uint ch) {
    return ch == 0u ? v.x : ch == 1u ? v.y : ch == 2u ? v.z : v.w;
}
static inline float component3(float3 v, uint ch) {
    return ch == 0u ? v.x : ch == 1u ? v.y : v.z;
}
// One triangle covering the viewport (the callback's rectangle).
static inline PreviewVOut full_screen_vertex(uint i) {
    uint x = (i << 1u) & 2u;
    uint y = i & 2u;
    PreviewVOut o;
    o.pos = float4(float(x) * 2.0 - 1.0, 1.0 - float(y) * 2.0, 0.0, 1.0);
    o.uv = float2(float(x), float(y));
    return o;
}
vertex PreviewVOut preview_vs(uint i [[vertex_id]]) {
    return full_screen_vertex(i);
}
vertex PreviewVOut overlay_vs(uint i [[vertex_id]]) {
    return full_screen_vertex(i);
}
// Densities: manual bilinear, clamped like WGSL textureLoad + clamp.
static inline float4 density(float2 uv, texture2d<float> neg,
                             constant PreviewParams &p) {
    float2 dims = p.size.xy;
    float2 xy = uv * dims - 0.5;
    float2 f = fract(xy);
    int2 i0 = int2(floor(xy));
    int2 mx = int2(dims) - int2(1, 1);
    int2 zero = int2(0, 0);
    float4 a = neg.read(uint2(min(max(i0, zero), mx)));
    float4 b = neg.read(uint2(min(max(i0 + int2(1, 0), zero), mx)));
    float4 c = neg.read(uint2(min(max(i0 + int2(0, 1), zero), mx)));
    float4 d = neg.read(uint2(min(max(i0 + int2(1, 1), zero), mx)));
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}
// Dodge & burn in stops, sampled like the densities (burn texture size).
static inline float local(float2 uv, texture2d<float> burn,
                          constant PreviewParams &p) {
    if (p.size.z == 0.0) {
        return 0.0;
    }
    float2 dims = p.size.xy;
    float2 xy = uv * dims - 0.5;
    float2 f = fract(xy);
    int2 i0 = int2(floor(xy));
    int2 mx = int2(burn.get_width(), burn.get_height()) - int2(1, 1);
    int2 zero = int2(0, 0);
    float a = burn.read(uint2(min(max(i0, zero), mx))).x;
    float b = burn.read(uint2(min(max(i0 + int2(1, 0), zero), mx))).x;
    float c = burn.read(uint2(min(max(i0 + int2(0, 1), zero), mx))).x;
    float d = burn.read(uint2(min(max(i0 + int2(1, 1), zero), mx))).x;
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}
static inline float curve(uint ch, float d, constant PreviewParams &p,
                          device const float4 *tables) {
    float n = p.lut.z;
    float x = clamp((d - p.lut.x) / (p.lut.y - p.lut.x) * (n - 1.0), 0.0, n - 1.0);
    uint i = min(uint(x), uint(n) - 1u);
    uint j = min(i + 1u, uint(n) - 1u);
    float t = x - float(i);
    float a = component4(tables[i], ch);
    return a + (component4(tables[j], ch) - a) * t;
}
static inline float profile(float v, constant PreviewParams &p,
                            device const float4 *tables) {
    float n = p.lut.z;
    float x = clamp((v - PROFILE_XMIN) / (PROFILE_XMAX - PROFILE_XMIN) * (n - 1.0),
                    0.0, n - 1.0);
    uint i = min(uint(x), uint(n) - 2u);
    float t = x - float(i);
    float a = tables[i].w;
    return a + (tables[i + 1u].w - a) * t;
}
// Tone profile on largest/smallest channel, middle kept between (rgb_tone).
static inline float3 print_tone(float3 x, constant PreviewParams &p,
                                device const float4 *tables) {
    float hi = max(x.x, max(x.y, x.z));
    float lo = min(x.x, min(x.y, x.z));
    float fh = profile(hi, p, tables);
    float fl = profile(lo, p, tables);
    float span = hi - lo;
    if (span <= 1e-6) {
        return clamp(float3(fh, fh, fh), float3(0.0), float3(1.0));
    }
    float3 o = fl + (fh - fl) * (x - float3(lo, lo, lo)) / span;
    return clamp(o, float3(0.0), float3(1.0));
}
static inline float rem_f(float x, float m) {
    return x - m * floor(x / m);
}
static inline float3 rgb_to_hsv(float3 c) {
    float mx = max(c.x, max(c.y, c.z));
    float mn = min(c.x, min(c.y, c.z));
    float d = mx - mn;
    float s = 0.0;
    if (mx > 0.0) {
        s = d / mx;
    }
    float h = 0.0;
    if (d > 1e-9) {
        if (mx == c.x) {
            h = 60.0 * rem_f((c.y - c.z) / d, 6.0);
        } else if (mx == c.y) {
            h = 60.0 * ((c.z - c.x) / d + 2.0);
        } else {
            h = 60.0 * ((c.x - c.y) / d + 4.0);
        }
    }
    return float3(h, s, mx);
}
static inline float3 hsv_to_rgb(float hue, float s, float v) {
    if (s <= 0.0) {
        return float3(v, v, v);
    }
    float h = rem_f(hue, 360.0) / 60.0;
    float i = floor(h);
    float f = h - i;
    float pp = v * (1.0 - s);
    float q = v * (1.0 - s * f);
    float t = v * (1.0 - s * (1.0 - f));
    switch (int(i)) {
        case 0: return float3(v, t, pp);
        case 1: return float3(q, v, pp);
        case 2: return float3(pp, v, t);
        case 3: return float3(pp, q, v);
        case 4: return float3(t, pp, v);
        default: return float3(v, pp, q);
    }
}
// Node index and weight of the next node, for x in 0..1 over n nodes.
static inline float2 node_idx(float x, uint n) {
    float q = clamp(x, 0.0, 1.0) * float(n - 1u);
    uint i = min(uint(q), n - 2u);
    return float2(float(i), q - float(i));
}
static inline float3 grid_sample(uint h, uint s, uint v,
                                 constant PreviewParams &p,
                                 device const float4 *tables) {
    uint base = uint(p.lut.z);
    return tables[base + (h * SATS + s) * VALUES + v].xyz;
}
static inline float3 grey_sample(float v, constant PreviewParams &p,
                                 device const float4 *tables) {
    uint base = uint(p.lut.z) + HUES * SATS * VALUES;
    float2 n = node_idx(v, 11u);
    uint i = uint(n.x);
    return mix(tables[base + i].xyz, tables[base + i + 1u].xyz, n.y);
}
// Saturation scale eased back to 1 on skin tones (engine::look::skin_kept).
static inline float skin_kept(float h, float s, float sat) {
    float dh = abs(rem_f(h - 25.0 + 180.0, 360.0) - 180.0);
    float hue = clamp(1.0 - dh / 20.0, 0.0, 1.0);
    float chroma = clamp((0.75 - s) / 0.25, 0.0, 1.0);
    float skin = hue * hue * (3.0 - 2.0 * hue) * chroma;
    return sat + (1.0 - sat) * skin;
}
static inline float3 apply_look(float3 c, constant PreviewParams &p,
                                device const float4 *tables) {
    if (p.look.w > 0.5) {
        return c;
    }
    float3 hsv = rgb_to_hsv(clamp(c, float3(0.0), float3(1.0)));
    float h = hsv.x;
    float s = hsv.y;
    float v = hsv.z;
    float k = p.look.x;
    float sat = skin_kept(h, s, p.look.y);
    if (p.look.z < 0.5 || k <= 0.0) {
        return hsv_to_rgb(h, min(s * sat, 1.0), v);
    }
    float hp = rem_f(h, 360.0) / 360.0 * float(HUES);
    uint hi = uint(hp) % HUES;
    float ht = hp - floor(hp);
    float2 sn = node_idx(s, SATS);
    float2 vn = node_idx(v, VALUES);
    float3 acc = float3(0.0);
    for (uint a = 0u; a < 2u; a++) {
        uint hh = (hi + a) % HUES;
        float hw = a == 1u ? ht : 1.0 - ht;
        for (uint b = 0u; b < 2u; b++) {
            float sw = b == 1u ? sn.y : 1.0 - sn.y;
            for (uint e = 0u; e < 2u; e++) {
                float vw = e == 1u ? vn.y : 1.0 - vn.y;
                acc += hw * sw * vw * grid_sample(hh, uint(sn.x) + b, uint(vn.x) + e, p, tables);
            }
        }
    }
    float3 g = grey_sample(v, p, tables);
    float gv = (g.x + g.y + g.z) / 3.0;
    float v2 = v + (gv + acc.z - v) * k;
    float s2 = clamp(s * (1.0 + (acc.y - 1.0) * k) * sat, 0.0, 1.0);
    float3 o = hsv_to_rgb(h + acc.x * k, s2, clamp(v2, 0.0, 1.0));
    return o + (g - float3(gv, gv, gv)) * (1.0 - s) * k;
}
static inline float srgb_decode(float v) {
    if (v <= 0.04045) {
        return v / 12.92;
    }
    return pow((v + 0.055) / 1.055, 2.4);
}
static inline float srgb_encode(float v) {
    if (v <= 0.0031308) {
        return v * 12.92;
    }
    return 1.055 * pow(v, 1.0 / 2.4) - 0.055;
}
// Soft gamut compression towards grey of same luminance (compress_gamut).
static inline float3 compress_gamut(float3 o, constant PreviewParams &p) {
    float g = clamp(dot(float3(p.out0.w, p.out1.w, p.out2.w), o), 0.0, 1.0);
    float d = 0.0;
    for (uint c = 0u; c < 3u; c++) {
        float v = component3(o, c);
        if (v < g) {
            d = max(d, (g - v) / max(g, 1e-6));
        } else if (v > g) {
            d = max(d, (v - g) / max(1.0 - g, 1e-6));
        }
    }
    if (d <= GAMUT_KNEE) {
        return o;
    }
    float x = (d - GAMUT_KNEE) / (1.0 - GAMUT_KNEE);
    float k = (GAMUT_KNEE + (1.0 - GAMUT_KNEE) * x / (1.0 + x)) / d;
    return float3(g, g, g) + (o - float3(g, g, g)) * k;
}
// Live straighten rotation (mirrors Rust decode::straighten_cow).
static inline float2 straighten_uv(float2 uv, constant PreviewParams &p) {
    float deg = p.size.w;
    if (abs(deg) < 0.01) {
        return uv;
    }
    float th = deg * (3.14159265358979323846 / 180.0);
    float c = cos(th);
    float s = sin(th);
    float2 dims = p.size.xy;
    float sc = min(dims.y / (dims.y * abs(c) + dims.x * abs(s)),
                   dims.x / (dims.x * abs(c) + dims.y * abs(s)));
    float2 d = (uv - 0.5) * dims * sc;
    float2 rot = float2(d.x * c + d.y * s, -d.x * s + d.y * c);
    return 0.5 + rot / dims;
}
fragment float4 preview_fs(PreviewVOut in [[stage_in]],
                           texture2d<float> neg [[texture(0)]],
                           texture2d<float> burn [[texture(1)]],
                           device const float4 *tables [[buffer(1)]],
                           constant PreviewParams &p [[buffer(0)]]) {
    float2 uv = straighten_uv(mix(p.uv.xy, p.uv.zw, in.uv), p);
    float3 d = density(uv, neg, p).xyz;
    // Dodge & burn moves print time before the tone profile.
    float shift = local(uv, burn, p) * p.size.z;
    float3 tone = float3(curve(0u, d.x, p, tables), curve(1u, d.y, p, tables),
                         curve(2u, d.z, p, tables)) + float3(shift, shift, shift);
    float3 pos = apply_look(print_tone(tone, p, tables), p, tables);
    float3 c = clamp(pos, float3(0.0), float3(1.0));
    float3 lin = float3(srgb_decode(c.x), srgb_decode(c.y), srgb_decode(c.z));
    float3 o = clamp(compress_gamut(float3(dot(p.out0.xyz, lin), dot(p.out1.xyz, lin),
                                           dot(p.out2.xyz, lin)), p),
                     float3(0.0), float3(1.0));
    if (p.lut.w > 0.5) {
        return float4(o, 1.0);
    }
    return float4(srgb_encode(o.x), srgb_encode(o.y), srgb_encode(o.z), 1.0);
}
// Textured RGBA overlay (clipping / burn mask / spots), alpha-blended by
// pipeline state; uv selects the same part of the image as the preview.
fragment float4 overlay_fs(PreviewVOut in [[stage_in]],
                           texture2d<float> tex [[texture(0)]],
                           sampler samp [[sampler(0)]],
                           constant OverlayParams &p [[buffer(0)]]) {
    float2 uv = mix(p.uv.xy, p.uv.zw, in.uv);
    return tex.sample(samp, uv);
}
