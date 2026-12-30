// Glint: glass, a surface that shows what is painted beneath it.
//
// The optics, their numbers and most of this shader are from rust-glass, https://github.com/MasterKPG/rust-glass
// (crates/rust-glass/src/gpu/glass.wgsl, common.wgsl and blur.wgsl), brought to HLSL and to windows that can be
// seen through:
//
//     Copyright (c) 2026 Mohammad Amara
//
//     Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
//     documentation files (the "Software"), to deal in the Software without restriction, including without
//     limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the
//     Software, and to permit persons to whom the Software is furnished to do so, subject to the following
//     conditions:
//
//     The above copyright notice and this permission notice shall be included in all copies or substantial portions
//     of the Software.
//
//     THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
//     TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL
//     THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF
//     CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
//     DEALINGS IN THE SOFTWARE.
//
// The surface is flat in the middle and curves down near its outline. A ray through the curved part is bent towards
// the middle, so pixels near the edge show what is behind from further inside: pressed together, and mirrored right
// at the rim. A thin ring at the outline bends the other way and draws in light from beside the glass. Red is bent
// more than blue.
//
// All colors are premultiplied, since the window can be see-through where nothing opaque is painted.

struct Glass {
    uint order;
    float presence;
    Bounds bounds;
    Bounds content_mask;
    Bounds element_bounds;
    Corners corner_radii;
    Hsla tint;
    float refraction;
    float depth;
    float outer_refraction;
    float outer_depth;
    float blur;
    float rim_width;
    float shadow_radius;
    float shadow_y;
    float unit;
    float dispersion;
    float darkest;
    float lightest;
    float saturation;
    float rim;
    float rim_base;
    float dark_edge;
    float spill;
    float glow;
    float shade;
    float shadow;
    float shadow_tint;
    float darkness;
    float2 light;
    // 0 corners as they are, 1 squircles, 2 cut off, 3 scooped out, 4 two steps.
    uint shape;
    // What the curved edge is cut as: 0 a quarter of a circle, 1 a squircle, 2 a flat face, 3 two ridges, 4 hollow.
    uint profile;
    // The surface: 0 clear, 1 frosted, 2 brushed, 3 paper, 4 linen, 5 iridescent.
    uint finish;
    // How much of the light it gathers falls into its shadow.
    float caustic;
};

struct GlassVertexOutput {
    nointerpolation uint glass_id: TEXCOORD0;
    float4 position: SV_Position;
    nointerpolation float4 tint: COLOR0;
    float4 clip_distance: SV_ClipDistance;
};

struct GlassFragmentInput {
    nointerpolation uint glass_id: TEXCOORD0;
    float4 position: SV_Position;
    nointerpolation float4 tint: COLOR0;
};

struct GlassFragmentOutput {
    float4 color: SV_Target0;
    // How much of what is painted there it takes the place of.
    float4 covers: SV_Target1;
};

StructuredBuffer<Glass> glasses: register(t1);

// What is painted so far is in `t_sprite`: whole, and in five levels of half the size each.
static const float GLASS_LAST_LEVEL = 5.0;

// Whether the computer draws without a graphics card.
bool glass_is_plain() {
    return glass_is_slow != 0u;
}

GlassVertexOutput glass_vertex(uint vertex_id: SV_VertexID, uint instance_id: SV_InstanceID) {
    float2 unit_vertex = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
    uint glass_id = batch_start_index + instance_id;
    Glass glass = glasses[glass_id];

    GlassVertexOutput output;
    output.position = to_device_position(unit_vertex, glass.bounds);
    output.clip_distance = distance_from_clip_rect(unit_vertex, glass.bounds, glass.content_mask);
    output.tint = hsla_to_rgba(glass.tint);
    output.glass_id = glass_id;
    return output;
}

// How far `at` is outside the outline (x), and the way out of the glass there (yz). The corners are continuous: they
// touch a round corner of their radius in the middle and run out longer.
float3 glass_outline(Glass glass, float2 at) {
    float2 half_size = glass.element_bounds.size * 0.5;
    float2 p = at - glass.element_bounds.origin - half_size;
    float least = min(half_size.x, half_size.y);
    float radius = min(pick_corner_radius(p, glass.corner_radii), least);
    float2 side = float2(p.x < 0.0 ? -1.0 : 1.0, p.y < 0.0 ? -1.0 : 1.0);

    // Corners that are cut off, scooped out or stepped: the edges, and the cut where it is nearer.
    float3 outline;
    if (glass.shape >= 2u && radius > 0.0) {
        float2 outside = abs(p) - half_size;
        float3 cut_outline = outside.x > outside.y ? float3(outside.x, side.x, 0.0) : float3(outside.y, 0.0, side.y);
        float2 from_edges = -outside;
        if (from_edges.x < radius && from_edges.y < radius) {
            float cut;
            float2 way;
            if (glass.shape == 2u) {
                cut = (radius - from_edges.x - from_edges.y) * 0.70710678;
                way = float2(0.70710678, 0.70710678);
            } else if (glass.shape == 3u) {
                float far = max(length(from_edges), 1e-4);
                cut = radius - far;
                way = from_edges / far;
            } else {
                float near = max(round(radius / 3.0), 1.0);
                float further = max(round(radius * 2.0 / 3.0), near);
                float2 first = float2(further - from_edges.x, near - from_edges.y);
                float2 second = float2(near - from_edges.x, further - from_edges.y);
                float2 nearer = min(first.x, first.y) > min(second.x, second.y) ? first : second;
                cut = min(nearer.x, nearer.y);
                way = nearer.x < nearer.y ? float2(1.0, 0.0) : float2(0.0, 1.0);
            }
            if (cut > cut_outline.x) {
                cut_outline = float3(cut, side * way);
            }
        }
        outline = cut_outline;
    } else {
        // A squircle runs out longer still, and turns later.
        float longer = glass.shape == 1u ? 1.5 : 1.35;
        float further = glass.shape == 1u ? 0.5 : 0.35;
        float room = saturate((least - radius) / max(radius * further, 0.01));
        float r = max(radius * lerp(1.0, longer, room), 0.01);
        float n = lerp(2.0, glass.shape == 1u ? 3.2 : 2.83, room);

        float2 q = abs(p) - (half_size - r);
        float2 e = q - r;
        outline = e.x > e.y ? float3(e.x, side.x, 0.0) : float3(e.y, 0.0, side.y);
        if (q.x > 0.0 && q.y > 0.0) {
            float2 u = abs(q) / r;
            float along = pow(pow(u.x, n) + pow(u.y, n), 1.0 / n);
            float2 slope = pow(u, n - 1.0) * pow(along, 1.0 - n) / r;
            float steep = max(length(slope), 1e-5);
            outline = float3((along - 1.0) / steep, side * slope / steep);
        }
    }
    return outline;
}

// The profile of a bevel that is a quarter of a circle: 1 at the rim, falling steeply to 0 where the curved part ends.
float glass_bevel(float t) {
    float u = 1.0 - saturate(t);
    return 1.0 - sqrt(max(1.0 - u * u, 0.0));
}

// The same for an edge that is cut another way than as a quarter of a circle.
float glass_bevel_cut(uint profile, float t) {
    if (profile == 1u) {
        // A squircle: flat longer, and steeper at the rim.
        float u = 1.0 - saturate(t);
        float u4 = u * u * u * u;
        return 1.0 - sqrt(sqrt(max(1.0 - u4, 0.0)));
    }
    if (profile == 2u) {
        // A flat face: all that is behind it is moved alike.
        return 0.55 * smoothstep(1.0, 0.88, t);
    }
    if (profile == 3u) {
        // Two ridges, one inside the other.
        return t >= 1.0 ? 0.0 : 0.8 * glass_bevel(frac(max(t, 0.0) * 2.0));
    }
    if (profile == 4u) {
        // Hollow: it bends the other way.
        return -0.7 * glass_bevel(t);
    }
    return glass_bevel(t);
}

// How far along the way out the glass shows what is behind it, `depth` pixels inside its outline.
float glass_bend(Glass glass, float depth) {
    return glass.outer_refraction * glass_bevel(depth / max(glass.outer_depth, 0.5))
        - glass.refraction * glass_bevel_cut(glass.profile, depth / max(glass.depth, 0.5));
}

float4 glass_bicubic(float2 uv, float level) {
    float2 size;
    float levels;
    t_sprite.GetDimensions(uint(level), size.x, size.y, levels);
    float2 x = uv * size - 0.5;
    float2 f = frac(x);
    float2 i = floor(x);
    float2 w0 = (1.0 - f) * (1.0 - f) * (1.0 - f) / 6.0;
    float2 w1 = (4.0 - 6.0 * f * f + 3.0 * f * f * f) / 6.0;
    float2 w3 = f * f * f / 6.0;
    float2 w2 = 1.0 - w0 - w1 - w3;
    float2 g0 = w0 + w1;
    float2 g1 = w2 + w3;
    float2 h0 = (i - 0.5 + w1 / g0) / size;
    float2 h1 = (i + 1.5 + w3 / g1) / size;
    float4 a = t_sprite.SampleLevel(s_sprite, float2(h0.x, h0.y), level);
    float4 b = t_sprite.SampleLevel(s_sprite, float2(h1.x, h0.y), level);
    float4 c = t_sprite.SampleLevel(s_sprite, float2(h0.x, h1.y), level);
    float4 d = t_sprite.SampleLevel(s_sprite, float2(h1.x, h1.y), level);
    return lerp(lerp(d, c, g0.x), lerp(b, a, g0.x), g0.y);
}

// Where `p` is in the textures.
float2 glass_place(float2 p) {
    float2 size;
    float levels;
    t_sprite.GetDimensions(0, size.x, size.y, levels);
    return clamp(p, 0.5, global_viewport_size - 0.5) / size;
}

// What is behind the window's pixel `p`, blurred over about `radius` pixels.
float4 glass_behind(float2 p, float radius) {
    float2 uv = glass_place(p);
    float level = radius < 0.35 ? 0.0 : clamp(log2(1.0 + radius * 0.75), 0.0, GLASS_LAST_LEVEL);
    float sharper = floor(level);
    float softer = level - sharper;
    float4 color;
    [branch]
    if (level < 0.02 || glass_is_plain()) {
        color = t_sprite.SampleLevel(s_sprite, uv, level);
    } else {
        color = sharper < 0.5 ? t_sprite.SampleLevel(s_sprite, uv, 0.0) : glass_bicubic(uv, sharper);
        if (softer >= 0.02) {
            color = lerp(color, glass_bicubic(uv, min(sharper + 1.0, GLASS_LAST_LEVEL)), softer);
        }
    }
    return color;
}

// The same for what is looked at very softly: from one level only.
float4 glass_around(float2 p, float radius) {
    float level = clamp(round(log2(1.0 + radius * 0.75)), 0.0, GLASS_LAST_LEVEL);
    float2 uv = glass_place(p);
    float4 color;
    [branch]
    if (glass_is_plain()) {
        color = t_sprite.SampleLevel(s_sprite, uv, level);
    } else {
        color = glass_bicubic(uv, level);
    }
    return color;
}

float glass_luma(float3 color) {
    return dot(color, float3(0.299, 0.587, 0.114));
}

float4 glass_vibrance(float4 color, float saturation) {
    return float4(max(lerp(glass_luma(color.rgb).xxx, color.rgb, saturation), 0.0), color.a);
}

// Lays an opaque color over `below`, `amount` of it.
float4 glass_lay(float4 below, float3 color, float amount) {
    return float4(lerp(below.rgb, color, amount), lerp(below.a, 1.0, amount));
}

float glass_bell(float x) {
    return exp(-x * x);
}

// The shadow beside the glass, colored by the light that passed through it.
float4 glass_shadow(Glass glass, float2 p, float d, float2 n) {
    float fallen = glass_outline(glass, p - float2(0.0, glass.shadow_y)).x;
    float soft = 1.0 / (1.0 + exp(fallen / max(glass.shadow_radius * 0.38, 0.01)));
    float contact = exp(-max(d, 0.0) / (1.2 * glass.unit)) * min(glass.dark_edge, 0.3) * 0.30;
    float a = saturate(glass.shadow * soft + contact) * glass.presence;
    float3 rgb = 0.0;
    // The light that the glass gathers falls into its shadow, on the side away from the light.
    float pool = 0.0;
    float3 gathered = 0.0;
    if (glass.caustic > 0.0) {
        float away = max(-dot(n, glass.light), 0.0);
        float near = exp(-max(d, 0.0) / max(glass.shadow_radius * 0.6, 2.0 * glass.unit));
        pool = glass.caustic * pow(away, 1.5) * near * glass.presence;
    }
    if ((glass.shadow_tint > 0.0 || pool > 0.004) && a > 0.004 && !glass_is_plain()) {
        float half_width = min(glass.element_bounds.size.x, glass.element_bounds.size.y) * 0.5;
        float2 middle = glass.element_bounds.origin + glass.element_bounds.size * 0.5;
        float2 q = p - n * (max(d, 0.0) + half_width * 0.95);
        float spread = max(half_width * 1.6, 10.0 * glass.unit);
        float3 passed = glass_vibrance(glass_around(lerp(q, middle, 0.55), spread), 2.4).rgb;
        rgb = min(passed * passed * 1.05, 1.0) * glass.shadow_tint;
        gathered = min(passed * passed * 1.6 + 0.08, 1.0);
    } else {
        // Nothing was looked at that could fall there.
        pool = 0.0;
    }
    pool = pool > 0.004 ? pool : 0.0;
    return float4(rgb * a * (1.0 - pool) + gathered * pool, max(a, pool));
}

// What is seen through the glass, bent and blurred, its colors taken apart where it is bent the most.
float4 glass_seen(Glass glass, float2 p, float depth, float2 n, float away) {
    // The colors change sides on the far side, where light leaves the body.
    float dispersion = glass.dispersion * lerp(1.0, -0.55, smoothstep(0.0, 0.5, away));
    float shift = glass_bend(glass, depth);
    // How many pixels behind the glass one pixel of it covers along the way out: many near the rim.
    float covers = abs(1.0 - glass_bend(glass, depth + 0.5) + glass_bend(glass, max(depth - 0.5, 0.0)));
    // The rim of real glass stays clearer than its body.
    float blur = glass.blur * lerp(0.45, 1.0, smoothstep(0.0, max(glass.depth, 1.0), depth));
    float spread = abs(shift * dispersion);
    float smoothed = max(blur, min((covers - 1.0) * 0.4, 6.0));

    float4 color;
    [branch]
    if (blur < 3.0 && (spread > 0.35 || covers > 1.3) && !glass_is_plain()) {
        float4 sum = 0.0;
        float3 weights = 0.0;
        float radius = max(blur < 1.2 ? 0.0 : blur, min(covers * 0.09, 2.0));
        [loop]
        for (uint i = 0u; i < 8u; i++) {
            float t = (float(i) + 0.5) / 8.0;
            // The color and the part of the pixel run through their steps in different orders.
            float within = (float((i * 5u + 2u) % 8u) + 0.5) / 8.0 - 0.5;
            float3 weight = max(1.0 - abs(t - float3(0.0, 0.5, 1.0)) * 1.9, 0.0);
            float hue = 1.0 - 2.0 * t;
            float bend = glass_bend(glass, max(depth + within, 0.0)) * (1.0 + dispersion * hue) - within;
            float4 seen = glass_behind(p + n * bend, radius);
            sum += float4(seen.rgb * weight, seen.a / 8.0);
            weights += weight;
        }
        color = float4(sum.rgb / weights, sum.a);
    } else {
        color = glass_behind(p + n * shift, smoothed);
        [branch]
        if (spread > 0.35 && !glass_is_plain()) {
            color.r = glass_behind(p + n * shift * (1.0 + dispersion), smoothed).r;
            color.b = glass_behind(p + n * shift * (1.0 - dispersion), smoothed).b;
        }
    }
    return color;
}

// The light on the glass: the glow and the shade of its body, the dark line inside its outline and the bright rim.
float4 glass_lit(Glass glass, float4 color, float2 p, float d, float2 n, float near, float away) {
    float unit = glass.unit;
    float depth = max(-d, 0.0);
    float half_width = min(glass.element_bounds.size.x, glass.element_bounds.size.y) * 0.5;

    float body = max(min(half_width * 0.95, 34.0 * unit), 1.0);
    float out_of_body = 1.0 - smoothstep(0.0, body, depth);
    out_of_body *= out_of_body;
    color.rgb *= 1.0 - glass.shade * out_of_body * near;
    color = glass_lay(color, 1.0, glass.glow * out_of_body * away);

    // The rim is where light turns the most, so the dark line has the color of all that is behind the body.
    float edge = glass_bell(max(-d - 0.18 * unit, 0.0) / max(0.40 * unit, 0.7));
    if (edge > 0.01 && glass.dark_edge > 0.0) {
        float2 middle = glass.element_bounds.origin + glass.element_bounds.size * 0.5;
        float2 q = lerp(p - n * half_width, middle, 0.8);
        float4 passed = glass_vibrance(glass_around(q, max(half_width * 0.85, 6.0 * unit)), 10.0);
        float amount = glass.dark_edge * edge * (1.0 - 0.92 * smoothstep(0.1, 0.8, away));
        color = lerp(color, float4(min(passed.rgb, passed.a) * 0.5, max(passed.a, color.a)), amount);
    }

    // The end of the glass, where its surface curves away: a little darker, on light glass.
    float band_width = max(min(glass.depth * 0.55, half_width * 0.5), 2.0 * unit);
    float band = 1.0 - smoothstep(0.0, band_width, depth);
    color.rgb *= 1.0 - band * band * lerp(0.05, 0.0, glass.darkness);

    // The rim: a fine bright line that fades into the body.
    float rim_width = max(glass.rim_width, 0.9);
    float fine = glass_bell((-d - rim_width * 0.55) / (rim_width * 0.68));
    float soft = exp(-depth / (rim_width * 3.2));
    float profile = 0.55 * fine + 0.45 * soft * (1.0 - 0.5 * glass.darkness);
    float halo = exp(-depth / max(2.0 * unit, 0.8)) * min(glass.glow * 2.4, 0.6) * smoothstep(0.0, 0.5, away);
    float faces = (1.0 - 0.9 * glass.dark_edge) * pow(near, 1.6) + pow(away, 1.2);
    float all_around = glass.rim_base + (1.0 - glass.rim_base) * min(faces, 1.0);
    float3 bright = lerp(1.0, min(glass_vibrance(color, 1.4).rgb * 1.5 + 0.15, 1.0), 0.25);
    return glass_lay(color, bright, saturate(glass.rim * (all_around * profile + faces * halo)));
}

// A number from 0 to 1 that is as good as any other, and the same for the same place.
float glass_grain(float2 at) {
    return frac(sin(dot(at, float2(127.1, 311.7))) * 43758.5453);
}

// The same, going softly from one place to the next.
float glass_cloud(float2 at) {
    float2 square = floor(at);
    float2 into = frac(at);
    into = into * into * (3.0 - 2.0 * into);
    float top = lerp(glass_grain(square), glass_grain(square + float2(1.0, 0.0)), into.x);
    float foot = lerp(glass_grain(square + float2(0.0, 1.0)), glass_grain(square + float2(1.0, 1.0)), into.x);
    return lerp(top, foot, into.y);
}

// What the surface of the glass is, on the color that is seen through it. The pattern lies on the piece: it goes with
// it when the piece moves, and is as fine on a screen with more pixels.
float4 glass_finished(Glass glass, float4 color, float2 p, float depth, float facing) {
    float2 at = (p - glass.element_bounds.origin) / max(glass.unit, 0.01);
    float3 rgb = color.rgb;
    if (glass.finish == 1u) {
        // Frosted: a little milk, a grain, and now and then a glitter.
        float glitter = pow(glass_grain(floor(at) + 17.0), 28.0);
        rgb = lerp(rgb, color.a, 0.05) * (0.97 + 0.06 * glass_grain(floor(at)));
        rgb += glitter * 0.12 * color.a;
    } else if (glass.finish == 2u) {
        // Brushed one way: fine lines of uneven strength, and a band of light across them.
        float lines = glass_cloud(float2(at.x * 0.035, at.y * 1.9));
        float band = (p.y - glass.element_bounds.origin.y) / max(glass.element_bounds.size.y, 1.0) - 0.32;
        rgb *= 0.92 + 0.14 * lines;
        rgb += exp(-band * band * 14.0) * 0.07 * color.a;
    } else if (glass.finish == 3u) {
        // Paper: fibers that lie every way, and nothing that shines.
        float2 one = float2(at.x * 0.825 + at.y * 0.565, at.y * 0.825 - at.x * 0.565);
        float2 other = float2(at.x * 0.622 - at.y * 0.783, at.y * 0.622 + at.x * 0.783);
        float fibers = 0.6 * glass_cloud(one * float2(0.9, 0.12)) + 0.4 * glass_cloud(other * float2(0.11, 0.8));
        rgb = lerp(rgb, glass_luma(rgb).xxx, 0.12) * (0.94 + 0.10 * fibers);
        rgb += (glass_grain(floor(at)) - 0.5) * 0.03 * color.a;
    } else if (glass.finish == 4u) {
        // Linen: threads that cross, each a little thicker or thinner than the next.
        float weave = 0.5 * abs(sin(at.x * 1.0472)) + 0.5 * abs(sin(at.y * 1.0472));
        float threads = glass_cloud(float2(at.x * 0.06, at.y * 0.9)) + glass_cloud(float2(at.x * 0.9, at.y * 0.06));
        rgb *= 0.90 + 0.10 * weave + 0.03 * threads;
    } else if (glass.finish == 5u) {
        // Iridescent: a film whose color goes with where on the glass it is and how it faces the light.
        float2 from_middle = p - glass.element_bounds.origin - glass.element_bounds.size * 0.5;
        float phase = (depth * 0.045 + dot(from_middle, float2(0.004, 0.006))) / max(glass.unit, 0.01) + facing * 0.35;
        float3 film = 0.5 + 0.5 * cos(6.2831853 * (phase + float3(0.0, 0.33, 0.67)));
        float amount = 0.10 + 0.30 * exp(-depth / max(glass.depth * 1.5, 4.0 * glass.unit));
        rgb = lerp(rgb, rgb * 0.6 + film * 0.55 * color.a, amount);
    }
    return float4(clamp(rgb, 0.0, color.a), color.a);
}

GlassFragmentOutput glass_fragment(GlassFragmentInput input) {
    Glass glass = glasses[input.glass_id];
    float2 p = input.position.xy;
    float3 outline = glass_outline(glass, p);
    float d = outline.x;
    float2 n = outline.yz;
    float covers = smoothstep(0.72, -0.72, d);

    float4 under = 0.0;
    [branch]
    if (covers < 1.0 && glass.shadow > 0.001) {
        under = glass_shadow(glass, p, d, n);
    }

    GlassFragmentOutput output;
    output.color = under;
    output.covers = under.a;
    [branch]
    if (covers > 0.0) {
        float depth = max(-d, 0.0);
        float facing = dot(n, glass.light);
        float near = max(facing, 0.0);
        float away = max(-facing, 0.0);
        float4 color = glass_seen(glass, p, depth, n, away);

        // Light from around the glass lies on its edge.
        float spill = glass.spill * (1.0 - 0.5 * glass.darkness) * exp(-depth / max(glass.depth * 0.8, 1.0));
        if (spill > 0.008 && !glass_is_plain()) {
            float2 beside = p + n * (glass.depth * 0.8 + 6.0 * glass.unit);
            color = lerp(color, glass_vibrance(glass_around(beside, 14.0 * glass.unit), 1.5), spill);
        }

        // The face: colors stronger, from the darkest to the lightest that it lets through, and its own color.
        color = glass_vibrance(color, glass.saturation);
        float light = lerp(0.5, glass_luma(color.rgb) / max(color.a, 0.001), color.a);
        float range = glass.lightest - glass.darkest;
        color = float4(color.rgb * range + glass.darkest, color.a * range + 1.0 - range);
        // Colored glass keeps its hue and follows how light it is behind it.
        float3 tint = input.tint.rgb * (0.86 + 0.26 * light) + 0.05 * light;
        color = glass_lay(color, tint, input.tint.a);
        [branch]
        if (glass.finish != 0u) {
            color = glass_finished(glass, color, p, depth, facing);
        }

        color = glass_lit(glass, color, p, d, n, near, away);
        float noise = frac(52.9829189 * frac(dot(p, float2(0.06711056, 0.00583715)))) - 0.5;
        color.rgb = clamp(color.rgb + noise / 255.0, 0.0, color.a);

        float body = covers * glass.presence;
        output.color = color * body + under * (1.0 - body);
        output.covers = body + under.a * (1.0 - body);
    }
    return output;
}

// One level of what is painted so far, from the one that is twice as large.

struct GlassLevel {
    // The part of the level that is drawn: left, top, right and bottom, from 0 to 1.
    float4 area;
    // One pixel of the level above.
    float2 pixel;
    // The last place in the level above that is still the window.
    float2 last;
};

struct GlassLevelVertexOutput {
    float4 position: SV_Position;
    float2 place: TEXCOORD0;
};

StructuredBuffer<GlassLevel> glass_levels: register(t1);

GlassLevelVertexOutput glass_level_vertex(uint vertex_id: SV_VertexID) {
    float2 unit_vertex = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
    GlassLevel level = glass_levels[0];
    float2 place = lerp(level.area.xy, level.area.zw, unit_vertex);

    GlassLevelVertexOutput output;
    output.position = float4(place * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    output.place = place;
    return output;
}

float4 glass_level_at(GlassLevel level, float2 place) {
    return t_sprite.SampleLevel(s_sprite, clamp(place, level.pixel * 0.5, level.last), 0.0);
}

float4 glass_level_fragment(GlassLevelVertexOutput input): SV_Target {
    GlassLevel level = glass_levels[0];
    float4 color = glass_level_at(level, input.place) * 4.0;
    color += glass_level_at(level, input.place + level.pixel * float2(-1.0, -1.0));
    color += glass_level_at(level, input.place + level.pixel * float2(1.0, -1.0));
    color += glass_level_at(level, input.place + level.pixel * float2(-1.0, 1.0));
    color += glass_level_at(level, input.place + level.pixel * float2(1.0, 1.0));
    return color / 8.0;
}
